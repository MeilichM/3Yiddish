//! Original terminal artwork. The pixel logo and smooth controls share the terminal palette.
use image::{Rgba, RgbaImage};

type Rgb = [u8; 3];

fn glyph(letter: char) -> [&'static str; 7] {
    match letter {
        '3' => [
            "####.", "....#", "....#", ".###.", "....#", "....#", "####.",
        ],
        'Y' => [
            "#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#..",
        ],
        'I' => ["###", ".#.", ".#.", ".#.", ".#.", ".#.", "###"],
        'D' => [
            "####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####.",
        ],
        'S' => [
            ".####", "#....", "#....", ".###.", "....#", "....#", "####.",
        ],
        'G' => [
            ".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".###.",
        ],
        'C' => [
            ".###.", "#...#", "#....", "#....", "#....", "#...#", ".###.",
        ],
        'P' => [
            "####.", "#...#", "#...#", "####.", "#....", "#....", "#....",
        ],
        'U' => [
            "#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
        ],
        'O' => [
            ".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
        ],
        'N' => [
            "#...#", "##..#", "##..#", "#.#.#", "#..##", "#..##", "#...#",
        ],
        'T' => [
            "#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#..",
        ],
        'R' => [
            "####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#",
        ],
        'B' => [
            "####.", "#...#", "#...#", "####.", "#...#", "#...#", "####.",
        ],
        'E' => [
            "#####", "#....", "#....", "####.", "#....", "#....", "#####",
        ],
        _ => [
            "#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
        ],
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0.0..=255.0 before converting to u8"
)]
fn clamp_u8(value: f32) -> u8 {
    value.clamp(0.0, 255.0) as u8
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped non-negative pixel coordinate fits u32"
)]
fn clamp_u32(value: f32) -> u32 {
    value.clamp(0.0, u32::MAX as f32) as u32
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "clamped image overlay coordinate fits i64"
)]
fn clamp_i64(value: f32) -> i64 {
    value.clamp(i64::MIN as f32, i64::MAX as f32) as i64
}

fn alpha_16(inside: u32) -> u8 {
    u8::try_from(inside.min(16) * 255 / 16).unwrap_or(255)
}

fn shade(color: Rgb, factor: f32) -> Rgba<u8> {
    let c = |v: u8| clamp_u8(f32::from(v) * factor);
    Rgba([c(color[0]), c(color[1]), c(color[2]), 255])
}

/// Flat pixels; `depth` adds a dark drop shadow that many pixels down and right.
fn finish(face: &[Vec<Option<Rgb>>], depth: u32) -> RgbaImage {
    let h = u32::try_from(face.len()).unwrap_or(u32::MAX);
    let w = u32::try_from(face[0].len()).unwrap_or(u32::MAX);
    let at = |x: u32, y: u32| face[y as usize][x as usize];
    let mut image = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            if let Some(color) = at(x, y) {
                image.put_pixel(x, y, shade(color, 1.0));
                for d in 1..=depth {
                    if x + d < w && y + d < h && at(x + d, y + d).is_none() {
                        image.put_pixel(x + d, y + d, shade(color, 0.35));
                    }
                }
            }
        }
    }
    image
}

/// "3YIDDISH": the 3 in `record`, the letters in `accent`.
pub fn logo(accent: Rgb, record: Rgb) -> RgbaImage {
    let word = "3YIDDISH";
    let width: usize = word.chars().map(|c| glyph(c)[0].len() + 1).sum::<usize>() - 1;
    let mut face = vec![vec![None; width * 2]; 14];
    let mut x = 0;
    for letter in word.chars() {
        let rows = glyph(letter);
        let color = if letter == '3' { record } else { accent };
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.chars().enumerate() {
                if v == '#' {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        face[r * 2 + dy][(x + c) * 2 + dx] = Some(color);
                    }
                }
            }
        }
        x += rows[0].len() + 1;
    }
    finish(&face, 0)
}

