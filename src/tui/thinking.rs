//! A looping ribbon of sound. Graphics and text share the same motion.
use super::{clamp_u8, pixel_cell, started, theme_rgb};
use image::{Rgba, RgbaImage};
use ratatui::{Frame, layout::Rect, style::Style, text::Span, widgets::Clear};
use std::f32::consts::{PI, TAU};

const FRAMES: u32 = 60;
fn tick() -> u32 {
    u32::try_from((started().elapsed().as_millis() / 50) % u128::from(FRAMES)).unwrap_or_default()
}

struct Ribbon {
    phase: f32,
    star: f32,
    crest: f32,
}

impl Ribbon {
    fn new(index: u32) -> Self {
        let phase = TAU * (index % FRAMES) as f32 / FRAMES as f32;
        Self {
            phase,
            star: 0.5 - 0.36 * phase.cos(),
            crest: 0.5 + 0.34 * phase.cos(),
        }
    }

    // Normalized height, tapered towards the two ends of the capsule.
    fn wave(&self, x: f32, offset: f32) -> f32 {
        let p = self.phase;
        let envelope = (PI * x).sin() * (0.17 + 0.055 * (TAU * x - p).cos());
        envelope
            * ((TAU * 1.65 * x - 2. * p + offset).sin() + 0.32 * (TAU * 2.8 * x + p + offset).sin())
    }

    fn image(
        &self,
        width: u32,
        height: u32,
        fill: [u8; 3],
        accent: [u8; 3],
        secondary: [u8; 3],
    ) -> RgbaImage {
        let (w, h) = (width as f32, height as f32);
        let mut image = RgbaImage::new(width, height);
        let size = h * 0.67;
        let span = (w - size).max(1.);
        let pulse = 0.5 + 0.5 * (self.phase * 3.).cos();
        let star_y = self.wave(self.star, 0.);
        let crest_y = self.wave(self.crest, PI);
        for col in 0..width {
            let px = col as f32 + 0.5;
            let x = ((px - size * 0.5) / span).clamp(0., 1.);
            let fade = (PI * x).sin().max(0.).sqrt();
            let waves = [self.wave(x, 0.), self.wave(x, PI), self.wave(x, 1.7) * 0.6];
            let sx = (px - size * 0.5 - self.star * span) / size;
            let cx = (px - size * 0.5 - self.crest * span) / size;
            let edge_x = (size * 0.5 - px.min(w - px)).max(0.);
            for row in 0..height {
                let py = row as f32 + 0.5 - h * 0.5;
                let edge = size * 0.5 - edge_x.hypot(py);
                if edge <= -0.5 {
                    continue;
                }
                let y = py / size;
                let sy = y - star_y;
                let cy = y - crest_y;
                let glow = |d: f32| 1. / (1. + d * d);
                let strand = |v: f32| {
                    let d = (y - v).abs() * size;
                    (1.25 - d).clamp(0., 1.) + 0.28 * glow(d / 2.5)
                };
                let light = glow(sx.hypot(sy) * 5.);
                let ember = glow(cx.hypot(cy) * 7.);
                let teal =
                    fade * (0.79 * strand(waves[0]) + 0.29 * strand(waves[2])) + 0.38 * light;
                let return_wave = fade * 0.61 * strand(waves[1]) + 0.43 * ember;
                // Concave four-point glint and a smaller bead on the return wave.
                let sparkle = (sx.abs().sqrt() + sy.abs().sqrt()).powi(2);
                let highlight = ((0.19 + 0.085 * pulse - sparkle) * size * 0.65 + 0.5)
                    .clamp(0., 1.)
                    + ((0.058 - cx.hypot(cy)) * size + 0.5).clamp(0., 1.);
                let rim = (1. - edge.abs()).max(0.) * (0.10 + 0.22 * light);
                let channel = |i: usize| {
                    let base = f32::from(fill[i]);
                    let a = f32::from(accent[i]);
                    let b = f32::from(secondary[i]);
                    clamp_u8(
                        base + (a - base) * (teal + rim)
                            + (b - base) * return_wave
                            + highlight * 165.,
                    )
                };
                image.put_pixel(
                    col,
                    row,
                    Rgba([
                        channel(0),
                        channel(1),
                        channel(2),
                        clamp_u8(255. * (edge + 0.5)),
                    ]),
                );
            }
        }
        image
    }
}

pub(super) const WIDTH: u16 = 10;

pub(super) fn draw_chat(frame: &mut Frame, area: Rect, fill: [u8; 3]) -> bool {
    let index = tick();
    let accent = theme_rgb().0;
    let secondary =
        [0, 1, 2].map(|i| clamp_u8(0.58 * f32::from(accent[i]) + 0.42 * f32::from(fill[i])));
    frame.render_widget(Clear, area);
    pixel_cell(frame, area, &format!("thinking-{index}"), |w, h| {
        Ribbon::new(index).image(w, h, fill, accent, secondary)
    })
}

pub(super) fn fallback() -> Vec<Span<'static>> {
    text_frame(tick())
}

fn text_frame(index: u32) -> Vec<Span<'static>> {
    let ribbon = Ribbon::new(index);
    let width = f32::from(WIDTH);
    let star = (ribbon.star * width).floor();
    (0..WIDTH)
        .map(|i| {
            let x = (f32::from(i) + 0.5) / width;
            let distance = (f32::from(i) - star).abs();
            let style = Style::default().fg(super::THEME_ACCENT);
            let glyph = if distance == 0. {
                "✦".into()
            } else {
                let mut bits = 0u32;
                for (offset, dots) in [
                    (-0.25 / width, [1, 2, 4, 64]),
                    (0.25 / width, [8, 16, 32, 128]),
                ] {
                    let row = clamp_u8(
                        (1.5 + 7. * ribbon.wave(x + offset, 0.))
                            .round()
                            .clamp(0., 3.),
                    );
                    bits |= dots[usize::from(row)];
                }
                char::from_u32(0x2800 + bits).unwrap_or('·').to_string()
            };
            use ratatui::style::Modifier;
            let style = if distance == 0. {
                style.add_modifier(Modifier::BOLD)
            } else if distance > 3. {
                style.add_modifier(Modifier::DIM)
            } else {
                style
            };
            Span::styled(glyph, style)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dotted_motion_survives_without_color() {
        let mut shapes = std::collections::HashSet::new();
        for index in 0..FRAMES {
            let cells = text_frame(index);
            assert!(
                cells
                    .iter()
                    .all(|c| c.style.fg == Some(super::super::THEME_ACCENT))
            );
            let text = cells.iter().map(|c| c.content.as_ref()).collect::<String>();
            assert_eq!(text.matches('✦').count(), 1);
            shapes.insert(text);
        }
        assert!(shapes.len() > FRAMES as usize / 2);
    }

    #[test]
    fn one_loop_has_distinct_frames_and_constant_bounds() {
        let mut seen = std::collections::HashSet::new();
        let render =
            |index| Ribbon::new(index).image(132, 36, [40; 3], [110, 185, 175], [78, 124, 113]);
        for i in 0..FRAMES {
            let image = render(i);
            assert_eq!(image[(0, 0)][3], 0);
            assert_eq!(image[(66, 18)][3], 255);
            assert!(seen.insert(image.into_raw()));
            assert_eq!(
                ratatui::text::Line::from(text_frame(i)).width(),
                usize::from(WIDTH)
            );
        }
        assert_eq!(render(0), render(FRAMES));
        assert_eq!(text_frame(0), text_frame(FRAMES));
    }
}
