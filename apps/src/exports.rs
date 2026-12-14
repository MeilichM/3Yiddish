use super::{AppWindow, State, Update, client::export, panel};
use anyhow::{Context, Result, ensure};
use super::client::session::TerminalFile;
use serde_json::Value;
use std::io::Read;

#[derive(Default)]
pub(super) enum Target {
    #[default]
    Session,
    Reply(usize),
    Saved(Vec<Value>),
    Terminal(Box<TerminalFile>),
}

#[derive(Default)]
pub(super) struct SessionFormats {
    pub text: bool,
    pub subtitles: bool,
    pub current: bool,
    pub original: bool,
}

pub(super) fn session_formats(session: &super::Session) -> SessionFormats {
    SessionFormats {
        text: session.messages.iter().any(|m| !m.private_note && !m.body.trim().is_empty()),
        subtitles: subtitles(session, None),
        current: responses(session, None).next().is_some(),
        original: session.restored_timings.is_empty()
            && session.transcripts.keys().any(|&i| {
                session.messages.get(i).is_some_and(|m| !m.private_note)
            }),
    }
}

fn imported_session(rows: &[Value]) -> Result<super::Session> {
    let mut session = super::Session::default();
    for source in rows {
        let text = source["text"].as_str().context("Missing transcript text")?;
        ensure!(
            !text.trim().is_empty(),
            "Transcript {} is empty",
            session.messages.len() + 1
        );
        let index = session.messages.len();
        session.messages.push(super::Message {
            body: text.into(),
            ..Default::default()
        });
        // A file may carry arbitrary metadata. Keep only displayed words and validated times.
        if let Ok(words) = export::timed_words(text, source) {
            let times = words
                .into_iter()
                .map(|(_, a, b)| (a, b))
                .collect::<Vec<_>>();
            session.restored_timings.insert(
                index,
                super::history::timing_source(text, &times, export::duration_ms(source), |_| None),
            );
            session.update_cues(index);
        }
    }
    ensure!(!session.messages.is_empty(), "Choose a transcript");
    Ok(session)
}

impl State {
    pub(super) fn open_saved_transcript(&mut self, u: &AppWindow) -> Result<()> {
        let session = match std::mem::take(&mut self.export_target) {
            Target::Saved(rows) => imported_session(&rows).inspect_err(|_| {
                self.export_target = Target::Saved(rows);
            })?,
            Target::Terminal(file) => super::history::Tab::from(*file).into(),
            _ => anyhow::bail!("Choose a transcript first"),
        };
        self.sessions.push(session);
        self.command(u, &format!("Session {}", self.sessions.len()))
    }

    pub(super) fn formats(&mut self, u: &AppWindow, target: Target) {
        let mut options = Vec::new();
        let saving = self.history.is_some();
        let session = self.current();
        let (title, has_text, subtitles, has_json, current) = match &target {
            Target::Session => {
                let f = session_formats(session);
                ("Export session", f.text, f.subtitles, f.original, f.current)
            }
            Target::Reply(i) => (
                "Export response",
                true,
                subtitles(session, Some(*i)),
                session.transcripts.contains_key(i),
                responses(session, Some(*i)).next().is_some(),
            ),
            Target::Terminal(file) => {
                options.push("Open a copy");
                let timed = file.subtitle_support();
                ("Import", timed.is_some(), timed == Some(true), false, false)
            }
            Target::Saved(rows) => {
                options.push("Open in new session");
                let timed = export::supports_subtitles(saved_rows(rows).map(|row| (row, std::iter::empty())));
                ("Saved transcript", true, timed, false, false)
            }
        };
        if has_text {
            options.extend(["Plain text", "Markdown"]);
            if subtitles {
                options.extend(["SubRip subtitles", "WebVTT subtitles"]);
            }
            if current {
                options.push("Current JSON");
            }
            if has_json {
                options.push("Original JSON");
            }
        }
        if matches!(target, Target::Session) {
            options.push("Terminal session");
            options.push("Convert saved JSON");
        }
        if !matches!(target, Target::Terminal(_)) {
            options.push("Close");
        }
        let detail = if matches!(target, Target::Terminal(_)) {
            if has_text && saving {
                "Opening saves both conversations and drafts in local history. Converting saves only the transcripts to a file."
            } else if has_text {
                "Open both conversations and drafts, or convert just the transcripts to a file."
            } else if saving {
                "Local history will save both conversations and drafts. Audio and attachments won’t be copied."
            } else {
                "Both conversations and drafts will open locally. Audio and attachments won’t be copied."
            }
        } else if matches!(target, Target::Saved(_)) {
            if saving {
                "Opening a session saves the text in local history. Converting alone leaves history unchanged."
            } else {
                "Open to read and edit, or choose a format to convert on this device."
            }
        } else if !has_text && session.messages.iter().any(|m| m.private_note) {
            "Export a Private Note from its own message menu."
        } else if !has_text {
            "Open a saved transcript to convert it on this device."
        } else if !subtitles && !session.chatting {
            "Subtitles need matching word timestamps for every response."
        } else {
            ""
        };
        self.export_target = target;
        panel(u, title, detail, "", &options);
    }

