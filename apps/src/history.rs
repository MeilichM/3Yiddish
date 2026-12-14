//! Opt-in text history. Never serialize State, attachments, protocol replies or credentials.
use super::client::session::{
    TerminalDurations, TerminalFile, TerminalLabel, TerminalTracks, TerminalWord,
};
use super::{AppWindow, Message, Session, State, client::export};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) const MAX: usize = super::client::session::LIMIT;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    version: u8,
    active: usize,
    tabs: Vec<Tab>,
    #[serde(default)]
    hide_rain: bool,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Tab {
    name: String,
    folder: String,
    draft: String,
    model: String,
    messages: Vec<Line>,
    #[serde(default)]
    chatting: bool,
    #[serde(default)]
    local: bool,
    #[serde(default)]
    transcription: String,
    #[serde(default)]
    other_draft: String,
    #[serde(default)]
    other_messages: Vec<Line>,
}
#[derive(Serialize, Deserialize)]
struct Line {
    mine: bool,
    audio: bool,
    body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timing: Option<Timing>,
}

// Only offsets into the displayed text. Never persist the original words,
// correction stack, response metadata or a path back to the recording.
#[derive(Serialize, Deserialize)]
struct Timing {
    times: Vec<(u64, u64)>,
    duration_ms: Option<u64>,
}

fn terminal_log(lines: Vec<Line>) -> (Vec<(bool, String)>, TerminalTracks, TerminalDurations) {
    let mut durations = TerminalDurations::new();
    let mut tracks = TerminalTracks::new();
    let mut log = Vec::with_capacity(lines.len());
    for line in lines {
        if line.body.trim().is_empty() {
            continue;
        }
        if let Some(timing) = line.timing {
            if let Some(ms @ 1..=86_400_000) = timing.duration_ms {
                durations.insert(log.len(), ms);
            }
            let words = timing
                .times
                .into_iter()
                .map(|(start, end)| TerminalWord {
                    timing: Some((start as f64 / 1000., end as f64 / 1000.)),
                })
                .collect();
            tracks.insert(log.len(), words);
        }
        log.push((line.mine, line.body));
    }
    (log, tracks, durations)
}

/// A portable copy always has a fresh ID, even when it originated in the TUI.
pub(super) fn terminal_copy(session: &Session) -> Result<(String, String)> {
    let tab = Tab::saved(session);
    let (plain_log, tracks, durations_ms) = terminal_log(tab.messages);
    let (other_log, other_tracks, other_durations_ms) = terminal_log(tab.other_messages);
    let id = uuid::Uuid::new_v4().to_string();
    let name = format!("{id}.json");
    let file = TerminalFile {
        session: TerminalLabel {
            id,
            title: if tab.name.is_empty() {
                "Untitled".into()
            } else {
                tab.name
            },
            folder: tab.folder,
        },
        input: tab.draft,
        other_input: tab.other_draft,
        chat: tab.chatting,
        plain_log,
        other_log,
        tracks,
        other_tracks,
        durations_ms,
        other_durations_ms,
    };
    ensure!(
        !file.plain_log.is_empty()
            || !file.other_log.is_empty()
            || !file.input.trim().is_empty()
            || !file.other_input.trim().is_empty(),
        "No non-private text to export"
    );
    let json = serde_json::to_string(&file)?;
    ensure!(json.len() <= MAX, "Terminal sessions must fit in 32 MiB");
    Ok((name, json))
}

#[cfg(not(target_os = "android"))]
pub(super) fn write_terminal_copy(path: &std::path::Path, json: &str) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("Choose a folder")?)?;
    file.write_all(json.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)
        .context("Save the session under a new filename")?;
    Ok(())
}

