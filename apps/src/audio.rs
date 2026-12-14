use anyhow::{Context, Result, ensure};
use cpal::{SampleFormat, traits::*};
use std::{
    io::Cursor,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
// The mono 16-bit PCM writer below emits a standard 44-byte RIFF header.
const PCM_HEADER: usize = 44;
const MAX: usize = (three_yiddish_client::LIMIT as usize - PCM_HEADER) / 2;

fn append_frames<T: cpal::Sample>(buf: &mut Vec<i16>, input: &[T], channels: usize)
where
    i16: cpal::FromSample<T>,
{
    let remaining = MAX.saturating_sub(buf.len());
    buf.extend(
        input
            .chunks_exact(channels)
            .take(remaining)
            .map(|frame| frame[0].to_sample::<i16>()),
    );
}

// LiveSession has an optional terminal recorder. Slint owns its Mic separately.
pub(super) type Recorder = Mic;
pub enum CaptureStop {
    InputLost,
    SizeLimit,
}

pub struct Mic {
    pub started: std::time::Instant,
    _stream: cpal::Stream,
    pub(super) rate: u32,
    data: Arc<Mutex<Vec<i16>>>,
    failed: Arc<AtomicBool>,
}
impl Mic {
    pub fn start() -> Result<Self> {
        let dev = cpal::default_host()
            .default_input_device()
            .context("No microphone available")?;
        let config = dev.default_input_config()?;
        let data = Arc::new(Mutex::new(Vec::new()));
        let failed = Arc::new(AtomicBool::new(false));
        let lost = failed.clone();
        let buf = data.clone();
        let channels = config.channels() as usize;
        macro_rules! stream {
            ($t:ty) => {
                dev.build_input_stream(
                    config.config(),
                    move |d: &[$t], _| {
                        if let Ok(mut b) = buf.lock() {
                            append_frames(&mut b, d, channels);
                        }
                    },
                    move |_| lost.store(true, Ordering::Relaxed),
                    None,
                )?
            };
        }
        let stream = match config.sample_format() {
            SampleFormat::F32 => stream!(f32),
            SampleFormat::I16 => stream!(i16),
            SampleFormat::I32 => stream!(i32),
            _ => anyhow::bail!("Unsupported microphone format"),
        };
        stream.play()?;
        Ok(Self {
            started: std::time::Instant::now(),
            _stream: stream,
            rate: config.sample_rate(),
            data,
            failed,
        })
    }
    pub fn meter(&self) -> (f32, Option<CaptureStop>) {
        let buf = self.data.lock().unwrap();
        let peak = buf
            .iter()
            .rev()
            .take(2048)
            .map(|v| v.unsigned_abs())
            .max()
            .unwrap_or(0);
        let stop = if self.failed.load(Ordering::Relaxed) {
            Some(CaptureStop::InputLost)
        } else if buf.len() >= MAX {
            Some(CaptureStop::SizeLimit)
        } else {
            None
        };
        (peak as f32 / 32768., stop)
    }
    pub fn drain(&self) -> Vec<i16> {
        std::mem::take(&mut *self.data.lock().unwrap())
    }
    pub fn finish(self) -> (u32, Vec<i16>) {
        // Close the input before taking the final buffer, including on Activity pause.
        drop(self._stream);
        let samples = std::mem::take(&mut *self.data.lock().unwrap());
        (self.rate, samples)
    }
}
pub fn wav(rate: u32, samples: Vec<i16>) -> Result<Vec<u8>> {
    ensure!(
        !samples.is_empty(),
        "No audio captured. Check your microphone."
    );
    let mut wav = Cursor::new(Vec::with_capacity(PCM_HEADER + samples.len() * 2));
    let mut w = hound::WavWriter::new(
        &mut wav,
        hound::WavSpec {
            channels: 1,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for s in samples {
        w.write_sample(s)?
    }
    w.finalize()?;
    Ok(wav.into_inner())
}

use rodio::Source;
use std::time::Duration;
use three_yiddish_client::playback::{self, Region, clock};

#[derive(Default)]
struct CursorState {
    position: f32,
    seek: Option<f32>,
    region: Region,
    failed: bool,
}

// Handle seeks before rodio applies speed, on the decoder thread. A UI event
// must never wait for a paused or drained output device to acknowledge a seek.
fn controlled(source: impl Source, state: Arc<Mutex<CursorState>>) -> impl Source {
    source
        .track_position()
        .periodic_access(Duration::from_millis(10), move |src| {
            let now = src.get_pos().as_secs_f32();
            let target = {
                let mut s = state.lock().unwrap();
                s.position = now;
                // Resolve an explicit jump against B before the decoder can drain at EOF.
                let requested = s.seek.take();
                s.region.restart(requested.unwrap_or(now)).or(requested)
            };
            if let Some(pos) = target {
                let result = src.try_seek(Duration::from_secs_f32(pos));
                let mut s = state.lock().unwrap();
                if result.is_err() {
                    s.failed = true;
                    s.region = Region::Off;
                } else {
                    s.position = pos;
                }
            }
        })
}

pub struct Playback {
    pub preview: bool,
    player: rodio::Player,
    state: Arc<Mutex<CursorState>>,
    duration: Option<f32>,
    _sink: rodio::MixerDeviceSink,
}
fn decoder(data: Vec<u8>) -> Result<Box<dyn Source + Send>> {
    if (data.starts_with(b"OggS") || data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]))
        && data[..data.len().min(65536)]
            .windows(8)
            .any(|w| w == b"OpusHead")
    {
        return Ok(Box::new(super::opus::Opus::open(data)?));
    }
    Ok(Box::new(
        rodio::Decoder::builder()
            .with_byte_len(data.len() as u64)
            .with_data(Cursor::new(data))
            .build()?,
    ))
}

fn word_target(ms: u64, duration: Option<f32>) -> Result<f32> {
    let target = ms as f32 / 1000.;
    ensure!(
        duration.is_none_or(|d| target < d),
        "Word is outside the recording"
    );
    Ok(target)
}

pub fn play(data: Vec<u8>) -> Result<Playback> {
    play_from(data, 0)
}

pub fn play_from(data: Vec<u8>, ms: u64) -> Result<Playback> {
    let source = decoder(data).context("Cannot read this audio file.")?;
    let duration = source.total_duration().map(|d| d.as_secs_f32());
    let mut cursor = CursorState::default();
    if ms > 0 {
        cursor.seek = Some(word_target(ms, duration)?);
    }
    let state = Arc::new(Mutex::new(cursor));
    let sink = rodio::DeviceSinkBuilder::open_default_sink()
        .context("Check your speakers or headphones.")?;
    let player = rodio::Player::connect_new(sink.mixer());
    player.append(controlled(source, state.clone()));
    Ok(Playback {
        preview: false,
        player,
        state,
        duration,
        _sink: sink,
    })
}

/// Read the WAV header once and borrow its sample bytes. Avoid allocating a
/// second PCM buffer for long takes. Other formats retain the file label.
pub fn note(data: &[u8]) -> Option<super::VoiceNote> {
    let reader = hound::WavReader::new(data).ok()?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.bits_per_sample != 16 || spec.sample_rate == 0 {
        return None;
    }
    let frames = reader.duration() as usize;
    if frames == 0 {
        return None;
    }
    let pcm = reader.into_inner().get(..frames.checked_mul(2)?)?;
    let peaks = playback::voice_peaks(pcm).map(i32::from);
    Some(super::VoiceNote {
        peaks: slint::ModelRc::new(slint::VecModel::from(peaks.to_vec())),
        duration: clock((frames as f32 / spec.sample_rate as f32).max(1.)).into(),
    })
}

impl Playback {
    #[cfg(target_os = "android")]
    pub fn pause(&self) {
        self.player.pause();
    }

    pub fn position_ms(&self) -> u64 {
        let s = self.state.lock().unwrap();
        (s.seek.unwrap_or(s.position) * 1000.).round() as u64
    }

    pub fn seek_word(&self, ms: u64) -> Result<()> {
        let target = word_target(ms, self.duration)?;
        {
            let mut s = self.state.lock().unwrap();
            s.region = Region::Off;
            s.seek = Some(target);
        }
        self.player.play();
        Ok(())
    }

    pub fn command(&self, action: &str, fraction: f32) {
        let mut s = self.state.lock().unwrap();
        let pos = s.seek.unwrap_or(s.position);
        match action {
            "Pause" if self.player.is_paused() => self.player.play(),
            "Pause" => self.player.pause(),
            "Speed" => self
                .player
                .set_speed(playback::next_rate(self.player.speed())),
            "Loop" => s.region = s.region.mark(pos),
            "Forward" | "Back" => {
                s.seek = Some(playback::skip(pos, action == "Forward", self.duration))
            }
            "Seek" => s.seek = self.duration.map(|d| playback::seek_target(d, fraction)),
            _ => {}
        }
    }
    pub fn update(&self, u: &super::AppWindow) -> bool {
        if self.player.empty() {
            return false;
        }
        use slint::ComponentHandle;
        let transport = u.global::<super::Transport>();
        let mut s = self.state.lock().unwrap();
        if std::mem::take(&mut s.failed) {
            u.warn("This audio format cannot seek".into());
        }
        let pos = s.seek.unwrap_or(s.position);
        transport.set_elapsed(clock(pos).into());
        transport.set_seconds(self.duration.unwrap_or_default());
        transport.set_progress(
            self.duration
                .filter(|d| *d > 0.)
                .map_or(-1., |d| (pos / d).min(1.)),
        );
        transport.set_paused(self.player.is_paused());
        transport.set_rate(format!("{}×", self.player.speed()).into());
        let (start, end) = match (s.region, self.duration) {
            (Region::Start(a), Some(d)) if d > 0. => ((a / d).min(1.), -1.),
            (Region::Loop(a, b), Some(d)) if d > 0. => ((a / d).min(1.), (b / d).min(1.)),
            _ => (-1., -1.),
        };
        transport.set_loop_active(matches!(s.region, Region::Loop(..)));
        transport.set_loop_start(start);
        transport.set_loop_end(end);
        transport.set_loop_label(match s.region {
            Region::Off => "".into(),
            Region::Start(a) if a >= 60. => format!("A  {}", clock(a)).into(),
            Region::Start(a) => format!("A  {:.1}s", a).into(),
            Region::Loop(a, b) if b >= 60. && a.floor() != b.floor() => {
                format!("{} – {}", clock(a), clock(b)).into()
            }
            Region::Loop(a, b) => format!("{:.1} – {:.1}s", a, b).into(),
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_take_stops_on_a_complete_frame_with_room_for_the_header() -> Result<()> {
        let mut samples = vec![0; MAX - 2];
        // The stereo callback crosses the limit. A late callback before the
        // next meter tick must leave the final accepted frame untouched.
        append_frames(&mut samples, &[123i16, 1, -456, 2, 789, 3], 2);
        append_frames(&mut samples, &[345i16, 4], 2);
        let bytes = wav(48_000, samples)?;
        assert_eq!(bytes.len() as u64, three_yiddish_client::LIMIT);
        let mut reader = hound::WavReader::new(Cursor::new(bytes))?;
        assert_eq!(reader.duration() as usize, MAX);
        reader.seek((MAX - 2) as u32)?;
        let tail = reader.samples::<i16>().collect::<hound::Result<Vec<_>>>()?;
        assert_eq!(tail, [123, -456]);
        Ok(())
    }

    #[test]
    fn decoder_loops_in_source_time_at_double_speed() {
        let state = Arc::new(Mutex::new(CursorState::default()));
        let mut wav = Cursor::new(Vec::new());
        let mut out = hound::WavWriter::new(
            &mut wav,
            hound::WavSpec {
                channels: 1,
                sample_rate: 16000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..48_000 {
            out.write_sample(0i16).unwrap();
        }
        out.finalize().unwrap();
        let source = decoder(wav.into_inner()).unwrap();
        let mut stream = controlled(source, state.clone()).speed(2.);
        let count = stream.sample_rate().get() as usize * stream.channels().get() as usize;
        stream.by_ref().take(count / 4).for_each(drop);
        let mut s = state.lock().unwrap();
        assert!((s.position - 0.5).abs() < 0.03);
        s.region = Region::Off.mark(0.2).mark(0.6);
        drop(s);
        stream.by_ref().take(count / 10).for_each(drop);
        let s = state.lock().unwrap();
        assert!(!s.failed);
        assert!((s.position - 0.3).abs() < 0.04, "{}", s.position);
        drop(s);
        // A forward skip can land at EOF before the next periodic callback.
        state.lock().unwrap().seek = Some(3.);
        assert_eq!(stream.by_ref().take(count / 10).count(), count / 10);
        let s = state.lock().unwrap();
        assert!(!s.failed);
        assert!((s.position - 0.4).abs() < 0.04, "{}", s.position);
    }
}

pub fn trim_take(data: &[u8]) -> Result<Vec<u8>> {
    let mut reader = hound::WavReader::new(Cursor::new(data))?;
    let spec = reader.spec();
    ensure!(
        spec.channels == 1 && spec.bits_per_sample == 16,
        "Invalid microphone format"
    );
    let mut pcm = reader.samples::<i16>().collect::<hound::Result<Vec<_>>>()?;
    let range = playback::speech_range(&pcm, spec.sample_rate)
        .ok_or_else(|| anyhow::anyhow!("No speech above the silence threshold"))?;
    ensure!(range.len() < pcm.len(), "No edge silence to trim");
    pcm.copy_within(range.clone(), 0);
    pcm.truncate(range.len());
    wav(spec.sample_rate, pcm)
}

#[test]
fn trim_preserves_native_rate_and_speech_edges() -> Result<()> {
    for rate in [16000, 44100, 48000] {
        let mut pcm = vec![0; rate as usize * 2];
        assert!(trim_take(&wav(rate, pcm.clone())?).is_err());
        pcm[rate as usize / 2..rate as usize].fill(i16::MIN);
        let cut = trim_take(&wav(rate, pcm)?)?;
        let r = hound::WavReader::new(Cursor::new(&cut))?;
        assert_eq!(r.spec().sample_rate, rate);
        assert_eq!(r.duration(), rate * 8 / 10);
        assert!(trim_take(&cut).is_err());
    }
    Ok(())
}

#[test]
fn note_tracks_source_amplitude_and_trimmed_duration() -> Result<()> {
    use slint::Model;
    let mut pcm = vec![0; 48000];
    pcm[16000..24000].fill(i16::MIN);
    let data = wav(16000, pcm)?;
    let voice = note(&data).unwrap();
    assert_eq!(voice.duration, "0:03");
    assert_eq!(voice.peaks.row_count(), 48);
    assert_eq!(voice.peaks.row_data(15), Some(0));
    assert_eq!(voice.peaks.row_data(16), Some(255));
    assert_eq!(voice.peaks.row_data(24), Some(0));
    assert_eq!(note(&trim_take(&data)?).unwrap().duration, "0:01");
    assert!(note(&data[..data.len() - 1]).is_none());
    Ok(())
}

#[test]
#[ignore = "requires ffmpeg with libopus and AAC encoders"]
fn preview_imported_voice_notes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (ext, codec, channels) in [
        ("opus", "libopus", 1),
        ("webm", "libopus", 2),
        ("m4a", "aac", 1),
    ] {
        let path = dir.path().join(format!("voice.{ext}"));
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2:sample_rate=48000",
                "-af",
                "volume=enable='lt(t,1)':volume=0",
                "-ac",
                &channels.to_string(),
                "-c:a",
                codec,
            ])
            .arg(&path)
            .status()?;
        ensure!(status.success(), "Cannot generate {ext}");
        let mut source = decoder(std::fs::read(path)?).with_context(|| format!("decode {ext}"))?;
        assert_eq!(source.channels().get(), channels, "{ext}");
        let rate = source.sample_rate().get() as usize * channels as usize;
        let duration = source.total_duration().context("Missing audio duration")?;
        assert!(
            (duration.as_secs_f64() - 2.).abs() < 0.05,
            "{ext}: {duration:?}"
        );
        for (ms, audible) in [(1300, true), (250, false), (1500, true)] {
            source
                .try_seek(Duration::from_millis(ms))
                .with_context(|| format!("seek {ext} to {ms}"))?;
            let samples: Vec<_> = source.by_ref().take(rate / 10).collect();
            assert_eq!(samples.len(), rate / 10, "{ext} at {ms}");
            let peak = samples.into_iter().map(f32::abs).fold(0., f32::max);
            assert_eq!(peak > 0.01, audible, "{ext} at {ms}: {peak}");
        }
    }
    Ok(())
}
