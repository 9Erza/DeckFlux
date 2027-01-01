//! Our own graphic faces of live tiles. Everything is made of rounded strokes
//! and rounded boxes, so it stays sharp on any key size and needs no pictures.

use ab_glyph::FontVec;
use image::RgbaImage;

use crate::tile::{ALARM, Page, Typeface, blend, centred, wrap};

#[derive(Clone, Debug, PartialEq)]
pub enum Art {
    /// A calendar sheet.
    Page(Page),
    /// The same day without the paper.
    Big(Page),
    Analog {
        hour: u32,
        minute: u32,
        second: Option<u32>,
    },
    /// The hour over the minutes.
    Stack {
        hour: u32,
        minute: u32,
    },
    /// Two cards of a flip clock.
    Flip {
        hour: u32,
        minute: u32,
    },
    /// A ring with the time in it; `part` of it is lit, out of 100.
    Dial {
        part: u8,
        text: String,
    },
    /// A drawn sky with the temperature under it.
    Weather {
        code: u8,
        text: String,
    },
    /// A gauge with a needle, out of 100.
    Needle {
        percent: u8,
        text: String,
    },
}

const WHITE: [u8; 3] = [255; 3];
const GREY: [u8; 3] = [60, 60, 66];
const DIM: [u8; 3] = [161, 161, 170];
const PAPER: [u8; 3] = [244, 244, 245];
const INK: [u8; 3] = [24, 24, 27];
const SUN: [u8; 3] = [251, 191, 36];
const CLOUD: [u8; 3] = [212, 212, 216];
const RAIN: [u8; 3] = [96, 165, 250];

/// The middle square of a screen, which the faces are drawn in. Places in it are
/// given out of 1.
struct Canvas<'a> {
    image: &'a mut RgbaImage,
    left: f32,
    top: f32,
    side: f32,
}

impl<'a> Canvas<'a> {
    /// `caption` leaves the foot of the screen free for the key's label.
    fn new(image: &'a mut RgbaImage, caption: bool) -> Self {
        let (width, height) = (image.width() as f32, image.height() as f32);
        let side = width.min(height) * if caption { 0.7 } else { 0.98 };
        let top = if caption { height * 0.02 } else { (height - side) / 2.0 };
        Self { image, left: (width - side) / 2.0, top, side }
    }

    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.left + x * self.side, self.top + y * self.side)
    }

    /// A stroke with round ends; from a point to itself it is a disc.
    fn stroke(&mut self, from: (f32, f32), to: (f32, f32), radius: f32, color: [u8; 3]) {
        let (a, b, r) = (self.at(from.0, from.1), self.at(to.0, to.1), radius * self.side);
        capsule(self.image, a, b, r, color);
    }

    fn disc(&mut self, center: (f32, f32), radius: f32, color: [u8; 3]) {
        self.stroke(center, center, radius, color);
    }

    /// A rounded box from its top left to its bottom right corner.
    fn slab(&mut self, from: (f32, f32), to: (f32, f32), radius: f32, color: [u8; 3]) {
        // Half a pixel at least, or a square corner would leave its edges faint.
        let r = (radius * self.side).max(0.5);
        let (a, b) = (self.at(from.0, from.1), self.at(to.0, to.1));
        for y in a.1 as i32..=b.1 as i32 {
            for x in a.0 as i32..=b.0 as i32 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let dx = ((px - (a.0 + b.0) / 2.0).abs() - ((b.0 - a.0) / 2.0 - r)).max(0.0);
                let dy = ((py - (a.1 + b.1) / 2.0).abs() - ((b.1 - a.1) / 2.0 - r)).max(0.0);
                if px >= a.0 && px <= b.0 && py >= a.1 && py <= b.1 {
                    blend(self.image, x, y, color, r - dx.hypot(dy) + 0.5);
                }
            }
        }
    }

    /// A line of text in the middle, its baseline at `y` and no wider than `room`.
    fn text(&mut self, font: &FontVec, text: &str, size: f32, y: f32, room: f32, color: [u8; 3]) {
        let (at, side) = (self.at(0.5, y), self.side);
        centred(self.image, font, text, side * size, at, side * room, color);
    }

    /// Part of a circle, clockwise from `from` for `turns` whole turns.
    #[allow(clippy::too_many_arguments)]
    fn arc(
        &mut self,
        center: (f32, f32),
        radius: f32,
        thick: f32,
        from: f32,
        turns: f32,
        color: [u8; 3],
    ) {
        let (cx, cy) = self.at(center.0, center.1);
        let (outer, inner) = (radius * self.side, (radius - thick) * self.side);
        for y in (cy - outer) as i32..=(cy + outer) as i32 {
            for x in (cx - outer) as i32..=(cx + outer) as i32 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let r = dx.hypot(dy);
                let turn = (dx.atan2(-dy) / std::f32::consts::TAU - from).rem_euclid(1.0);
                if turn < turns {
                    let cover = (outer - r).clamp(0.0, 1.0) * (r - inner).clamp(0.0, 1.0);
                    blend(self.image, x, y, color, cover);
                }
            }
        }
    }
}

