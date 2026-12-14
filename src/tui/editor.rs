use super::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use std::ops::Range;
use unicode_bidi::BidiInfo;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub(super) struct Editor {
    cursor: Option<usize>,
    anchor: Option<usize>,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    pub width: std::cell::Cell<usize>,
}

pub(super) struct Row<'a> {
    pub(super) glyphs: Vec<(usize, &'a str)>,
    // Logical byte boundary and visual insertion column in graphemes.
    stops: Vec<(usize, usize)>,
    rtl: bool,
}

pub(super) fn rows(text: &str, width: usize) -> Vec<Row<'_>> {
    let mut result = Vec::new();
    let mut base = 0;
    for para in text.split('\n') {
        let bidi = BidiInfo::new(para, None);
        let rtl = bidi.paragraphs.first().is_some_and(|p| p.level.is_rtl());
        let mut iter = para.grapheme_indices(true).peekable();
        loop {
            let mut run = Vec::new();
            let mut used = 0;
            while let Some(&(i, g)) = iter.peek() {
                if used + g.width() > width && !run.is_empty() {
                    break;
                }
                used += g.width();
                run.push((i, g));
                iter.next();
            }
            let levels: Vec<_> = run.iter().map(|(i, _)| bidi.levels[*i]).collect();
            let order = BidiInfo::reorder_visual(&levels);
            let mut stops = Vec::new();
            let mut glyphs = Vec::new();
            for (col, &idx) in order.iter().enumerate() {
                let (i, g) = run[idx];
                let reverse = levels[idx].is_rtl();
                stops.push((base + i, col + usize::from(reverse)));
                glyphs.push((base + i, g));
                if idx + 1 == run.len() && iter.peek().is_none() {
                    stops.push((base + i + g.len(), col + usize::from(!reverse)));
                }
            }
            if run.is_empty() {
                stops.push((base, 0));
            }
            stops.sort_by_key(|s| s.1);
            result.push(Row { glyphs, stops, rtl });
            if iter.peek().is_none() {
                break;
            }
        }
        base += para.len() + 1;
    }
    result
}

