//! A moonlit alpine lake. Bake the relief and stardust on resize. Only the
//! twinkling lights and their broken reflections need a clock.
use super::{Color, Frame, Instant, Rect, sat_u16};
use crate::tui::{clamp_u8, surface_rgb, theme_rgb};

struct Light {
    x: u16,
    y: u16,
    phase: f32,
    bright: bool,
}

#[derive(Default)]
pub(super) struct Night {
    size: (u16, u16, u16),
    stars: Vec<Light>,
    dust: Vec<(u16, u16, char, usize)>,
    terrain: Vec<(u16, u16, char, usize)>,
    water: Vec<Light>,
    beacon: Option<(u16, u16)>,
    start: Option<Instant>,
}

fn mix(mut v: u32) -> u32 {
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb352d);
    v ^= v >> 15;
    v.wrapping_mul(0x846ca68b) ^ (v >> 16)
}

// One cell contains two columns of four dots, numbered from the top.
fn dots(a: u8, b: u8) -> char {
    let bits = (a & 7) | ((a & 8) << 3) | ((b & 7) << 3) | ((b & 8) << 4);
    char::from_u32(0x2800 + u32::from(bits)).unwrap_or(' ')
}

impl Night {
    fn compose(&mut self, w: u16, h: u16, horizon: u16) {
        self.size = (w, h, horizon);
        self.stars.clear();
        self.terrain.clear();
        self.water.clear();
        self.dust.clear();
        self.beacon = None;
        let depth = h - horizon;
        let lake = (depth / 6).clamp(1, 4);
        let shore = h.saturating_sub(lake);
        for x in 0..w {
            let u = f32::from(x) / f32::from(w);
            // A wide, curved band of distant stardust behind the brighter stars.
            if horizon >= 6 && w >= 56 {
                let axis = f32::from(horizon) * (0.06 + 1.5 * (u - 0.76).powi(2));
                for y in 0..horizon {
                    let seed = mix(u32::from(x) << 16 | u32::from(y) | 0x8000);
                    let d = (axis - f32::from(y)).abs() / f32::from(horizon);
                    if d > 0.24 || f32::from((seed & 255) as u8) > 106. - d * 480. {
                        continue;
                    }
                    let speck = if d < 0.06 && seed & 1 == 0 {
                        '⠂'
                    } else {
                        '⠄'
                    };
                    self.dust.push((x, y, speck, if d < 0.08 { 2 } else { 1 }));
                }
            }
            if x % 9 != 0 {
                continue;
            }
            for y in (0..shore).step_by(3) {
                let seed = mix((u32::from(x) << 16) | u32::from(y));
                let sx = x.saturating_add((seed % 8) as u16);
                let sy = y.saturating_add(((seed >> 8) % 3) as u16);
                if sx >= w || sy >= shore || (sy >= horizon && sx > w / 5 && sx < w - w / 5) {
                    continue;
                }
                self.stars.push(Light {
                    x: sx,
                    y: sy,
                    phase: f32::from((seed >> 16) as u16) * 0.001,
                    bright: seed % 6 == 1,
                });
            }
        }
        if depth < 6 || w < 36 {
            return;
        }
        let beacon = w / 4;
        let mut trees = Vec::new();
        for x in 0..w {
            // Angular peaks with a broken, moonlit snow line. Sample both
            // sides of the cell separately for smooth diagonal silhouettes.
            let height = |half: f32| {
                let u = (f32::from(x) + half) / f32::from(w);
                let profile = [
                    (0.01, 0.37),
                    (0.106, 0.58),
                    (0.163, 0.36),
                    (0.32, 0.17),
                    (0.39, 0.11),
                    (0.66, 0.16),
                    (0.765, 0.39),
                    (0.843, 0.58),
                    (0.878, 0.48),
                    (0.964, 0.68),
                ]
                .into_iter()
                .map(|(p, a)| a - (p - u).abs() * 3.05)
                .fold(0.0_f32, f32::max);
                let noise = 0.019 * (u * 163.).sin() + 0.024 * (u * 87.).cos();
                clamp_u8(((profile + noise) * f32::from((depth - lake).min(28)) * 4.).round())
            };
            let (a, b) = (height(0.), height(0.5));
            let seed = mix(u32::from(x) + 47);
            let light = height(1.5) > a;
            for row in 0..a.max(b).div_ceil(4) {
                let mask =
                    |v: u8| [0, 8, 12, 14, 15][usize::from(v.saturating_sub(4 * row).min(4))];
                let (l, r) = (mask(a), mask(b));
                let snow = a.max(b) - row * 4 <= 3 + (seed % 7) as u8;
                let (glyph, tint) = if snow && light {
                    (dots(l, r), 5)
                } else if a.max(b) - row * 4 <= 4 {
                    (dots(l, r), if light { 4 } else { 3 })
                } else if light {
                    (
                        dots(15, if (seed >> (row % 12)) & 1 == 1 { 5 } else { 10 }),
                        3,
                    )
                } else {
                    ('⣿', 1)
                };
                self.terrain
                    .push((x, shore - 1 - u16::from(row), glyph, tint));
            }
            let u = f32::from(x) / f32::from(w);
            let edge = (u - 0.49).abs() * 2.;
            // Dark headlands at the lower corners frame the open water.
            let bank = super::extent(
                depth.min(22),
                edge * edge * (0.82 + 0.16 * (u * 54.).sin()) * 0.43,
            );
            for dy in 0..bank {
                self.terrain
                    .push((x, h - 1 - dy, if dy + 1 == bank { '⣤' } else { '⣿' }, 0));
            }
            if edge > 0.68 && depth >= 10 && x >= 2 && x < w - 2 && x % 5 == 2 {
                let root = h - 1 - bank;
                let pine = if seed.is_multiple_of(3) && depth >= 13 {
                    &["  ⡇  ", " ⢀⣿⡀ ", " ⣠⣿⣄ ", "⢀⣴⣿⣦⡀", "⣠⣶⣿⣶⣄"][..]
                } else {
                    &["  ⡇  ", " ⢠⣿⡄ ", " ⣴⣿⣦ "][..]
                };
                for (dy, row) in pine.iter().rev().enumerate() {
                    for (dx, c) in row.chars().enumerate() {
                        if c != ' ' {
                            trees.push((x - 2 + sat_u16(dx), root - sat_u16(dy), c, 2));
                        }
                    }
                }
            }
            for dy in bank..lake {
                let noise = mix(seed ^ u32::from(dy));
                let glint = w >= 74 && depth >= 11 && x.abs_diff(beacon) <= 1 + (noise % 5) as u16;
                if glint || noise.is_multiple_of(4) {
                    self.water.push(Light {
                        x,
                        y: h - 1 - dy,
                        phase: f32::from((noise >> 16) as u16) * 0.001,
                        bright: glint,
                    });
                }
            }
        }
        self.terrain.extend(trees);
        if w >= 74 && depth >= 11 {
            // A small lighthouse on the outcrop, with an open lantern room.
            self.beacon = Some((beacon, shore - 5));
            for (dy, row) in [
                "    ⢀⣴⣦⡀    ",
                "    ⢸ ⢸     ",
                "    ⠺⣿⠗    ",
                "     ⣿     ",
                "    ⢰⣿⡆    ",
                "⣀⣠⣤⣶⣿⣿⣿⣶⣤⣄⣀",
            ]
            .iter()
            .enumerate()
            {
                for (dx, c) in row.chars().enumerate() {
                    if c != ' ' {
                        self.terrain.push((
                            beacon - 5 + sat_u16(dx),
                            shore - 6 + sat_u16(dy),
                            c,
                            if dy == 5 { 2 } else { 4 },
                        ));
                    }
                }
            }
        }
    }