    #[cfg(not(target_os = "android"))]
    pub(super) fn launch_session(&self, u: &AppWindow) -> Result<()> {
        let mut args = std::env::args_os().skip(1);
        if args.next().as_deref() != Some(std::ffi::OsStr::new("--open-session")) {
            return Ok(());
        }
        let path = args.next().context("Choose a session file after --open-session")?;
        ensure!(args.next().is_none(), "Open one session file at a time");
        self.named_job(u, "Opening session", async move {
            tokio::task::spawn_blocking(move || {
                let file = TerminalFile::read(std::path::Path::new(&path))?;
                Ok(Update::TerminalSession(Box::new(file)))
            })
            .await?
        });
        Ok(())
    }

    pub(super) fn read_transcript(
        &self,
        u: &AppWindow,
        open: impl FnOnce() -> Result<std::fs::File> + Send + 'static,
    ) {
        self.named_job(u, "Opening transcript", async move {
            tokio::task::spawn_blocking(move || {
                let mut data = Vec::new();
                let max = super::history::MAX;
                open()?.take(max as u64 + 1).read_to_end(&mut data)?;
                ensure!(data.len() <= max, "Choose a session up to 32 MiB");
                if let Ok(file) = TerminalFile::parse(&data) {
                    return Ok(Update::TerminalSession(Box::new(file)));
                }
                ensure!(
                    data.len() as u64 <= super::client::LIMIT,
                    "Choose a transcript up to 25 MiB"
                );
                Ok(Update::Convert(export::parse(&data)?))
            })
            .await?
        });
    }

    pub(super) fn pick_transcript(&self, _u: &AppWindow) -> Result<()> {
        #[cfg(target_os = "android")]
        super::android::call(28, "")?;
        #[cfg(not(target_os = "android"))]
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Transcript or session", &["json", "jsonl"])
            .pick_file()
        {
            self.read_transcript(_u, move || Ok(std::fs::File::open(path)?));
        }
        Ok(())
    }

