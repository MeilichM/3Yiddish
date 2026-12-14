//! Hand off a desktop workspace to a replacement binary. Nothing is passed in
//! URLs or environment variables. Media follows the text as length-framed bytes
//! on the inherited handle, never in persistent history.
use super::{AppWindow, File, Session, State, client, history::Tab};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use std::{
    collections::BTreeMap,
    io::{Read, Seek, Write},
    path::PathBuf,
    process::Command,
};

const FLAG: &str = "--resume-slint-v1";
const MAX: u64 = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Workspace {
    active: usize,
    rain: bool,
    history: bool,
    engine: bool,
    #[serde(default)]
    takes: Vec<(bool, bool)>,
    tabs: Vec<(Tab, String, bool)>,
    #[serde(default)]
    reviews: Vec<(Review, Review)>,
}

// Only carry fields needed for word review. Never pass arbitrary response fields
// through the replacement process or expose reconstructed timings as original JSON.
#[derive(Serialize, Deserialize, Default)]
struct Review {
    #[serde(default)]
    history_distance: f32,
    tracks: BTreeMap<usize, Track>,
    changes: Vec<(usize, usize, String, String)>,
}

#[derive(Serialize, Deserialize)]
struct Track {
    text: String,
    times: Vec<(u64, u64)>,
    #[serde(default)]
    scores: BTreeMap<usize, f32>,
    duration_ms: Option<u64>,
}

impl Review {
    fn capture(session: &Session, other: bool) -> Self {
        let (raw, restored, changes) = if other {
            (
                &session.other.transcripts,
                &session.other.restored_timings,
                &session.other.corrections,
            )
        } else {
            (
                &session.transcripts,
                &session.restored_timings,
                &session.corrections,
            )
        };
        let tracks = raw
            .iter()
            .chain(restored)
            .map(|(&i, value)| {
                let text = value["text"].as_str().unwrap_or_default();
                let times = client::export::timed_words(text, value)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(_, a, b)| (a, b))
                    .collect();
                let duration_ms = client::export::duration_ms(value);
                (
                    i,
                    Track {
                        text: text.to_owned(),
                        times,
                        scores: client::export::confidence(text, value)
                            .enumerate()
                            .filter_map(|(i, p)| p.map(|p| (i, p)))
                            .collect(),
                        duration_ms,
                    },
                )
            })
            .collect();
        let changes = changes
            .iter()
            .map(|c| {
                (
                    c.index,
                    c.edit.start,
                    c.edit.old.clone(),
                    c.edit.new.clone(),
                )
            })
            .collect();
        let history_distance = if other {
            session.other.history_distance
        } else {
            session.history_distance
        };
        Self {
            tracks,
            changes,
            history_distance,
        }
    }

    fn restore(self, session: &mut Session) -> Result<()> {
        session.history_distance = self.history_distance.max(0.);
        let response = |i: usize| session.messages.get(i).is_some_and(|m| !m.mine);
        for (index, start, old, new) in self.changes {
            ensure!(response(index), "Invalid correction index");
            session.corrections.push(super::correction::Change {
                index,
                edit: client::export::WordEdit { start, old, new },
            });
        }
        for (i, track) in self.tracks {
            ensure!(response(i), "Invalid transcript index");
            ensure!(
                track.times.is_empty()
                    || track.times.len() == track.text.split_whitespace().count(),
                "Incomplete transcript timing"
            );
            session.restored_timings.insert(
                i,
                super::history::timing_source(&track.text, &track.times, track.duration_ms, |n| {
                    track.scores.get(&n).copied()
                }),
            );
        }
        let indices = session
            .restored_timings
            .keys()
            .copied()
            .chain(session.corrections.iter().map(|c| c.index))
            .collect::<std::collections::BTreeSet<_>>();
        for i in indices {
            session.update_cues(i);
        }
        Ok(())
    }
}

fn binary() -> Result<PathBuf> {
    let path = std::env::current_exe()?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        if let Some(original) = path.as_os_str().as_bytes().strip_suffix(b" (deleted)") {
            return Ok(std::ffi::OsStr::from_bytes(original).into());
        }
    }
    Ok(path)
}