fn capsule(image: &mut RgbaImage, a: (f32, f32), b: (f32, f32), r: f32, color: [u8; 3]) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = (dx * dx + dy * dy).max(1e-6);
    for y in (a.1.min(b.1) - r) as i32..=(a.1.max(b.1) + r + 1.0) as i32 {
        for x in (a.0.min(b.0) - r) as i32..=(a.0.max(b.0) + r + 1.0) as i32 {
            let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
            let t = ((px * dx + py * dy) / length).clamp(0.0, 1.0);
            blend(image, x, y, color, r - (px - t * dx).hypot(py - t * dy) + 0.5);
        }
    }
}

/// Where a hand of `length` points after `turn` of the way round.
fn hand(center: (f32, f32), turn: f32, length: f32) -> (f32, f32) {
    let angle = turn * std::f32::consts::TAU;
    (center.0 + angle.sin() * length, center.1 - angle.cos() * length)
}

/// `color` is for the main text, `accent` for what the eye should find first.
pub fn draw(
    image: &mut RgbaImage,
    art: &Art,
    font: &FontVec,
    typeface: Typeface,
    color: [u8; 3],
    accent: Option<[u8; 3]>,
    caption: bool,
) {
    let lit = accent.unwrap_or(crate::tile::ACCENT);
    let mut c = Canvas::new(image, caption);
    let number = |c: &mut Canvas, text: &str, size, y, room, color| {
        if typeface == Typeface::Segment {
            segments(c, text, size, y, room, color);
        } else {
            c.text(font, text, size, y, room, color);
        }
    };
    match art {
        Art::Page(page) => sheet(&mut c, font, page, accent),
        Art::Big(page) => {
            let band = accent.filter(|_| !page.free).unwrap_or(page.band);
            c.text(font, &page.weekday, 0.16, 0.19, 0.94, band);
            number(
                &mut c,
                &page.day.to_string(),
                0.64,
                0.68,
                0.94,
                if page.free { band } else { color },
            );
            let foot = page.occasion.as_deref().unwrap_or(&page.month);
            c.text(font, foot, 0.15, 0.90, 0.96, if page.occasion.is_some() { band } else { DIM });
        }
        Art::Analog { hour, minute, second } => {
            let mid = (0.5, 0.5);
            c.disc(mid, 0.48, [32, 32, 38]);
            for tick in 0..12 {
                let turn = tick as f32 / 12.0;
                let (length, thick) = if tick % 3 == 0 { (0.35, 0.018) } else { (0.40, 0.01) };
                c.stroke(hand(mid, turn, length), hand(mid, turn, 0.43), thick, DIM);
            }
            let minutes = *minute as f32 + second.unwrap_or(0) as f32 / 60.0;
            let hours = (*hour % 12) as f32 + minutes / 60.0;
            c.stroke(mid, hand(mid, hours / 12.0, 0.23), 0.035, color);
            c.stroke(mid, hand(mid, minutes / 60.0, 0.36), 0.025, color);
            if let Some(second) = second {
                let turn = *second as f32 / 60.0;
                c.stroke(hand(mid, turn + 0.5, 0.08), hand(mid, turn, 0.40), 0.011, lit);
            }
            c.disc(mid, 0.045, lit);
        }
        Art::Stack { hour, minute } => {
            number(&mut c, &format!("{hour:02}"), 0.56, 0.46, 0.9, color);
            number(&mut c, &format!("{minute:02}"), 0.56, 0.95, 0.9, lit);
        }
        Art::Flip { hour, minute } => {
            for (value, left) in [(hour, 0.02), (minute, 0.52)] {
                c.slab((left, 0.22), (left + 0.46, 0.78), 0.08, [39, 39, 46]);
                let text = format!("{value:02}");
                let (at, side) = (c.at(left + 0.23, 0.635), c.side);
                if typeface == Typeface::Segment {
                    segmented(c.image, &text, side * 0.34, at, side * 0.4, color);
                } else {
                    centred(c.image, font, &text, side * 0.37, at, side * 0.4, color);
                }
                c.stroke((left, 0.5), (left + 0.46, 0.5), 0.007, [12, 12, 14]);
            }
        }
        Art::Dial { part, text } => {
            c.arc((0.5, 0.5), 0.49, 0.08, 0.0, 1.0, GREY);
            c.arc((0.5, 0.5), 0.49, 0.08, 0.0, f32::from(*part) / 100.0, lit);
            number(&mut c, text, 0.34, 0.62, 0.7, color);
        }
        Art::Weather { code, text } => {
            sky(&mut c, *code);
            number(&mut c, text, 0.36, 0.95, 0.94, color);
        }
        Art::Needle { percent, text } => {
            let mid = (0.5, 0.52);
            // Three quarters of a circle, open at the foot.
            let turns = 0.75 * f32::from((*percent).min(100)) / 100.0;
            c.arc(mid, 0.48, 0.09, 0.625, 0.75, GREY);
            c.arc(mid, 0.48, 0.09, 0.625, turns, lit);
            c.stroke(mid, hand(mid, 0.625 + turns, 0.33), 0.022, color);
            c.disc(mid, 0.06, color);
            number(&mut c, text, 0.22, 0.94, 0.7, color);
        }
    }
}

