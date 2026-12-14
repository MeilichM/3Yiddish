//! The composer owns one unsent take. Only a recording created in this process
//! can be trimmed or deleted. Imported audio always stays read-only.
use super::{Screen, Voice, peaks, voice_toggle};
use anyhow::{Result, bail};
use std::{io::Write, path::PathBuf};

pub(super) const PREVIEW: usize = usize::MAX / 2;

pub(super) fn stage(s: &mut Screen, path: PathBuf) {
    if s.attachment.is_some() || s.busy || super::recording(s) || super::live_active(s) {
        s.notice = "Finish the current take first.".into();
        return;
    }
    s.attachment = Some(path);
}

pub(super) fn listen(s: &mut Screen) {
    let Some(path) = s.attachment.clone() else {
        return;
    };
    s.voices.entry(PREVIEW).or_insert(Voice {
        path,
        seconds: 0.,
        peaks: vec![],
    });
    voice_toggle(s, PREVIEW);
}

pub(super) fn take(s: &mut Screen) -> Option<Voice> {
    let path = s.attachment.take()?;
    if s.voice_play.as_ref().is_some_and(|p| p.index == PREVIEW) {
        s.playback = None;
        s.voice_play = None;
    }
    s.own_take = false;
    Some(s.voices.remove(&PREVIEW).unwrap_or(Voice {
        path,
        seconds: 0.,
        peaks: vec![],
    }))
}

pub(super) fn discard(s: &mut Screen) {
    let own = s.own_take;
    if let Some(voice) = take(s)
        && own
        && let Err(e) = std::fs::remove_file(&voice.path)
    {
        s.notice = format!("Could not remove recording: {e}");
    }
}

fn speech(pcm: &[f32]) -> Result<&[f32]> {
    let Some(range) = three_yiddish_client::playback::speech_range_f32(pcm, 16_000) else {
        bail!("No speech above the silence threshold");
    };
    Ok(&pcm[range])
}

pub(super) fn trim(s: &mut Screen) -> Result<()> {
    if !s.own_take {
        bail!("Only new microphone recordings can be trimmed");
    }
    let Some(path) = s.attachment.as_ref() else {
        return Ok(());
    };
    let pcm = crate::asr::decode(std::fs::read(path)?)?;
    let cut = speech(&pcm)?;
    if cut.len() == pcm.len() {
        bail!("No edge silence to trim");
    }
    let bytes = crate::asr::wav(cut)?;
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut opts = std::fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&tmp)?;
    let written = file.write_all(&bytes);
    drop(file);
    s.voice_play = None;
    s.playback = None;
    if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(tmp);
        return Err(e.into());
    }
    let levels: Vec<_> = cut
        .chunks(800)
        .map(|c| c.iter().fold(0.0f32, |m, x| m.max(x.abs())))
        .collect();
    s.voices.insert(
        PREVIEW,
        Voice {
            path: path.clone(),
            seconds: cut.len() as f32 / 16000.,
            peaks: peaks(&levels),
        },
    );
    s.notice = "Trimmed edge silence · Space to listen".into();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_protects_imports_and_trims_only_owned_audio() {
        let mut s = Screen::default();
        let path = std::env::temp_dir().join(format!("{}.wav", uuid::Uuid::new_v4()));
        let mut pcm = vec![0.; 32000];
        pcm[8000..16000].fill(0.5);
        std::fs::write(&path, crate::asr::wav(&pcm).unwrap()).unwrap();
        s.input = "draft".into();
        super::super::attach_text(&mut s, path.to_str().unwrap());
        assert!(s.pending_key.is_none() && s.plain_log.is_empty());
        assert!(trim(&mut s).is_err());
        discard(&mut s);
        assert!(path.is_file());
        assert_eq!(s.input, "draft");
        stage(&mut s, path.clone());
        s.own_take = true;
        trim(&mut s).unwrap();
        assert_eq!(
            crate::asr::decode(std::fs::read(&path).unwrap())
                .unwrap()
                .len(),
            12800
        );
        discard(&mut s);
        assert!(!path.exists());
        assert!(speech(&[0.; 800]).is_err());
    }
}
