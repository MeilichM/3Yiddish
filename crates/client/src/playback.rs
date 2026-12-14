//! Playback decisions in source seconds, independent of output speed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Region {
    #[default]
    Off,
    Start(f32),
    Loop(f32, f32),
}
impl Region {
    pub fn mark(self, pos: f32) -> Self {
        match self {
            Self::Off => Self::Start(pos),
            Self::Start(a) if pos > a + 0.1 => Self::Loop(a, pos),
            _ => Self::Off,
        }
    }
    pub fn restart(self, pos: f32) -> Option<f32> {
        match self {
            Self::Loop(a, b) if pos >= b => Some(a),
            _ => None,
        }
    }
}
pub fn next_rate(rate: f32) -> f32 {
    if rate >= 2. { 0.5 } else { rate + 0.25 }
}
pub fn skip(pos: f32, forward: bool, duration: Option<f32>) -> f32 {
    (pos + if forward { 5. } else { -5. }).clamp(0., duration.unwrap_or(f32::MAX))
}

/// Keep 150 ms on either side of speech without copying or resampling the take.
fn speech_edges<T>(
    pcm: &[T],
    rate: u32,
    level: impl Fn(&T) -> f32,
) -> Option<std::ops::Range<usize>> {
    let audible = |sample: &T| level(sample) > 0.012;
    let first = pcm.iter().position(audible)?;
    let last = pcm.iter().rposition(audible)?;
    let pad = (u64::from(rate) * 150 / 1000) as usize;
    Some(first.saturating_sub(pad)..(last + 1 + pad).min(pcm.len()))
}

pub fn speech_range(pcm: &[i16], rate: u32) -> Option<std::ops::Range<usize>> {
    speech_edges(pcm, rate, |s| f32::from(s.unsigned_abs()) / 32768.)
}

pub fn speech_range_f32(pcm: &[f32], rate: u32) -> Option<std::ops::Range<usize>> {
    speech_edges(pcm, rate, |s| s.abs())
}

pub fn clock(seconds: f32) -> String {
    let s = seconds as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn seek_target(seconds: f32, fraction: f32) -> f32 {
    seconds.max(0.) * fraction.clamp(0., 1.)
}

/// Preserve transients when several waveform samples share one visible bar.
/// When stretching a short waveform, repeat its samples.
pub fn bar_peak(peaks: &[u8], index: usize, bars: usize) -> Option<u8> {
    if index >= bars || peaks.is_empty() {
        return None;
    }
    let start = index * peaks.len() / bars;
    let end = ((index + 1) * peaks.len() / bars).max(start + 1);
    peaks[start..end].iter().copied().max()
}

const BARS: usize = 48;

/// Both adapters use the TUI's relative scale, 2% noise floor and truncation.
/// Short recordings repeat frames rather than leaving gaps in the wave.
fn envelope(frames: usize, sample: impl Fn(usize) -> f32) -> [u8; BARS] {
    if frames == 0 {
        return [0; BARS];
    }
    let levels: [f32; BARS] = std::array::from_fn(|i| {
        let start = i * frames / BARS;
        let end = ((i + 1) * frames / BARS).max(start + 1);
        (start..end).map(&sample).fold(0., f32::max)
    });
    let loudest = levels.iter().copied().fold(0.02, f32::max);
    levels.map(|level| ((level / loudest).clamp(0., 1.).powf(0.8) * 255.) as u8)
}

/// Terminal microphone levels. An empty history means no waveform is available.
pub fn level_peaks(levels: &[f32]) -> Vec<u8> {
    if levels.is_empty() {
        return Vec::new();
    }
    envelope(levels.len(), |i| levels[i]).to_vec()
}

/// Borrow mono PCM16 directly from the WAV body, without a second audio buffer.
pub fn voice_peaks(pcm: &[u8]) -> [u8; BARS] {
    envelope(pcm.len() / 2, |i| {
        f32::from(i16::from_le_bytes([pcm[2 * i], pcm[2 * i + 1]]).unsigned_abs()) / 32768.
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_edges_match_across_capture_formats() {
        let mut pcm = vec![393i16; 16_000];
        assert_eq!(speech_range(&pcm, 16_000), None);
        pcm[4_000] = -394;
        pcm[8_000] = i16::MIN;
        let normalized: Vec<_> = pcm.iter().map(|&s| f32::from(s) / 32768.).collect();
        assert_eq!(speech_range(&pcm, 16_000), Some(1_600..10_401));
        assert_eq!(
            speech_range_f32(&normalized, 16_000),
            speech_range(&pcm, 16_000)
        );
        assert_eq!(speech_range_f32(&[0.012, -0.012], 16_000), None);
    }

    #[test]
    fn narrow_waves_keep_every_peak() {
        for bars in [1, 7, 24, 47, 48, 91] {
            for i in 0..BARS {
                let mut peaks = [0; BARS];
                peaks[i] = 255;
                assert!((0..bars).any(|j| bar_peak(&peaks, j, bars) == Some(255)));
            }
        }
        assert_eq!(bar_peak(&[], 0, 24), None);
        assert_eq!(bar_peak(&[50], 0, 0), None);
        assert_eq!(clock(seek_target(122., 0.5)), "1:01");
        assert_eq!(seek_target(122., 1.1), 122.);
        assert_eq!(seek_target(122., -0.2), 0.);
    }

    #[test]
    fn level_and_pcm_waves_agree_on_short_quiet_and_full_scale_takes() {
        for samples in [
            vec![100i16, -250],
            vec![i16::MIN, 8192, 0],
            (0..137).map(|i| i * 19).collect(),
        ] {
            let bytes: Vec<_> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            let levels: Vec<_> = samples
                .iter()
                .map(|s| f32::from(s.unsigned_abs()) / 32768.)
                .collect();
            assert_eq!(level_peaks(&levels), voice_peaks(&bytes));
        }
        assert!(level_peaks(&[]).is_empty());
        assert_eq!(voice_peaks(&[]), [0; 48]);
        assert_eq!(level_peaks(&[0.25, 1.])[0], 84);
        assert_eq!(level_peaks(&[0.01])[0], 146);
    }
}