/// An icon inside a thin rounded box of `size` pixels (16 or more): the button look.
pub fn tile(name: &str, color: Rgb, size: u32) -> RgbaImage {
    let mut image = RgbaImage::new(size, size);
    let edge = shade(color, 0.55);
    for i in 1..size - 1 {
        for (x, y) in [(i, 0), (i, size - 1), (0, i), (size - 1, i)] {
            image.put_pixel(x, y, edge);
        }
    }
    Icon::named(name).paint(&mut image, size as f32 * 0.78, color);
    image
}

/// One end of a message bubble, the size of a screen cell: a filled cell whose outer corners
/// are rounded (smoothly, by sampling each pixel 4x4) at the top and/or bottom.
pub fn cap(width: u32, height: u32, color: Rgb, left: bool, top: bool, bottom: bool) -> RgbaImage {
    let radius = (width as f32).min(height as f32 / 2.0);
    let mut image = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let mut inside = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    // Mirror so the rounded side is always at x = 0.
                    let px = (x as f32 + (sx as f32 + 0.5) / 4.0).min(width as f32);
                    let px = if left { px } else { width as f32 - px };
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                    let corner = if top && py < radius {
                        Some(radius)
                    } else if bottom && py > height as f32 - radius {
                        Some(height as f32 - radius)
                    } else {
                        None
                    };
                    let out = corner
                        .is_some_and(|cy| px < radius && (px - radius).hypot(py - cy) > radius);
                    inside += u32::from(!out);
                }
            }
            image.put_pixel(x, y, Rgba([color[0], color[1], color[2], alpha_16(inside)]));
        }
    }
    image
}

/// A corner of a fat bubble: a cell filled only in the half that touches the bubble (the lower
/// half for a top corner), with the outer corner of that half rounded.
pub fn half_cap(width: u32, height: u32, color: Rgb, left: bool, top: bool) -> RgbaImage {
    let half = height as f32 / 2.0;
    let radius = (width as f32).min(half);
    let mut image = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let mut inside = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                    let px = if left { px } else { width as f32 - px };
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                    // Distance into the filled half, measured from its outer edge.
                    let depth = if top { py - half } else { half - py };
                    let filled = depth >= 0.0
                        && !(px < radius
                            && depth < radius
                            && (px - radius).hypot(depth - radius) > radius);
                    inside += u32::from(filled);
                }
            }
            image.put_pixel(x, y, Rgba([color[0], color[1], color[2], alpha_16(inside)]));
        }
    }
    image
}

/// A filled rectangle with smoothly rounded corners (each pixel sampled 4x4) on a clear canvas.
fn plate(
    (width, height): (u32, u32),
    (left, top): (f32, f32),
    (wide, tall): (f32, f32),
    radius: f32,
    fill: Rgb,
) -> RgbaImage {
    let mut image = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let mut inside = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0 - left;
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0 - top;
                    // Fold onto one corner.
                    let (fx, fy) = (px.min(wide - px), py.min(tall - py));
                    let filled = fx >= 0.0
                        && fy >= 0.0
                        && !(fx < radius
                            && fy < radius
                            && (fx - radius).hypot(fy - radius) > radius);
                    inside += u32::from(filled);
                }
            }
            image.put_pixel(x, y, Rgba([fill[0], fill[1], fill[2], alpha_16(inside)]));
        }
    }
    image
}

/// Controls for toolbars, messages and voice notes. Strokes use a 16-unit grid with rounded joins.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Icon {
    Plus,
    Close,
    Mic,
    Live,
    Stop,
    Send,
    Phone,
    Heart,
    HeartOpen,
    Page,
    Chat,
    Cpu,
    Gpu,
    Whisper,
    Omni,
    SignIn,
    Profile,
    Hosted,
    Local,
    Private,
    Model,
    Copy,
    Check,
    Edit,
    Play,
    Pause,
    Retry,
    Export,
}

impl Icon {
    fn named(name: &str) -> Self {
        match name {
            "plus" => Self::Plus,
            "mic" => Self::Mic,
            "live" => Self::Live,
            "stop" => Self::Stop,
            "send" => Self::Send,
            "phone" => Self::Phone,
            "heart" => Self::Heart,
            "heart-open" => Self::HeartOpen,
            "page" => Self::Page,
            "chat" => Self::Chat,
            "cpu" => Self::Cpu,
            "gpu" => Self::Gpu,
            "whisper" => Self::Whisper,
            "omni" => Self::Omni,
            "sign-in" => Self::SignIn,
            "profile" => Self::Profile,
            "hosted" => Self::Hosted,
            "local" => Self::Local,
            "private" => Self::Private,
            "model" => Self::Model,
            "refresh" => Self::Retry,
            "download" => Self::Export,
            "play" => Self::Play,
            "pause" => Self::Pause,
            "check" => Self::Check,
            _ => Self::Close, // close or an unknown control
        }
    }

