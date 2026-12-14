//! Stream Opus packets from Ogg and WebM. Rodio's built-in decoder handles the other codecs.
use anyhow::{Context, Result, ensure};
use rodio::{ChannelCount, SampleRate, Source, source::SeekError};
use std::{io::Cursor, time::Duration};
use symphonia::core::{
    codecs::CODEC_TYPE_OPUS,
    formats::{FormatReader, SeekMode, SeekTo},
    io::MediaSourceStream,
    units::TimeBase,
};

const RATE: u32 = 48_000;

pub(super) struct Opus {
    reader: Box<dyn FormatReader>,
    track: u32,
    clock: TimeBase,
    duration: Option<Duration>,
    channels: ChannelCount,
    decoder: opus_decoder::OpusDecoder,
    pcm: Vec<f32>,
    pending: std::ops::Range<usize>,
    delay: usize,
    skip: usize,
}

impl Opus {
    pub fn open(data: Vec<u8>) -> Result<Self> {
        let stream = MediaSourceStream::new(Box::new(Cursor::new(data)), Default::default());
        let reader = symphonia::default::get_probe()
            .format(
                &Default::default(),
                stream,
                &Default::default(),
                &Default::default(),
            )?
            .format;
        let track = reader
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec == CODEC_TYPE_OPUS)
            .context("No Opus audio track")?;
        let params = &track.codec_params;
        let header = params
            .extra_data
            .as_deref()
            .filter(|h| h.starts_with(b"OpusHead") && h.len() >= 19)
            .context("Missing Opus header")?;
        ensure!(
            matches!(header[9], 1 | 2) && header[18] == 0,
            "Unsupported Opus channel mapping"
        );
        let channels = ChannelCount::new(header[9].into()).unwrap();
        let delay = usize::from(u16::from_le_bytes([header[10], header[11]]));
        let clock = params.time_base.context("Missing audio time base")?;
        let duration = params.n_frames.map(|n| Duration::from(clock.calc_time(n)));
        let decoder = opus_decoder::OpusDecoder::new(RATE, channels.get() as usize)?;
        let pcm = vec![0.; decoder.max_frame_size_per_channel() * channels.get() as usize];
        let mut source = Self {
            track: track.id,
            reader,
            clock,
            duration,
            channels,
            decoder,
            pcm,
            pending: 0..0,
            delay,
            skip: delay,
        };
        source.refill().context("Missing Opus samples")?;
        Ok(source)
    }

    fn refill(&mut self) -> Option<()> {
        loop {
            let packet = self.reader.next_packet().ok()?;
            if packet.track_id() != self.track || packet.data.is_empty() {
                continue;
            }
            let count = self
                .decoder
                .decode_float(&packet.data, &mut self.pcm, false)
                .ok()?;
            let skip = count.min(self.skip);
            self.skip -= skip;
            if skip < count {
                let n = self.channels.get() as usize;
                self.pending = skip * n..count * n;
                return Some(());
            }
        }
    }
}

impl Iterator for Opus {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.pending.is_empty() {
            self.refill()?;
        }
        Some(self.pcm[self.pending.next()?])
    }
}

impl Source for Opus {
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap()
    }
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        // Decode 80 ms before the target to rebuild Opus prediction state.
        let start = pos.saturating_sub(Duration::from_millis(80));
        let result = self
            .reader
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: start.into(),
                    track_id: Some(self.track),
                },
            )
            .map_err(|err| SeekError::Other(std::sync::Arc::new(err)))?;
        self.decoder.reset();
        self.pending = 0..0;
        let actual = Duration::from(self.clock.calc_time(result.actual_ts));
        self.skip =
            (pos.saturating_sub(actual).as_secs_f64() * RATE as f64).round() as usize + self.delay;
        Ok(())
    }
}
