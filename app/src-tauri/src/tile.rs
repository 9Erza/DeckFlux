//! Writes the changing value of a live tile on top of its image. The window
//! draws everything else, but it may be closed while the value changes.

use std::{fs, sync::OnceLock};

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use image::{DynamicImage, Rgba, RgbaImage};

use crate::art::{self, Art};

/// A bold font every installation of the system has, so none is bundled.
// shortcut: Windows and macOS paths only, add more with Linux support.
const FONTS: &[&str] = &[
    "C:\\Windows\\Fonts\\segoeuib.ttf",
    "C:\\Windows\\Fonts\\arialbd.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    // Not a target yet; this lets the tests run there.
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
];

/// Fonts the system has for the other typefaces; without one the plain is used.
const HEAVY: &[&str] =
    &["C:\\Windows\\Fonts\\impact.ttf", "/System/Library/Fonts/Supplemental/Impact.ttf"];
const MONO: &[&str] = &[
    "C:\\Windows\\Fonts\\consolab.ttf",
    "/System/Library/Fonts/Supplemental/Courier New Bold.ttf",
];
const SERIF: &[&str] = &[
    "C:\\Windows\\Fonts\\timesbd.ttf",
    "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf",
];

fn font(typeface: Typeface) -> Option<&'static FontVec> {
    static LOADED: [OnceLock<Option<FontVec>>; 4] = [const { OnceLock::new() }; 4];
    let (slot, paths) = match typeface {
        Typeface::Plain | Typeface::Segment => (0, FONTS),
        Typeface::Heavy => (1, HEAVY),
        Typeface::Mono => (2, MONO),
        Typeface::Serif => (3, SERIF),
    };
    let found = LOADED[slot].get_or_init(|| {
        paths.iter().find_map(|path| FontVec::try_from_vec(fs::read(path).ok()?).ok())
    });
    found.as_ref().or_else(|| (slot > 0).then(|| font(Typeface::Plain)).flatten())
}

/// A statistic drawn behind its number. Values are percent of the scale.
#[derive(Clone, Debug, PartialEq)]
pub enum Chart {
    /// Oldest first.
    Graph(Vec<u8>),
    Ring(u8),
    Bar(u8),
    /// Drawn whole by [`art`], with its number.
    Needle(u8),
}

/// The lettering of a tile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Typeface {
    #[default]
    Plain,
    Heavy,
    Mono,
    Serif,
    /// The bars of an old display, for digits only.
    Segment,
}

impl Typeface {
    /// The names `style.font` of a key may have.
    pub fn named(name: Option<&str>) -> Self {
        match name {
            Some("heavy") => Self::Heavy,
            Some("mono") => Self::Mono,
            Some("serif") => Self::Serif,
            Some("segment") => Self::Segment,
            _ => Self::Plain,
        }
    }
}

/// How many readings a graph is wide.
pub const HISTORY: usize = 40;

pub const ACCENT: [u8; 3] = [56, 189, 248];
pub const WARN: [u8; 3] = [245, 158, 11];
pub const ALARM: [u8; 3] = [239, 68, 68];
pub const GOOD: [u8; 3] = [34, 197, 94];

/// What a live screen has on top of its image.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    pub text: Option<String>,
    pub chart: Option<Chart>,
    /// Colours the chart and frames the screen.
    pub alert: Option<[u8; 3]>,
    /// A small mark in the corner: the program is open.
    pub dot: bool,
    /// A graphic face, drawn instead of plain text.
    pub art: Option<Art>,
    pub typeface: Typeface,
    /// The chosen colour of rings, hands and charts.
    pub accent: Option<[u8; 3]>,
    /// The key has a label, which a graphic face must leave room for.
    pub caption: bool,
    /// Speaking indicator: a filled dot while talking, a hollow ring while not.
    pub speaking: Option<bool>,
    /// A small line at the top, above the value (a dial's mode).
    pub header: Option<String>,
    /// A small picture in a corner (a program icon).
    pub icon: Option<std::sync::Arc<deckflux_platform::Picture>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    /// On the coloured top, and under it the day of the week.
    pub month: String,
    pub weekday: String,
    pub day: u32,
    pub occasion: Option<String>,
    pub band: [u8; 3],
    /// A Sunday or a day off, whose number is in the band's colour too.
    pub free: bool,
}