    fn ink(self, x: f32, y: f32) -> bool {
        use Icon::*;
        let stroke = |points: &[(f32, f32)]| {
            points.windows(2).any(|pair| {
                let (a, b) = pair[0];
                let (dx, dy) = (pair[1].0 - a, pair[1].1 - b);
                let t = (((x - a) * dx + (y - b) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                (x - a - t * dx).hypot(y - b - t * dy) < 0.93
            })
        };
        let (dx, dy) = (x - 8., y - 8.);
        let rounded = |half_w: f32, half_h: f32, r: f32| {
            let (u, v) = (dx.abs() - half_w + r, dy.abs() - half_h + r);
            u.max(0.).hypot(v.max(0.)) + u.max(v).min(0.) - r
        };
        match self {
            Plus => stroke(&[(2., 8.), (14., 8.)]) || stroke(&[(8., 2.), (8., 14.)]),
            Close => stroke(&[(3., 3.), (13., 13.)]) || stroke(&[(13., 3.), (3., 13.)]),
            Mic => {
                let capsule = dx.hypot(((dy + 2.).abs() - 2.25).max(0.));
                (capsule - 2.15).abs() < 0.9
                    || (y >= 7. && (dx.hypot(y - 7.) - 5.25).abs() < 0.9)
                    || stroke(&[(8., 12.), (8., 14.5)])
            }
            Live => {
                let radius = dx.hypot(dy);
                radius < 1.65
                    || (dx.abs() > dy.abs() * 1.15
                        && ((radius - 4.1).abs() < 0.78 || (radius - 7.).abs() < 0.8))
            }
            Stop => rounded(4.35, 4.35, 1.35) <= 0.,
            Send => {
                stroke(&[(1.6, 6.6), (14.4, 1.6), (9.4, 14.4), (7., 9.), (1.6, 6.6)])
                    || stroke(&[(7., 9.), (14., 2.)])
            }
            Phone => rounded(4.25, 6.45, 1.7).abs() < 0.9 || stroke(&[(7., 12.), (9., 12.)]),
            Heart | HeartOpen => {
                let u = dx.abs();
                let v = y - 6.;
                // At the notch, round the join between the two lobes.
                let notch = (3.45_f32.powi(2) - 3.1_f32.powi(2)).sqrt();
                let distance = if v < 0. && -v * 3.1 < (3.1 - u) * notch {
                    -u.hypot(v + notch)
                } else if v > u - 3.1 {
                    (u + v - 3.1) * std::f32::consts::FRAC_1_SQRT_2 - 3.45
                } else {
                    (u - 3.1).hypot(v) - 3.45
                };
                if matches!(self, Heart) {
                    distance < 0.75
                } else {
                    distance.abs() < 0.85
                }
            }
            Page => {
                stroke(&[
                    (9., 1.5),
                    (4., 1.5),
                    (3., 2.5),
                    (3., 13.5),
                    (4., 14.5),
                    (12., 14.5),
                    (13., 13.5),
                    (13., 5.5),
                    (9., 1.5),
                    (9., 5.5),
                    (13., 5.5),
                ]) || stroke(&[(6., 8.5), (10., 8.5)])
                    || stroke(&[(6., 11.5), (9., 11.5)])
            }
            Chat => {
                stroke(&[
                    (3., 2.5),
                    (13., 2.5),
                    (14.5, 4.),
                    (14.5, 10.),
                    (13., 11.5),
                    (7., 11.5),
                    (3., 14.3),
                    (3., 11.5),
                    (1.5, 10.),
                    (1.5, 4.),
                    (3., 2.5),
                ]) || (dx.abs() - 3.).hypot(y - 7.) < 1.
                    || dx.hypot(y - 7.) < 1.
            }
            Cpu => {
                rounded(4.5, 4.5, 1.2).abs() < 0.85
                    || rounded(2., 2., 0.65) < 0.
                    || ((3.5..7.25).contains(&dx.abs()) && (dy.abs() - 2.).abs() < 0.85)
                    || ((3.5..7.25).contains(&dy.abs()) && (dx.abs() - 2.).abs() < 0.85)
            }
            Gpu => {
                rounded(6.5, 4.25, 1.2).abs() < 0.85
                    || ((x - 5.8).hypot(dy) - 1.8).abs() < 0.78
                    || stroke(&[(10., 6.6), (11.5, 6.6)])
                    || stroke(&[(10., 9.4), (11.5, 9.4)])
                    || stroke(&[(5., 14.5), (10., 14.5)])
            }
            Whisper => stroke(&[(1.5, 3.), (4.5, 13.), (8., 6.), (11.5, 13.), (14.5, 3.)]),
            Omni => {
                (y < 11.5 && (dx.hypot(y - 7.) - 5.4).abs() < 0.95)
                    || stroke(&[(2., 13.5), (5., 13.5), (5., 11.5)])
                    || stroke(&[(11., 11.5), (11., 13.5), (14., 13.5)])
            }
            SignIn | Profile => {
                let head = ((x - 6.).hypot(y - 4.6) - 3.).abs() < 0.88;
                let shoulder = x < 7.2 && y < 14.4 && ((x - 6.).hypot(y - 14.8) - 4.9).abs() < 0.9;
                head || shoulder
                    || if matches!(self, SignIn) {
                        stroke(&[(9.5, 11.5), (14.5, 11.5)]) || stroke(&[(12., 9.), (12., 14.)])
                    } else {
                        stroke(&[(9.5, 12.), (11.4, 14.), (15., 9.5)])
                    }
            }
            Hosted => {
                // Outline the union of the cloud lobes, leaving the middle open.
                let cloud = ((x - 7.).hypot(y - 7.) - 4.7)
                    .min((x - 11.4).hypot(y - 9.6) - 3.5)
                    .min((x - 4.2).hypot(y - 10.) - 3.1)
                    .min(((x - 7.8).abs() - 3.6).max((y - 10.).abs() - 3.1));
                cloud.abs() < 0.86
            }
            Local => {
                stroke(&[
                    (2., 2.5),
                    (14., 2.5),
                    (14.8, 3.3),
                    (14.8, 10.2),
                    (14., 11.),
                    (2., 11.),
                    (1.2, 10.2),
                    (1.2, 3.3),
                    (2., 2.5),
                ]) || stroke(&[(8., 11.), (8., 14.)])
                    || stroke(&[(5., 14.), (11., 14.)])
            }
            Private => {
                (y <= 7.
                    && ((dx.hypot(y - 5.) - 3.4).abs() < 0.85 && y <= 5.
                        || y >= 5. && (dx.abs() - 3.4).abs() < 0.85))
                    || stroke(&[(3., 7.), (13., 7.), (13., 14.), (3., 14.), (3., 7.)])
                    || stroke(&[(8., 10.), (8., 11.3)])
            }
            Model => {
                stroke(&[(1.5, 5.), (8., 1.7), (14.5, 5.), (8., 8.3), (1.5, 5.)])
                    || [8., 11.]
                        .iter()
                        .any(|&top| stroke(&[(1.5, top), (8., top + 3.3), (14.5, top)]))
            }
            Copy => {
                stroke(&[(3., 10.), (2., 9.), (2., 3.), (3., 2.), (9., 2.), (10., 3.)])
                    || stroke(&[
                        (6., 7.),
                        (7., 6.),
                        (13., 6.),
                        (14., 7.),
                        (14., 13.),
                        (13., 14.),
                        (7., 14.),
                        (6., 13.),
                        (6., 7.),
                    ])
            }
            Check => stroke(&[(2., 8.), (6., 12.), (14., 4.)]),
            Edit => {
                stroke(&[
                    (2., 14.),
                    (3., 10.),
                    (11., 2.),
                    (12., 2.),
                    (14., 4.),
                    (14., 5.),
                    (6., 13.),
                    (2., 14.),
                ]) || stroke(&[(9., 4.), (12., 7.)])
            }
            Play => x >= 4. && x + 1.65 * (y - 8.).abs() <= 14.,
            Pause => (2.5..13.5).contains(&y) && ((x - 8.).abs() - 3.).abs() < 1.5,
            Retry => {
                (((x - 8.).hypot(y - 8.) - 5.65).abs() < 1. && (x >= 7. || y < 7. || y > 10.))
                    || stroke(&[(2., 2.), (2., 6.), (6., 6.)])
            }
            Export => {
                stroke(&[(8., 2.), (8., 10.)])
                    || stroke(&[(4., 6.5), (8., 10.5), (12., 6.5)])
                    || stroke(&[
                        (2., 11.),
                        (2., 13.),
                        (3., 14.),
                        (13., 14.),
                        (14., 13.),
                        (14., 11.),
                    ])
            }
        }
    }

    pub(crate) fn render(self, width: u32, height: u32, ink: Rgb, fill: Rgb) -> RgbaImage {
        let w = width as f32;
        let h = height as f32;
        let mut image = plate(
            (width, height),
            (w * 0.05, h * 0.06),
            (w * 0.9, h * 0.88),
            h * 0.31,
            fill,
        );
        self.paint(&mut image, w.min(h) * 0.72, ink);
        image
    }
    fn paint(self, image: &mut RgbaImage, size: f32, ink: Rgb) {
        let (w, h) = (image.width() as f32, image.height() as f32);
        let scale = 16. / size.max(1.);

        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let mut count = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let coord = |p: u32, s: i32, size: f32| {
                        8. + (p as f32 + (s as f32 + 0.5) / 4. - size / 2.) * scale
                    };
                    count += u32::from(self.ink(coord(x, sx, w), coord(y, sy, h)));
                }
            }
            if count > 0 {
                use image::Pixel;
                pixel.blend(&Rgba([ink[0], ink[1], ink[2], alpha_16(count)]));
            }
        }
    }
}