    pub(super) fn save_transcript(&mut self, u: &AppWindow, action: &str) -> Result<()> {
        let session = &self.sessions[self.index];
        let selected = match self.export_target {
            Target::Reply(i) => Some(i),
            _ => None,
        };
        if action == "Current JSON" {
            let json = current_json(session, selected)?;
            return self.export_json(u, json);
        }
        if action == "Original JSON" {
            let json = if let Some(i) = selected {
                serde_json::to_string_pretty(
                    session
                        .transcripts
                        .get(&i)
                        .context("Original JSON unavailable after refresh")?,
                )?
            } else {
                ensure!(
                    !session.transcripts.is_empty() && session.restored_timings.is_empty(),
                    "Original JSON is unavailable for restored transcripts"
                );
                let rows: Vec<_> = session
                    .transcripts
                    .iter()
                    .filter_map(|(&i, row)| {
                        session
                            .messages
                            .get(i)
                            .filter(|m| !m.private_note)
                            .map(|_| row)
                    })
                    .collect();
                ensure!(!rows.is_empty(), "Export a private note from its own menu");
                serde_json::to_string_pretty(&rows)?
            };
            return self.export_json(u, json);
        }
        let ext = match action {
            "Plain text" => "txt",
            "Markdown" => "md",
            "SubRip subtitles" => "srt",
            "WebVTT subtitles" => "vtt",
            _ => anyhow::bail!("Unknown format"),
        };
        let data = match &self.export_target {
            Target::Terminal(file) => render_saved(&file.transcripts()?, ext)?,
            Target::Saved(rows) => render_saved(rows, ext)?,
            _ => render_session(session, selected, ext)?,
        };
        let name = format!("3Yiddish.{ext}");
        #[cfg(target_os = "android")]
        {
            self.pending_export = data;
            super::android::call(5, &name)?;
        }
        #[cfg(not(target_os = "android"))]
        {
            let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() else {
                return Ok(());
            };
            self.save_export(u, path, data, false);
        }
        self.export_target = Target::Session;
        super::close(u);
        Ok(())
    }
}

fn saved_rows(rows: &[Value]) -> impl Iterator<Item = export::Row<'_>> {
    rows.iter().map(|v| export::Row {
        mine: false,
        text: v["text"].as_str().unwrap_or_default(),
        source: Some(v),
    })
}

fn render_saved(rows: &[Value], ext: &str) -> Result<String> {
    export::render(saved_rows(rows), ext)
}

fn responses(
    session: &super::Session,
    selected: Option<usize>,
) -> impl Iterator<Item = (usize, &super::Message)> {
    session.messages.iter().enumerate().filter(move |(i, m)| {
        !m.mine && !m.body.trim().is_empty() && selected.map_or(!m.private_note, |k| *i == k)
    })
}

// Rebuild from visible text only. A whole-response rewrite can invalidate
// timestamps, in which case the CLI can still convert the text and Markdown.
fn current_json(session: &super::Session, selected: Option<usize>) -> Result<String> {
    let mut rows = Vec::new();
    for (i, message) in responses(session, selected) {
        let text = message.body.as_str();
        let mut row = serde_json::json!({"text": text});
        if let Some(source) = session.timing_source(i) {
            let edits = session
                .corrections
                .iter()
                .filter(|c| c.index == i)
                .map(|c| &c.edit);
            if let Ok(words) = export::edited_words(text, source, edits) {
                let times = words
                    .into_iter()
                    .map(|(_, a, b)| (a, b))
                    .collect::<Vec<_>>();
                row = super::history::timing_source(
                    text,
                    &times,
                    export::duration_ms(source),
                    |_| None,
                );
            }
        }
        rows.push(row);
    }
    ensure!(!rows.is_empty(), "Choose a response to export");
    if selected.is_some() {
        Ok(serde_json::to_string_pretty(&rows[0])?)
    } else {
        Ok(serde_json::to_string_pretty(&rows)?)
    }
}

pub(super) fn render_session(
    session: &super::Session,
    selected: Option<usize>,
    ext: &str,
) -> Result<String> {
    export::render_edited(session_rows(session, selected), ext)
}

pub(super) fn subtitles(session: &super::Session, selected: Option<usize>) -> bool {
    export::supports_subtitles(session_rows(session, selected))
}

