use super::{Resume, Screen};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Session {
    pub id: String,
    pub title: String,
    pub folder: String,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            title: "Untitled".into(),
            folder: String::new(),
        }
    }
}
impl Session {
    pub fn label(&self) -> String {
        let title = if self.folder.is_empty() {
            self.title.clone()
        } else {
            format!("{} / {}", self.folder, self.title)
        };
        format!("{title} · {}", self.id.chars().take(6).collect::<String>())
    }
}
fn private_dir(dir: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    Ok(())
}
fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

pub(super) struct Store {
    root: PathBuf,
    previous: Vec<u8>,
    pub enabled: bool,
}
impl Store {
    pub fn new(root: PathBuf, enabled: bool) -> Self {
        Self {
            root,
            previous: Vec::new(),
            enabled,
        }
    }
    fn path(&self, id: &str) -> Result<PathBuf> {
        Ok(self.root.join(format!("{}.json", Uuid::parse_str(id)?)))
    }
    pub fn save(&mut self, s: &Screen) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        let mut snapshot = Resume::capture(s);
        snapshot.pair_view = false;
        snapshot.playground_view = None;
        snapshot.voices.sort_by_key(|v| v.0);
        snapshot.other_voices.sort_by_key(|v| v.0);
        let bytes = serde_json::to_vec(&snapshot)?;
        if bytes == self.previous {
            return Ok(());
        }
        if bytes.len() > 32 * 1024 * 1024 {
            bail!("Session exceeds 32 MiB");
        }
        let target = self.path(&s.session.id)?;
        private_dir(&self.root)?;
        let tmp = self.root.join(format!("{}.tmp", Uuid::new_v4()));
        write_new(&tmp, &bytes)?;
        if let Err(e) = fs::rename(&tmp, target) {
            let _ = fs::remove_file(tmp);
            return Err(e.into());
        }
        self.previous = bytes;
        Ok(())
    }
    pub fn list(&self) -> Result<Vec<Resume>> {
        if !self.enabled || !self.root.exists() {
            return Ok(vec![]);
        }
        let mut entries = Vec::new();
        for file in fs::read_dir(&self.root)? {
            let file = file?;
            let path = file.path();
            if path.extension().is_none_or(|e| e != "json") || !file.file_type()?.is_file() {
                continue;
            }
            let meta = file.metadata()?;
            if meta.len() > 32 * 1024 * 1024 {
                continue;
            }
            if let Ok(resume) = serde_json::from_slice::<Resume>(&fs::read(&path)?)
                && self.path(&resume.session.id).ok().as_ref() == Some(&path)
            {
                entries.push((meta.modified()?, resume));
            }
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.0));
        Ok(entries.into_iter().map(|e| e.1).collect())
    }
    pub fn open(&mut self, s: &mut Screen, id: Option<&str>) -> Result<()> {
        if !self.enabled {
            bail!("Session storage disabled in demo mode");
        }
        if s.busy || super::recording(s) || super::live_active(s) || s.own_take || s.other_own_take
        {
            bail!("Finish the current recording or request first");
        }
        self.save(s)?;
        let resume = if let Some(id) = id {
            let data = fs::read(self.path(id)?)?;
            let saved: Resume = serde_json::from_slice(&data)?;
            if saved.session.id != id {
                bail!("Session ID mismatch");
            }
            saved
        } else {
            Resume::default()
        };
        s.hover = None;
        s.preview.clear();
        s.playback = None;
        s.voice_play = None;
        s.editor = Default::default();
        s.other_editor = Default::default();
        s.history = Default::default();
        s.other_history = Default::default();
        s.corrections.clear();
        s.other_corrections.clear();
        s.edit_mode = false;
        s.correction = None;
        s.focus = None;
        s.copied = None;
        resume.apply(s);
        self.previous.clear();
        self.save(s)
    }
}

