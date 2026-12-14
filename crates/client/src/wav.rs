//! A duration hint for the broker's preliminary credit hold. Count whole frames
//! without decoding or copying audio. Leave compressed and unusual files to the service.
pub(super) fn duration_ms(wav: &[u8]) -> Option<u64> {
    let header = wav.get(..12)?;
    let u32le = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap());
    let u16le = |b: &[u8]| u16::from_le_bytes(b.try_into().unwrap());
    if &header[..4] != b"RIFF"
        || &header[8..] != b"WAVE"
        || u32le(&header[4..8]) as usize != wav.len() - 8
    {
        return None;
    }
    let mut chunks = &wav[12..];
    let mut format = None;
    let mut audio = None;
    while !chunks.is_empty() {
        let head = chunks.get(..8)?;
        let size = u32le(&head[4..]) as usize;
        chunks = &chunks[8..];
        let bytes = chunks.get(..size)?;
        chunks = chunks.get(size.checked_add(size % 2)?..)?;
        match &head[..4] {
            b"fmt " => {
                let spec = bytes.get(..16)?;
                if format.is_some() || u16le(&spec[..2]) != 1 {
                    return None;
                }
                let channels = u16le(&spec[2..4]);
                let rate = u32le(&spec[4..8]);
                let width = u16le(&spec[14..]);
                if channels == 0
                    || !(8000..=384000).contains(&rate)
                    || !matches!(width, 8 | 16 | 24 | 32)
                {
                    return None;
                }
                let frame = channels.checked_mul(width / 8)?;
                if frame != u16le(&spec[12..14])
                    || rate.checked_mul(frame.into())? != u32le(&spec[8..12])
                {
                    return None;
                }
                format = Some((rate, frame));
            }
            b"data" if audio.is_none() && size > 0 => audio = Some(size),
            b"data" => return None,
            _ => {}
        }
    }
    let (rate, frame) = format?;
    let size = audio?;
    if size % usize::from(frame) != 0 {
        return None;
    }
    let frames = size / usize::from(frame);
    Some((frames as u64 * 1000).div_ceil(rate.into()))
}

#[cfg(test)]
pub(super) fn sample(rate: u32, channels: u16, frames: u32) -> Vec<u8> {
    let frame = channels * 2;
    let length = frames * u32::from(frame);
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + length).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    bytes.extend(channels.to_le_bytes());
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * u32::from(frame)).to_le_bytes());
    bytes.extend(frame.to_le_bytes());
    bytes.extend(b"\x10\0data");
    bytes.extend(length.to_le_bytes());
    bytes.resize(bytes.len() + length as usize, 0);
    bytes
}

#[test]
fn duration_uses_frames_and_skips_padded_metadata() {
    let mut bytes = sample(44100, 2, 44101);
    assert_eq!(duration_ms(&bytes), Some(1001));
    bytes.splice(36..36, *b"JUNK\x01\0\0\0x\0");
    let size = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    assert_eq!(duration_ms(&bytes), Some(1001));
    assert_eq!(duration_ms(&bytes[..bytes.len() - 2]), None);
    bytes[20] = 3;
    assert_eq!(duration_ms(&bytes), None);
    assert_eq!(duration_ms(b"RIFF"), None);
}