fn channel() -> Result<std::fs::File> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{MemfdFlags, memfd_create};
        Ok(memfd_create("3yiddish-refresh", MemfdFlags::CLOEXEC)?.into())
    }
    #[cfg(not(target_os = "linux"))]
    Ok(tempfile::tempfile()?)
}

fn block(out: &mut impl Write, data: &[u8], max: u64) -> Result<()> {
    ensure!(data.len() as u64 <= max, "Workspace too large to refresh");
    out.write_all(&(data.len() as u64).to_le_bytes())?;
    out.write_all(data)?;
    Ok(())
}
fn read_block(input: &mut impl Read, max: u64) -> Result<Vec<u8>> {
    let mut len = [0; 8];
    input.read_exact(&mut len)?;
    let n = u64::from_le_bytes(len);
    ensure!(n <= max, "Invalid refresh size");
    let mut bytes = Vec::new();
    input.take(n).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == n, "Incomplete refresh");
    Ok(bytes)
}

fn write_media(
    out: &mut impl Write,
    file: &Option<File>,
    voices: &BTreeMap<usize, File>,
) -> Result<()> {
    let entries = file
        .iter()
        .map(|f| (None, f))
        .chain(voices.iter().map(|(&i, f)| (Some(i), f)));
    for (index, (name, data)) in entries {
        block(out, &serde_json::to_vec(&(index, name))?, 65536)?;
        block(out, data, client::LIMIT)?;
    }
    block(out, &[], 0)
}

fn read_media(
    input: &mut impl Read,
    file: &mut Option<File>,
    voices: &mut BTreeMap<usize, File>,
    count: usize,
) -> Result<()> {
    let mut remaining = client::LIMIT * 3;
    loop {
        let header = read_block(input, 65536)?;
        if header.is_empty() {
            return Ok(());
        }
        let (index, name): (Option<usize>, String) = serde_json::from_slice(&header)?;
        let data = read_block(input, remaining.min(client::LIMIT))?;
        remaining -= data.len() as u64;
        if let Some(i) = index {
            ensure!(
                i < count && !voices.contains_key(&i),
                "Invalid voice note index"
            );
            voices.insert(i, (name, data));
        } else {
            ensure!(file.is_none(), "Duplicate attachment");
            *file = Some((name, data));
        }
    }
}

fn has_private_notes(sessions: &[Session]) -> bool {
    sessions.iter().any(|s| {
        s.private_note
            || s.private_draft
            || s.other.private_draft
            || s.other.private_note
            || s.messages
                .iter()
                .chain(&s.other.messages)
                .any(|m| m.private_note)
    })
}

impl Workspace {
    fn write(&self, out: &mut impl Write, sessions: &[Session]) -> Result<()> {
        ensure!(
            !has_private_notes(sessions),
            "Private notes cannot be handed off"
        );
        block(out, &serde_json::to_vec(self)?, MAX)?;
        for s in sessions {
            write_media(out, &s.file, &s.voices)?;
            write_media(out, &s.other.file, &s.other.voices)?;
        }
        Ok(())
    }
    fn read(input: &mut impl Read) -> Result<(Self, Vec<Session>)> {
        let mut meta: Self = serde_json::from_slice(&read_block(input, MAX)?)?;
        ensure!(meta.active < meta.tabs.len(), "Missing active session");
        ensure!(
            meta.reviews.is_empty() || meta.reviews.len() == meta.tabs.len(),
            "Incomplete review data"
        );
        let mut reviews = std::mem::take(&mut meta.reviews).into_iter();
        let mut sessions = Vec::new();
        for (tab, mode, local) in meta.tabs.drain(..) {
            let mut s = Session::from(tab);
            s.transcription = mode;
            s.local = local;
            read_media(input, &mut s.file, &mut s.voices, s.messages.len())?;
            read_media(
                input,
                &mut s.other.file,
                &mut s.other.voices,
                s.other.messages.len(),
            )?;
            if let Some(&(active, other)) = meta.takes.get(sessions.len()) {
                s.own_take = active && s.file.is_some();
                s.other.own_take = other && s.other.file.is_some();
            }
            if let Some((active, other)) = reviews.next() {
                active.restore(&mut s)?;
                s.switch();
                other.restore(&mut s)?;
                s.switch();
            }
            sessions.push(s);
        }
        Ok((meta, sessions))
    }
}