impl Overlay {
    /// Whether there is nothing to draw; the look alone draws nothing.
    pub fn is_empty(&self) -> bool {
        self.text.is_none()
            && self.chart.is_none()
            && self.alert.is_none()
            && !self.dot
            && self.art.is_none()
            && self.speaking.is_none()
            && self.header.is_none()
            && self.icon.is_none()
    }
}

pub fn draw(image: DynamicImage, overlay: &Overlay, color: [u8; 3]) -> DynamicImage {
    let mut image = image.into_rgba8();
    let accent = overlay.alert.or(overlay.accent);
    let font = font(overlay.typeface);
    if let (Some(art), Some(font)) = (&overlay.art, font) {
        art::draw(&mut image, art, font, overlay.typeface, color, accent, overlay.caption);
    }
    if let Some(chart) = &overlay.chart {
        draw_chart(&mut image, chart, accent.unwrap_or(ACCENT));
    }
    if let Some(alert) = overlay.alert {
        frame(&mut image, alert);
    }
    if overlay.dot {
        disc(&mut image, GOOD);
    }
    if let Some(speaking) = overlay.speaking {
        speaking_mark(&mut image, speaking);
    }
    if let Some(icon) = &overlay.icon {
        draw_icon(&mut image, icon);
    }
    if let (Some(header), Some(font)) = (&overlay.header, font) {
        let (width, height) = (image.width() as f32, image.height() as f32);
        centred(
            &mut image,
            font,
            header,
            height * 0.15,
            (width / 2.0, height * 0.2),
            width * 0.9,
            color,
        );
    }
    if let (Some(text), Some(font)) = (&overlay.text, font) {
        if overlay.typeface == Typeface::Segment && art::is_segmented(text) {
            let (width, height) = (image.width() as f32, image.height() as f32);
            let (largest, middle) = places(overlay.chart.as_ref());
            let room = if matches!(overlay.chart, Some(Chart::Ring(_))) { 0.4 } else { 0.88 };
            let size = height * largest * 1.15;
            art::segmented(
                &mut image,
                text,
                size,
                (width / 2.0, height * middle + size * 0.37),
                width * room,
                color,
            );
        } else {
            write(&mut image, font, text, color, overlay.chart.as_ref());
        }
    }
    image.into()
}

/// Mixes `color` into one pixel; outside the image nothing happens.
pub fn blend(image: &mut RgbaImage, x: i32, y: i32, color: [u8; 3], cover: f32) {
    if x < 0 || y < 0 || x >= image.width() as i32 || y >= image.height() as i32 {
        return;
    }
    let pixel = image.get_pixel_mut(x as u32, y as u32);
    let cover = cover.clamp(0.0, 1.0);
    let mix =
        |from: u8, to: u8| (f32::from(from) * (1.0 - cover) + f32::from(to) * cover).round() as u8;
    let [r, g, b, _] = pixel.0;
    *pixel = Rgba([mix(r, color[0]), mix(g, color[1]), mix(b, color[2]), 255]);
}