impl Editor {
    fn pos(&self, text: &str) -> usize {
        self.cursor.unwrap_or(text.len()).min(text.len())
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn selection(&self, text: &str) -> Range<usize> {
        let p = self.pos(text);
        let a = self.anchor.unwrap_or(p);
        a.min(p)..a.max(p)
    }
    pub fn insert(&mut self, text: &mut String, value: &str) {
        let range = self.selection(text);
        let room =
            16000usize.saturating_sub(text.chars().count() - text[range.clone()].chars().count());
        let value: String = value.chars().take(room).collect();
        if range.is_empty() && value.is_empty() {
            return;
        }
        if self.undo.len() >= 100 {
            self.undo.remove(0);
        }
        self.undo.push((text.clone(), self.pos(text)));
        self.redo.clear();
        let pos = range.start + value.len();
        text.replace_range(range, &value);
        self.cursor = Some(
            text.grapheme_indices(true)
                .map(|(i, _)| i)
                .find(|&i| i >= pos)
                .unwrap_or(text.len()),
        );
        self.anchor = None;
    }
    pub fn key(&mut self, text: &mut String, key: KeyEvent) -> bool {
        use KeyCode::*;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let pos = self.pos(text);
        match key.code {
            Char('a') if ctrl => {
                self.anchor = Some(0);
                self.cursor = Some(text.len());
            }
            Char('z' | 'y') if ctrl => {
                let (from, to) = if shift || key.code == Char('y') {
                    (&mut self.redo, &mut self.undo)
                } else {
                    (&mut self.undo, &mut self.redo)
                };
                if let Some((old, p)) = from.pop() {
                    to.push((std::mem::replace(text, old), pos));
                    self.cursor = Some(p);
                    self.anchor = None;
                }
            }
            Esc if self.anchor.is_some() => self.anchor = None,
            Enter if shift || key.modifiers.contains(KeyModifiers::ALT) => self.insert(text, "\n"),
            Char('j') if ctrl => self.insert(text, "\n"),
            Backspace | Delete => {
                if self.selection(text).is_empty() {
                    self.anchor = if key.code == Backspace {
                        text[..pos]
                            .grapheme_indices(true)
                            .next_back()
                            .map(|(i, _)| i)
                    } else {
                        text[pos..].graphemes(true).next().map(|g| pos + g.len())
                    };
                }
                self.insert(text, "");
            }
            Left | Right | Up | Down | Home | End => {
                let layout = rows(text, self.width.get().max(1));
                let Some((r, c)) = layout
                    .iter()
                    .enumerate()
                    .find_map(|(r, row)| row.stops.iter().position(|s| s.0 == pos).map(|c| (r, c)))
                else {
                    return false;
                };
                let row = &layout[r];
                let target = match key.code {
                    Home if ctrl => 0,
                    End if ctrl => text.len(),
                    Home | End => {
                        if (key.code == Home) ^ row.rtl {
                            row.stops[0].0
                        } else {
                            row.stops.last().unwrap().0
                        }
                    }
                    Up | Down => {
                        let next = if key.code == Up {
                            r.saturating_sub(1)
                        } else {
                            (r + 1).min(layout.len() - 1)
                        };
                        layout[next]
                            .stops
                            .iter()
                            .min_by_key(|s| s.1.abs_diff(row.stops[c].1))
                            .unwrap()
                            .0
                    }
                    Left if c > 0 => row.stops[c - 1].0,
                    Right if c + 1 < row.stops.len() => row.stops[c + 1].0,
                    _ => {
                        let forward = (key.code == Right) ^ row.rtl;
                        let next = if forward {
                            layout.get(r + 1)
                        } else {
                            r.checked_sub(1).map(|i| &layout[i])
                        };
                        next.map_or(pos, |line| {
                            if forward ^ line.rtl {
                                line.stops[0].0
                            } else {
                                line.stops.last().unwrap().0
                            }
                        })
                    }
                };
                self.anchor = shift.then_some(self.anchor.unwrap_or(pos));
                self.cursor = Some(target);
            }
            Char(c) if !ctrl && !c.is_control() => self.insert(text, &c.to_string()),
            _ => return false,
        }
        true
    }
    pub fn lines(&self, text: &str, width: usize, height: usize) -> Vec<Line<'static>> {
        self.width.set(width.max(1));
        let layout = rows(text, width.max(1));
        let pos = self.pos(text);
        let sel = self.selection(text);
        let active = layout
            .iter()
            .position(|row| row.stops.iter().any(|s| s.0 == pos))
            .unwrap_or(0);
        let start = (active + 1).saturating_sub(height);
        layout
            .into_iter()
            .skip(start)
            .take(height)
            .map(|row| {
                let caret = row.stops.iter().find(|s| s.0 == pos).map(|s| s.1);
                let mut spans = Vec::new();
                for (col, (i, g)) in row.glyphs.iter().enumerate() {
                    if caret == Some(col) {
                        spans.push(Span::raw("▏"));
                    }
                    let style = if sel.contains(i) {
                        Style::default().add_modifier(Modifier::REVERSED)
                    } else {
                        Style::default()
                    };
                    spans.push(Span::styled(g.to_string(), style));
                }
                if caret == Some(row.glyphs.len()) {
                    spans.push(Span::raw("▏"));
                }
                let line = Line::from(spans);
                if row.rtl { line.right_aligned() } else { line }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_rtl_graphemes_and_restore() {
        let mut e = Editor::default();
        let mut t = "אַב".to_string();
        assert_eq!(e.lines(&t, 20, 3)[0].to_string(), "▏באַ");
        let mut press = |code, mods| e.key(&mut t, KeyEvent::new(code, mods));
        press(KeyCode::Right, KeyModifiers::NONE);
        press(KeyCode::Right, KeyModifiers::SHIFT);
        press(KeyCode::Char('x'), KeyModifiers::NONE);
        assert_eq!(t, "xב");
        e.key(
            &mut t,
            KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL),
        );
        assert_eq!(t, "אַב");
        e.key(
            &mut t,
            KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL),
        );
        assert_eq!(t, "xב");
    }
    #[test]
    fn mixed_script_wrap_preserves_every_boundary() {
        let t = "hello ייִדיש 123\n\nאבג";
        for width in 1..20 {
            let mut stops: Vec<_> = rows(t, width)
                .iter()
                .flat_map(|r| r.stops.iter().map(|s| s.0))
                .collect();
            stops.sort();
            let mut expected: Vec<_> = t.grapheme_indices(true).map(|(i, _)| i).collect();
            expected.push(t.len());
            assert_eq!(stops, expected);
        }
    }
}
