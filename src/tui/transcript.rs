use super::{Click, Hit, KeyCode, KeyEvent, KeyModifiers, Screen, Value, editor::Editor, voice};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Word {
    pub timing: Option<(f32, f32)>,
    confidence: Option<f32>,
    original: Option<String>,
}
pub(super) type Tracks = BTreeMap<usize, Vec<Word>>;

fn key(s: &str) -> String {
    s.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

pub(super) fn parse(text: &str, result: &Value) -> Vec<Word> {
    let mut entries = result["words"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(
            result["segments"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|s| s["words"].as_array().into_iter().flatten()),
        )
        .peekable();
    text.split_whitespace()
        .map(|token| {
            let Some(raw) = entries.peek() else {
                return Word::default();
            };
            if !raw["word"].as_str().is_some_and(|w| key(w) == key(token)) {
                return Word::default();
            }
            let raw = entries.next().unwrap();
            let number = |name: &str| serde_json::from_value::<f32>(raw[name].clone()).ok();
            let timing = number("start")
                .zip(number("end"))
                .filter(|&(a, b)| a >= 0. && a < b && b < 86400.);
            let confidence = number("confidence")
                .or_else(|| number("probability"))
                .filter(|p| (0.0..=1.0).contains(p));
            Word {
                timing,
                confidence,
                original: None,
            }
        })
        .collect()
}

pub(super) struct Correction {
    pub message: usize,
    pub word: usize,
    pub editor: Editor,
    pub text: String,
}

impl Correction {
    // Keep the controls near the edited word even in a very wide terminal.
    pub fn controls(&self, frame: &mut ratatui::Frame, hits: &mut Vec<Hit>, area: Rect, y: u16) {
        let anchor = hits
            .iter()
            .find(|hit| hit.action == Click::Word(self.message, self.word))
            .map_or(area.x, |hit| hit.area.x);
        hits.clear();
        let mut x = anchor.min(area.right().saturating_sub(24)).max(area.x);
        for (label, code, style) in [
            (
                " Enter Save ",
                KeyCode::Enter,
                Style::default().fg(Color::Black).bg(super::THEME_ACCENT),
            ),
            (
                " Esc Cancel ",
                KeyCode::Esc,
                Style::default().fg(Color::Gray).bg(super::surface()),
            ),
        ] {
            let rect = Rect::new(x, y, super::sat_u16(label.len()), 1);
            frame.render_widget(ratatui::widgets::Paragraph::new(label).style(style), rect);
            hits.push(Hit {
                area: rect,
                action: Click::Key(code),
            });
            x = rect.right();
        }
    }
    pub fn paste(&mut self, value: &str) {
        let clean = super::clean(value);
        let text = clean.trim();
        if !text.is_empty() && !text.contains(char::is_whitespace) {
            self.editor.insert(&mut self.text, text);
        }
    }
}

pub(super) fn select(s: &mut Screen, i: usize, n: usize, edit: bool) {
    let Some((_, text)) = s.plain_log.get(i) else {
        return;
    };
    let Some(token) = text.split_whitespace().nth(n) else {
        return;
    };
    if super::recording(s) || super::live_active(s) || s.attachment.is_some() {
        return;
    }
    if !edit
        && let Some((a, _)) = s
            .tracks
            .get(&i)
            .and_then(|t| t.get(n))
            .and_then(|w| w.timing)
        && let Some(index) = i.checked_sub(1)
        && s.voices.contains_key(&index)
    {
        if crate::audio::SEEKS {
            voice::voice_start(s, index, a);
        } else {
            s.notice = "Seeking unavailable on this device".into();
        }
        return;
    }
    let mut edit = Correction {
        message: i,
        word: n,
        editor: Editor::default(),
        text: token.to_owned(),
    };
    edit.editor.key(
        &mut edit.text,
        KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL),
    );
    s.hover = None;
    s.focus = None;
    s.notice.clear();
    s.correction = Some(edit);
    s.edit_mode = false;
}

fn replace(s: &mut Screen, i: usize, n: usize, value: &str) -> Option<String> {
    let text = &mut s.plain_log.get_mut(i)?.1;
    let old = text.split_whitespace().nth(n)?;
    let start = old.as_ptr() as usize - text.as_ptr() as usize;
    let previous = old.to_string();
    let words = s
        .tracks
        .entry(i)
        .or_insert_with(|| vec![Word::default(); text.split_whitespace().count()]);
    let word = words.get_mut(n)?;
    word.original.get_or_insert_with(|| previous.clone());
    if word.original.as_deref() == Some(value) {
        word.original = None;
    }
    text.replace_range(start..start + previous.len(), value);
    Some(previous)
}

pub(super) fn handle(s: &mut Screen, k: KeyEvent) -> bool {
    if let Some(mut edit) = s.correction.take() {
        match k.code {
            KeyCode::Esc => {}
            KeyCode::Enter if edit.text.split_whitespace().count() == 1 => {
                if let Some(old) = replace(s, edit.message, edit.word, edit.text.trim())
                    && old != edit.text.trim()
                {
                    s.corrections.push((edit.message, edit.word, old));
                    s.notice = "Correction saved · Ctrl+Z to undo".into();
                }
            }
            KeyCode::Enter => {
                s.notice = "Enter one replacement word".into();
                s.correction = Some(edit);
            }
            KeyCode::Char(c)
                if c.is_whitespace()
                    || (c == 'j' && k.modifiers.contains(KeyModifiers::CONTROL)) =>
            {
                s.correction = Some(edit);
            }
            _ => {
                edit.editor.key(&mut edit.text, k);
                s.correction = Some(edit);
            }
        }
        return true;
    }
    match k.code {
        KeyCode::F(2) => {
            s.edit_mode = !s.edit_mode;
            s.notice = if s.edit_mode {
                "Choose a word to correct"
            } else {
                "Correction mode off"
            }
            .into();
        }
        KeyCode::Esc if s.edit_mode => s.edit_mode = false,
        KeyCode::Char('z')
            if k.modifiers.contains(KeyModifiers::CONTROL)
                && s.input.is_empty()
                && !s.corrections.is_empty() =>
        {
            if let Some((i, n, old)) = s.corrections.pop() {
                replace(s, i, n, &old);
                s.notice = "Correction undone".into();
            }
        }
        _ => return false,
    }
    true
}

pub(super) struct Layout {
    pub lines: Vec<Line<'static>>,
    cells: Vec<Vec<(u16, u16, usize)>>,
}
impl Layout {
    pub fn new(s: &Screen, i: usize, text: &str, width: usize) -> Self {
        let editing = s.correction.as_ref().filter(|edit| edit.message == i);
        let mut staged;
        let mut selection = 0..0;
        let text = if let Some(edit) = editing
            && let Some(old) = text.split_whitespace().nth(edit.word)
        {
            let start = old.as_ptr() as usize - text.as_ptr() as usize;
            staged = text.to_owned();
            edit.editor.width.set(width);
            let range = edit.editor.selection(&edit.text);
            selection = start + range.start..start + range.end;
            staged.replace_range(start..start + old.len(), &edit.text);
            if range.is_empty() {
                staged.insert(selection.start, '▏');
            }
            staged.as_str()
        } else {
            text
        };
        let track = s.tracks.get(&i);
        let mine = s.plain_log.get(i).is_some_and(|m| m.0);
        let accent = if mine {
            Color::Black
        } else {
            super::THEME_ACCENT
        };
        let at = s
            .voice_play
            .as_ref()
            .filter(|p| p.index.checked_add(1) == Some(i))
            .map(|p| p.position());
        let mut lines = Vec::new();
        let mut cells = Vec::new();
        let mut n = 0;
        let mut para_start = 0;
        for para in text.split('\n') {
            let mut previous = 0;
            let mut token = None;
            for line in textwrap::wrap(
                para,
                textwrap::Options::new(width).word_splitter(textwrap::WordSplitter::NoHyphenation),
            ) {
                let mut spans = Vec::new();
                let mut row = Vec::new();
                let mut x = 0;
                let start = previous + para[previous..].find(line.as_ref()).unwrap_or(0);
                if start > previous {
                    token = None;
                }
                previous = (start + line.len()).min(para.len());
                let mut ids = BTreeMap::new();
                for (byte, c) in line.char_indices() {
                    if c.is_whitespace() {
                        token = None;
                    } else {
                        let index = *token.get_or_insert_with(|| {
                            let id = n;
                            n += 1;
                            id
                        });
                        ids.insert(byte, index);
                    }
                }
                for run in super::editor::rows(&line, usize::MAX) {
                    for (byte, g) in run.glyphs {
                        let mut style = Style::default();
                        let w = super::sat_u16(g.width());
                        if let Some(&id) = ids.get(&byte) {
                            if let Some(word) = track.and_then(|t| t.get(id)) {
                                if word.original.is_some() {
                                    style = style
                                        .fg(accent)
                                        .add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
                                } else if word.confidence.is_some_and(|v| v < 0.7) {
                                    style = style.add_modifier(Modifier::UNDERLINED);
                                }
                                if let Some((a, b)) = word.timing
                                    && at.is_some_and(|t| t >= a && t < b)
                                {
                                    style = style.bg(accent).fg(if mine {
                                        super::THEME_ACCENT
                                    } else {
                                        Color::Black
                                    });
                                }
                            }
                            if editing.is_some_and(|edit| edit.word == id) {
                                let selected = selection.contains(&(para_start + start + byte));
                                style = Style::default().fg(accent).add_modifier(if selected {
                                    Modifier::REVERSED
                                } else {
                                    Modifier::UNDERLINED
                                });
                            }
                            match row.last_mut() {
                                Some((_, end, prev)) if *prev == id => *end = x + w,
                                _ => row.push((x, x + w, id)),
                            }
                        }
                        spans.push(Span::styled(g.to_owned(), style));
                        x += w;
                    }
                }
                cells.push(row);
                lines.push(Line::from(spans));
            }
            para_start += para.len() + 1;
        }
        Self { lines, cells }
    }
    pub fn hits(&self, hits: &mut Vec<Hit>, i: usize, rect: Rect, top: u16, first: usize, h: u16) {
        for (r, row) in self
            .cells
            .iter()
            .enumerate()
            .skip(first)
            .take(usize::from(h))
        {
            let left = rect
                .right()
                .saturating_sub(2 + super::sat_u16(self.lines[r].width()));
            for &(a, b, id) in row {
                hits.push(Hit {
                    action: Click::Word(i, id),
                    area: Rect::new(left + a, top + super::sat_u16(r - first), b - a, 1),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::{Voice, draw_plain, hit_at};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;
    #[test]
    fn rtl_hit_seeks_highlights_and_corrects() {
        let mut s = Screen::default();
        let text = "א גוטן טאג";
        s.plain_log = vec![(true, String::new()), (false, text.into())];
        s.voices.insert(
            0,
            Voice {
                path: Default::default(),
                seconds: 10.,
                peaks: vec![],
            },
        );
        s.tracks.insert(1,parse(text,&json!({"words":[{"word":"א","start":0,"end":1},{"word":"גוטן","start":1,"end":2,"confidence":0.2},{"word":"טאג","start":2,"end":4}]})));
        let mut term = Terminal::new(TestBackend::new(60, 24)).unwrap();
        let mut hits = vec![];
        term.draw(|f| hits = draw_plain(f, &s)).unwrap();
        let area = hits
            .iter()
            .find(|h| h.action == Click::Word(1, 1))
            .unwrap()
            .area;
        assert_eq!(hit_at(&hits, area.x, area.y), Some(Click::Word(1, 1)));
        let cell = &term.backend().buffer()[(area.x, area.y)];
        assert_eq!(cell.symbol(), "ן");
        assert!(cell.modifier.contains(Modifier::UNDERLINED));
        select(&mut s, 1, 1, false);
        assert_eq!(s.voice_play.as_ref().unwrap().offset, 1.);
        term.draw(|f| {
            draw_plain(f, &s);
        })
        .unwrap();
        assert_eq!(
            term.backend().buffer()[(area.x, area.y)].bg,
            crate::tui::THEME_ACCENT
        );
        select(&mut s, 1, 1, true);
        for c in "שיינעם".chars() {
            handle(&mut s, KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        handle(&mut s, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(s.plain_log[1].1, "א שיינעם טאג");
        assert!(s.tracks[&1][1].original.is_some());
        handle(
            &mut s,
            KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL),
        );
        assert_eq!(s.plain_log[1].1, text);
        assert!(s.tracks[&1][1].original.is_none());
    }
    #[test]
    fn wrapped_tokens_keep_indices_and_missing_metadata_stays_unknown() {
        let s = Screen::default();
        let layout = Layout::new(&s, 0, "abcdefghi abc", 4);
        assert_eq!(
            layout.cells.iter().map(|r| r[0].2).collect::<Vec<_>>(),
            [0, 0, 0, 1]
        );
        assert!(
            parse("abc", &json!({"words":[{"word":"xyz","start":1,"end":2}]}))[0]
                .timing
                .is_none()
        );
    }
}
