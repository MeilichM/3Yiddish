use super::{Click, Hit, Job, Screen};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    widgets::Paragraph,
};

pub(super) fn source(s: &Screen, i: usize) -> Option<usize> {
    if s.voices.contains_key(&i) {
        return Some(i);
    }
    let previous = i.checked_sub(1)?;
    if s.voices.contains_key(&previous) {
        return Some(previous);
    }
    if s.chat && !s.plain_log.get(i)?.0 && s.plain_log.get(previous)?.0 {
        return previous.checked_sub(1).filter(|j| s.voices.contains_key(j));
    }
    None
}

pub(super) fn retry(s: &mut Screen, i: usize) -> Option<Job> {
    if s.busy || super::recording(s) || super::live_active(s) {
        return None;
    }
    if let Some(idx) = source(s, i) {
        let voice = s.voices.get(&idx)?.clone();
        if !voice.path.is_file() {
            s.notice = "Recording unavailable".into();
            return None;
        }
        let path = voice.path.clone();
        s.voices.insert(s.plain_log.len(), voice);
        s.plain_log.push((true, String::new()));
        return Some(if s.chat {
            Job::Chat {
                audio: Some(path),
                log: s.plain_log.clone(),
            }
        } else {
            super::stream::Pending::start(s, path, false)
        });
    }
    if !s.chat {
        return None;
    }
    let previous = (0..=i).rev().find(|&j| {
        s.plain_log
            .get(j)
            .is_some_and(|(mine, t)| *mine && !t.is_empty())
    })?;
    let log = s.plain_log[..=previous].to_vec();
    s.plain_log.push(log.last()?.clone());
    Some(Job::Chat { log, audio: None })
}

#[derive(Clone, Copy)]
pub(super) enum Hover {
    Message(usize),
    Pointer {
        x: u16,
        y: u16,
        menu: Option<usize>,
        since: std::time::Instant,
    },
}

impl Screen {
    pub(super) fn over(&self, rect: Rect) -> bool {
        self.palette.is_none()
            && matches!(self.hover,Some(Hover::Pointer{x,y,..}) if rect.contains((x,y).into()))
    }
}

impl Hover {
    pub(super) fn at(hits: &[Hit], x: u16, y: u16) -> Self {
        // Only cross into an action row that was already visible.
        let menu = hits.iter().find_map(|h| match h.action {
            Click::Edit(i) if h.area.y == y => Some(i),
            _ => None,
        });
        Self::Pointer {
            x,
            y,
            menu,
            since: std::time::Instant::now(),
        }
    }
}

pub(super) fn actions(frame: &mut Frame, s: &Screen, hits: &mut Vec<Hit>, i: usize, rect: Rect) {
    let (px, py) = match s.hover {
        Some(Hover::Message(id)) if id == i => (rect.x, rect.y),
        Some(Hover::Pointer { x, y, menu, .. })
            if rect.contains((x, y).into()) || (y == rect.bottom() && menu == Some(i)) =>
        {
            (x, y)
        }
        _ => return,
    };
    let (mine, text) = &s.plain_log[i];
    if text.is_empty()
        || s.edit_mode
        || s.correction.is_some()
        || s.attachment.is_some()
        || super::recording(s)
        || super::live_active(s)
        || s.palette.is_some()
    {
        return;
    }
    const BUTTON_WIDTH: u16 = 3;
    use crate::art::Icon::*;
    let copied = s
        .copied
        .is_some_and(|(id, at)| id == i && at.elapsed().as_millis() < 1200);
    let mut items = vec![
        (if copied { Check } else { Copy }, Click::CopyAt(i)),
        (Edit, Click::Edit(i)),
    ];
    let audio = source(s, i);
    if let Some(index) = audio {
        let playing = s
            .voice_play
            .as_ref()
            .is_some_and(|p| p.index == index && !p.paused);
        items.push((
            if playing { Pause } else { Play },
            Click::VoiceToggle(index),
        ));
    }
    if !s.busy
        && (audio.is_some()
            || (s.chat
                && s.plain_log[..=i]
                    .iter()
                    .any(|(own, t)| *own && !t.is_empty())))
    {
        items.push((Retry, Click::Retry(i)));
    }
    items.push((Export, Click::Export(i)));
    let width = BUTTON_WIDTH * super::sat_u16(items.len());
    let mut x = if *mine {
        rect.right().saturating_sub(width)
    } else {
        rect.x
    };
    let y = rect.bottom();
    if py == y && !(x.min(rect.x)..(x + width).max(rect.right())).contains(&px) {
        return;
    }
    for (icon, action) in items {
        let area = Rect::new(x, y, BUTTON_WIDTH, 1);
        let hot = area.contains((px, py).into()) || s.focus == Some(action);
        let accent = super::theme_rgb().0;
        let surface = super::surface_rgb();
        let (ink, fill) = if hot {
            (surface, accent)
        } else {
            (accent, surface)
        };
        let key = format!("message-{icon:?}-{hot}");
        if !super::pixel_cell(frame, area, &key, |w, h| icon.render(w, h, ink, fill)) {
            let (nerd, plain) = match icon {
                Copy => ("\u{f0c5}", "⧉"),
                Check => ("\u{f00c}", "✓"),
                Edit => ("\u{f040}", "✎"),
                Play => ("\u{f04b}", "▶"),
                Pause => ("\u{f04c}", "Ⅱ"),
                Retry => ("\u{f021}", "↻"),
                Export => ("\u{f019}", "⇩"),
                _ => ("•", "•"),
            };
            let rgb = |[r, g, b]: [u8; 3]| Color::Rgb(r, g, b);
            let style = Style::default().fg(rgb(ink)).bg(rgb(fill));
            frame.render_widget(
                Paragraph::new(if super::nerd_font() { nerd } else { plain })
                    .centered()
                    .style(style),
                area,
            );
        }
        hits.push(Hit { area, action });
        x += area.width;
    }
}
