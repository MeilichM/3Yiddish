use super::{
    Click, Control, Hit, PEAKS, Page, PlayClick, Screen, THEME_ACCENT, THEME_RECORD, VOICE_WIDTH,
    art_columns, bar, bar_ends, button_columns, chat_offered, clean, compute, draw_pair,
    draw_voice, live::LivePace, live_active, mode_icon, model_icon, offer, outline, outline_box,
    outline_controls, paired, phone_button, pill_caps, pixel_art, pixel_cell, plate, playground,
    progress_bar, recording, round_theme, sat_u16, slim_round, square, surface, surface_rgb,
    theme_rgb, thinking, visual, voice_spans,
};
use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

pub(super) fn draw_plain(frame: &mut Frame, state: &Screen) -> Vec<Hit> {
    let mut hits = Vec::new();
    let screen = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().fg(Color::Reset).bg(Color::Reset)),
        screen,
    );
    state.history.limit.set(usize::MAX);
    state.history.visible.set(1);
    if screen.width < 40 || screen.height < 16 {
        if screen.width >= 24 && screen.height >= 10 {
            if let Some(card) = state.share_card {
                playground::draw_share(frame, card, screen, &mut hits);
                return hits;
            }
            if let Some(model) = state
                .model_card
                .and_then(|i| state.catalog.get(i).map(|m| (i, m)))
            {
                let first = !state.catalog.iter().any(|m| m.installed);
                playground::draw_model_card(frame, model, first, screen, &mut hits);
                return hits;
            }
            if state.chat_card {
                playground::draw_chat_card(frame, state.chat_size.unwrap_or(0), screen, &mut hits);
                return hits;
            }
        }
        if screen.width >= 24
            && screen.height >= 10
            && !state.play.view
            && !state.pair_view
            && !state.play.consent
            && state.share_card.is_none()
            && state.model_card.is_none()
            && !state.chat_card
        {
            return super::compact::draw(frame, state);
        }
        let how = if outline() {
            // On a phone the keyboard takes most of a sideways screen.
            "3Yiddish\nNot enough room: hide the keyboard (Back)."
        } else {
            "3Yiddish\nMake the window bigger."
        };
        frame.render_widget(
            Paragraph::new(how).wrap(ratatui::widgets::Wrap { trim: true }),
            screen,
        );
        return hits;
    }
    let margin = if screen.width >= 80 { 2 } else { 1 };
    let area = Rect::new(
        screen.x + margin,
        screen.y + 1,
        screen.width - margin * 2,
        // One spare row at the bottom: Sixel terminals round images up to whole pixel bands,
        // and a picture spilling past the last row scrolls the screen.
        screen.height - 3,
    );
    // The top bar is three rows (its content sits on the middle one), like the typing bar.
    let head = area.y + 1;
    let active = recording(state);
    let live_on = live_active(state);
    let busy_mic = active || live_on;
    let side_w = button_columns();
    // The typing bar: its text row, with half a row of padding above and below.
    let bar_y = area.bottom() - 2;
    // The playground's Review and List have no typing bar: they reach to the bottom.
    let play = state.play.view && !state.pair_view;
    let typing_bar = !play || state.play.page == Page::Record;
    // The rain stays between the top bar and the typing bar (the pairing view has none: a
    // QR code wants a quiet background).
    if super::rain::enabled(state) {
        super::rain::draw(
            frame,
            state,
            Rect::new(
                screen.x,
                area.y + 5,
                screen.width,
                if typing_bar {
                    // A clear row above the bar's line: some terminals let a letter's glyph
                    // spill into the row below it and nick the line.
                    bar_y.saturating_sub(area.y + 8)
                } else {
                    area.bottom().saturating_sub(area.y + 5)
                },
            ),
        );
    }
    // One slim row: logo on the left; updates, refresh and quit on the right.
    let (accent, record) = theme_rgb();
    let big = art_columns(86, 14, 2).filter(|w| area.width >= w + 2 * side_w + 6);
    if let Some(w) = big {
        // A bit smaller than the buttons, centered on the bar's three rows.
        pixel_cell(
            frame,
            Rect::new(area.x, area.y, w, 3),
            "logo-big",
            |cw, ch| {
                let art = crate::art::logo(accent, record);
                let scale = ((ch * 4 / 9) / art.height()).max(1);
                let scaled = image::imageops::resize(
                    &art,
                    art.width() * scale,
                    art.height() * scale,
                    image::imageops::FilterType::Nearest,
                );
                let mut canvas = image::RgbaImage::new(cw, ch);
                image::imageops::overlay(
                    &mut canvas,
                    &scaled,
                    0,
                    (ch.saturating_sub(scaled.height()) / 2) as i64,
                );
                canvas
            },
        );
    }
    match art_columns(86, 14, 1).filter(|w| big.is_none() && area.width >= w + 16) {
        _ if big.is_some() => {}
        Some(w) => {
            pixel_art(frame, Rect::new(area.x, head, w, 1), "logo", false, || {
                crate::art::logo(accent, record)
            });
        }
        None => frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    "3",
                    Style::default()
                        .fg(THEME_RECORD)
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
                Span::styled(
                    "YIDDISH",
                    Style::default()
                        .fg(THEME_ACCENT)
                        .add_modifier(ratatui::style::Modifier::BOLD),
                ),
            ])),
            Rect::new(area.x, head, 10, 1),
        ),
    }
    // Where the logo ends, so alerts never write over it.
    // (The big logo is drawn at two thirds of the room kept for it.)
    let logo_end = area.x
        + big
            .map(|w| w * 2 / 3 + 1)
            .or_else(|| art_columns(86, 14, 1))
            .unwrap_or(8)
        + 2;
    if !state.play.view
        && !state.play.consent
        && !state.pair_view
        && state.share_card.is_none()
        && state.model_card.is_none()
        && !state.chat_card
        && state.correction.is_none()
    {
        hits.push(Hit {
            area: Rect::new(area.x, area.y, logo_end - area.x - 2, 3),
            action: Click::Commands,
        });
    }
    let mut tools: Vec<Control> = Vec::new();
    if state.hub.enabled && !state.hub.hosted && !state.play.view && !state.pair_view {
        tools.push(("Local", Click::Service, !state.busy && !busy_mic));
    }
    if !state.hub.hosted
        && let Some(label) = &state.model_switch
    {
        tools.insert(
            0,
            (
                label.as_str(),
                Click::SwitchModel,
                !state.upgrading && !state.busy && !busy_mic,
            ),
        );
    }
    if !state.hub.hosted && chat_offered(state) {
        tools.insert(0, ("mode", Click::Mode, !state.busy && !busy_mic));
    }
    let mut x = area.right();
    if state.hub.hosted {
        x = super::hub::header(
            frame,
            state,
            &mut hits,
            Rect::new(area.x, area.y, area.width, 3),
            logo_end,
        );
    } else {
        for (icon, color, action, enabled) in [
            (("close", "✕"), THEME_RECORD, Click::Key(KeyCode::Esc), true),
            // Something to get (a new version, a model, the font): the refresh button becomes
            // the way to get it, and the bar says what a click will do.
            match offer(state) {
                Some((action, _)) => (("download", "↓"), THEME_ACCENT, action, !busy_mic),
                None => (
                    ("refresh", "↻"),
                    THEME_ACCENT,
                    Click::Key(KeyCode::Char('r')),
                    !state.busy && !busy_mic,
                ),
            },
        ] {
            x -= side_w;
            square(
                frame,
                state,
                &mut hits,
                Rect::new(x, area.y, side_w, 3),
                (icon.0, &[icon.1]),
                color,
                (action, enabled),
            );
            x -= 1;
        }
        // The engine button is the first to go when the bar is crowded: the
        // status (room is kept for it, so the button does not come and go with every recording)
        // and an alert all come before it.
        let chips = sat_u16(tools.len()) * (side_w + 1);
        let others = chips
        + 16
        // On the phone look an alert has its own row under the bar.
        + if state.notice.is_empty() || outline() { 0 } else { 9 };
        if let Some((gpu, available)) = compute(state)
            && x >= logo_end + side_w + 1 + others
        {
            // A bolt for the graphics card, a chip for the processor; a click switches.
            x -= side_w;
            square(
                frame,
                state,
                &mut hits,
                Rect::new(x, area.y, side_w, 3),
                if gpu {
                    ("gpu", &["▦"])
                } else {
                    ("cpu", &["▣"])
                },
                if gpu { THEME_ACCENT } else { Color::Gray },
                (
                    Click::Compute,
                    available && state.compute_switch.is_none() && !state.busy && !busy_mic,
                ),
            );
            x -= 1;
        }
        // Contribute: in the accent color while the playground (or its explanation) shows.
        let lit = play || state.play.consent;
        if x >= logo_end + side_w && (lit || x >= logo_end + side_w + 1 + chips + 16) {
            // The buttons to its left come first on a narrow screen, but never the way back to the chat.
            x -= side_w;
            square(
                frame,
                state,
                &mut hits,
                Rect::new(x, area.y, side_w, 3),
                // A full heart while sharing is on, an open one otherwise; the way to stop
                // sharing is inside Contribute.
                if state.sharing {
                    ("heart", &["♥"])
                } else {
                    ("heart-open", &["♡"])
                },
                if lit { THEME_ACCENT } else { Color::Gray },
                (
                    Click::Play(PlayClick::Toggle),
                    !busy_mic && !state.play.thinking,
                ),
            );
            x = x.saturating_sub(1);
        }
    }
    for (label, action, enabled) in tools.iter().rev() {
        if x < logo_end + side_w {
            break;
        }
        x -= side_w;
        let icon: (&str, &[&str]) = match action {
            Click::Service => ("local", &["▤"]),
            Click::Mode => mode_icon(state.chat),
            _ => model_icon(label),
        };
        square(
            frame,
            state,
            &mut hits,
            Rect::new(x, area.y, side_w, 3),
            icon,
            THEME_ACCENT,
            (*action, *enabled),
        );
        x = x.saturating_sub(1);
    }
    let elapsed;
    let (status, status_color) = if active {
        ("● Recording", THEME_RECORD)
    } else if let Some(live) = &state.live {
        let color = match live.pace {
            LivePace::KeepingUp => THEME_RECORD,
            LivePace::Lagging => THEME_ACCENT,
            LivePace::Skipping => THEME_RECORD,
        };
        (live.status_label(), color)
    } else if let Some(seconds) = state.hub.elapsed() {
        elapsed = format!("{}  {}", state.hub.status(), super::clock(seconds));
        (elapsed.as_str(), THEME_ACCENT)
    } else if let Some(job) = &state.pending {
        elapsed = format!(
            "Transcribing  {}",
            super::clock(job.started.elapsed().as_secs_f32())
        );
        (elapsed.as_str(), THEME_ACCENT)
    } else if state.busy {
        if state.chat {
            ("◌ Thinking", Color::DarkGray)
        } else {
            ("◌ Transcribing", Color::DarkGray)
        }
    } else {
        ("", Color::DarkGray)
    };
    // The lines around the two bars. The phone look has none: eighth-of-a-cell lines come out
    // dashed there, and the shapes frame the bars by themselves.
    let lines = !outline();
    let mut status_w = sat_u16(status.chars().count());
    // On a narrow screen the status would run into the logo; the typing bar and the
    // thinking bubble say the same there.
    if x.saturating_sub(status_w + 1) + 2 < logo_end {
        if state.live.is_some() && !active && state.notice.is_empty() && state.progress.is_none() {
            frame.render_widget(
                Paragraph::new(status)
                    .right_aligned()
                    .style(Style::default().fg(status_color)),
                Rect::new(area.x, area.y + if lines { 4 } else { 3 }, area.width, 1),
            );
        }
        status_w = 0;
    } else {
        frame.render_widget(
            Paragraph::new(status).style(Style::default().fg(status_color)),
            Rect::new(x.saturating_sub(status_w + 1), head, status_w, 1),
        );
    }
    // Alerts live in the top bar, between the logo and the buttons. One that does not fit
    // there whole (a narrow window, a phone) gets the row under the bar to itself.
    // With nothing else to say, the bar says what the download button is offering.
    let hint = offer(state)
        .filter(|_| state.notice.is_empty() && !busy_mic && !state.busy)
        .map(|(_, words)| words.to_owned());
    // A model on its way: a bar, filling as it comes, in place of any other words.
    let hint = state
        .progress
        .as_ref()
        .map(|(label, done, total)| progress_bar(label, *done, *total))
        .or(hint);
    if !state.notice.is_empty() || hint.is_some() {
        let left = logo_end;
        let right = x.saturating_sub(status_w + 2);
        let notice = match &hint {
            Some(words) => words.clone(),
            None => clean(&state.notice).replace('\n', " "),
        };
        let length = sat_u16(notice.chars().count());
        if right > left && length <= right - left {
            // Centered on the window itself; nudged only if it would touch the logo or buttons.
            let start = (area.x + area.width.saturating_sub(length) / 2)
                .min(right - length)
                .max(left);
            frame.render_widget(
                Paragraph::new(notice).style(Style::default().fg(THEME_ACCENT)),
                Rect::new(start, head, length, 1),
            );
        } else if hint.is_none() {
            let mut text: String = notice.chars().take(area.width as usize).collect();
            if length > area.width {
                text.pop();
                text.push('…');
            }
            let width = sat_u16(text.chars().count());
            frame.render_widget(
                Paragraph::new(text).style(Style::default().fg(THEME_ACCENT)),
                Rect::new(
                    area.x + (area.width - width) / 2,
                    area.y + if lines { 4 } else { 3 },
                    width,
                    1,
                ),
            );
        }
    }
    if lines {
        frame.render_widget(
            Paragraph::new("▔".repeat(area.width as usize))
                .style(Style::default().fg(Color::DarkGray)),
            Rect::new(area.x, area.y + 3, area.width, 1),
        );
        // And one above the bar; both hug it (drawn on the near edge of their rows).
        frame.render_widget(
            Paragraph::new("▁".repeat(area.width as usize))
                .style(Style::default().fg(Color::DarkGray)),
            Rect::new(area.x, area.y - 1, area.width, 1),
        );
    }
    if let Some(card) = state.share_card {
        let top = area.y + 4;
        playground::draw_share(
            frame,
            card,
            Rect::new(
                area.x,
                top,
                area.width,
                screen.height.saturating_sub(top + 1),
            ),
            &mut hits,
        );
        return hits;
    }
    if state.chat_card {
        let top = area.y + 4;
        playground::draw_chat_card(
            frame,
            state.chat_size.unwrap_or(0),
            Rect::new(
                area.x,
                top,
                area.width,
                screen.height.saturating_sub(top + 1),
            ),
            &mut hits,
        );
        return hits;
    }
    if let Some(model) = state
        .model_card
        .and_then(|i| state.catalog.get(i).map(|m| (i, m)))
    {
        let top = area.y + 4;
        let first = !state.catalog.iter().any(|m| m.installed);
        playground::draw_model_card(
            frame,
            model,
            first,
            Rect::new(
                area.x,
                top,
                area.width,
                screen.height.saturating_sub(top + 1),
            ),
            &mut hits,
        );
        return hits;
    }
    if state.play.consent && !state.pair_view {
        let top = area.y + 4;
        playground::draw_consent(
            frame,
            Rect::new(
                area.x,
                top,
                area.width,
                screen.height.saturating_sub(top + 1),
            ),
            &mut hits,
        );
        return hits;
    }
    if state.pair_view {
        // Everything under the top bar: a QR code needs the rows the typing bar would take.
        let top = area.y + 4;
        draw_pair(
            frame,
            state,
            Rect::new(
                area.x,
                top,
                area.width,
                screen.height.saturating_sub(top + 1),
            ),
            &mut hits,
        );
        return hits;
    }
    if !typing_bar {
        let top = area.y + 5;
        playground::draw(
            frame,
            state,
            Rect::new(area.x, top, area.width, area.bottom().saturating_sub(top)),
            &mut hits,
        );
        return hits;
    }
    let extra = if state.correction.is_some() {
        0
    } else {
        draw_composer(frame, state, area, bar_y, &mut hits)
    };
    if play {
        let top = area.y + 5;
        playground::draw(
            frame,
            state,
            Rect::new(
                area.x,
                top,
                area.width,
                bar_y.saturating_sub(2).saturating_sub(top),
            ),
            &mut hits,
        );
        return hits;
    }
    let bar_y = bar_y - extra;
    // Messages, newest at the bottom, sized to their text. What you sent is on the right in
    // the accent color; transcripts come in on the left. Clicking a transcript copies it.
    let top = area.y + 6;
    let mut y = bar_y.saturating_sub(4);
    if let Some(reader) = state.live.as_ref().and_then(|l| l.reader.as_ref()) {
        let bottom = bar_y.saturating_sub(2);
        reader.draw(
            frame,
            Rect::new(area.x, top - 1, area.width, bottom.saturating_sub(top - 1)),
            !state.rain_off,
        );
        return hits;
    }
    let text_width = (area.width as usize * 3 / 4).clamp(20, 76);
    // A bubble. With image support its ends are truly round (drawn pixel by pixel) and it is
    // exactly as tall as its text; otherwise half-blocks soften the edges.
    let round = round_theme();
    let (accent, _) = theme_rgb();
    let bubble = |frame: &mut Frame,
                  y: u16,
                  lines: Vec<Line<'static>>,
                  inner: u16,
                  colors: (Color, Color),
                  right: bool| {
        let h = sat_u16(lines.len());
        let w = inner.max(6).saturating_add(4).min(area.width);
        let x = if right { area.right() - w } else { area.x };
        let (text, style, outer) = plate(frame, Rect::new(x, y, w, h), colors);
        frame.render_widget(
            Paragraph::new(lines)
                .alignment(Alignment::Right)
                .style(style)
                .block(Block::default().padding(ratatui::widgets::Padding::horizontal(1))),
            text,
        );
        outer
    };
    // Round bubbles sit one row apart; the half-block kind needs its padding rows too.
    let gap = if round.is_some() { 1 } else { 3 };
    if round.is_some() {
        y += 1;
    }
    if state.busy && state.history.offset == 0 && !state.preview.visible().is_empty() && y > top {
        let text = visual(state.preview.visible(), text_width);
        let mut preview: Vec<_> = text
            .lines()
            .rev()
            .take(usize::from(y - top))
            .map(|l| Line::from(l.to_string()))
            .collect();
        preview.reverse();
        y = y.saturating_sub(sat_u16(preview.len()));
        let inner = sat_u16(preview.iter().map(Line::width).max().unwrap_or(1));
        if !preview.is_empty() {
            bubble(frame, y, preview, inner, (THEME_ACCENT, surface()), false);
        }
        y = y.saturating_sub(gap);
    } else if state.busy && state.history.offset == 0 && y > top {
        if state.chat
            && y - top >= 2
            && let Some(fill) = round
            && thinking::draw_chat(frame, Rect::new(area.x, y - 2, 16, 2), fill)
        {
            y -= 2;
        } else {
            y -= 1;
            let rect = Rect::new(area.x, y, thinking::WIDTH + 2, 1);
            frame.render_widget(ratatui::widgets::Clear, rect);
            frame.render_widget(
                Paragraph::new(Line::from(thinking::fallback())).centered(),
                rect,
            );
        }
        y = y.saturating_sub(gap);
    }
    let mut visible = 0;
    let mut skip = state.history.offset;
    if skip > 0 {
        frame.render_widget(
            Paragraph::new("↓ Latest")
                .alignment(Alignment::Center)
                .style(Style::default().fg(THEME_ACCENT)),
            Rect::new(area.x, bar_y - 3, area.width, 1),
        );
    }
    for (index, (mine, text)) in state.plain_log.iter().enumerate().rev() {
        if y <= top {
            break;
        }
        if skip > 0 {
            let rows = super::history::height(state, index, text_width, round.is_some());
            if skip >= rows && index > 0 {
                skip -= rows;
                continue;
            }
            if skip >= rows {
                state
                    .history
                    .limit
                    .set(state.history.offset - (skip - rows + 1));
            }
            skip = skip.min(rows - 1);
        }

        let layout = (state.tracks.contains_key(&index)
            || state
                .correction
                .as_ref()
                .is_some_and(|c| c.message == index)
            || (state.edit_mode && !text.is_empty()))
        .then(|| super::transcript::Layout::new(state, index, &clean(text), text_width));
        let mut lines: Vec<Line> = if let Some(l) = &layout {
            l.lines.clone()
        } else {
            visual(&clean(text), text_width)
                .lines()
                .map(|l| Line::from(l.to_owned()))
                .collect()
        };
        let mut inner = sat_u16(lines.iter().map(Line::width).max().unwrap_or(1));
        let voice = state.voices.get(&index);
        if let (Some(dark), Some(voice)) = (round, voice) {
            // Drawn with pixels: a fat, short bubble (see `draw_voice`).
            if y < top + 3 {
                break;
            }
            visible += 1;
            y -= 3;
            let w = VOICE_WIDTH.min(area.width);
            draw_voice(
                frame,
                &mut hits,
                state,
                (index, voice),
                Rect::new(area.right() - w, y, w, 3),
                (accent, dark),
            );
            y = y.saturating_sub(gap);
            continue;
        }
        // Without image support: play/pause, the wave in characters, and the time.
        if let Some(voice) = voice {
            if text.is_empty() {
                lines.clear();
            }
            lines.push(Line::from(voice_spans(state, index, voice)));
            inner = inner.max(sat_u16(PEAKS) + 8);
        }
        let show_controls = voice.is_some() && skip == 0;
        lines.truncate(lines.len().saturating_sub(skip));
        skip = 0;
        let available = usize::from(y - top);
        let first = lines.len().saturating_sub(available);
        if lines.len() > available {
            lines.drain(..lines.len() - available);
        }
        let h = sat_u16(lines.len().max(1));
        visible += usize::from(h);
        y -= h;
        let copied = state
            .copied
            .is_some_and(|(i, at)| i == index && at.elapsed().as_millis() < 1200);
        let colors = if *mine {
            (Color::Black, THEME_ACCENT)
        } else if copied {
            (THEME_ACCENT, surface())
        } else {
            (Color::Reset, surface())
        };
        let rect = bubble(frame, y, lines, inner, colors, *mine);
        if show_controls {
            // The player is the bubble's last row: text starts two columns in.
            let row = rect.bottom() - if round.is_some() { 1 } else { 2 };
            let start = rect.right().saturating_sub(2 + sat_u16(PEAKS) + 8);
            let button = Rect::new(start, row, 3, 1);
            if state.over(button) {
                frame.buffer_mut().set_style(
                    button,
                    Style::default().add_modifier(ratatui::style::Modifier::REVERSED),
                );
            }
            hits.push(Hit {
                area: button,
                action: Click::VoiceToggle(index),
            });
            let peak_cols = sat_u16(PEAKS);
            for i in 0..peak_cols {
                hits.push(Hit {
                    area: Rect::new(start + 3 + i, row, 1, 1),
                    action: Click::VoiceSeek(index, i * 1000 / peak_cols),
                });
            }
        }
        if let Some(layout) = layout {
            layout.hits(&mut hits, index, rect, y, first, h);
            hits.push(Hit {
                area: Rect::new(rect.x, y, 1, h),
                action: Click::CopyAt(index),
            });
        } else if *mine && voice.is_none() {
            hits.push(Hit {
                area: rect,
                action: Click::Message(index),
            });
        } else if !*mine {
            hits.push(Hit {
                area: rect,
                action: Click::CopyAt(index),
            });
        }
        super::messages::actions(frame, state, &mut hits, index, rect);
        y = y.saturating_sub(gap);
    }
    if let Some(edit) = &state.correction {
        edit.controls(frame, &mut hits, area, bar_y);
    }
    state.history.visible.set(visible.max(1));
    hits
}

