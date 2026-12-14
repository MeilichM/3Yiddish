//! Offsets come from Slint's shaped text, including bidi runs and wrapped lines.
use super::client::export::WordEdit;
use super::{AppWindow, State, close, panel};
use anyhow::{Context, Result, ensure};

#[derive(Debug)]
pub(super) struct Change {
    pub(super) index: usize,
    pub(super) edit: WordEdit,
}

fn word(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let left = text.get(..cursor)?;
    let start = left.trim_end_matches(|c: char| !c.is_whitespace()).len();
    let token = text[start..].split_whitespace().next()?;
    text[start..].starts_with(token).then_some((start, token))
}

pub(super) struct Cue {
    bytes: std::ops::Range<usize>,
    time: std::ops::Range<u64>,
}

pub(super) fn active(cues: &[Cue], ms: u64) -> Option<std::ops::Range<usize>> {
    let i = cues
        .partition_point(|c| c.time.start <= ms)
        .checked_sub(1)?;
    cues[i].time.contains(&ms).then(|| cues[i].bytes.clone())
}

pub(super) fn rtl(text: &str) -> bool {
    unicode_bidi::get_base_direction_full(text) == unicode_bidi::Direction::Rtl
}

fn marks<'a>(
    text: &str,
    source: Option<&serde_json::Value>,
    edits: impl DoubleEndedIterator<Item = &'a WordEdit>,
) -> Vec<super::ReviewMark> {
    let mut original = text.to_owned();
    for edit in edits.rev() {
        if edit.apply(&mut original, true).is_err() {
            return vec![];
        }
    }
    let mut scores = source
        .filter(|v| v["text"].as_str() == Some(&original))
        .map(|v| super::client::export::confidence(&original, v));
    text.split_whitespace()
        .zip(original.split_whitespace())
        .filter_map(|(word, before)| {
            let score = scores.as_mut().and_then(|s| s.next()).flatten();
            let corrected = word != before;
            if !corrected && !score.is_some_and(|p| p < 0.7) {
                return None;
            }
            let first = word.as_ptr() as usize - text.as_ptr() as usize;
            Some(super::ReviewMark {
                token: word.into(),
                rtl: rtl(word),
                first: first as i32,
                last: (first + word.len()) as i32,
                corrected,
            })
        })
        .collect()
}

impl super::Session {
    pub(super) fn update_cues(&mut self, index: usize) {
        self.cues.remove(&index);
        let marks = marks(
            &self.messages[index].body,
            self.timing_source(index),
            self.corrections
                .iter()
                .filter(|c| c.index == index)
                .map(|c| &c.edit),
        );
        self.messages[index].marks = slint::ModelRc::new(slint::VecModel::from(marks));
        let Some(source) = self.timing_source(index) else {
            return;
        };
        if index == 0 || !self.voices.contains_key(&(index - 1)) {
            return;
        }
        let text = self.messages[index].body.as_str();
        let edits = self
            .corrections
            .iter()
            .filter(|c| c.index == index)
            .map(|c| &c.edit);
        let Ok(words) = super::client::export::edited_words(text, source, edits) else {
            return;
        };
        if words.is_empty() {
            return;
        }
        let cues = words
            .into_iter()
            .map(|(token, a, b)| {
                let start = token.as_ptr() as usize - text.as_ptr() as usize;
                Cue {
                    bytes: start..start + token.len(),
                    time: a..b,
                }
            })
            .collect();
        self.cues.insert(index, cues);
    }
}

impl State {
    pub(super) fn seek_word(&mut self, u: &AppWindow, index: usize, cursor: usize) -> Result<()> {
        if u.get_busy()
            || self.mic.is_some()
            || u.get_live()
            || !u.get_file().is_empty()
            || !u.get_panel().is_empty()
        {
            return Ok(());
        }
        let session = self.current();
        let Some(cues) = session.cues.get(&index) else {
            return Ok(());
        };
        let Some((start, _)) = word(&session.messages[index].body, cursor) else {
            return Ok(());
        };
        let Ok(n) = cues.binary_search_by_key(&start, |c| c.bytes.start) else {
            return Ok(());
        };
        let ms = cues[n].time.start;
        let voice = index - 1;
        if u.get_playing_message() == voice as i32
            && let Some(player) = &self.player
        {
            return player.seek_word(ms);
        }
        let data = self
            .current()
            .voices
            .get(&voice)
            .context("Recording no longer cached")?
            .1
            .clone();
        self.player = Some(super::audio::play_from(data, ms)?);
        u.set_playing_message(voice as i32);
        Ok(())
    }