fn session_rows(
    session: &super::Session,
    selected: Option<usize>,
) -> impl Iterator<Item = (export::Row<'_>, impl Iterator<Item = &export::WordEdit>)> {
    session
        .messages
        .iter()
        .enumerate()
        .filter(move |(i, m)| selected.map_or(!m.private_note, |k| *i == k))
        .map(|(i, m)| {
            (
                export::Row {
                    mine: m.mine,
                    text: m.body.as_str(),
                    source: session.timing_source(i),
                },
                session
                    .corrections
                    .iter()
                    .filter(move |c| c.index == i)
                    .map(|c| &c.edit),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, Session, correction::Change};

    #[test]
    fn open_cli_transcripts_without_metadata_or_invented_timestamps() {
        let input = r#"{"text":"אַ גוטן","segments":[{"words":[{"word":"אַ","start":0,"end":0.2},{"word":"גוטן","start":0.3,"end":0.7}]}],"extra":"omit"}
{"text":"plain","words":[{"word":"wrong","start":0,"end":1}]}"#;
        let rows = export::parse(input.as_bytes()).unwrap();
        let session = imported_session(&rows).unwrap();
        assert_eq!(session.messages.len(), 2);
        assert!(session.transcripts.is_empty() && session.voices.is_empty());
        assert!(session.timing_source(1).is_none());
        let json = current_json(&session, None).unwrap();
        assert!(!json.contains("omit") && !json.contains("wrong"));
        assert!(
            render_session(&session, Some(0), "srt")
                .unwrap()
                .contains("00:00:00,300 --> 00:00:00,700")
        );
        assert!(!subtitles(&session, None));
        assert!(subtitles(&session, Some(0)));
        assert!(!subtitles(&session, Some(1)));
        assert!(render_session(&session, None, "srt").is_err());
        assert!(imported_session(&[rows[0].clone(), serde_json::json!({"text":" "})]).is_err());
    }

    #[test]
    fn exported_corrections_stay_with_their_recordings() {
        let mut session = Session::default();
        let original = serde_json::json!({"text":"א","audio_ms":2100,"words":[{"word":"א","start":0.1,"end":0.8}]});
        for replacement in ["איין", "צוויי"] {
            session.messages.push(Message {
                mine: true,
                audio: true,
                ..Default::default()
            });
            let index = session.messages.len();
            session.messages.push(Message {
                body: replacement.into(),
                ..Default::default()
            });
            session.transcripts.insert(index, original.clone());
            session.corrections.push(Change {
                index,
                edit: export::WordEdit {
                    start: 0,
                    old: "א".into(),
                    new: replacement.into(),
                },
            });
        }
        assert!(subtitles(&session, None));
        let all = render_session(&session, None, "srt").unwrap();
        assert!(all.contains("00:00:00,100 --> 00:00:00,800\nאיין"));
        assert!(all.contains("00:00:02,200 --> 00:00:02,900\nצוויי"));
        let json = current_json(&session, None).unwrap();
        let rows = export::parse(json.as_bytes()).unwrap();
        let converted = export::render(
            rows.iter().map(|source| export::Row {
                text: source["text"].as_str().unwrap(),
                mine: false,
                source: Some(source),
            }),
            "srt",
        )
        .unwrap();
        assert_eq!(converted, all);
        session.messages[2].private_note = true;
        session.messages[3].private_note = true;
        let json = current_json(&session, None).unwrap();
        assert!(!json.contains("צוויי"));
        assert!(current_json(&session, Some(3)).unwrap().contains("צוויי"));
        let public = render_session(&session, None, "srt").unwrap();
        assert!(public.contains("איין") && !public.contains("צוויי"));
        let one = render_session(&session, Some(3), "vtt").unwrap();
        assert!(one.contains("00:00:00.100 --> 00:00:00.800\nצוויי"));
        assert!(!one.contains("איין"));
        let mixed = session_formats(&session);
        assert!(mixed.text && mixed.subtitles && mixed.original && mixed.current);
        session.messages[1].private_note = true;
        let private = session_formats(&session);
        assert!(!private.text && !private.subtitles && !private.original && !private.current);
        session.messages[1].private_note = false;
        assert!(session.transcripts.values().all(|v| v == &original));
        session.messages[1].body = "Entirely rewritten".into();
        let rewritten = current_json(&session, Some(1)).unwrap();
        assert_eq!(
            export::parse(rewritten.as_bytes()).unwrap(),
            vec![serde_json::json!({"text":"Entirely rewritten"})]
        );
    }
}