impl State {
    pub(super) fn reload(&mut self, u: &AppWindow) -> Result<()> {
        if has_private_notes(&self.sessions) {
            // A replacement process would require serializing the private audio and text.
            self.show_side(u);
            u.window().request_redraw();
            u.info("Refreshed in place for privacy.".into());
            return Ok(());
        }
        let path = binary()?;
        ensure!(
            path.is_file(),
            "Cannot find the updated 3Yiddish executable"
        );
        let mut pipe = channel()?;
        let meta = Workspace {
            active: self.index,
            history: self.history.is_some(),
            rain: u.get_rain(),
            engine: self.managed.is_some(),
            takes: self
                .sessions
                .iter()
                .map(|s| (s.own_take, s.other.own_take))
                .collect(),
            reviews: self
                .sessions
                .iter()
                .map(|s| (Review::capture(s, false), Review::capture(s, true)))
                .collect(),
            tabs: self
                .sessions
                .iter()
                .map(|s| (Tab::from(s), s.transcription.clone(), s.local))
                .collect(),
        };
        meta.write(&mut pipe, &self.sessions)?;
        pipe.rewind()?;
        let mut cmd = Command::new(path);
        cmd.arg(FLAG).stdin(pipe);
        // The replacement acquires the history lock. Release owned helpers
        // before replacement so none is orphaned across exec.
        self.pause_phone();
        self.reset_phone(u);
        self.dictation = Default::default();
        u.set_dictation("".into());
        self.managed = None;
        self.local = client::LocalService::loopback()?;
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            Err(cmd.exec()).context("Cannot refresh 3Yiddish")
        }
        #[cfg(not(unix))]
        {
            self.history = None;
            if let Err(e) = cmd.spawn() {
                if meta.history {
                    self.resume_history()?;
                }
                return Err(e).context("Cannot refresh 3Yiddish");
            }
            slint::quit_event_loop()?;
            Ok(())
        }
    }
    pub(super) fn resume_refresh(&mut self, u: &AppWindow) -> Result<bool> {
        if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
            return Ok(false);
        }
        let (meta, sessions) = Workspace::read(&mut std::io::stdin().lock())
            .context("Cannot restore refreshed workspace")?;
        #[cfg(unix)]
        rustix::stdio::dup2_stdin(std::fs::File::open("/dev/null")?)?;
        self.sessions = sessions;
        self.index = meta.active;
        u.set_rain(meta.rain);
        self.show_side(u);
        // Reapply after the replacement window has its actual viewport.
        #[cfg(not(target_os = "windows"))]
        if self.current().history_distance > 0. {
            let distance = self.current().history_distance;
            let window = u.as_weak();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(u) = window.upgrade() {
                    u.set_history_distance(distance);
                    u.set_jump(!u.get_jump());
                }
            });
        }
        if meta.history {
            super::report(u, self.resume_history());
        }
        if meta.engine {
            super::report(u, self.start(u, true));
        }
        Ok(true)
    }
}