fn draw_chart(image: &mut RgbaImage, chart: &Chart, color: [u8; 3]) {
    let (width, height) = (image.width() as f32, image.height() as f32);
    match chart {
        Chart::Graph(values) => {
            let (left, right) = (width * 0.08, width * 0.92);
            let (top, bottom) = (height * 0.12, height * 0.68);
            let step = (right - left) / HISTORY as f32;
            // A short history grows from the right.
            let start = right - step * values.len() as f32;
            // The line reaches back to the previous reading, so a jump has no gap.
            let mut before = None;
            for x in start.max(left) as i32..right as i32 {
                let i = ((x as f32 - start) / step) as usize;
                let Some(value) = values.get(i) else { continue };
                let line = bottom - (bottom - top) * f32::from((*value).min(100)) / 100.0;
                let (line, last) = (line as i32, before.replace(line as i32));
                let (from, to) = (line.min(last.unwrap_or(line)), line.max(last.unwrap_or(line)));
                for y in from..(bottom as i32).max(to + 2) {
                    let cover = match y {
                        y if y < to + 2 => 1.0,
                        y if y >= line => 0.35,
                        _ => continue,
                    };
                    blend(image, x, y, color, cover);
                }
            }
        }
        Chart::Ring(percent) => {
            // High enough to leave the caption under it free.
            let (cx, cy) = (width / 2.0, height * 0.39);
            let outer = height.min(width) * 0.33;
            let inner = outer - height * 0.07;
            let filled = f32::from((*percent).min(100)) / 100.0;
            for y in (cy - outer) as i32..=(cy + outer) as i32 {
                for x in (cx - outer) as i32..=(cx + outer) as i32 {
                    let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                    let r = dx.hypot(dy);
                    let cover = (outer - r).clamp(0.0, 1.0) * (r - inner).clamp(0.0, 1.0);
                    if cover == 0.0 {
                        continue;
                    }
                    // Clockwise from the top, as a part of the whole turn.
                    let turn = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
                    let paint = if turn < filled { color } else { [60, 60, 66] };
                    blend(image, x, y, paint, cover);
                }
            }
        }
        Chart::Bar(percent) => {
            let (left, length) = (width * 0.1, width * 0.8);
            let filled = length * f32::from((*percent).min(100)) / 100.0;
            for y in (height * 0.14) as i32..(height * 0.23) as i32 {
                for x in left as i32..(left + length) as i32 {
                    let paint = if (x as f32) < left + filled { color } else { [60, 60, 66] };
                    blend(image, x, y, paint, 1.0);
                }
            }
        }
        Chart::Needle(_) => {}
    }
}

/// One line in the middle, made smaller if it would be wider than `room`.
pub fn centred(
    image: &mut RgbaImage,
    font: &FontVec,
    text: &str,
    size: f32,
    (middle, baseline): (f32, f32),
    room: f32,
    color: [u8; 3],
) {
    let measure = |size: f32| {
        let scaled = font.as_scaled(PxScale::from(size));
        text.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum::<f32>()
    };
    let size = size * (room / measure(size)).min(1.0);
    let scaled = font.as_scaled(PxScale::from(size));
    let mut x = middle - measure(size) / 2.0;
    for c in text.chars() {
        let id = font.glyph_id(c);
        let glyph = id.with_scale_and_position(size, point(x, baseline));
        x += scaled.h_advance(id);
        let Some(outline) = font.outline_glyph(glyph) else { continue };
        let corner = outline.px_bounds().min;
        outline.draw(|dx, dy, cover| {
            let (px, py) = (corner.x as i32 + dx as i32, corner.y as i32 + dy as i32);
            blend(image, px, py, color, cover);
        });
    }
}

/// A rounded border, as thick as a fingernail on the key.
fn frame(image: &mut RgbaImage, color: [u8; 3]) {
    let (width, height) = (image.width() as f32, image.height() as f32);
    let radius = width.min(height) * 0.2;
    let thick = width.min(height) * 0.05;
    for y in 0..image.height() {
        for x in 0..image.width() {
            // Distance to the edge of the rounded rectangle, positive inside.
            let dx = ((x as f32 + 0.5 - width / 2.0).abs() - (width / 2.0 - radius)).max(0.0);
            let dy = ((y as f32 + 0.5 - height / 2.0).abs() - (height / 2.0 - radius)).max(0.0);
            let straight = (width / 2.0 - (x as f32 + 0.5 - width / 2.0).abs())
                .min(height / 2.0 - (y as f32 + 0.5 - height / 2.0).abs());
            let inside = if dx > 0.0 && dy > 0.0 { radius - dx.hypot(dy) } else { straight };
            if (0.0..thick).contains(&inside) {
                blend(image, x as i32, y as i32, color, 1.0);
            }
        }
    }
}