fn terminal_lines(
    log: Vec<(bool, String)>,
    mut tracks: TerminalTracks,
    durations: TerminalDurations,
) -> Vec<Line> {
    log.into_iter()
        .enumerate()
        .filter_map(|(index, (mine, body))| {
            // A voice-only row has no text. Match timings before dropping it.
            if body.trim().is_empty() {
                return None;
            }
            let timing = tracks.remove(&index).and_then(|words| {
                let times = words
                    .into_iter()
                    .map(|word| {
                        let (a, b) = word.timing?;
                        (0. <= a && a < b && b < 86400.)
                            .then(|| ((a * 1000.).round() as u64, (b * 1000.).round() as u64))
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(Timing {
                    times,
                    duration_ms: durations.get(&index).copied(),
                })
            });
            Some(Line {
                mine,
                body,
                audio: false,
                timing,
            })
        })
        .collect()
}

impl From<TerminalFile> for Tab {
    fn from(file: TerminalFile) -> Self {
        Self {
            name: file.session.title,
            folder: file.session.folder,
            draft: file.input,
            model: String::new(),
            chatting: file.chat,
            local: true,
            transcription: "Transcribe".into(),
            messages: terminal_lines(file.plain_log, file.tracks, file.durations_ms),
            other_draft: file.other_input,
            other_messages: terminal_lines(
                file.other_log,
                file.other_tracks,
                file.other_durations_ms,
            ),
        }
    }
}

type Sources = std::collections::BTreeMap<usize, serde_json::Value>;

fn save_timings(
    lines: &mut [Line],
    raw: &Sources,
    restored: &Sources,
    changes: &[super::correction::Change],
) {
    for (&i, source) in raw.iter().chain(restored) {
        let Some(line) = lines.get_mut(i).filter(|l| !l.mine) else {
            continue;
        };
        let edits = changes.iter().filter(|c| c.index == i).map(|c| &c.edit);
        let Ok(words) = export::edited_words(&line.body, source, edits) else {
            continue;
        };
        if !words.is_empty() {
            line.timing = Some(Timing {
                times: words.into_iter().map(|(_, a, b)| (a, b)).collect(),
                duration_ms: export::duration_ms(source),
            });
        }
    }
}

fn restore_timings(lines: &mut [Line]) -> Sources {
    let mut sources = Sources::new();
    for (i, line) in lines.iter_mut().enumerate() {
        let Some(timing) = line.timing.take() else {
            continue;
        };
        if line.mine
            || timing.times.is_empty()
            || timing.times.len() != line.body.split_whitespace().count()
        {
            continue;
        }
        let source = timing_source(&line.body, &timing.times, timing.duration_ms, |_| None);
        if export::timed_words(&line.body, &source).is_ok() {
            sources.insert(i, source);
        }
    }
    sources
}

pub(super) fn timing_source(
    text: &str,
    times: &[(u64, u64)],
    duration_ms: Option<u64>,
    score: impl Fn(usize) -> Option<f32>,
) -> serde_json::Value {
    let words: Vec<_> = text
        .split_whitespace()
        .enumerate()
        .map(|(n, word)| {
            let mut entry = serde_json::json!({"word":word});
            if let Some(&(a, b)) = times.get(n) {
                entry["start"] = (a as f64 / 1000.).into();
                entry["end"] = (b as f64 / 1000.).into();
            }
            if let Some(p) = score(n) {
                entry["confidence"] = p.into();
            }
            entry
        })
        .collect();
    serde_json::json!({"text":text,"words":words,"audio_ms":duration_ms})
}
impl From<&Message> for Line {
    fn from(m: &Message) -> Self {
        Self {
            mine: m.mine,
            audio: m.audio,
            body: m.body.to_string(),
            timing: None,
        }
    }
}
impl From<Line> for Message {
    fn from(m: Line) -> Self {
        Self {
            marks: Default::default(),
            timed: false,
            cached: false,
            operation: Default::default(),
            note: Default::default(),
            mine: m.mine,
            private_note: false,
            audio: m.audio,
            body: m.body.into(),
        }
    }
}
impl From<&Session> for Tab {
    fn from(s: &Session) -> Self {
        Self {
            name: s.name.clone(),
            folder: s.folder.clone(),
            draft: s.draft.to_string(),
            model: s.model.clone(),
            chatting: s.chatting,
            local: s.local,
            transcription: s.transcription.clone(),
            other_draft: s.other.draft.to_string(),
            other_messages: s.other.messages.iter().map(Line::from).collect(),
            messages: s.messages.iter().map(Line::from).collect(),
        }
    }
}
impl Tab {
    fn saved(s: &Session) -> Self {
        let mut tab = Self::from(s);
        if s.private_note || s.private_draft {
            tab.draft.clear();
        }
        if s.other.private_note || s.other.private_draft {
            tab.other_draft.clear();
        }
        save_timings(
            &mut tab.messages,
            &s.transcripts,
            &s.restored_timings,
            &s.corrections,
        );
        let other = &s.other;
        save_timings(
            &mut tab.other_messages,
            &other.transcripts,
            &other.restored_timings,
            &other.corrections,
        );
        // Remove complete pairs after timing lookup, which uses original indices.
        for (lines, messages) in [
            (&mut tab.messages, &s.messages),
            (&mut tab.other_messages, &other.messages),
        ] {
            let mut flags = messages.iter();
            lines.retain(|_| flags.next().is_some_and(|m| !m.private_note));
        }
        tab
    }
}
impl From<Tab> for Session {
    fn from(mut tab: Tab) -> Self {
        Self {
            restored_timings: restore_timings(&mut tab.messages),
            name: tab.name,
            folder: tab.folder,
            draft: tab.draft.into(),
            model: tab.model,
            chatting: tab.chatting,
            local: tab.local,
            transcription: tab.transcription,
            other: super::Side {
                restored_timings: restore_timings(&mut tab.other_messages),
                draft: tab.other_draft.into(),
                messages: tab.other_messages.into_iter().map(Message::from).collect(),
                ..Default::default()
            },
            messages: tab.messages.into_iter().map(Message::from).collect(),
            ..Default::default()
        }
    }
}

pub(super) fn data_dir() -> Result<PathBuf> {
    #[cfg(target_os = "android")]
    let base = PathBuf::from(super::android::call(19, "")?);
    #[cfg(not(target_os = "android"))]
    let base = directories::ProjectDirs::from("org", "TripleU", "3Yiddish")
        .context("No local data directory")?
        .data_local_dir()
        .to_owned();
    Ok(base)
}

fn directory() -> Result<PathBuf> {
    Ok(data_dir()?.join("history"))
}

pub(super) struct Store {
    dir: PathBuf,
    _guard: fs::File,
    due: Option<Instant>,
}
impl Store {
    fn lock(dir: PathBuf) -> Result<Self> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        let guard = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("sessions.lock"))?;
        guard
            .try_lock()
            .context("Close the other 3Yiddish window to use history")?;
        Ok(Self {
            dir,
            _guard: guard,
            due: None,
        })
    }
    fn read(&self) -> Result<Snapshot> {
        let path = self.dir.join("sessions.json");
        ensure!(
            fs::metadata(&path)?.len() <= MAX as u64,
            "History exceeds 32 MiB"
        );
        let snapshot: Snapshot = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(
            snapshot.version == 1 && snapshot.active < snapshot.tabs.len(),
            "Unsupported session history"
        );
        ensure!(
            snapshot.tabs.iter().all(|t| matches!(
                t.transcription.as_str(),
                "" | "Transcribe"
                    | "Speech to English"
                    | "English to Yiddish"
                    | "Yiddish to English"
            )),
            "Unknown transcription mode"
        );
        Ok(snapshot)
    }
    fn write(&mut self, sessions: &[Session], active: usize, rain: bool) -> Result<()> {
        // A transient write failure must not silently disable saving.
        self.due = Some(Instant::now() + Duration::from_secs(10));
        let data = serde_json::to_vec(&Snapshot {
            version: 1,
            active,
            hide_rain: !rain,
            tabs: sessions.iter().map(Tab::saved).collect(),
        })?;
        ensure!(
            data.len() <= MAX,
            "History exceeds 32 MiB. Export before closing."
        );
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        tmp.write_all(&data)?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.dir.join("sessions.json"))?;
        self.due = None;
        Ok(())
    }
}