#[test]
fn handoff_preserves_both_sides_and_rejects_incomplete_media() -> Result<()> {
    let mut s = Session {
        history_distance: 425.,
        draft: "שלום".into(),
        own_take: true,
        file: Some(("one.wav".into(), vec![1, 2, 3])),
        ..Default::default()
    };
    s.switch();
    s.draft = "Chat".into();
    s.history_distance = 123.;
    s.messages.push(super::Message {
        private_note: false,
        marks: Default::default(),
        timed: false,
        cached: false,
        operation: Default::default(),
        note: Default::default(),
        mine: true,
        audio: true,
        body: "voice".into(),
    });
    s.voices.insert(0, ("two.wav".into(), vec![4, 5, 6]));
    s.last_chat = Some(serde_json::json!({"unused":"raw response"}));
    let meta = Workspace {
        active: 0,
        rain: false,
        history: false,
        engine: false,
        takes: vec![(s.own_take, s.other.own_take)],
        reviews: vec![(Review::capture(&s, false), Review::capture(&s, true))],
        tabs: vec![(Tab::from(&s), "Speech to English".into(), true)],
    };
    let mut data = Vec::new();
    s.other.private_note = true;
    assert!(meta.write(&mut data, std::slice::from_ref(&s)).is_err());
    assert!(data.is_empty());
    s.other.private_note = false;
    s.messages[0].private_note = true;
    assert!(meta.write(&mut data, std::slice::from_ref(&s)).is_err());
    assert!(data.is_empty());
    s.messages[0].private_note = false;
    meta.write(&mut data, &[s])?;
    assert!(!String::from_utf8_lossy(&data).contains("raw response"));
    let (restored, tabs) = Workspace::read(&mut data.as_slice())?;
    assert!(!restored.rain && !restored.history);
    let tab = &tabs[0];
    assert!(!tab.own_take && tab.other.own_take);
    assert!(tab.chatting && tab.local);
    assert_eq!(tab.transcription, "Speech to English");
    assert_eq!(tab.draft, "Chat");
    assert_eq!(
        (tab.history_distance, tab.other.history_distance),
        (123., 425.)
    );
    assert_eq!(tab.other.draft, "שלום");
    assert_eq!(tab.voices[&0].1, [4, 5, 6]);
    assert_eq!(tab.other.file.as_ref().unwrap().1, [1, 2, 3]);
    data.truncate(data.len() - 9);
    assert!(Workspace::read(&mut data.as_slice()).is_err());
    Ok(())
}

#[test]
fn repeated_refresh_keeps_inactive_word_review_without_raw_responses() -> Result<()> {
    use super::{
        Message,
        correction::{Change, active},
    };
    let mut s = Session::default();
    s.messages.push(Message {
        mine: true,
        audio: true,
        ..Default::default()
    });
    s.messages.push(Message {
        body: "אַ גוטן".into(),
        ..Default::default()
    });
    s.voices.insert(0, ("take.wav".into(), vec![1, 2, 3]));
    s.transcripts.insert(
        1,
        serde_json::json!({
            "text":"א גוטן", "duration":3.25, "extra":"excluded metadata",
            "segments":[{"words":[
                {"word":"א","start":0.1,"end":0.6,"extra":"excluded metadata"},
                {"word":"גוטן","start":0.8,"end":1.2,"probability":0.4}
            ]}]
        }),
    );
    s.corrections.push(Change {
        index: 1,
        edit: client::export::WordEdit {
            start: 0,
            old: "א".into(),
            new: "אַ".into(),
        },
    });
    s.switch();
    for _ in 0..2 {
        let meta = Workspace {
            active: 0,
            rain: true,
            history: false,
            engine: false,
            takes: vec![],
            reviews: vec![(Review::capture(&s, false), Review::capture(&s, true))],
            tabs: vec![(Tab::from(&s), s.transcription.clone(), s.local)],
        };
        let mut data = Vec::new();
        meta.write(&mut data, &[s])?;
        assert!(!String::from_utf8_lossy(&data).contains("excluded metadata"));
        s = Workspace::read(&mut data.as_slice())?.1.pop().unwrap();
        assert!(s.chatting && s.last_transcript().is_none());
        s.switch();
        assert!(s.transcripts.is_empty());
        assert_eq!(s.last_transcript(), Some(1));
        let source = s.timing_source(1).unwrap();
        assert_eq!(client::export::duration_ms(source), Some(3250));
        assert_eq!(
            client::export::confidence("א גוטן", source).nth(1),
            Some(Some(0.4))
        );
        let range = active(&s.cues[&1], 850).unwrap();
        assert_eq!(&s.messages[1].body[range], "גוטן");
        let subtitle = client::export::render_edited(
            [(
                client::export::Row {
                    text: &s.messages[1].body,
                    mine: false,
                    source: Some(source),
                },
                s.corrections.iter().map(|c| &c.edit),
            )],
            "vtt",
        )?;
        assert!(subtitle.contains("00:00:00.100 --> 00:00:00.600\nאַ"));
        let mut body = s.messages[1].body.to_string();
        s.corrections[0].edit.apply(&mut body, true)?;
        assert_eq!(body, "א גוטן");
        s.switch();
    }
    Ok(())
}
