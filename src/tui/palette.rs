use super::{
    Click, Hit, KeyCode, KeyEvent, KeyModifiers, Screen, THEME_ACCENT,
    sessions::{self, Store},
    visual,
};
use anyhow::Result;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, Clear, Paragraph},
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone)]
enum Action {
    Button(Click),
    Hub(super::hub::Action),
    New,
    Open(String),
    Rename,
    Folder,
    Search,
    Export(&'static str),
    Edit,
    Latest,
    Rain,
    Playback(KeyCode),
}
#[derive(Default)]
enum Page {
    #[default]
    Commands,
    Search,
    Rename,
    Folder,
}
#[derive(Default)]
pub(super) struct Palette {
    page: Page,
    query: String,
    selected: usize,
    first: usize,
    rows: usize,
    filtered: Vec<usize>,
    entries: Vec<(String, String, Action)>,
}

impl Palette {
    pub fn commands(s: &Screen, hits: &[Hit]) -> Self {
        let mut menu = Self::default();
        let mut add =
            |label: &str, action: Action| menu.entries.push((label.into(), String::new(), action));
        if s.hub.enabled {
            for (name, action) in super::hub::commands(s) {
                add(name, Action::Hub(action));
            }
        }
        add("Search sessions and transcripts   Ctrl+F", Action::Search);
        add(
            if s.rain_off {
                "Resume Yiddish rain"
            } else {
                "Turn off Yiddish rain"
            },
            Action::Rain,
        );
        add("New session", Action::New);
        add("Rename session", Action::Rename);
        add("Organize session in folder", Action::Folder);
        for (button, label) in [
            (Click::Attach, "Transcribe audio file   Ctrl+O"),
            (Click::Play(super::PlayClick::Toggle), "Open Playground"),
            (Click::Play(super::PlayClick::ShareOpen), "Sharing settings"),
            (Click::Key(KeyCode::Char('r')), "Refresh   Ctrl+R"),
            (Click::Key(KeyCode::Enter), "Send   Enter"),
            (Click::Record, "Record audio   F10"),
            (Click::Live, "Live Captions   F11"),
            (Click::Mode, "Switch chat / transcription"),
            (Click::Pair, "Pair phone"),
            (Click::Compute, "Switch CPU / GPU"),
            (Click::SwitchModel, "Switch model"),
            (Click::UpdateModel, "Download model"),
            (Click::UpdateApp, "Update app"),
            (Click::GetFont, "Install font"),
            (Click::RemoveAttachment, "Remove attachment"),
        ] {
            if hits.iter().any(|h| h.action == button) || super::hosted_shortcut(s, button) {
                add(label, Action::Button(button));
            }
        }
        if hits.iter().any(|h| h.action == Click::Live) {
            add(
                "Live Reader   F9",
                Action::Button(Click::Key(KeyCode::F(9))),
            );
        }
        if let Some((&i, _)) = s.tracks.last_key_value() {
            add(
                "Copy last transcript   Ctrl+Y",
                Action::Button(Click::CopyAt(i)),
            );
        }
        if let Some(i) = s.plain_log.iter().rposition(|(_, t)| !t.is_empty()) {
            add("Copy last message", Action::Button(Click::CopyAt(i)));
        }
        if let Some(i) = (0..s.plain_log.len())
            .rev()
            .find(|i| s.voices.contains_key(i))
        {
            add(
                "Replay / pause latest recording",
                Action::Button(Click::VoiceToggle(i)),
            );
        }
        if s.voice_play.is_some() {
            for (k, label) in [
                (KeyCode::Left, "Back 5 seconds   Alt+←"),
                (KeyCode::Right, "Forward 5 seconds   Alt+→"),
                (KeyCode::Char('s'), "Playback speed   Alt+S"),
                (KeyCode::Char('b'), "Loop start / end / clear   Alt+B"),
            ] {
                add(label, Action::Playback(k));
            }
        }
        add("Correct transcript word   F2", Action::Edit);
        add("Jump to latest   Ctrl+End", Action::Latest);
        for ext in ["txt", "md", "srt", "vtt"] {
            add(
                &format!("Export transcript · {}", ext.to_uppercase()),
                Action::Export(ext),
            );
        }
        menu
    }
    pub fn search(s: &Screen, store: &mut Store) -> Result<Self> {
        store.save(s)?;
        let mut menu = Self {
            page: Page::Search,
            ..Default::default()
        };
        for item in store.list()? {
            let body = item
                .plain_log
                .iter()
                .chain(&item.other_log)
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            menu.entries
                .push((item.session.label(), body, Action::Open(item.session.id)));
        }
        Ok(menu)
    }
    // Session bodies can be large. Refilter only when the query changes.
    fn filter(&mut self) {
        self.selected = 0;
        self.first = 0;
        self.filtered.clear();
        let query = self.query.to_lowercase();
        if !query.is_empty() {
            self.filtered
                .extend(
                    self.entries
                        .iter()
                        .enumerate()
                        .filter_map(|(n, (title, body, _))| {
                            (title.to_lowercase().contains(&query)
                                || body.to_lowercase().contains(&query))
                            .then_some(n)
                        }),
                );
        }
    }
    fn count(&self) -> usize {
        if self.query.is_empty() {
            self.entries.len()
        } else {
            self.filtered.len()
        }
    }
    fn entry(&self, index: usize) -> Option<&(String, String, Action)> {
        self.entries.get(if self.query.is_empty() {
            index
        } else {
            *self.filtered.get(index)?
        })
    }
    pub fn paste(&mut self, text: &str) {
        self.query.extend(
            text.chars()
                .filter(|c| !c.is_control())
                .take(120usize.saturating_sub(self.query.chars().count())),
        );
        self.filter();
    }
    fn layout(&mut self, area: Rect, count: usize) -> Option<Rect> {
        if area.width < 15 || area.height < 7 {
            return None;
        }
        let narrow = area.width < 40;
        let w = if narrow {
            area.width - 2
        } else {
            (area.width - 4).min(68)
        };
        let h = if matches!(self.page, Page::Commands | Page::Search) {
            (area.height - u16::from(!narrow)).min(17)
        } else {
            5
        };
        let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
        self.rows = usize::from(h - 5);
        self.first = self
            .first
            .min(count.saturating_sub(self.rows))
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(self.rows.max(1)));
        Some(rect)
    }
    pub fn mouse(&mut self, m: crossterm::event::MouseEvent, area: Rect) -> Option<KeyCode> {
        use crossterm::event::{MouseButton, MouseEventKind::*};
        let count = self.count();
        let rect = self.layout(area, count)?;
        let click = m.kind == Down(MouseButton::Left);
        let inside = rect.contains((m.column, m.row).into());
        let offset = m.row.checked_sub(rect.y + 4).map(usize::from).filter(|&n| {
            inside && n < self.rows && m.column > rect.x && m.column < rect.right() - 1
        });
        match m.kind {
            ScrollUp | ScrollDown if self.rows > 0 && count > 0 => {
                let down = m.kind == ScrollDown;
                let old = self.first;
                self.first = if down {
                    (old + 1).min(count.saturating_sub(self.rows))
                } else {
                    old.saturating_sub(1)
                };
                if old != self.first {
                    self.selected = self.first + offset.unwrap_or(self.selected - old);
                } else if down {
                    self.selected = (self.selected + 1).min(count - 1);
                } else {
                    self.selected = self.selected.saturating_sub(1);
                }
            }
            Down(MouseButton::Left) if !inside => return Some(KeyCode::Esc),
            Moved | Down(MouseButton::Left) => {
                let index = self.first + offset?;
                if index < count {
                    self.selected = index;
                    return click.then_some(KeyCode::Enter);
                }
            }
            _ => {}
        }
        None
    }
    pub fn draw(&mut self, frame: &mut Frame) {
        let count = self.count();
        let Some(rect) = self.layout(frame.area(), count) else {
            return;
        };
        if rect.y < 5 || frame.area().width < 40 {
            frame.render_widget(Clear, frame.area());
        }
        let (first, rows) = (self.first, self.rows);
        let (title, placeholder) = match self.page {
            Page::Commands => ("Commands", "Find a command"),
            Page::Search => ("Sessions", "Search all transcripts"),
            Page::Rename => ("Rename session", "Session name"),
            Page::Folder => ("Session folder", "Empty to ungroup"),
        };

        let base = Style::default().bg(super::surface());
        let accent = base.fg(THEME_ACCENT);
        let muted = base.add_modifier(Modifier::DIM);
        frame.render_widget(Clear, rect);
        frame.render_widget(
            Block::bordered()
                .border_type(ratatui::widgets::BorderType::Rounded)
                .style(base)
                .border_style(accent),
            rect,
        );
        let row = |dy, pad| Rect::new(rect.x + pad, rect.y + dy, rect.width - 2 * pad, 1);
        let header = row(1, 2);
        frame.render_widget(
            Paragraph::new(title).style(accent.add_modifier(Modifier::BOLD)),
            header,
        );
        if header.width > 22 && count > 0 {
            frame.render_widget(
                Paragraph::new(format!("{:02} / {:02}", self.selected + 1, count))
                    .right_aligned()
                    .style(muted),
                header,
            );
        }
        let field = row(2, 2);
        let query = visual(&self.query, usize::from(field.width - 3));
        let (text, style) = if self.query.is_empty() {
            (format!("› {placeholder}"), muted)
        } else {
            (
                format!("› {}▏", query.lines().last().unwrap_or_default()),
                base,
            )
        };
        frame.render_widget(Paragraph::new(text).style(style), field);
        if rows == 0 {
            return;
        }
        frame.render_widget(
            Paragraph::new("─".repeat(usize::from(rect.width - 2))).style(muted),
            row(3, 1),
        );
        if count > rows {
            let thumb = (rows * rows / count).max(1);
            let top = first * (rows - thumb) / (count - rows);
            for n in 0..rows {
                let (symbol, style) = if (top..top + thumb).contains(&n) {
                    ("┃", accent)
                } else {
                    ("│", muted)
                };
                frame.render_widget(
                    Paragraph::new(symbol).style(style),
                    Rect::new(rect.right() - 1, rect.y + 4 + super::sat_u16(n), 1, 1),
                );
            }
        }
        if count == 0 {
            frame.render_widget(Paragraph::new("No matches").style(muted), row(4, 2));
        }
        for i in first..count.min(first + rows) {
            let Some((label, _, _)) = self.entry(i) else {
                break;
            };
            let selected = i == self.selected;
            let style = if selected {
                accent.add_modifier(Modifier::REVERSED | Modifier::BOLD)
            } else {
                base
            };
            let r = row(4 + super::sat_u16(i - first), 1);
            frame.render_widget(Block::default().style(style), r);
            let (name, key) = if matches!(self.page, Page::Commands) {
                label.split_once("   ").unwrap_or((label, ""))
            } else {
                (label.as_str(), "")
            };
            let key_width = if r.width > 35 && !key.is_empty() {
                super::sat_u16(key.len() + 2)
            } else {
                0
            };
            let w = r.width - 2 - key_width;
            let name = if matches!(self.page, Page::Commands) && r.width < 36 {
                match name {
                    "Search sessions and transcripts" => "Search sessions",
                    "Organize session in folder" => "Move to folder",
                    "Transcribe audio file" => "Attach audio",
                    "Switch chat / transcription" => "Switch mode",
                    "Turn off Yiddish rain" => "Pause rain",
                    "Resume Yiddish rain" => "Resume rain",
                    _ => name,
                }
            } else {
                name
            };
            let name = visual(name, usize::from(w));
            frame.render_widget(
                Paragraph::new(name.lines().next().unwrap_or_default()).style(style),
                Rect::new(r.x + 1, r.y, w, 1),
            );
            if key_width > 0 {
                frame.render_widget(
                    Paragraph::new(key)
                        .right_aligned()
                        .style(if selected { style } else { muted }),
                    Rect::new(r.right() - key_width - 1, r.y, key_width, 1),
                );
            }
        }
    }
    pub fn key(mut self, k: KeyEvent, s: &mut Screen, store: &mut Store) -> Result<Option<Click>> {
        use KeyCode::*;
        match k.code {
            Esc => return Ok(None),
            Home => self.selected = 0,
            End => self.selected = self.count().saturating_sub(1),
            PageUp => self.selected = self.selected.saturating_sub(self.rows),
            PageDown => {
                self.selected = (self.selected + self.rows).min(self.count().saturating_sub(1))
            }
            Up | BackTab => self.selected = self.selected.saturating_sub(1),
            Down | Tab => self.selected = (self.selected + 1).min(self.count().saturating_sub(1)),
            Backspace => {
                if let Some((i, _)) = self.query.grapheme_indices(true).next_back() {
                    self.query.truncate(i);
                }
                self.filter();
            }
            Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => self.paste(&c.to_string()),
            Enter => {
                match self.page {
                    Page::Rename | Page::Folder => {
                        if matches!(self.page, Page::Rename) {
                            if !self.query.trim().is_empty() {
                                s.session.title = self.query.trim().into();
                            }
                        } else {
                            s.session.folder = self.query.trim().into();
                        }
                        store.save(s)?;
                        return Ok(None);
                    }
                    _ => {}
                }
                if let Some((_, _, action)) = self.entry(self.selected) {
                    match action.clone() {
                        Action::Hub(a) => super::hub::choose(s, a),
                        Action::Button(c) => return Ok(Some(c)),
                        Action::Search => s.palette = Some(Self::search(s, store)?),
                        Action::Rename => {
                            s.palette = Some(Self {
                                page: Page::Rename,
                                ..Default::default()
                            })
                        }
                        Action::Folder => {
                            s.palette = Some(Self {
                                page: Page::Folder,
                                ..Default::default()
                            })
                        }
                        Action::New => store.open(s, None)?,
                        Action::Open(id) => {
                            store.open(s, Some(&id))?;
                            let query = self.query.to_lowercase();
                            let find = |log: &[(bool, String)]| {
                                log.iter()
                                    .rposition(|(_, t)| t.to_lowercase().contains(&query))
                            };
                            if !query.is_empty() {
                                if find(&s.plain_log).is_none() && find(&s.other_log).is_some() {
                                    super::switch_mode(s);
                                }
                                s.history.target = find(&s.plain_log);
                            }
                        }
                        Action::Export(ext) => {
                            s.notice =
                                format!("Saved {}", sessions::export(s, ext, None)?.display())
                        }
                        Action::Latest => s.history.offset = 0,
                        Action::Rain => s.rain_off = !s.rain_off,
                        Action::Edit => {
                            s.edit_mode = true;
                            s.notice = "Click a word to correct it".into();
                        }
                        Action::Playback(code) => {
                            super::voice::shortcut(s, KeyEvent::new(code, KeyModifiers::ALT));
                        }
                    }
                    return Ok(None);
                }
            }
            _ => {}
        }
        s.palette = Some(self);
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_rows_follow_mouse_and_close_outside() {
        use crossterm::event::{MouseButton, MouseEvent, MouseEventKind::*};
        use ratatui::{Terminal, backend::TestBackend};
        for (w, h) in [(24, 10), (96, 28)] {
            let mut menu = Palette::commands(&Screen::default(), &[]);
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            let area = Rect::new(0, 0, w, h);
            let panel = menu.layout(area, menu.entries.len()).unwrap();
            let mouse = |kind, column, row| MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            };
            let click = Down(MouseButton::Left);
            assert_eq!(
                menu.mouse(mouse(Moved, panel.x + 3, panel.y + 5), area),
                None
            );
            assert_eq!(menu.selected, 1);
            term.draw(|f| menu.draw(f)).unwrap();
            let text = super::super::tests::rendered_text(&term);
            assert!(text.contains("Commands") && !text.contains("↑↓"));
            if w > 70 {
                assert!(text.contains("Ctrl+F"));
            }
            assert_eq!(
                menu.mouse(mouse(click, panel.x + 3, panel.y + 5), area),
                Some(KeyCode::Enter)
            );
            assert_eq!(
                menu.mouse(mouse(ScrollDown, panel.x + 3, panel.y + 5), area),
                None
            );
            if menu.entries.len() > menu.rows {
                assert_eq!((menu.first, menu.selected), (1, 2));
                term.draw(|f| menu.draw(f)).unwrap();
                assert!(!super::super::tests::rendered_text(&term).contains("Search sessions"));
                assert_eq!(
                    menu.mouse(mouse(click, panel.x + 3, panel.y + 5), area),
                    Some(KeyCode::Enter)
                );
                assert_eq!(menu.selected, 2);
                menu.mouse(mouse(ScrollUp, 0, 0), area);
                assert_eq!((menu.first, menu.selected), (0, 1));
                for _ in 0..menu.count() + 2 {
                    menu.mouse(mouse(ScrollDown, 0, 0), area);
                }
                assert_eq!(menu.first + menu.rows, menu.count());
                assert_eq!(menu.selected + 1, menu.count());
                menu.paste("rename");
                assert_eq!((menu.first, menu.selected, menu.count()), (0, 0, 1));
                assert_eq!(menu.entry(0).unwrap().0, "Rename session");
                menu.paste("xyz");
                menu.mouse(mouse(ScrollUp, 0, 0), area);
                term.draw(|f| menu.draw(f)).unwrap();
                assert!(super::super::tests::rendered_text(&term).contains("No matches"));
            }
            assert_eq!(menu.mouse(mouse(click, 0, 0), area), Some(KeyCode::Esc));
        }
    }
    #[test]
    fn search_opens_matching_transcript_and_rename_persists() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut store = Store::new(dir.clone(), true);
        let mut s = Screen::default();
        s.plain_log.push((false, "שלום עליכם".into()));
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let mut p = Palette::commands(&s, &[]);
        p.paste("rename");
        p.key(enter, &mut s, &mut store).unwrap();
        let mut p = s.palette.take().unwrap();
        p.paste("Greeting");
        p.key(enter, &mut s, &mut store).unwrap();
        store.open(&mut s, None).unwrap();
        let mut p = Palette::search(&s, &mut store).unwrap();
        p.paste("שלום");
        assert_eq!(p.count(), 1);
        p.key(enter, &mut s, &mut store).unwrap();
        assert_eq!(s.session.title, "Greeting");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
