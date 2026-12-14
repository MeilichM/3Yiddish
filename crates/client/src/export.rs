//! File conversion never submits another transcription or estimates timestamps.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::fmt::Write;

pub struct Row<'a> {
    pub text: &'a str,
    pub mine: bool,
    pub source: Option<&'a Value>,
}

pub fn parse(bytes: &[u8]) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    for value in serde_json::Deserializer::from_slice(bytes).into_iter::<Value>() {
        match value.context("Choose transcript JSON or JSON Lines")? {
            Value::Array(batch) => rows.extend(batch),
            single => rows.push(single),
        }
    }
    if let [row] = rows.as_slice()
        && row.get("text").is_none()
        && row.get("plain_log").is_some()
    {
        drop(rows);
        return crate::session::TerminalFile::parse(bytes)?.transcripts();
    }
    ensure!(
        !rows.is_empty() && rows.iter().all(|v| v["text"].is_string()),
        "Each transcript needs a text field"
    );
    Ok(rows)
}

fn clock(ms: u64, sep: char) -> String {
    format!(
        "{:02}:{:02}:{:02}{sep}{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

fn key(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

fn millis(value: &Value) -> Option<u64> {
    seconds_ms(value.as_f64()?)
}

pub(crate) fn seconds_ms(seconds: f64) -> Option<u64> {
    (0.0..86400.0)
        .contains(&seconds)
        .then(|| (seconds * 1000.).round() as u64)
}

/// Source duration includes trailing silence between recordings.
pub fn duration_ms(source: &Value) -> Option<u64> {
    source["audio_ms"]
        .as_u64()
        .or_else(|| millis(&source["duration"]))
}

fn entries(source: &Value) -> impl Iterator<Item = &Value> {
    let direct = source["words"].as_array().filter(|v| !v.is_empty());
    let nested = source["segments"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["words"].as_array().into_iter().flatten());
    direct
        .into_iter()
        .flatten()
        .chain(nested.filter(move |_| direct.is_none()))
}

/// Confidence may be present even when a model returns no word timestamps.
/// Unmatched tokens never inherit the following word's score.
pub fn confidence<'a>(text: &'a str, source: &'a Value) -> impl Iterator<Item = Option<f32>> + 'a {
    let mut words = entries(source).peekable();
    text.split_whitespace().map(move |token| {
        let word = *words.peek()?;
        if !word["word"].as_str().is_some_and(|s| key(s) == key(token)) {
            return None;
        }
        words.next();
        word["confidence"]
            .as_f64()
            .or_else(|| word["probability"].as_f64())
            .filter(|p| (0.0..=1.0).contains(p))
            .map(|p| p as f32)
    })
}

/// Match timestamps to the displayed text before using them for subtitles or live captions.
pub fn timed_words<'a>(text: &'a str, source: &Value) -> Result<Vec<(&'a str, u64, u64)>> {
    let mut result = Vec::new();
    let mut words = entries(source);
    let mut prior_start = 0;
    for token in text.split_whitespace() {
        let word = words
            .next()
            .context("Missing word timestamps. Choose text or Markdown.")?;
        ensure!(
            word["word"].as_str().is_some_and(|s| key(s) == key(token)),
            "Text no longer matches its timings. Choose text or Markdown."
        );
        let (a, b) = millis(&word["start"])
            .zip(millis(&word["end"]))
            .filter(|(a, b)| a < b && *a >= prior_start)
            .context("Invalid word timestamps. Choose text or Markdown.")?;
        prior_start = a;
        result.push((token, a, b));
    }
    ensure!(
        words.next().is_none(),
        "Timing count does not match the transcript"
    );
    Ok(result)
}

/// A replacement at the byte offset in the transcript immediately before this edit.
#[derive(Debug)]
pub struct WordEdit {
    pub start: usize,
    pub old: String,
    pub new: String,
}

impl WordEdit {
    pub fn apply(&self, text: &mut String, undo: bool) -> Result<()> {
        let (from, to) = if undo {
            (&self.new, &self.old)
        } else {
            (&self.old, &self.new)
        };
        let start = self.start;
        let end = start.saturating_add(from.len());
        ensure!(
            !from.is_empty()
                && !to.is_empty()
                && !from.contains(char::is_whitespace)
                && !to.contains(char::is_whitespace)
                && text.get(start..end) == Some(from.as_str())
                && text[..start]
                    .chars()
                    .next_back()
                    .is_none_or(char::is_whitespace)
                && text[end..].chars().next().is_none_or(char::is_whitespace),
            "Expected a single matching transcript word"
        );
        text.replace_range(start..end, to);
        Ok(())
    }
}

/// Reuse the exact same validated word boundaries for playback and subtitles.
pub fn edited_words<'a, 'e>(
    text: &'a str,
    source: &Value,
    edits: impl IntoIterator<Item = &'e WordEdit>,
) -> Result<Vec<(&'a str, u64, u64)>> {
    let mut edits = edits.into_iter().peekable();
    if edits.peek().is_none() {
        return timed_words(text, source);
    }
    let original = {
        let raw = source["text"]
            .as_str()
            .context("Missing original transcript")?;
        let mut replay = raw.to_owned();
        for edit in edits {
            edit.apply(&mut replay, false)?;
        }
        ensure!(
            replay == text,
            "Text no longer matches its timings. Choose text or Markdown."
        );
        raw
    };
    let timings = timed_words(original, source)?;
    Ok(text
        .split_whitespace()
        .zip(timings)
        .map(|(token, (_, a, b))| (token, a, b))
        .collect())
}

/// Validate the same rows and corrections as the subtitle writer without building output.
pub fn supports_subtitles<'a, I: IntoIterator<Item = &'a WordEdit>>(
    rows: impl IntoIterator<Item = (Row<'a>, I)>,
) -> bool {
    let mut found = false;
    for (row, edits) in rows {
        if row.mine || row.text.trim().is_empty() {
            continue;
        }
        let Some(source) = row.source else { return false };
        if duration_ms(source).is_some_and(|ms| ms > 86_400_000)
            || edited_words(row.text, source, edits).is_err()
        {
            return false;
        }
        found = true;
    }
    found
}

pub fn render<'a>(rows: impl IntoIterator<Item = Row<'a>>, ext: &str) -> Result<String> {
    render_edited(rows.into_iter().map(|row| (row, std::iter::empty())), ext)
}

/// Keep timestamps only for verified one-to-one replacements. Never rewrite service JSON.
pub fn render_edited<'a, I: IntoIterator<Item = &'a WordEdit>>(
    rows: impl IntoIterator<Item = (Row<'a>, I)>,
    ext: &str,
) -> Result<String> {
    ensure!(
        matches!(ext, "txt" | "md" | "srt" | "vtt"),
        "Choose txt, md, srt or vtt"
    );
    let mut output = String::new();
    let mut count = 0;
    let mut origin = 0u64;
    let sep = if ext == "srt" { ',' } else { '.' };
    if ext == "vtt" {
        output.push_str("WEBVTT\n\n");
    }
    for (row, edits) in rows {
        if row.text.trim().is_empty() {
            continue;
        }
        match ext {
            "txt" => writeln!(output, "{}", row.text)?,
            "md" => writeln!(
                output,
                "**{}**\n\n{}\n",
                if row.mine { "You" } else { "3Yiddish" },
                row.text
            )?,
            _ if row.mine => continue,
            _ => {
                let source = row
                    .source
                    .context("Subtitles need word timestamps. Choose text or Markdown.")?;
                let mut last = 0;
                for (token, a, b) in edited_words(row.text, source, edits)? {
                    last = last.max(b);
                    count += 1;
                    let escaped = token
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;");
                    writeln!(
                        output,
                        "{count}\n{} --> {}\n{escaped}\n",
                        clock(origin + a, sep),
                        clock(origin + b, sep)
                    )?;
                }
                let duration = duration_ms(source).unwrap_or(0);
                ensure!(duration <= 86_400_000, "Invalid recording duration");
                origin += duration.max(last);
            }
        }
    }
    ensure!(
        !output.trim().is_empty() && (!matches!(ext, "srt" | "vtt") || count > 0),
        "No transcript to export"
    );
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corrections_preserve_only_verified_cue_positions() {
        let raw = serde_json::json!({"text":"א א", "segments":[{"words":[
            {"word":"א","start":0,"end":0.2},{"word":"א","start":0.4,"end":1}
        ]}]});
        let edits = [
            WordEdit {
                start: 0,
                old: "א".into(),
                new: "אַ".into(),
            },
            WordEdit {
                start: "אַ ".len(),
                old: "א".into(),
                new: "גוטן!".into(),
            },
        ];
        let render_text = |text: &str, ext: &str| {
            render_edited(
                [(
                    Row {
                        text,
                        source: Some(&raw),
                        mine: false,
                    },
                    &edits,
                )],
                ext,
            )
        };
        assert!(
            render_text("אַ גוטן!", "vtt")
                .unwrap()
                .contains("00:00:00.400 --> 00:00:01.000\nגוטן!")
        );
        assert!(
            render_text("אַ גוטן!", "srt")
                .unwrap()
                .contains("00:00:00,400 --> 00:00:01,000\nגוטן!")
        );
        assert!(render_text("אַ אַנדערש", "srt").is_err());
        assert!(render_text("אַ גוטן! extra", "vtt").is_err());
        let mut body = String::from("אַ גוטן!");
        for e in edits.iter().rev() {
            e.apply(&mut body, true).unwrap();
        }
        assert_eq!(body, raw["text"]);
        assert!(edits[0].apply(&mut "אב".to_owned(), false).is_err());
        let split = WordEdit {
            start: 0,
            old: "א".into(),
            new: "א ב".into(),
        };
        assert!(split.apply(&mut body, false).is_err());
    }

    #[test]
    fn direct_and_nested_json_lines_keep_silence_and_round_milliseconds() {
        let rows=parse(r#"{"text":"א גוטן!","words":[{"word":"א","start":0,"end":0.25},{"word":"גוטן","start":0.25,"end":1}],"audio_ms":2150}
{"text":"שלום","segments":[{"words":[{"word":"שלום","start":0.1009,"end":1}]}]}"#.as_bytes()).unwrap();
        let lines = || {
            rows.iter().map(|v| Row {
                text: v["text"].as_str().unwrap(),
                mine: false,
                source: Some(v),
            })
        };
        let srt = render(lines(), "srt").unwrap();
        assert!(srt.contains("00:00:00,250 --> 00:00:01,000\nגוטן!"));
        assert!(srt.contains("3\n00:00:02,251 --> 00:00:03,150\nשלום"));
        assert!(
            render(lines(), "vtt")
                .unwrap()
                .starts_with("WEBVTT\n\n1\n00:00:00.000")
        );
        assert!(
            render(
                [Row {
                    text: "Changed",
                    mine: false,
                    source: Some(&rows[0])
                }],
                "srt"
            )
            .is_err()
        );
        assert!(
            render(
                [Row {
                    text: "Plain",
                    mine: false,
                    source: None
                }],
                "vtt"
            )
            .is_err()
        );
    }
}