impl State {
    #[cfg(not(target_os = "android"))]
    pub(super) fn resume_history(&mut self) -> Result<()> {
        let dir = directory()?;
        if dir.join("sessions.json").try_exists()? {
            self.history = Some(Store::lock(dir)?);
        }
        Ok(())
    }
    pub(super) fn restore(&mut self, u: &AppWindow) -> Result<()> {
        let dir = directory()?;
        if !dir.join("sessions.json").try_exists()? {
            return Ok(());
        }
        let store = Store::lock(dir)?;
        let saved = store
            .read()
            .context("Could not open local history. Saved data left untouched.")?;
        self.sessions = saved.tabs.into_iter().map(Session::from).collect();
        self.index = saved.active;
        u.set_rain(!saved.hide_rain);
        self.show_side(u);
        self.history = Some(store);
        Ok(())
    }
    pub(super) fn enable_history(&mut self, u: &AppWindow) -> Result<()> {
        let mut store = Store::lock(directory()?)?;
        ensure!(
            !store.dir.join("sessions.json").try_exists()?,
            "Saved sessions already exist. Restart to load them."
        );
        self.remember_side(u);
        store.write(&self.sessions, self.index, u.get_rain())?;
        self.history = Some(store);
        Ok(())
    }
    pub(super) fn disable_history(&mut self) -> Result<()> {
        let store = self.history.as_ref().context("History already off")?;
        fs::remove_file(store.dir.join("sessions.json"))?;
        self.history = None;
        Ok(())
    }
    pub(super) fn changed(&mut self) {
        if let Some(store) = &mut self.history {
            store
                .due
                .get_or_insert_with(|| Instant::now() + Duration::from_millis(500));
        }
    }
    pub(super) fn flush(&mut self, u: &AppWindow, force: bool) -> Result<()> {
        if self.history.is_none() {
            return Ok(());
        }
        self.remember_side(u);
        if let Some(store) = &mut self.history
            && (force || store.due.is_some_and(|t| Instant::now() >= t))
        {
            store
                .write(&self.sessions, self.index, u.get_rain())
                .context("History save failed. Export before closing.")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_toggle_replaces_saved_draft_without_erasing_the_other_side() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut store = Store::lock(tmp.path().to_owned())?;
        let mut s = Session {
            draft: "pending clip".into(),
            ..Default::default()
        };
        s.other.draft = "keep chat".into();
        for private in [false, true, false] {
            s.private_note = private;
            for _ in 0..2 {
                store.write(std::slice::from_ref(&s), 0, true)?;
                let mut restored = Session::from(store.read()?.tabs.remove(0));
                if restored.chatting {
                    restored.switch();
                }
                assert_eq!(restored.draft, if private { "" } else { "pending clip" });
                assert_eq!(restored.other.draft, "keep chat");
                s.switch();
            }
        }
        s.private_note = true;
        s.take_audio();
        s.switch();
        assert!(Tab::saved(&s).other_draft.is_empty());
        assert!(!terminal_copy(&s)?.1.contains("pending clip"));
        Ok(())
    }

    #[test]
    fn private_pairs_are_omitted_on_both_sides() {
        let mut s = Session::default();
        for messages in [&mut s.messages, &mut s.other.messages] {
            for (body, mine, private_note) in [
                ("personal.wav", true, true),
                ("personal reply", false, true),
                ("public reply", false, false),
            ] {
                messages.push(Message {
                    body: body.into(),
                    mine,
                    private_note,
                    ..Default::default()
                });
            }
        }
        let saved = serde_json::to_string(&Tab::saved(&s)).unwrap();
        assert!(!saved.contains("personal"));
        assert_eq!(saved.matches("public reply").count(), 2);
    }

    #[test]
    fn terminal_copy_preserves_both_sides_and_reindexes_non_private_words() -> Result<()> {
        let mut session = Session {
            name: "Lesson".into(),
            folder: "School".into(),
            draft: "do not export".into(),
            private_note: true,
            ..Default::default()
        };
        session.other.draft = "chat draft".into();
        session.messages.push(Message {
            private_note: true,
            body: "do not export".into(),
            ..Default::default()
        });
        session.messages.push(Message {
            body: "שלום".into(),
            ..Default::default()
        });
        session.transcripts.insert(
            1,
            serde_json::json!({
                "extra":"do not export", "words":[{"word":"שלום", "start":0.1, "end":1.2}]
            }),
        );
        session.switch();
        let (name, json) = terminal_copy(&session)?;
        assert_ne!(name, terminal_copy(&session)?.0);
        assert!(!json.contains("do not export"));
        let raw: serde_json::Value = serde_json::from_str(&json)?;
        assert_eq!(
            name,
            format!("{}.json", raw["session"]["id"].as_str().unwrap())
        );
        assert_eq!(raw["other_tracks"]["0"][0]["timing"][1], 1.2);
        let mut restored = Session::from(Tab::from(TerminalFile::parse(json.as_bytes())?));
        assert!(restored.chatting && restored.local);
        assert_eq!(restored.draft, "chat draft");
        restored.switch();
        assert_eq!(restored.messages[0].body, "שלום");
        assert_eq!(restored.restored_timings[&0]["words"][0]["start"], 0.1);
        #[cfg(not(target_os = "android"))]
        {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join(name);
            write_terminal_copy(&path, &json)?;
            assert!(write_terminal_copy(&path, "replacement").is_err());
            assert_eq!(fs::read_to_string(path)?, json);
        }
        Ok(())
    }

    #[test]
    fn restart_keeps_corrected_subtitles_without_raw_or_replaced_words() -> Result<()> {
        use crate::{correction::Change, exports::render_session};
        let tmp = tempfile::tempdir()?;
        let mut store = Store::lock(tmp.path().to_owned())?;
        let mut s = Session::default();
        for replacement in ["איין", "צוויי"] {
            s.messages.push(Message {
                mine: true,
                audio: true,
                ..Default::default()
            });
            let index = s.messages.len();
            s.messages.push(Message {
                body: replacement.into(),
                ..Default::default()
            });
            s.transcripts.insert(
                index,
                serde_json::json!({
                    "text":"replaced", "duration":2.1, "extra":"private",
                    "segments":[{"words":[{"word":"replaced","start":0.1,"end":0.8}]}]
                }),
            );
            s.corrections.push(Change {
                index,
                edit: export::WordEdit {
                    start: 0,
                    old: "replaced".into(),
                    new: replacement.into(),
                },
            });
        }
        let all = render_session(&s, None, "srt")?;
        let one = render_session(&s, Some(3), "vtt")?;
        assert!(all.contains("00:00:02,200"));
        for _ in 0..2 {
            let (_, json) = terminal_copy(&s)?;
            let rows = export::parse(json.as_bytes())?;
            let direct = export::render(
                rows.iter().map(|v| export::Row {
                    mine: false,
                    text: v["text"].as_str().unwrap(),
                    source: Some(v),
                }),
                "srt",
            )?;
            assert_eq!(direct, all);
            let mut copy = Session::from(Tab::from(TerminalFile::parse(json.as_bytes())?));
            if copy.chatting {
                copy.switch();
            }
            assert_eq!(render_session(&copy, None, "srt")?, all);
            s.switch();
        }
        for _ in 0..2 {
            s.switch();
            store.write(&[s], 0, true)?;
            let saved = fs::read_to_string(tmp.path().join("sessions.json"))?;
            assert!(!saved.contains("private") && !saved.contains("replaced"));
            s = Session::from(store.read()?.tabs.remove(0));
            s.switch();
            assert!(s.transcripts.is_empty() && s.corrections.is_empty());
            assert_eq!(render_session(&s, None, "srt")?, all);
            assert_eq!(render_session(&s, Some(3), "vtt")?, one);
        }
        s.messages[1].body = "rewritten".into();
        store.write(&[s], 0, true)?;
        let restored = Session::from(store.read()?.tabs.remove(0));
        assert!(render_session(&restored, None, "srt").is_err());
        assert_eq!(render_session(&restored, Some(3), "vtt")?, one);
        Ok(())
    }

    #[test]
    fn text_only_restart_and_exclusive_writer() {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Store::lock(tmp.path().to_owned()).unwrap();
        assert!(Store::lock(tmp.path().to_owned()).is_err());
        let mut second = Session {
            name: "Lesson".into(),
            folder: "School".into(),
            local: true,
            transcription: "English to Yiddish".into(),
            draft: "שלום".into(),
            messages: vec![Message {
                private_note: false,
                marks: Default::default(),
                timed: false,
                cached: false,
                operation: Default::default(),
                note: Default::default(),
                mine: false,
                audio: false,
                body: "אַ גוטן".into(),
            }],
            file: Some(("private.wav".into(), vec![42])),
            last_chat: Some(serde_json::json!({"raw": "private"})),
            ..Default::default()
        };
        second.switch();
        second.draft = "Chat draft".into();
        assert!(second.file.is_none());
        assert_eq!(second.search_sides("Lesson", "שלום"), [false, true]);
        store.write(&[Session::default()], 0, true).unwrap();
        store
            .write(&[Session::default(), second], 1, false)
            .unwrap();
        drop(store);
        let store = Store::lock(tmp.path().to_owned()).unwrap();
        let mut saved = store.read().unwrap();
        assert_eq!(saved.active, 1);
        assert!(saved.hide_rain);
        let mut tab = Session::from(saved.tabs.remove(1));
        assert!(tab.chatting);
        assert_eq!(tab.draft, "Chat draft");
        tab.switch();
        assert!(tab.file.is_none());
        assert_eq!(tab.draft, "שלום");
        assert!(tab.local);
        assert_eq!(tab.transcription, "English to Yiddish");
        assert_eq!(tab.messages[0].body, "אַ גוטן");
        assert_eq!(
            (tab.name.as_str(), tab.folder.as_str()),
            ("Lesson", "School")
        );
        let file = tmp.path().join("sessions.json");
        assert!(!fs::read_to_string(&file).unwrap().contains("private"));
        fs::write(&file, b"{}").unwrap();
        assert!(store.read().is_err());
    }
}