/// The month on a coloured top, the day large below, and the weekday or, on a
/// special day, its name at the foot.
fn sheet(c: &mut Canvas, font: &FontVec, page: &Page, accent: Option<[u8; 3]>) {
    // A day off keeps its red whatever colour is chosen.
    let band = accent.filter(|_| !page.free).unwrap_or(page.band);
    c.slab((0.02, 0.02), (0.98, 0.98), 0.16, PAPER);
    // The coloured top: rounded above, straight below.
    c.slab((0.02, 0.02), (0.98, 0.34), 0.16, band);
    c.slab((0.02, 0.20), (0.98, 0.28), 0.0, band);
    c.slab((0.02, 0.28), (0.98, 0.36), 0.0, PAPER);
    c.text(font, &page.month, 0.17, 0.21, 0.88, WHITE);
    let number = if page.free { band } else { INK };
    let name = page.occasion.as_deref().map(|n| wrap(n, 2, |l| l.chars().count() <= 13));
    // A name on two lines takes some room from the number.
    let (size, baseline) = match &name {
        Some(lines) if lines.len() > 1 => (0.42, 0.63),
        _ => (0.50, 0.70),
    };
    c.text(font, &page.day.to_string(), size, baseline, 0.88, number);
    match name {
        None => c.text(font, &page.weekday, 0.15, 0.89, 0.88, [82, 82, 91]),
        Some(lines) => {
            let first = if lines.len() > 1 { 0.78 } else { 0.88 };
            for (row, line) in lines.iter().enumerate() {
                c.text(font, line, 0.14, first + row as f32 * 0.15, 0.88, band);
            }
        }
    }
}