/// The dot in the top right corner.
fn disc(image: &mut RgbaImage, color: [u8; 3]) {
    let size = image.width().min(image.height()) as f32;
    let (cx, cy, r) = (image.width() as f32 - size * 0.14, size * 0.14, size * 0.065);
    for y in (cy - r) as i32..=(cy + r) as i32 {
        for x in (cx - r) as i32..=(cx + r) as i32 {
            let distance = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            blend(image, x, y, color, r - distance);
        }
    }
}

/// The speaking indicator in the top right corner, as Discord's own: a filled
/// green dot while talking, a hollow ring while silent.
fn speaking_mark(image: &mut RgbaImage, speaking: bool) {
    let size = image.width().min(image.height()) as f32;
    let radius = size * 0.085;
    let thickness = size * 0.032;
    let (cx, cy) = (image.width() as f32 - size * 0.16, size * 0.16);
    let reach = radius + 1.5;
    for y in (cy - reach) as i32..=(cy + reach) as i32 {
        for x in (cx - reach) as i32..=(cx + reach) as i32 {
            let distance = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            if speaking {
                blend(image, x, y, GOOD, radius - distance + 0.5);
            } else {
                let outer = (radius - distance + 0.5).clamp(0.0, 1.0);
                let inner = (distance - (radius - thickness) + 0.5).clamp(0.0, 1.0);
                let cover = outer * (1.0 - inner);
                blend(image, x, y, [120, 124, 134], cover);
            }
        }
    }
}

/// How large one line of text is and where its middle is, around a chart.
fn places(chart: Option<&Chart>) -> (f32, f32) {
    match chart {
        None | Some(Chart::Needle(_)) => (0.42, 0.5),
        Some(Chart::Ring(_)) => (0.2, 0.39),
        Some(Chart::Graph(_)) => (0.3, 0.42),
        Some(Chart::Bar(_)) => (0.36, 0.5),
    }
}

/// Draws a small picture at the right side of the screen.
fn draw_icon(image: &mut RgbaImage, picture: &deckflux_platform::Picture) {
    let pixels = picture.width as usize * picture.height as usize;
    if pixels == 0 || picture.rgba.len() < pixels * 4 {
        return;
    }
    let (width, height) = (image.width() as f32, image.height() as f32);
    let box_size = height * 0.34;
    let scale = box_size / picture.width.max(picture.height) as f32;
    let w = (picture.width as f32 * scale).round().max(1.0) as i32;
    let h = (picture.height as f32 * scale).round().max(1.0) as i32;
    let ox = (width - w as f32 - width * 0.08) as i32;
    let oy = ((height - h as f32) * 0.5) as i32;
    for y in 0..h {
        for x in 0..w {
            let sx = ((x as f32 / scale) as u32).min(picture.width - 1);
            let sy = ((y as f32 / scale) as u32).min(picture.height - 1);
            let i = ((sy * picture.width + sx) * 4) as usize;
            let alpha = f32::from(picture.rgba[i + 3]) / 255.0;
            if alpha > 0.0 {
                let color = [picture.rgba[i], picture.rgba[i + 1], picture.rgba[i + 2]];
                blend(image, ox + x, oy + y, color, alpha);
            }
        }
    }
}