    pub(super) fn paint(&mut self, frame: &mut Frame, area: Rect, top: u16, free: &[u16]) {
        let (w, h, horizon) = (area.width, area.height, top - area.y);
        if self.size != (w, h, horizon) {
            self.compose(w, h, horizon);
        }
        let time = self
            .start
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_secs_f32();
        let base = surface_rgb();
        let (accent, _) = theme_rgb();
        let shades = [0.075, 0.14, 0.22, 0.31, 0.43, 0.56, 0.71, 0.9].map(|a| {
            let [r, g, b] = [0, 1, 2]
                .map(|i| clamp_u8(f32::from(base[i]) * (1. - a) + f32::from(accent[i]) * a));
            Color::Rgb(r, g, b)
        });
        let mut put = |x: u16, y: u16, c: char, shade: usize| {
            if x < free[usize::from(y)] {
                frame.buffer_mut()[(area.x + x, area.y + y)]
                    .set_char(c)
                    .set_fg(shades[shade]);
            }
        };
        let moon_x = w / 6;
        let moon_y = (horizon / 4).saturating_sub(1);
        let moon = w >= 64
            && horizon >= 5
            && free[usize::from(moon_y)..usize::from(moon_y + 5)]
                .iter()
                .all(|&end| end > moon_x + 10);
        let in_moon =
            |x: u16, y: u16| moon && y.abs_diff(moon_y + 2) <= 2 && x.abs_diff(moon_x + 4) < 8;
        for &(x, y, c, shade) in &self.dust {
            if !in_moon(x, y) {
                put(x, y, c, shade);
            }
        }
        for star in &self.stars {
            let (x, y) = (star.x, star.y);
            if in_moon(x, y) {
                continue;
            }
            let pulse = (time * 1.35 + star.phase).sin();
            let level = if pulse > 0.76 {
                2
            } else if pulse > -0.35 {
                1
            } else {
                0
            };
            let (c, shade) = if star.bright {
                (if level == 2 { '✦' } else { '⋆' }, 4 + level)
            } else {
                ('·', 2 + level)
            };
            put(x, y, c, shade);
        }
        if moon {
            // Two columns per row keep the outer limb round in a terminal.
            // Feather the horns and shade the inner arc toward the dark side.
            const CRESCENT: [(&str, &[usize]); 5] = [
                (" ⣠⣴⠞⠁", &[0, 6, 7, 6, 4]),
                ("⣰⣿⡏", &[6, 7, 5]),
                ("⣿⣿⣧", &[7, 7, 5]),
                ("⠹⣿⣿⣷⣤⣀⡀⢀⡠⠂", &[6, 7, 7, 6, 5, 5, 4, 4, 5, 4]),
                (" ⠙⠻⢿⣿⣿⡿⠟⠋", &[0, 5, 6, 7, 7, 7, 7, 6, 5]),
            ];
            for (dy, (row, light)) in CRESCENT.iter().enumerate() {
                for (dx, (c, &shade)) in row.chars().zip(*light).enumerate() {
                    if c != ' ' {
                        put(moon_x + sat_u16(dx), moon_y + sat_u16(dy), c, shade);
                    }
                }
            }
        }
        let phase = time % 17.;
        if phase > 8. && phase < 9.4 && w >= 72 && horizon >= 5 {
            let t = (phase - 8.) / 1.4;
            let x = w - w / 5 - super::extent(w / 3, t);
            let y = 1 + u16::from(clamp_u8((t * 3.).floor()));
            if x + 6 < free[usize::from(y)] {
                for (dx, c) in "✧⠒⠉⠁".chars().enumerate() {
                    put(x + sat_u16(dx), y, c, 7 - dx * 2);
                }
            }
        }
        for &(x, y, c, shade) in &self.terrain {
            put(x, y, c, shade);
        }
        let flash = (time * 1.45).cos().max(0.).powi(8);
        if let Some((x, y)) = self.beacon {
            put(x, y, if flash > 0.5 { '✦' } else { '•' }, 7);
        }
        for light in &self.water {
            let wave = (time * 2.1 + light.phase).sin();
            let shade = if light.bright {
                3 + usize::from(wave > 0.) + usize::from(flash > 0.5)
            } else {
                1
            };
            put(
                light.x,
                light.y,
                if wave > 0.5 {
                    '⠒'
                } else if wave < -0.5 {
                    '⠂'
                } else {
                    '⠤'
                },
                shade,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};
    #[test]
    fn lake_keeps_its_sky_clear_for_captions() {
        let mut night = Night::default();
        for (w, h) in [(24, 6), (64, 14), (110, 26), (160, 38)] {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            let mut free = vec![w; usize::from(h)];
            for occupied in [false, true] {
                if occupied {
                    free[..usize::from(h / 2)].fill(0);
                }
                term.draw(|frame| night.paint(frame, frame.area(), h / 2, &free))
                    .unwrap();
                let rows: Vec<String> = term
                    .backend()
                    .buffer()
                    .content
                    .chunks(usize::from(w))
                    .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
                    .collect();
                if occupied {
                    assert!(
                        rows[..usize::from(h / 2)]
                            .iter()
                            .all(|s| s.trim().is_empty())
                    );
                } else if w >= 110 {
                    assert!(rows.iter().any(|s| s.contains("⠻⢿⣿⣿⡿⠟")));
                    assert!(rows.iter().any(|s| s.contains("⠺⣿⠗")));
                }
            }
        }
    }
}