/// The weather of a WMO code, in the upper part of the square.
fn sky(c: &mut Canvas, code: u8) {
    let sun = |c: &mut Canvas, at: (f32, f32), size: f32| {
        c.disc(at, size, SUN);
        for ray in 0..8 {
            let turn = ray as f32 / 8.0;
            c.stroke(hand(at, turn, size * 1.4), hand(at, turn, size * 1.75), size * 0.13, SUN);
        }
    };
    let cloud = |c: &mut Canvas, color| {
        c.disc((0.38, 0.33), 0.11, color);
        c.disc((0.53, 0.26), 0.16, color);
        c.disc((0.67, 0.34), 0.10, color);
        c.stroke((0.34, 0.37), (0.68, 0.37), 0.075, color);
    };
    let drop = |c: &mut Canvas, x: f32| c.stroke((x, 0.50), (x - 0.04, 0.58), 0.022, RAIN);
    match code {
        0 => sun(c, (0.5, 0.29), 0.15),
        1 | 2 => {
            sun(c, (0.36, 0.22), 0.11);
            cloud(c, CLOUD);
        }
        45 | 48 => {
            for (row, (from, to)) in
                [(0.25, 0.70), (0.31, 0.76), (0.22, 0.66), (0.33, 0.72)].into_iter().enumerate()
            {
                let y = 0.14 + row as f32 * 0.12;
                c.stroke((from, y), (to, y), 0.028, DIM);
            }
        }
        51..=67 | 80..=82 => {
            cloud(c, CLOUD);
            for x in [0.40, 0.53, 0.66] {
                drop(c, x);
            }
        }
        71..=77 | 85 | 86 => {
            cloud(c, CLOUD);
            for (x, y) in [(0.38, 0.52), (0.52, 0.58), (0.66, 0.52)] {
                c.disc((x, y), 0.032, WHITE);
            }
        }
        95.. => {
            cloud(c, DIM);
            c.stroke((0.55, 0.40), (0.46, 0.52), 0.03, SUN);
            c.stroke((0.46, 0.52), (0.56, 0.50), 0.03, SUN);
            c.stroke((0.56, 0.50), (0.47, 0.62), 0.03, SUN);
        }
        3 => cloud(c, CLOUD),
        _ => c.disc((0.5, 0.3), 0.08, ALARM),
    }
}

/// Which of the seven bars each digit lights: top, the two upper sides, middle,
/// the two lower sides, bottom.
const DIGITS: [u8; 10] = [
    0b1110111, 0b0010010, 0b1011101, 0b1011011, 0b0111010, 0b1101011, 0b1101111, 0b1010010,
    0b1111111, 0b1111011,
];

/// Whether [`segments`] can write all of `text`.
pub fn is_segmented(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit() || ":. -".contains(c))
}

/// Writes digits as the bars of an old display, in the middle of the image:
/// all figures are in pixels, as for a font.
pub fn segmented(
    image: &mut RgbaImage,
    text: &str,
    size: f32,
    (middle, baseline): (f32, f32),
    room: f32,
    color: [u8; 3],
) {
    let narrow = |c: char| ":. ".contains(c);
    let units: f32 = text.chars().map(|c| if narrow(c) { 0.28 } else { 0.68 }).sum();
    // As tall as a font's digits, and smaller if the row would not fit.
    let tall = (size * 0.74).min(room / units.max(0.1));
    let (half, top, thick) = (tall / 2.0, baseline - tall, tall * 0.075);
    let mut x = middle - units * tall / 2.0;
    for c in text.chars() {
        let mut bar = |a: (f32, f32), b: (f32, f32)| {
            capsule(image, (x + a.0, top + a.1), (x + b.0, top + b.1), thick, color);
        };
        let (l, r) = (tall * 0.08, tall * 0.54);
        let gap = thick * 1.6;
        match c.to_digit(10) {
            Some(digit) => {
                let lines = [
                    ((l + gap, thick), (r - gap, thick)),
                    ((l, gap), (l, half - gap)),
                    ((r, gap), (r, half - gap)),
                    ((l + gap, half), (r - gap, half)),
                    ((l, half + gap), (l, tall - gap)),
                    ((r, half + gap), (r, tall - gap)),
                    ((l + gap, tall - thick), (r - gap, tall - thick)),
                ];
                for (bit, (a, b)) in lines.into_iter().enumerate() {
                    if DIGITS[digit as usize] & (0x40 >> bit) != 0 {
                        bar(a, b);
                    }
                }
            }
            None if c == ':' => {
                for y in [tall * 0.33, tall * 0.69] {
                    bar((tall * 0.14, y), (tall * 0.14, y));
                }
            }
            None if c == '.' => bar((tall * 0.14, tall - thick), (tall * 0.14, tall - thick)),
            None if c == '-' => bar((l + gap, half), (r - gap, half)),
            None => {}
        }
        x += tall * if narrow(c) { 0.28 } else { 0.68 };
    }
}

fn segments(c: &mut Canvas, text: &str, size: f32, y: f32, room: f32, color: [u8; 3]) {
    let (at, side) = (c.at(0.5, y), c.side);
    segmented(c.image, text, side * size, at, side * room, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_digit_lights_its_own_bars() {
        assert_eq!(DIGITS[8].count_ones(), 7);
        assert_eq!(DIGITS[1].count_ones(), 2);
        let mut seen = DIGITS.to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), 10);
        assert!(is_segmented("12:05") && !is_segmented("21°C"));
    }
}