fn draw_composer(
    frame: &mut Frame,
    state: &Screen,
    area: Rect,
    bar_y: u16,
    hits: &mut Vec<Hit>,
) -> u16 {
    let screen = frame.area();
    let play = state.play.view;
    let active = recording(state);
    let live_on = live_active(state);
    let busy_mic = active || live_on;
    let side_w = button_columns();
    let lines = !outline();
    // Bottom: one slim row, edge to edge: plus, the typing line, mic/send. The playground's
    // Record screen has the line and the record button only (nothing is typed or attached).
    let typed = !play && (state.attachment.is_some() || !state.input.trim().is_empty());
    let busy = if play {
        state.play.thinking
    } else {
        state.busy
    };
    if !play {
        square(
            frame,
            state,
            hits,
            Rect::new(area.x, bar_y - 1, side_w, 3),
            ("plus", &["+"]),
            THEME_ACCENT,
            (Click::Attach, !busy_mic && !state.busy),
        );
    } else if phone_button() {
        // Pair a phone to record and review there: in the accent color while one is paired.
        square(
            frame,
            state,
            hits,
            Rect::new(area.x, bar_y - 1, side_w, 3),
            ("phone", &["▯"]),
            if paired(state) {
                THEME_ACCENT
            } else {
                Color::Gray
            },
            (Click::Pair, !busy_mic && !busy),
        );
    }
    let show_live = !play && (crate::audio::LIVE_CAPTURE || live_on);
    if show_live {
        square(
            frame,
            state,
            hits,
            Rect::new(area.right() - 2 * side_w - 1, bar_y - 1, side_w, 3),
            if live_on {
                ("stop", &["■"])
            } else {
                ("live", &["◎"])
            },
            if live_on { THEME_RECORD } else { THEME_ACCENT },
            (
                Click::Live,
                live_on || (!active && !state.busy && (!typed || state.chat)),
            ),
        );
    }
    let (icon, color, action, enabled): ((&str, &[&str]), Color, Click, bool) =
        if (state.pending.is_some() || state.hub.submitting()) && !play {
            (
                ("stop", &["■"]),
                THEME_RECORD,
                Click::CancelTranscription,
                true,
            )
        } else if active {
            let level = state.levels.last().copied().map_or(0, bar);
            let color = if crate::audio::LIVE_LEVEL {
                Color::Rgb(184 + level * 10, 65 + level * 10, 92 + level * 8)
            } else {
                THEME_RECORD
            };
            (("stop", &["■"]), color, Click::Record, true)
        } else if typed {
            (
                ("send", &["➤"]),
                THEME_ACCENT,
                Click::Key(KeyCode::Enter),
                !state.busy && !live_on,
            )
        } else {
            (
                ("mic", &["●"]),
                THEME_RECORD,
                Click::Record,
                !busy && !live_on,
            )
        };
    square(
        frame,
        state,
        hits,
        Rect::new(area.right() - side_w, bar_y - 1, side_w, 3),
        icon,
        color,
        (action, enabled),
    );
    let box_area = if play && !phone_button() {
        Rect::new(area.x, bar_y, area.width.saturating_sub(side_w + 1), 1)
    } else if show_live {
        Rect::new(
            area.x + side_w + 1,
            bar_y,
            area.width.saturating_sub(3 * side_w + 3),
            1,
        )
    } else {
        Rect::new(
            area.x + side_w + 1,
            bar_y,
            area.width.saturating_sub(2 * side_w + 2),
            1,
        )
    };
    let inner = box_area.width.saturating_sub(2) as usize;
    let mut composer =
        if !play && !busy_mic && state.attachment.is_none() && !state.input.is_empty() {
            state.editor.lines(
                &state.input,
                inner.saturating_sub(1),
                usize::from(screen.height.saturating_sub(15).clamp(1, 5)),
            )
        } else {
            Vec::new()
        };
    let line = if busy_mic {
        super::voice::meter(state, inner)
    } else if let Some(path) = state.attachment.as_ref().filter(|_| !play) {
        let remove = Rect::new(box_area.x + 1, bar_y, 3, 1);
        attachment_line(state, path, remove, hits)
    } else if let Some(last) = composer.pop() {
        last
    } else {
        let placeholder = if play {
            " Voice"
        } else if state.chat {
            " Message"
        } else {
            " Audio or text"
        };
        Line::styled(placeholder, Style::default().fg(Color::DarkGray))
    };
    // The typing bar is a fat rounded bubble: the text row plus half a row above and below,
    // with corners drawn as real pixels when the terminal can.
    let fill = surface();
    let extra = sat_u16(composer.len());
    if extra > 0 {
        composer.push(line);
        let rect = Rect::new(box_area.x, bar_y - extra - 1, box_area.width, extra + 3);
        let block = Block::bordered()
            .border_type(ratatui::widgets::BorderType::Rounded)
            .border_style(Style::default().fg(Color::DarkGray));
        frame.render_widget(
            Paragraph::new(composer)
                .block(block)
                .style(Style::default().bg(fill)),
            rect,
        );
    } else if outline_controls() {
        // The phone look: a round outline, red while recording.
        outline_box(
            frame,
            Rect::new(box_area.x, bar_y - 1, box_area.width, 3),
            if busy_mic {
                THEME_RECORD
            } else {
                Color::DarkGray
            },
        );
        frame.render_widget(
            Paragraph::new(line),
            Rect::new(box_area.x + 1, bar_y, box_area.width.saturating_sub(2), 1),
        );
    } else {
        frame.render_widget(
            // Both end cells belong to the rounded caps, including in text mode.
            Paragraph::new(line).style(Style::default().bg(fill)),
            Rect::new(box_area.x + 1, bar_y, box_area.width.saturating_sub(2), 1),
        );
    }
    if outline_controls() || extra > 0 {
        // Drawn above.
    } else if slim_round() && box_area.width > 4 {
        pill_caps(frame, box_area.x, box_area.right() - 1, bar_y, fill);
    } else if box_area.width > 4 {
        let edge = (box_area.width - 2) as usize;
        for (row, half, top) in [(bar_y - 1, "▄", true), (bar_y + 1, "▀", false)] {
            frame.render_widget(
                Paragraph::new(half.repeat(edge)).style(Style::default().fg(fill)),
                Rect::new(box_area.x + 1, row, box_area.width - 2, 1),
            );
            let _ = top;
        }
        bar_ends(
            frame,
            box_area.x,
            box_area.right() - 1,
            bar_y,
            surface_rgb(),
        );
    }
    if lines {
        frame.render_widget(
            Paragraph::new("▁".repeat(area.width as usize))
                .style(Style::default().fg(Color::DarkGray)),
            Rect::new(area.x, bar_y - 2 - extra, area.width, 1),
        );
        frame.render_widget(
            Paragraph::new("▔".repeat(area.width as usize))
                .style(Style::default().fg(Color::DarkGray)),
            Rect::new(area.x, bar_y + 2, area.width, 1),
        );
    }
    extra
}

pub(super) fn attachment_line(
    state: &Screen,
    path: &std::path::Path,
    remove: Rect,
    hits: &mut Vec<Hit>,
) -> Line<'static> {
    hits.push(Hit {
        area: remove,
        action: Click::RemoveAttachment,
    });
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let icon = if state.over(remove) {
        Span::styled(
            "‹✕›",
            Style::default()
                .fg(THEME_RECORD)
                .add_modifier(ratatui::style::Modifier::BOLD),
        )
    } else {
        Span::styled(" ✕ ", Style::default().fg(THEME_ACCENT))
    };
    Line::from(vec![icon, Span::raw(" "), Span::raw(clean(&name))])
}