/// Writes one large line, or up to three smaller ones for a longer text.
fn write(image: &mut RgbaImage, font: &FontVec, text: &str, color: [u8; 3], chart: Option<&Chart>) {
    let (width, height) = (image.width() as f32, image.height() as f32);
    let room = width * 0.88;
    let measure = |text: &str, size: f32| {
        let scaled = font.as_scaled(PxScale::from(size));
        text.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum::<f32>()
    };
    let (largest, middle) = places(chart);
    let room = if matches!(chart, Some(Chart::Ring(_))) { width * 0.4 } else { room };
    let mut size = height * largest;
    let one = !text.contains('\n') && size * (room / measure(text, size)) >= height * 0.2;
    let lines = if one {
        size *= (room / measure(text, size)).min(1.0);
        vec![text.to_string()]
    } else {
        size = height * 0.19;
        // Smaller, down to a point, rather than breaking a long word.
        let longest = text.split_whitespace().map(|w| measure(w, size)).fold(0.0, f32::max);
        size = (size * (room / longest).min(1.0)).max(height * 0.14);
        wrap(text, 3, |line| measure(line, size) <= room)
    };
    let scaled = font.as_scaled(PxScale::from(size));
    // Digits have no descenders, so centre on the part above the baseline.
    let first = height * middle + scaled.ascent() * 0.36
        - (lines.len().saturating_sub(1)) as f32 * size * 0.5;
    for (row, line) in lines.iter().enumerate() {
        let mut x = (width - measure(line, size)) / 2.0;
        let baseline = first + row as f32 * size;
        for c in line.chars() {
            let id = font.glyph_id(c);
            let glyph = id.with_scale_and_position(size, point(x, baseline));
            x += scaled.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else { continue };
            let corner = outline.px_bounds().min;
            outline.draw(|dx, dy, cover| {
                let (px, py) = (corner.x as i32 + dx as i32, corner.y as i32 + dy as i32);
                blend(image, px, py, color, cover);
            });
        }
    }
}