/// A round button: a filled rounded square two thirds of the canvas tall, centered, with the
/// icon sampled directly at the terminal resolution.
pub fn button(width: u32, height: u32, name: &str, color: Rgb, fill: Rgb) -> RgbaImage {
    let tile = (height * 2 / 3).min(width) as f32;
    let (left, top) = ((width as f32 - tile) / 2.0, (height as f32 - tile) / 2.0);
    let mut image = plate(
        (width, height),
        (left, top),
        (tile, tile),
        tile * 0.32,
        fill,
    );
    Icon::named(name).paint(&mut image, tile * 0.63, color);
    image
}

/// The background of a piece of a fat bubble: three rows tall, filled in the middle two
/// thirds (the text row plus half a row either side), clear above and below.
fn band(width: u32, height: u32, background: Rgb) -> RgbaImage {
    let mut image = RgbaImage::new(width, height);
    for y in height / 6..height - height / 6 {
        for x in 0..width {
            image.put_pixel(x, y, shade(background, 1.0));
        }
    }
    image
}

/// An icon inside a fat bubble, centered.
pub fn icon_on(width: u32, height: u32, name: &str, color: Rgb, background: Rgb) -> RgbaImage {
    let mut image = band(width, height, background);
    Icon::named(name).paint(
        &mut image,
        (height as f32 * 0.43).min(width as f32 * 0.87),
        color,
    );
    image
}

