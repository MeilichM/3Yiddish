//! The review protocol and span rules shared by the service and Slint.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Why a span of the draft is marked.
pub const REASONS: [&str; 9] = [
    "wrong",
    "weird",
    "fluency",
    "accent",
    "loshn-koydesh",
    "name",
    "english",
    "dropped",
    "custom",
];
pub(super) const MAX_TEXT: usize = 4000;
const MAX_MARKS: usize = 200;

/// One marked span of the draft. `start..end` are word numbers in the draft (see `words`),
/// `end` not included; `start == end` marks a place between two words, where the model
/// dropped something.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    pub start: usize,
    pub end: usize,
    /// The draft's words in the span (filled in here, not trusted from the page).
    #[serde(default)]
    pub heard: String,
    /// What it should be: text replaces the span, an empty text means nothing was said
    /// there, and none means no correction was given (the span stays as heard).
    pub right: Option<String>,
    pub reason: String,
    /// The speaker's own words for a custom reason.
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Take {
    pub n: u32,
    /// The recording, relative to the free-bench folder: `audio/NNN.wav`, 16 kHz mono.
    pub audio: String,
    pub seconds: f32,
    pub created: String,
    pub updated: String,
    /// What our model wrote; never changed afterwards.
    pub draft: String,
    /// Which model wrote it and on what: `{"name": ..., "engine": "gpu" | "cpu" | ...}`.
    pub draft_model: Value,
    /// The exact text the speaker considers right: the draft with his marks applied, or what
    /// he typed out.
    #[serde(rename = "final")]
    pub final_text: String,
    /// `final` was typed out by hand instead of derived from the marks.
    #[serde(default)]
    pub typed: bool,
    /// `pending` (not reviewed yet), `correct` (no marks), `fixed`, or `tossed`.
    pub status: String,
    pub marks: Vec<Mark>,
    /// Always true: an exam recording, never training data.
    pub held_out: bool,
    /// Where this take was sent (a contributor's Send), once it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<String>,
}

impl Take {
    /// Use the actual review, since two edits can share the same second.
    pub fn revision(&self) -> String {
        let data = serde_json::to_vec(&(
            self.n,
            &self.created,
            &self.updated,
            &self.draft,
            &self.final_text,
            self.typed,
            &self.status,
            &self.marks,
            &self.sent,
        ))
        .expect("review fields are plain JSON");
        use sha2::{Digest, Sha256};
        use std::fmt::Write;
        let mut tag = String::from("\"");
        for byte in Sha256::digest(&data) {
            write!(tag, "{byte:02x}").unwrap();
        }
        tag.push('"');
        tag
    }
}

/// What the speaker decided about a take.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    #[serde(default)]
    pub marks: Vec<Mark>,
    /// The whole text typed out by hand, when the marks were not enough.
    #[serde(default)]
    pub typed: Option<String>,
    /// A bad take: kept, but not counted.
    #[serde(default)]
    pub toss: bool,
}

/// The draft's words, the one way a transcript is split everywhere (the page gets this list
/// instead of splitting by itself).
pub fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// Check the marks against the draft and put them in order. Spans may touch but not overlap,
/// and one place between two words holds one insertion.
pub fn check(draft: &str, mut marks: Vec<Mark>) -> Result<Vec<Mark>> {
    let words = words(draft);
    ensure!(marks.len() <= MAX_MARKS, "Too many marks");
    marks.sort_by_key(|m| (m.start, m.end));
    let mut last: Option<(usize, usize)> = None;
    for mark in &mut marks {
        ensure!(
            mark.start <= mark.end && mark.end <= words.len(),
            "A mark is outside the text"
        );
        ensure!(
            REASONS.contains(&mark.reason.as_str()),
            "Unknown reason for a mark"
        );
        if let Some((start, end)) = last {
            ensure!(
                mark.start >= end && (mark.start, mark.end) != (start, end),
                "Two marks overlap"
            );
        }
        last = Some((mark.start, mark.end));
        mark.heard = words[mark.start..mark.end].join(" ");
        mark.note = mark.note.trim().to_owned();
        mark.right = mark
            .right
            .take()
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "));
        ensure!(
            mark.note.chars().count() <= 300
                && mark
                    .right
                    .as_ref()
                    .is_none_or(|t| t.chars().count() <= MAX_TEXT),
            "A correction is too long"
        );
        if mark.start == mark.end {
            ensure!(
                mark.right.as_ref().is_some_and(|t| !t.is_empty()),
                "A missing word needs its text"
            );
        }
    }
    Ok(marks)
}

/// The draft with the (checked) marks applied.
pub fn apply(draft: &str, marks: &[Mark]) -> String {
    let words = words(draft);
    let mut out: Vec<&str> = Vec::new();
    let mut at = 0;
    for mark in marks {
        out.extend(&words[at..mark.start]);
        match &mark.right {
            Some(right) => out.extend(right.split_whitespace()),
            None => out.extend(&words[mark.start..mark.end]),
        }
        at = mark.end;
    }
    out.extend(&words[at..]);
    out.join(" ")
}