/// Breaks `text` into at most `most` lines that `fits`, at spaces where it can,
/// ending with an ellipsis if not all of it goes in.
pub fn wrap(text: &str, most: usize, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    // A line break in the text starts a new line here too.
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let joined = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if fits(&joined) {
                line = joined;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // A word longer than a line is cut where the line ends.
            for c in word.chars() {
                line.push(c);
                if !fits(&line) && line.chars().count() > 1 {
                    line.pop();
                    lines.push(std::mem::replace(&mut line, c.to_string()));
                }
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.len() > most {
        lines.truncate(most);
        if let Some(last) = lines.last_mut() {
            last.push('…');
            while !fits(last) && last.chars().count() > 1 {
                last.pop();
                last.pop();
                last.push('…');
            }
        }
    }
    lines
}

/// Draws a level bar along the bottom edge, grey when muted.
pub fn bar(image: DynamicImage, percent: u8, muted: bool) -> DynamicImage {
    let mut image = image.into_rgba8();
    let (width, height) = image.dimensions();
    let (margin, thickness) = (width / 12, (height / 14).max(4));
    let length = width - 2 * margin;
    let filled = length * u32::from(percent.min(100)) / 100;
    let on = if muted { [110, 110, 110] } else { [56, 189, 248] };
    for x in 0..length {
        let [r, g, b] = if x < filled { on } else { [45, 45, 45] };
        for y in height - thickness * 2..height - thickness {
            image.put_pixel(margin + x, y, Rgba([r, g, b, 255]));
        }
    }
    image.into()
}

/// `#rrggbb`, as the window stores colours.
pub fn color(hex: Option<&str>) -> [u8; 3] {
    let parsed = hex.and_then(|h| u32::from_str_radix(h.strip_prefix('#')?, 16).ok());
    parsed.map_or([255; 3], |v| [(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_grows_with_the_level() {
        let lit = |percent| {
            let image = bar(DynamicImage::new_rgb8(176, 112), percent, false).into_rgba8();
            image.pixels().filter(|p| p.0 == [56, 189, 248, 255]).count()
        };
        assert_eq!(lit(0), 0);
        assert_eq!(lit(50) * 2, lit(100));
    }

    #[test]
    fn writes_on_the_image() {
        let blank = DynamicImage::new_rgb8(120, 120);
        let text = Overlay { text: Some("12:34:56".into()), ..Overlay::default() };
        let written = draw(blank, &text, color(Some("#ff0000"))).into_rgba8();
        let red = written.pixels().filter(|p| p.0 == [255, 0, 0, 255]).count();
        assert!(red > 50, "{red}");
    }

    #[test]
    fn breaks_long_text_into_lines() {
        let fits = |line: &str| line.chars().count() <= 6;
        assert_eq!(wrap("one two three", 3, fits), ["one", "two", "three"]);
        assert_eq!(wrap("abcdefghij", 3, fits), ["abcdef", "ghij"]);
        assert_eq!(wrap("a\nb", 3, fits), ["a", "b"]);
        assert_eq!(wrap("aaaaaa bbbbbb cccccc dddd", 2, fits), ["aaaaaa", "bbbbb…"]);
    }

    #[test]
    fn a_calendar_page_covers_the_screen_with_paper() {
        let page = Page {
            month: "STYCZEŃ".into(),
            weekday: "piątek".into(),
            day: 1,
            occasion: Some("Nowy Rok".into()),
            band: ALARM,
            free: true,
        };
        let overlay = Overlay { art: Some(Art::Page(page)), ..Overlay::default() };
        let image = draw(DynamicImage::new_rgb8(176, 112), &overlay, [255; 3]).into_rgba8();
        let count = |c: [u8; 3]| image.pixels().filter(|p| p.0[..3] == c).count();
        assert!(count([244, 244, 245]) > 3000 && count(ALARM) > 1500);
        assert_eq!(image.get_pixel(2, 2).0[..3], [0, 0, 0]);
    }

    #[test]
    fn the_speaking_mark_is_filled_only_while_talking() {
        let drawn = |speaking| {
            let overlay = Overlay { speaking: Some(speaking), ..Overlay::default() };
            let image = draw(DynamicImage::new_rgb8(120, 120), &overlay, [255; 3]).into_rgba8();
            image.pixels().filter(|p| p.0 == [GOOD[0], GOOD[1], GOOD[2], 255]).count()
        };
        assert!(drawn(true) > 100);
        assert_eq!(drawn(false), 0);
    }

    #[test]
    fn a_fuller_ring_colours_more() {
        let lit = |percent| {
            let overlay = Overlay { chart: Some(Chart::Ring(percent)), ..Overlay::default() };
            let image = draw(DynamicImage::new_rgb8(120, 120), &overlay, [255; 3]).into_rgba8();
            image.pixels().filter(|p| p.0 == [56, 189, 248, 255]).count()
        };
        assert_eq!(lit(0), 0);
        assert!(lit(50) > 0 && lit(100) > lit(50));
    }

    /// Writes sample screens to the folder in `DECKFLUX_SAMPLES`, to look at.
    #[test]
    fn samples() {
        let Ok(folder) = std::env::var("DECKFLUX_SAMPLES") else { return };
        let graph = (0..30).map(|i| (50.0 + 40.0 * (i as f32 / 4.0).sin()) as u8).collect();
        let all = [
            ("graph", Some(Chart::Graph(graph)), "57%", None),
            ("ring", Some(Chart::Ring(72)), "72°C", Some(WARN)),
            ("bar", Some(Chart::Bar(91)), "91%", Some(ALARM)),
            ("text", None, "Bohemian Rhapsody\nQueen", None),
            ("long", None, "a longer line of output from some command here", None),
        ];
        for (name, chart, text, alert) in all {
            let overlay = Overlay {
                text: Some(text.into()),
                chart,
                alert,
                dot: name == "bar",
                ..Overlay::default()
            };
            let image = draw(DynamicImage::new_rgb8(120, 120), &overlay, [255; 3]);
            image.save(format!("{folder}/{name}.png")).unwrap();
        }
    }
}