    pub(super) fn pick_word(&mut self, u: &AppWindow, index: usize, cursor: usize) {
        if !u.get_correcting() || !u.get_panel().is_empty() {
            return;
        }
        let Some(m) = self.current().messages.get(index).filter(|m| !m.mine) else {
            return;
        };
        let Some((start, token)) = word(&m.body, cursor) else {
            return;
        };
        let old = token.to_owned();
        u.set_correcting(false);
        panel(u, "Correct word", "", "Word", &["Save correction"]);
        u.set_answer(old.as_str().into());
        self.pending_word = Some(Change {
            index,
            edit: WordEdit {
                start,
                old,
                new: String::new(),
            },
        });
    }

    pub(super) fn correct(&mut self, u: &AppWindow, undo: bool) -> Result<()> {
        if !undo {
            let answer = super::visible_answer(u);
            let token = answer.trim();
            ensure!(
                !token.is_empty() && !token.contains(char::is_whitespace),
                "Enter one word"
            );
            let Some(change) = self.pending_word.as_mut() else {
                return Ok(());
            };
            change.edit.new = token.to_owned();
        }
        let session = &mut self.sessions[self.index];
        let change = if undo {
            session.corrections.last()
        } else {
            self.pending_word.as_ref()
        };
        let Some(change) = change else { return Ok(()) };
        let index = change.index;
        let Some(m) = session.messages.get_mut(index) else {
            return Ok(());
        };
        let mut body = m.body.to_string();
        change.edit.apply(&mut body, undo)?;
        m.body = body.into();
        if undo {
            self.current().corrections.pop();
        } else if let Some(change) = self.pending_word.take()
            && change.edit.old != change.edit.new
        {
            self.current().corrections.push(change);
        }
        self.current().update_cues(index);
        self.refresh(u);
        close(u);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highlights_follow_edited_offsets_and_clear_during_silence() {
        let mut session = super::super::Session::default();
        session.voices.insert(0, ("test.wav".into(), vec![]));
        session.messages.push(Default::default());
        session.messages.push(super::super::Message {
            body: "גוטן א".into(),
            ..Default::default()
        });
        session.transcripts.insert(
            1,
            serde_json::json!({"text":"א א","words":[
                {"word":"א","start":0.2,"end":0.6}, {"word":"א","start":1,"end":2}
            ]}),
        );
        session.corrections.push(Change {
            index: 1,
            edit: WordEdit {
                start: 0,
                old: "א".into(),
                new: "גוטן".into(),
            },
        });
        session.update_cues(1);
        let cues = &session.cues[&1];
        assert_eq!(active(cues, 199), None);
        assert_eq!(active(cues, 200), Some(0.."גוטן".len()));
        assert_eq!(active(cues, 600), None);
        assert_eq!(active(cues, 1000), Some("גוטן ".len().."גוטן א".len()));
        assert_eq!(active(cues, 2000), None);
        session.corrections.clear();
        session.update_cues(1);
        assert!(!session.cues.contains_key(&1));
    }

    #[test]
    fn confidence_does_not_depend_on_timing_or_change_the_text() {
        let original = "אַ גוטן טאָג ווי גייט";
        let source = serde_json::json!({"text":original,"segments":[{"words":[
            {"word":"אַ","confidence":0.7},
            {"word":"גוטן","probability":0.69},
            {"word":"טאָג","confidence":-1},
            {"word":"גייט","confidence":0.15}
        ]}]});
        let edit = WordEdit {
            start: "אַ ".len(),
            old: "גוטן".into(),
            new: "hello".into(),
        };
        let next = "אַ hello טאָג ווי גייט";
        let ranges = marks(next, Some(&source), [&edit].into_iter());
        assert_eq!(ranges.len(), 2);
        assert!(ranges[0].corrected && !ranges[0].rtl);
        assert_eq!(
            &next[ranges[1].first as usize..ranges[1].last as usize],
            "גייט"
        );
        assert!(ranges[1].rtl && !ranges[1].corrected);
        assert!(marks(next, Some(&source), std::iter::empty()).is_empty());
        assert_eq!(
            marks(original, Some(&source), std::iter::empty())[0].token,
            "גוטן"
        );
    }

    #[test]
    fn direction_skips_leading_numbers_and_neutral_punctuation() {
        assert!(rtl("2026 … שלום world"));
        assert!(!rtl("2026 … hello שלום"));
        assert!(!rtl("123"));
    }

    #[test]
    fn repeated_rtl_word_at_caret() {
        let prefix = "אַ גוטן\n\n  ";
        let text = format!("{prefix}אַ גוטן");
        for offset in [0, 2, 4] {
            assert_eq!(
                word(&text, prefix.len() + offset),
                Some((prefix.len(), "אַ"))
            );
        }
        assert_eq!(word(&text, 1), None);
        assert_eq!(word(&text, text.len()).unwrap().1, "גוטן");
    }
}