fn time(seconds: f32, sep: char) -> String {
    let ms = std::time::Duration::try_from_secs_f32(seconds)
        .unwrap_or_default()
        .as_micros()
        .saturating_add(500)
        / 1000;
    format!(
        "{:02}:{:02}:{:02}{sep}{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
pub fn format_export(s: &Screen, ext: &str, index: Option<usize>) -> Result<String> {
    let mut output = String::new();
    let mut cues = 0;
    let mut origin = 0.;
    if ext == "vtt" {
        output.push_str("WEBVTT\n\n");
    }
    for (i, (mine, text)) in s.plain_log.iter().enumerate() {
        if (index.is_none() && s.private_rows.contains(&i))
            || index.is_some_and(|id| i != id)
            || text.trim().is_empty()
        {
            continue;
        }
        match ext {
            "txt" => {
                output.push_str(text);
                output.push('\n');
            }
            "md" => output.push_str(&format!(
                "**{}**\n\n{text}\n\n",
                if *mine { "You" } else { "3Yiddish" }
            )),
            "srt" | "vtt" => {
                if *mine && !s.tracks.contains_key(&i) {
                    continue;
                }
                let track = s
                    .tracks
                    .get(&i)
                    .context("Subtitles require word timestamps")?;
                let sep = if ext == "srt" { ',' } else { '.' };
                let mut last = 0.;
                for (n, token) in text.split_whitespace().enumerate() {
                    let (a, b) = track
                        .get(n)
                        .and_then(|w| w.timing)
                        .context("Missing word timestamps · use TXT or Markdown")?;
                    cues += 1;
                    output.push_str(&format!(
                        "{cues}\n{} --> {}\n{token}\n\n",
                        time(origin + a, sep),
                        time(origin + b, sep)
                    ));
                    last = b;
                }
                origin += i
                    .checked_sub(1)
                    .and_then(|id| s.voices.get(&id))
                    .map_or(last, |v| v.seconds.max(last));
            }
            _ => bail!("Unknown export format"),
        }
    }
    if output.trim().is_empty() || (matches!(ext, "srt" | "vtt") && cues == 0) {
        bail!("No transcript available for this format");
    }
    Ok(output)
}
pub fn export(s: &Screen, ext: &str, index: Option<usize>) -> Result<PathBuf> {
    let data = format_export(s, ext, index)?;
    let dir = Path::new("state/exports");
    private_dir(dir)?;
    let path = dir.join(format!("{}.{}", Uuid::new_v4(), ext));
    write_new(&path, data.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::{Voice, switch_mode, transcript};
    use serde_json::json;
    #[test]
    fn restart_preserves_audio_tracks_and_both_drafts() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let mut store = Store::new(dir.clone(), true);
        let mut s = Screen {
            input: "first draft".into(),
            plain_log: vec![(true, String::new()), (false, "א גוטן".into())],
            ..Default::default()
        };
        s.voices.insert(
            0,
            Voice {
                path: "take.wav".into(),
                seconds: 1.,
                peaks: vec![10],
            },
        );
        s.tracks.insert(1,transcript::parse("א גוטן",&json!({"words":[{"word":"א","start":0,"end":0.25},{"word":"גוטן","start":0.25,"end":1}]})));
        assert!(
            format_export(&s, "srt", None)
                .unwrap()
                .contains("00:00:00,250 --> 00:00:01,000\nגוטן")
        );
        assert!(
            format_export(&s, "vtt", None)
                .unwrap()
                .starts_with("WEBVTT\n\n1\n00:00:00.000 --> 00:00:00.250")
        );
        assert_eq!(format_export(&s, "txt", None).unwrap(), "א גוטן\n");
        assert!(
            format_export(&s, "md", None)
                .unwrap()
                .contains("**3Yiddish**")
        );
        switch_mode(&mut s);
        s.input = "second draft".into();
        s.session.folder = "talks".into();
        s.session.title = "first".into();
        let id = s.session.id.clone();
        store.save(&s).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(store.path(&id).unwrap())
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        store.open(&mut s, None).unwrap();
        assert!(s.input.is_empty());
        assert_eq!(store.list().unwrap().len(), 2);
        store.open(&mut s, Some(&id)).unwrap();
        assert_eq!(s.input, "second draft");
        assert!(s.session.label().contains("talks / first"));
        switch_mode(&mut s);
        assert_eq!(s.input, "first draft");
        assert_eq!(s.voices[&0].seconds, 1.);
        assert_eq!(s.tracks[&1][1].timing, Some((0.25, 1.)));
        s.tracks.clear();
        assert!(format_export(&s, "vtt", None).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