/// A voice note's wave inside a fat bubble: thin bars centered on the line, the first
/// `done` (0 to 1) of them in `played`, the rest in `rest`. With no peaks (an attached file)
/// it is a slider: a line with a round knob.
pub fn wave(
    width: u32,
    height: u32,
    peaks: &[u8],
    done: f32,
    (played, rest, background): (Rgb, Rgb, Rgb),
) -> RgbaImage {
    let mut image = band(width, height, background);
    let middle = height as f32 / 2.0;
    if peaks.is_empty() {
        let knob = clamp_i64(done.clamp(0.0, 1.0) * (width as f32 - 8.0) + 4.0);
        let mid = clamp_u32(middle);
        for x in 2..width.saturating_sub(2) {
            let color = if i64::from(x) < knob { played } else { rest };
            for y in mid.saturating_sub(1)..=mid {
                image.put_pixel(x, y, shade(color, 1.0));
            }
        }
        for y in 0..height {
            for x in 0..width {
                let d = ((i64::from(x) - knob) as f32).hypot(y as f32 + 0.5 - middle);
                if d <= 4.5 {
                    image.put_pixel(x, y, shade(played, 1.0));
                }
            }
        }
        return image;
    }
    // Bars 3 pixels wide, 2 apart.
    let count = (width / 5).max(1);
    for i in 0..count {
        let level = three_yiddish_client::playback::bar_peak(peaks, i as usize, count as usize)
            .unwrap_or_default();
        let tall = (level as f32 / 255.0 * (height as f32 * 2.0 / 3.0 - 10.0)).max(3.0);
        let color = if (i as f32 + 0.5) / count as f32 <= done {
            played
        } else {
            rest
        };
        let (top, bottom) = (
            clamp_u32(middle - tall / 2.0),
            clamp_u32(middle + tall / 2.0),
        );
        for y in top..bottom.min(height) {
            for dx in 0..3 {
                // Clip the corners so each bar has soft ends.
                let end = y == top || y + 1 == bottom;
                if end && dx != 1 && tall > 4.0 {
                    continue;
                }
                let x = i * 5 + 1 + dx;
                if x < width {
                    image.put_pixel(x, y, shade(color, 1.0));
                }
            }
        }
    }
    image
}

