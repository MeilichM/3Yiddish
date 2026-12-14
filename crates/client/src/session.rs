//! Portable text-only sessions shared by the CLI and Slint.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{io::Read, path::Path};

pub const LIMIT: usize = 32 * 1024 * 1024;

// Read the terminal's Resume wire format as data only. In particular, a selected
// file must never grant access to a voice path or restore a pending attachment.
#[derive(Serialize, Deserialize)]
pub struct TerminalFile {
    #[serde(default)]
    pub session: TerminalLabel,
    pub input: String,
    pub plain_log: Vec<(bool, String)>,
    pub chat: bool,
    pub other_input: String,
    pub other_log: Vec<(bool, String)>,
    #[serde(default)]
    pub tracks: TerminalTracks,
    #[serde(default)]
    pub other_tracks: TerminalTracks,
    // Optional for older terminal snapshots. Durations include trailing silence.
    #[serde(default, skip_serializing_if = "TerminalDurations::is_empty")]
    pub durations_ms: TerminalDurations,
    #[serde(default, skip_serializing_if = "TerminalDurations::is_empty")]
    pub other_durations_ms: TerminalDurations,
}

#[derive(Default, Serialize, Deserialize)]
pub struct TerminalLabel {
    #[serde(default)]
    pub id: String,
    pub title: String,
    pub folder: String,
}

pub type TerminalDurations = std::collections::BTreeMap<usize, u64>;
pub type TerminalTracks = std::collections::BTreeMap<usize, Vec<TerminalWord>>;

#[derive(Serialize, Deserialize)]
pub struct TerminalWord {
    pub timing: Option<(f64, f64)>,
}

impl TerminalFile {
    // Conversion uses the transcription side even if the session was saved in Chat.
    fn responses(&self) -> impl Iterator<Item = (&str, Option<&Vec<TerminalWord>>, Option<&u64>)> {
        let (log, tracks, durations) = if self.chat {
            (
                &self.other_log,
                &self.other_tracks,
                &self.other_durations_ms,
            )
        } else {
            (&self.plain_log, &self.tracks, &self.durations_ms)
        };
        log.iter().enumerate().filter_map(|(i, (mine, text))| {
            (!mine && !text.trim().is_empty())
                .then(|| (text.as_str(), tracks.get(&i), durations.get(&i)))
        })
    }

    /// None for draft-only sessions. Otherwise indicate whether all responses are timed.
    pub fn subtitle_support(&self) -> Option<bool> {
        self.responses()
            .map(|(_, words, _)| words.is_some())
            .reduce(|a, b| a && b)
    }

    /// Never emit drafts, prompts or file labels.
    pub fn transcripts(&self) -> Result<Vec<serde_json::Value>> {
        use serde_json::json;
        let mut rows = Vec::new();
        for (text, words, duration) in self.responses() {
            let mut row = json!({"text": text});
            if let Some(words) = words {
                let entries = text
                    .split_whitespace()
                    .zip(words)
                    .filter_map(|(token, word)| {
                        let (start, end) = word.timing?;
                        Some(json!({"word": token, "start": start, "end": end}))
                    });
                row["words"] = serde_json::Value::Array(entries.collect());
                if let Some(ms) = duration {
                    row["audio_ms"] = json!(ms);
                }
            }
            rows.push(row);
        }
        ensure!(
            !rows.is_empty(),
            "No transcription responses in this session"
        );
        Ok(rows)
    }

    pub fn read(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        let file = std::fs::File::open(path).context("Cannot open session file")?;
        ensure!(file.metadata()?.is_file(), "Choose a session JSON file");
        file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() <= LIMIT, "Choose a session up to 32 MiB");
        let mut file: Self =
            serde_json::from_slice(bytes).context("Invalid 3Yiddish session JSON")?;
        for (tracks, log, durations) in [
            (&mut file.tracks, &file.plain_log, &mut file.durations_ms),
            (
                &mut file.other_tracks,
                &file.other_log,
                &mut file.other_durations_ms,
            ),
        ] {
            tracks.retain(|index, words| {
                let Some((false, text)) = log.get(*index) else {
                    return false;
                };
                let mut previous = 0.;
                words.len() == text.split_whitespace().count()
                    && words.iter().all(|word| {
                        let Some((start, end)) = word.timing else {
                            return false;
                        };
                        let valid = previous <= start
                            && crate::export::seconds_ms(start)
                                .zip(crate::export::seconds_ms(end))
                                .is_some_and(|(a, b)| a < b && b < 86_400_000);
                        previous = start;
                        valid
                    })
            });
            durations
                .retain(|index, ms| tracks.contains_key(index) && (1..=86_400_000).contains(ms));
        }
        Ok(file)
    }
}

#[test]
fn portable_session_drops_external_references_and_invalid_tracks() -> Result<()> {
    let data = serde_json::json!({
        "input":"draft", "chat":false, "other_input":"question", "other_log":[],
        "plain_log":[[true,"audio"],[false,"א גוטן"],[false,"שלום"]],
        "tracks":{"0":[{"timing":[0,1]}],"1":[{"timing":[1,2]},{"timing":[0,1]}],
                  "2":[{"timing":[0,1],"original":"secret"}]},
        "durations_ms":{"0":100,"1":200,"2":1234,"3":500},
        "voices":[[0,"secret",1,[]]],"attachment":"secret","other_attachment":"secret",
        "pair_view":true,"playground_view":true
    });
    let mut short = data.clone();
    short["tracks"]["2"][0]["timing"] = serde_json::json!([0.1, 0.1001]);
    let short = TerminalFile::parse(&serde_json::to_vec(&short)?)?;
    assert!(short.tracks.is_empty() && short.durations_ms.is_empty());
    let parsed = TerminalFile::parse(&serde_json::to_vec(&data)?)?;
    assert_eq!(parsed.tracks.keys().copied().collect::<Vec<_>>(), [2]);
    assert_eq!(parsed.durations_ms, TerminalDurations::from([(2, 1234)]));
    assert_eq!(parsed.other_input, "question");
    let encoded = serde_json::to_string(&parsed)?;
    assert!(!encoded.contains("secret") && !encoded.contains("pair_view"));
    assert!(TerminalFile::parse(b"{}").is_err());
    Ok(())
}