/// One end of a fat bar, one cell wide and three rows tall: filled in the middle two thirds
/// with both outer corners rounded, clear above and below.
pub fn bar_end(width: u32, height: u32, color: Rgb, left: bool) -> RgbaImage {
    let (top, bottom) = (height as f32 / 6.0, height as f32 * 5.0 / 6.0);
    let radius = (width as f32).min((bottom - top) / 2.0);
    let mut image = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let mut inside = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                    let px = if left { px } else { width as f32 - px };
                    let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                    // Distance from the nearer horizontal edge of the bar.
                    let depth = (py - top).min(bottom - py);
                    let filled = depth >= 0.0
                        && !(px < radius
                            && depth < radius
                            && (px - radius).hypot(depth - radius) > radius);
                    inside += u32::from(filled);
                }
            }
            image.put_pixel(x, y, Rgba([color[0], color[1], color[2], alpha_16(inside)]));
        }
    }
    image
}

#[cfg(test)]
mod tests {
    #[test]
    fn message_buttons_have_distinct_readable_marks_and_clear_corners() {
        use super::Icon::*;
        for (w, h) in [(18, 12), (27, 19), (48, 32)] {
            let mut seen = std::collections::HashSet::new();
            for icon in [Copy, Edit, Play, Pause, Retry, Export, Check] {
                let image = icon.render(w, h, [255; 3], [0; 3]);
                assert_eq!(image[(0, 0)][3], 0);
                assert!(image.pixels().filter(|p| p[0] > 128).count() > 5);
                assert!(seen.insert(image.into_raw()));
            }
        }
    }
    #[test]
    fn art_has_pixels() {
        let logo = super::logo([0, 255, 255], [255, 0, 0]);
        assert_eq!(logo.dimensions(), (86, 14));
        assert!(logo.pixels().any(|p| p[3] > 0));
        let mut seen = std::collections::HashSet::new();
        for name in [
            "page",
            "chat",
            "live",
            "check",
            "download",
            "pause",
            "play",
            "plus",
            "mic",
            "stop",
            "send",
            "refresh",
            "phone",
            "close",
            "gpu",
            "cpu",
            "whisper",
            "omni",
            "sign-in",
            "profile",
            "hosted",
            "local",
            "private",
            "model",
            "heart",
            "heart-open",
        ] {
            let icon = super::button(45, 57, name, [255; 3], [0; 3]);
            assert_eq!(icon[(0, 0)][3], 0);
            assert!(icon.pixels().filter(|p| p[0] > 128).count() > 50, "{name}");
            assert!(seen.insert(icon.into_raw()), "duplicate icon {name}");
            assert_eq!(super::tile(name, [255; 3], 20).dimensions(), (20, 20));
        }
    }
}
