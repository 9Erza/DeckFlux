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

/// Which side of the cover a now-playing tile shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MediaFace {
    /// Album art when there is some, plain text otherwise.
    #[default]
    Auto,
    /// Album art fills the screen.
    Art,
    /// Text on the key's background.
    Text,
    /// A progress ring with the time inside.
    Ring,
}

impl MediaFace {
    pub fn named(name: &str) -> Self {
        match name {
            "art" => Self::Art,
            "text" => Self::Text,
            "ring" => Self::Ring,
            _ => Self::Auto,
        }
    }
}

/// A now-playing tile's content, drawn by [`draw`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaOverlay {
    pub title: String,
    pub artist: String,
    pub program: String,
    pub program_icon: Option<std::sync::Arc<deckflux_platform::Picture>>,
    pub playing: bool,
    /// A time line such as `−2:14` or `1:23 / 3:36`; empty hides it.
    pub time: String,
    /// How far the track is, in percent; `None` when it publishes no timeline.
    pub progress: Option<u8>,
    pub face: MediaFace,
    pub show_program: bool,
    pub scroll: bool,
    /// Animation position for a scrolling title; zero while still.
    pub tick: u64,
    /// The screen behind is album art, so text needs a dark scrim.
    pub art: bool,
    /// Whether anything plays; without it there is no play mark.
    pub live: bool,
}

/// What a live screen has on top of its image.
/// A Discord microphone or headset switch, drawn in Discord's own manner over the whole screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub headset: bool,
    /// Muted, or deafened.
    pub off: bool,
    /// Whether the microphone is heard right now; `None` leaves the ring out.
    pub speaking: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    pub voice: Option<Voice>,
    /// A voice channel: who talks now, or else who is in it.
    pub people: Option<std::sync::Arc<Vec<deckflux_platform::Person>>>,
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
    /// A now-playing tile, which has its own layout.
    pub media: Option<MediaOverlay>,
    /// An AI tool tile: a state, a mascot and what is left of the limits.
    pub agent: Option<AgentOverlay>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentOverlay {
    pub status: String,
    pub status_color: [u8; 3],
    pub mascot: Option<(std::sync::Arc<deckflux_platform::Picture>, crate::mascot::Pose)>,
    /// A bar's text, how full it is, and what is left of the limit (its colour).
    pub bars: Vec<(String, u8, u8)>,
    pub note: Option<String>,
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
            && self.voice.is_none()
            && self.people.is_none()
            && self.speaking.is_none()
            && self.header.is_none()
            && self.icon.is_none()
            && self.media.is_none()
            && self.agent.is_none()
    }
}

pub fn draw(image: DynamicImage, overlay: &Overlay, color: [u8; 3]) -> DynamicImage {
    let mut image = image.into_rgba8();
    let accent = overlay.alert.or(overlay.accent);
    let font = font(overlay.typeface);
    if let Some(media) = &overlay.media {
        if let Some(font) = font {
            draw_media(&mut image, media, font, color, accent.unwrap_or(ACCENT));
        }
        if let Some(alert) = overlay.alert {
            frame(&mut image, alert);
        }
        return image.into();
    }
    if let Some(agent) = &overlay.agent {
        if let Some(font) = font {
            draw_agent(&mut image, agent, font, color);
        }
        if let Some(alert) = overlay.alert {
            frame(&mut image, alert);
        }
        return image.into();
    }
    if let Some(voice) = overlay.voice {
        draw_voice(&mut image, voice);
    }
    if let (Some(people), Some(font)) = (&overlay.people, font) {
        draw_people(&mut image, people, font);
    }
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
            // Inside the alert frame, which has the same colour.
            width * if overlay.alert.is_some() { 0.8 } else { 0.9 },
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

/// A wide screen has the mascot on the left, a square one between the state and
/// the bars.
fn draw_agent(image: &mut RgbaImage, agent: &AgentOverlay, font: &FontVec, color: [u8; 3]) {
    let (width, height) = (image.width() as f32, image.height() as f32);
    let margin = height * 0.05;
    let wide = width > height * 1.3 && agent.mascot.is_some();
    let left = if wide { height } else { margin };
    let room = width - left - margin;
    let row = height * 0.17;
    let bars = &agent.bars[..agent.bars.len().min(2)];
    // Beside a mascot on a square key the two bars share a row, which leaves it room.
    let paired = agent.mascot.is_some() && !wide && bars.len() == 2 && agent.note.is_none();
    let notes = agent.note.as_deref().map_or(0, |n| n.lines().count());
    let rows = if paired { 1 } else { bars.len() + notes };
    let below = height - margin - rows as f32 * (row + 2.0);
    let middle = (left + room / 2.0, margin + row / 2.0);
    centred(image, font, &agent.status, row, middle, room, agent.status_color);
    if let Some((picture, pose)) = &agent.mascot {
        let (x, y, size) = if wide {
            (margin, margin, height - 2.0 * margin)
        } else {
            let size = (below - margin - row).min(room);
            ((width - size) / 2.0, margin + row, size)
        };
        let part = |of: i32| size * of as f32 / 1000.0;
        let place = (x + part(pose.x), y + part(pose.y), part(pose.width), part(pose.height));
        draw_smooth(image, picture, place);
    }
    // Without a mascot the rows sit under the state instead of at the bottom.
    let top = if agent.mascot.is_some() && !wide { below } else { margin + row * 1.5 };
    for (i, (text, percent, left_over)) in bars.iter().enumerate() {
        let (x, y, long) = if paired {
            let half = (room - 2.0) / 2.0;
            (left + i as f32 * (half + 2.0), top, half)
        } else {
            (left, top + i as f32 * (row + 2.0), room)
        };
        let fill = match left_over {
            41.. => [22, 120, 66],
            15..=40 => [150, 100, 10],
            _ => [160, 40, 40],
        };
        let full = (long * f32::from(*percent) / 100.0) as i32;
        for py in y as i32..(y + row) as i32 {
            for px in 0..long as i32 {
                let shade = if px < full { fill } else { [48, 48, 54] };
                blend(image, x as i32 + px, py, shade, 1.0);
            }
        }
        let at = (x + long / 2.0, y + row / 2.0);
        centred(image, font, text, row * 0.9, at, long * 0.96, color);
    }
    for (i, line) in agent.note.iter().flat_map(|n| n.lines()).enumerate() {
        let y = top + (bars.len() + i) as f32 * (row + 2.0) + row / 2.0;
        centred(image, font, line, row * 0.9, (left + room / 2.0, y), room, color);
    }
}

/// Draws a picture into a place of any size, between pixels too, so that slow
/// movement does not jerk.
fn draw_smooth(
    image: &mut RgbaImage,
    picture: &deckflux_platform::Picture,
    (x, y, width, height): (f32, f32, f32, f32),
) {
    let (w, h) = (picture.width as i32, picture.height as i32);
    if width < 8.0 || height < 8.0 || picture.rgba.len() < (w * h * 4) as usize {
        return;
    }
    let texel = |tx: i32, ty: i32| -> [f32; 4] {
        if tx < 0 || ty < 0 || tx >= w || ty >= h {
            return [0.0; 4];
        }
        let p = &picture.rgba[((ty * w + tx) * 4) as usize..][..4];
        let alpha = f32::from(p[3]) / 255.0;
        // Colours weighted by their cover, so clear pixels do not darken edges.
        [f32::from(p[0]) * alpha, f32::from(p[1]) * alpha, f32::from(p[2]) * alpha, alpha]
    };
    for py in y.floor() as i32..(y + height).ceil() as i32 {
        let sy = (py as f32 + 0.5 - y) / height * h as f32 - 0.5;
        for px in x.floor() as i32..(x + width).ceil() as i32 {
            let sx = (px as f32 + 0.5 - x) / width * w as f32 - 0.5;
            let (tx, ty) = (sx.floor() as i32, sy.floor() as i32);
            let (fx, fy) = (sx - tx as f32, sy - ty as f32);
            let mut mixed = [0.0; 4];
            for (dx, dy, part) in [
                (0, 0, (1.0 - fx) * (1.0 - fy)),
                (1, 0, fx * (1.0 - fy)),
                (0, 1, (1.0 - fx) * fy),
                (1, 1, fx * fy),
            ] {
                for (sum, value) in mixed.iter_mut().zip(texel(tx + dx, ty + dy)) {
                    *sum += value * part;
                }
            }
            if mixed[3] > 0.004 {
                let color = [0, 1, 2].map(|i| (mixed[i] / mixed[3]).round().min(255.0) as u8);
                blend(image, px, py, color, mixed[3].min(1.0));
            }
        }
    }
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

/// The distance from a point to the line between `a` and `b`.
fn to_segment((x, y): (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - a.0 - along * dx).hypot(y - a.1 - along * dy)
}

/// A round badge with a microphone or headphones: blurple while on, red and struck through while
/// off, inside a thick green ring while talking.
fn draw_voice(image: &mut RgbaImage, voice: Voice) {
    const BLURPLE: [u8; 3] = [88, 101, 242];
    const DIMMED: [u8; 3] = [74, 38, 42];
    const RED: [u8; 3] = [242, 63, 67];
    const TALKING: [u8; 3] = [35, 165, 90];
    const SILENT: [u8; 3] = [78, 80, 88];
    let (width, height) = (image.width(), image.height());
    let size = width.min(height) as f32;
    let (cx, cy, radius) = (width as f32 / 2.0, height as f32 / 2.0, size * 0.36);
    let (badge, ink) = if voice.off { (DIMMED, RED) } else { (BLURPLE, [255; 3]) };
    for py in 0..height as i32 {
        for px in 0..width as i32 {
            let (x, y) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
            let out = x.hypot(y);
            blend(image, px, py, badge, radius - out + 0.5);
            if let Some(speaking) = voice.speaking {
                let (color, half) = if speaking { (TALKING, 0.045) } else { (SILENT, 0.018) };
                blend(image, px, py, color, size * half - (out - size * 0.43).abs() + 0.5);
            }
            // The drawing is laid out in units of the badge's radius.
            let inside = glyph((x / radius, y / radius), voice.headset, voice.off);
            blend(image, px, py, ink, inside * radius + 0.5);
        }
    }
}

/// A round avatar, or the outline of a person when there is none.
fn avatar(
    image: &mut RgbaImage,
    person: &deckflux_platform::Person,
    (cx, cy): (f32, f32),
    radius: f32,
) {
    let picture = person.picture.as_deref().filter(|p| {
        p.width > 0 && p.height > 0 && p.rgba.len() >= (p.width * p.height * 4) as usize
    });
    let reach = radius.ceil() as i32 + 1;
    for py in cy as i32 - reach..=cy as i32 + reach {
        for px in cx as i32 - reach..=cx as i32 + reach {
            let (x, y) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
            let cover = radius - x.hypot(y) + 0.5;
            let color = match picture {
                Some(p) => {
                    let side = p.width.min(p.height) as f32;
                    let sample = |at: f32, length: u32| {
                        let from = (length as f32 - side) / 2.0;
                        let within = (at / radius + 1.0) / 2.0 * side;
                        (from + within).clamp(0.0, length as f32 - 1.0) as u32
                    };
                    let i = ((sample(y, p.height) * p.width + sample(x, p.width)) * 4) as usize;
                    [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]]
                }
                None => [88, 101, 242],
            };
            blend(image, px, py, color, cover);
            if picture.is_none() {
                let head = radius * 0.3 - x.hypot(y + radius * 0.2);
                let body = radius * 0.58 - x.hypot(y - radius * 0.78);
                let white = head.max(body.min(radius * 0.84 - x.hypot(y))) + 0.5;
                blend(image, px, py, [255; 3], white.min(cover));
            }
        }
    }
}

/// A circle around an avatar.
fn ring(image: &mut RgbaImage, (cx, cy): (f32, f32), radius: f32, half: f32, color: [u8; 3]) {
    let reach = (radius + half).ceil() as i32 + 1;
    for py in cy as i32 - reach..=cy as i32 + reach {
        for px in cx as i32 - reach..=cx as i32 + reach {
            let out = (px as f32 + 0.5 - cx).hypot(py as f32 + 0.5 - cy);
            blend(image, px, py, color, half - (out - radius).abs() + 0.5);
        }
    }
}

/// A small red struck-through icon beside a name: headphones when deafened, else a microphone.
fn silenced_mark(image: &mut RgbaImage, (cx, cy): (f32, f32), half: f32, deaf: bool) {
    const RED: [u8; 3] = [242, 63, 67];
    let unit = half / 0.65;
    let reach = half.ceil() as i32 + 1;
    for py in cy as i32 - reach..=cy as i32 + reach {
        for px in cx as i32 - reach..=cx as i32 + reach {
            let p = ((px as f32 + 0.5 - cx) / unit, (py as f32 + 0.5 - cy) / unit);
            blend(image, px, py, RED, glyph(p, deaf, true) * unit + 0.5);
        }
    }
}

/// Whoever talks, large, in a green ring. While nobody does, the people of the channel from the
/// top down, the last line counting those that did not fit. Black around, so it floats on the key.
fn draw_people(image: &mut RgbaImage, people: &[deckflux_platform::Person], font: &FontVec) {
    const TALKING: [u8; 3] = [35, 165, 90];
    const QUIET: [u8; 3] = [148, 155, 164];
    for pixel in image.pixels_mut() {
        *pixel = image::Rgba([0, 0, 0, 255]);
    }
    let (width, height) = (image.width() as f32, image.height() as f32);
    let talking: Vec<_> = people.iter().filter(|p| p.speaking).collect();
    // One person, talking or alone, takes the whole screen.
    if let Some(first) = talking.first().copied().or((people.len() == 1).then(|| &people[0])) {
        let at = (width / 2.0, height * 0.4);
        let radius = height * 0.29;
        avatar(image, first, at, radius);
        if first.speaking {
            ring(image, at, radius + height * 0.05, height * 0.028, TALKING);
        }
        let (name, size) = fit_line(font, &first.name, height * 0.17, width * 0.9);
        centred(image, font, &name, size, (width / 2.0, height * 0.87), width * 0.94, [255; 3]);
        if first.muted || first.deaf {
            let corner = (width / 2.0 + radius, height * 0.62);
            ring(image, corner, 0.0, height * 0.14, [0; 3]);
            silenced_mark(image, corner, height * 0.11, first.deaf);
        }
        if talking.len() > 1 {
            let more = format!("+{}", talking.len() - 1);
            let corner = (width - height * 0.14, height * 0.13);
            centred(image, font, &more, height * 0.16, corner, height * 0.28, TALKING);
        }
        return;
    }
    // Four lines: everyone when there are four or fewer, else three and the count of the rest.
    let shown = if people.len() > 4 { 3 } else { people.len() };
    let line = height / 4.0;
    let radius = line * 0.44;
    let (face, mark, size) = (line * 1.1, line * 0.85, line * 0.62);
    let marks = people.iter().take(shown).any(|p| p.muted || p.deaf);
    let room = width - face - if marks { mark } else { 0.0 } - line * 0.3;
    let names: Vec<(String, f32)> =
        people.iter().take(shown).map(|p| fit_line(font, &p.name, size, room)).collect();
    // The block of avatars, names and icons sits in the middle of the screen.
    let longest = names.iter().map(|(n, s)| text_width(font, n, *s)).fold(0.0, f32::max);
    let block = face + longest + if marks { mark } else { 0.0 };
    let left = ((width - block) / 2.0).max(line * 0.1);
    let top = (height - line * people.len().min(4) as f32) / 2.0;
    for (i, (person, (name, fitted))) in people.iter().zip(&names).enumerate() {
        let middle = top + line * (i as f32 + 0.5);
        avatar(image, person, (left + radius, middle), radius);
        let silent = person.muted || person.deaf;
        let centre = (left + face + text_width(font, name, *fitted) / 2.0, middle);
        let color = if silent { QUIET } else { [255; 3] };
        centred(image, font, name, *fitted, centre, room + 2.0, color);
        if silent {
            let at = (left + face + longest + mark * 0.6, middle);
            silenced_mark(image, at, line * 0.36, person.deaf);
        }
    }
    if people.len() > shown {
        let more = format!("+{}", people.len() - shown);
        centred(image, font, &more, size, (width / 2.0, top + line * 3.5), width, QUIET);
    }
}

/// How far inside the microphone or headphones a point is, struck through when off. The drawing
/// fits a square from -0.65 to 0.65.
fn glyph(p: (f32, f32), headset: bool, off: bool) -> f32 {
    let stroke = |from, to, half: f32| half - to_segment(p, from, to);
    let inside = if headset {
        let band = if p.1 <= 0.05 { 0.065 - (p.0.hypot(p.1 - 0.05) - 0.47).abs() } else { -1.0 };
        let left = stroke((-0.42, 0.12), (-0.42, 0.34), 0.15);
        let right = stroke((0.42, 0.12), (0.42, 0.34), 0.15);
        band.max(left).max(right)
    } else {
        let cradle = if p.1 >= -0.02 { 0.06 - (p.0.hypot(p.1 + 0.02) - 0.37).abs() } else { -1.0 };
        let capsule = stroke((0.0, -0.36), (0.0, -0.02), 0.21);
        let stem = stroke((0.0, 0.36), (0.0, 0.53), 0.06);
        let foot = stroke((-0.2, 0.55), (0.2, 0.55), 0.06);
        capsule.max(cradle).max(stem).max(foot)
    };
    if !off {
        return inside;
    }
    let slash = to_segment(p, (0.56, -0.56), (-0.56, 0.56));
    // A gap around the line, so that it reads across the drawing.
    inside.min(slash - 0.17).max(0.075 - slash)
}

/// The speaking indicator of other tiles, in the top right corner: a filled green dot and a green
/// frame while talking, a hollow ring while silent.
fn speaking_mark(image: &mut RgbaImage, speaking: bool) {
    if speaking {
        frame(image, GOOD);
    }
    let size = image.width().min(image.height()) as f32;
    let radius = size * 0.13;
    let thickness = size * 0.045;
    let (cx, cy) = (image.width() as f32 - size * 0.2, size * 0.2);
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

fn text_width(font: &FontVec, text: &str, size: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    text.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum()
}

fn draw_text_at(
    image: &mut RgbaImage,
    font: &FontVec,
    text: &str,
    size: f32,
    (x, baseline): (f32, f32),
    color: [u8; 3],
    alpha: f32,
) {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut x = x;
    for c in text.chars() {
        let id = font.glyph_id(c);
        let glyph = id.with_scale_and_position(size, point(x, baseline));
        x += scaled.h_advance(id);
        let Some(outline) = font.outline_glyph(glyph) else { continue };
        let corner = outline.px_bounds().min;
        outline.draw(|dx, dy, cover| {
            let (px, py) = (corner.x as i32 + dx as i32, corner.y as i32 + dy as i32);
            blend(image, px, py, color, cover * alpha);
        });
    }
}

/// Fits one line: shrinks it, then cuts it with an ellipsis if it still does not fit.
fn fit_line(font: &FontVec, text: &str, desired: f32, room: f32) -> (String, f32) {
    if room <= 0.0 {
        return (String::new(), desired);
    }
    let width = text_width(font, text, desired);
    if width <= room {
        return (text.to_string(), desired);
    }
    let size = (desired * room / width).max(desired * 0.55);
    if text_width(font, text, size) <= room {
        return (text.to_string(), size);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut take = chars.len();
    while take > 1 {
        take -= 1;
        let head: String = chars[..take].iter().collect();
        let candidate = format!("{}…", head.trim_end());
        if text_width(font, &candidate, size) <= room {
            return (candidate, size);
        }
    }
    ("…".into(), size)
}

/// A title that moves sideways when it is too long, separated by a dot.
fn scroll_line(font: &FontVec, text: &str, size: f32, room: f32, tick: u64) -> String {
    if text_width(font, text, size) <= room {
        return text.to_string();
    }
    let full: Vec<char> = format!("{text}   ·   ").chars().collect();
    if full.is_empty() {
        return String::new();
    }
    let offset = ((tick as usize) * 2) % full.len();
    let mut out = String::new();
    for i in 0..full.len() {
        let ch = full[(offset + i) % full.len()];
        out.push(ch);
        if text_width(font, &out, size) > room {
            out.pop();
            break;
        }
    }
    out
}

fn draw_picture_square(
    image: &mut RgbaImage,
    picture: &deckflux_platform::Picture,
    x: f32,
    y: f32,
    size: f32,
) {
    let pixels = picture.width as usize * picture.height as usize;
    if pixels == 0 || picture.rgba.len() < pixels * 4 {
        return;
    }
    let scale = size / picture.width.max(picture.height) as f32;
    let w = (picture.width as f32 * scale).round().max(1.0) as i32;
    let h = (picture.height as f32 * scale).round().max(1.0) as i32;
    let (ox, oy) = (x as i32, y as i32);
    for py in 0..h {
        for px in 0..w {
            let sx = ((px as f32 / scale) as u32).min(picture.width - 1);
            let sy = ((py as f32 / scale) as u32).min(picture.height - 1);
            let i = ((sy * picture.width + sx) * 4) as usize;
            let alpha = f32::from(picture.rgba[i + 3]) / 255.0;
            if alpha > 0.0 {
                let color = [picture.rgba[i], picture.rgba[i + 1], picture.rgba[i + 2]];
                blend(image, ox + px, oy + py, color, alpha);
            }
        }
    }
}

fn scrim(image: &mut RgbaImage) {
    let height = image.height();
    let start = height * 38 / 100;
    for y in start..height {
        let t = (y - start) as f32 / (height - start).max(1) as f32;
        let cover = 0.12 + 0.62 * t;
        for x in 0..image.width() {
            blend(image, x as i32, y as i32, [0, 0, 0], cover);
        }
    }
}

fn draw_ring(
    image: &mut RgbaImage,
    cx: f32,
    cy: f32,
    outer: f32,
    thickness: f32,
    percent: u8,
    color: [u8; 3],
) {
    let inner = outer - thickness;
    let filled = f32::from(percent.min(100)) / 100.0;
    for y in (cy - outer) as i32..=(cy + outer) as i32 {
        for x in (cx - outer) as i32..=(cx + outer) as i32 {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let r = dx.hypot(dy);
            let cover = (outer - r).clamp(0.0, 1.0) * (r - inner).clamp(0.0, 1.0);
            if cover == 0.0 {
                continue;
            }
            let turn = (dx.atan2(-dy) / std::f32::consts::TAU).rem_euclid(1.0);
            let paint = if turn < filled { color } else { [60, 60, 66] };
            blend(image, x, y, paint, cover);
        }
    }
}

fn draw_play_mark(image: &mut RgbaImage, x: f32, y: f32, size: f32, playing: bool, color: [u8; 3]) {
    let radius = size * 0.8;
    let (cx, cy) = (x + size / 2.0, y + size / 2.0);
    for py in (cy - radius) as i32..=(cy + radius) as i32 {
        for px in (cx - radius) as i32..=(cx + radius) as i32 {
            let d = (px as f32 + 0.5 - cx).hypot(py as f32 + 0.5 - cy);
            blend(image, px, py, [0, 0, 0], (radius - d + 0.5).clamp(0.0, 1.0) * 0.38);
        }
    }
    let half = size * 0.3;
    if playing {
        let left = cx - half * 0.65;
        let right = cx + half;
        for py in (cy - half) as i32..=(cy + half) as i32 {
            let t = ((py as f32 + 0.5 - cy).abs() / half).clamp(0.0, 1.0);
            let end = left + (right - left) * (1.0 - t);
            for px in (left as i32)..=(end as i32) {
                blend(image, px, py, color, 1.0);
            }
        }
    } else {
        let bar_w = (half * 0.42).max(1.5);
        let gap = half * 0.32;
        let top = (cy - half).round() as i32;
        let bottom = (cy + half).round() as i32;
        for py in top..=bottom {
            for px in (cx - gap - bar_w) as i32..=(cx - gap) as i32 {
                blend(image, px, py, color, 1.0);
            }
            for px in (cx + gap) as i32..=(cx + gap + bar_w) as i32 {
                blend(image, px, py, color, 1.0);
            }
        }
    }
}

fn draw_media_ring(
    image: &mut RgbaImage,
    media: &MediaOverlay,
    font: &FontVec,
    color: [u8; 3],
    accent: [u8; 3],
    margin: f32,
) {
    let (width, height) = (image.width() as f32, image.height() as f32);
    let room = width - margin * 2.0;
    let mark = height * 0.11;
    if media.live {
        draw_play_mark(image, width - margin - mark, margin, mark, media.playing, color);
    }
    let outer = width.min(height) * 0.29;
    let thickness = (width.min(height) * 0.055).max(3.0);
    let (cx, cy) = (width / 2.0, height * 0.47);
    if let Some(progress) = media.progress {
        draw_ring(image, cx, cy, outer, thickness, progress, accent);
    }
    let inner = (outer - thickness) * 2.0;
    if !media.time.is_empty() {
        let size = (inner * 0.42).min(height * 0.19);
        let (line, size) = fit_line(font, &media.time, size, inner * 0.92);
        let w = text_width(font, &line, size);
        draw_text_at(image, font, &line, size, (cx - w / 2.0, cy + size * 0.35), color, 1.0);
    }
    if !media.title.is_empty() {
        let desired = height * 0.125;
        let (text, size) = if media.scroll {
            (scroll_line(font, &media.title, desired, room, media.tick), desired)
        } else {
            fit_line(font, &media.title, desired, room)
        };
        let w = text_width(font, &text, size);
        let x = if media.scroll && w >= room - 1.0 { margin } else { (width - w) / 2.0 };
        draw_text_at(image, font, &text, size, (x, height - margin * 0.5), color, 0.95);
    }
    if media.show_program && !media.program.is_empty() {
        let size = height * 0.11;
        let mut left = margin;
        if let Some(icon) = &media.program_icon {
            let icon_size = height * 0.2;
            draw_picture_square(image, icon, margin, margin, icon_size);
            left += icon_size + height * 0.03;
        }
        let available = width - margin - left;
        let (line, size) = fit_line(font, &media.program, size, available);
        draw_text_at(image, font, &line, size, (left, margin + size * 0.9), color, 0.85);
    }
}

fn draw_media(
    image: &mut RgbaImage,
    media: &MediaOverlay,
    font: &FontVec,
    color: [u8; 3],
    accent: [u8; 3],
) {
    let (width, height) = (image.width() as f32, image.height() as f32);
    let margin = width * 0.07;
    let room = width - margin * 2.0;
    if media.art {
        scrim(image);
    }
    if media.face == MediaFace::Ring && media.progress.is_some() {
        draw_media_ring(image, media, font, color, accent, margin);
        return;
    }
    let mark = height * 0.11;
    if media.live {
        draw_play_mark(image, width - margin - mark, margin, mark, media.playing, color);
    }
    if media.show_program && !media.program.is_empty() {
        let icon_size = height * 0.24;
        let mut left = margin;
        if let Some(icon) = &media.program_icon {
            draw_picture_square(image, icon, margin, margin, icon_size);
            left += icon_size + height * 0.04;
        }
        let size = height * 0.125;
        let reserved = if media.live { mark + height * 0.06 } else { 0.0 };
        let available = width - margin - left - reserved;
        let (line, size) = fit_line(font, &media.program, size, available);
        draw_text_at(image, font, &line, size, (left, margin + size * 0.95), color, 0.92);
    }
    let bar_height = (height * 0.045).max(3.0);
    let bar_y = height - margin * 0.7 - bar_height;
    if let Some(progress) = media.progress {
        let bar_w = room;
        let filled = bar_w * f32::from(progress.min(100)) / 100.0;
        let (y0, y1) = (bar_y.round() as i32, (bar_y + bar_height).round() as i32);
        let x0 = margin.round() as i32;
        for y in y0..y1 {
            for x in 0..bar_w.round() as i32 {
                let paint = if (x as f32) < filled { accent } else { [60, 60, 66] };
                blend(image, x0 + x, y, paint, 1.0);
            }
        }
    }
    let top_limit = margin
        + if media.show_program { height * 0.27 } else { height * 0.02 }
        + if media.live { height * 0.02 } else { 0.0 };
    let bottom = if media.progress.is_some() { bar_y - height * 0.04 } else { height - margin };
    let bottom_line = !media.artist.is_empty() || !media.time.is_empty();
    let bottom_height = if bottom_line { height * 0.15 } else { 0.0 };
    let (lines, title_size) = {
        let mut size = height * 0.185;
        loop {
            let mut lines = if media.scroll {
                vec![scroll_line(font, &media.title, size, room, media.tick)]
            } else {
                wrap(&media.title, 2, |line| text_width(font, line, size) <= room)
            };
            if lines.is_empty() {
                lines.push(String::new());
            }
            let needed = lines.len() as f32 * size * 1.08 + bottom_height;
            let available = bottom - top_limit;
            if needed <= available || size <= height * 0.12 {
                break (lines, size);
            }
            size -= height * 0.015;
        }
    };
    let line_height = title_size * 1.08;
    let title_height = lines.len() as f32 * line_height;
    let start = (bottom - bottom_height - title_height).max(top_limit);
    let mut baseline = start + title_size * 0.92;
    for line in &lines {
        if line.is_empty() {
            baseline += line_height;
            continue;
        }
        let w = text_width(font, line, title_size);
        let x = if media.scroll && w >= room - 1.0 { margin } else { (width - w) / 2.0 };
        draw_text_at(image, font, line, title_size, (x, baseline), color, 1.0);
        baseline += line_height;
    }
    if bottom_line {
        let size = height * 0.12;
        let baseline = bottom - size * 0.12;
        let (time_text, time_size) = fit_line(font, &media.time, size, room * 0.62);
        let time_width =
            if time_text.is_empty() { 0.0 } else { text_width(font, &time_text, time_size) };
        let gap = width * 0.04;
        let artist_room =
            (room - time_width - if time_text.is_empty() { 0.0 } else { gap }).max(0.0);
        if !media.artist.is_empty() {
            let (artist, a_size) = fit_line(font, &media.artist, size, artist_room);
            draw_text_at(image, font, &artist, a_size, (margin, baseline), color, 0.82);
        }
        if !time_text.is_empty() {
            draw_text_at(
                image,
                font,
                &time_text,
                time_size,
                (width - margin - time_width, baseline),
                color,
                0.82,
            );
        }
    }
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

/// Sets a cover into a rounded card with a thin light edge, black around it.
pub fn card(image: DynamicImage) -> DynamicImage {
    let mut image = image.into_rgba8();
    let (width, height) = (image.width() as f32, image.height() as f32);
    let (inset, radius) = ((height * 0.045).round(), height * 0.16);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        // The distance outside the rounded rectangle, negative inside it.
        let dx = (x as f32 + 0.5 - width / 2.0).abs() - (width / 2.0 - inset - radius);
        let dy = (y as f32 + 0.5 - height / 2.0).abs() - (height / 2.0 - inset - radius);
        let out = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
        let cover = (0.5 - out).clamp(0.0, 1.0);
        let edge = (1.2 - (out + 1.0).abs()).clamp(0.0, 1.0) * 0.35;
        for channel in &mut pixel.0[..3] {
            let lit = f32::from(*channel) * (1.0 - edge) + 255.0 * edge;
            *channel = (lit * cover).round() as u8;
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

    fn sample_cover(width: u32, height: u32) -> std::sync::Arc<deckflux_platform::Picture> {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let u = x as f32 / width.max(1) as f32;
                let v = y as f32 / height.max(1) as f32;
                rgba.extend_from_slice(&[
                    (30.0 + 190.0 * u) as u8,
                    (70.0 + 120.0 * (1.0 - v)) as u8,
                    (120.0 + 110.0 * v) as u8,
                    255,
                ]);
            }
        }
        std::sync::Arc::new(deckflux_platform::Picture { width, height, rgba })
    }

    #[test]
    fn media_samples() {
        let Ok(folder) = std::env::var("DECKFLUX_SAMPLES") else { return };
        let cover = sample_cover(120, 120);
        let cases = [
            ("art", MediaFace::Auto, true, false, 0),
            ("art-scroll", MediaFace::Auto, true, true, 7),
            ("art-program", MediaFace::Art, true, false, 0),
            ("text", MediaFace::Text, false, false, 0),
            ("text-long", MediaFace::Text, false, false, 0),
            ("ring", MediaFace::Ring, false, false, 0),
        ];
        for (width, height) in [(120, 120), (176, 112)] {
            for (name, face, art, scroll, tick) in cases {
                let mut base = RgbaImage::new(width, height);
                if art {
                    for (x, y, pixel) in base.enumerate_pixels_mut() {
                        let u = x as f32 / width as f32;
                        let v = y as f32 / height as f32;
                        *pixel = Rgba([
                            (30.0 + 190.0 * u) as u8,
                            (70.0 + 120.0 * (1.0 - v)) as u8,
                            (120.0 + 110.0 * v) as u8,
                            255,
                        ]);
                    }
                } else {
                    base.pixels_mut().for_each(|p| *p = Rgba([16, 18, 26, 255]));
                }
                let long = name == "text-long" || scroll;
                let media = MediaOverlay {
                    title: if long {
                        "Call Me Baby (If You Don’t Know My Name) — a very long title".into()
                    } else {
                        "Call Me Baby (If You Don’t Know My Name)".into()
                    },
                    artist: "David Tavaré".into(),
                    program: "Spotify".into(),
                    program_icon: Some(sample_cover(32, 32)),
                    playing: true,
                    time: "-1:54".into(),
                    progress: Some(47),
                    face,
                    show_program: true,
                    scroll,
                    tick,
                    art,
                    live: true,
                };
                let overlay =
                    Overlay { media: Some(media), accent: Some(ACCENT), ..Overlay::default() };
                let image = draw(base.into(), &overlay, [255; 3]);
                image.save(format!("{folder}/media-{name}-{width}x{height}.png")).unwrap();
            }
        }
        let _ = cover;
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

#[test]
fn a_now_playing_tile_shows_text_and_only_a_timeline_it_has() {
    let base = || DynamicImage::new_rgb8(120, 120);
    let overlay = |progress: Option<u8>| Overlay {
        media: Some(MediaOverlay {
            title: "Song".into(),
            artist: "Band".into(),
            program: "App".into(),
            playing: true,
            time: if progress.is_some() { "-1:00".into() } else { String::new() },
            progress,
            live: true,
            ..Default::default()
        }),
        accent: Some(ACCENT),
        ..Default::default()
    };
    let count =
        |image: &RgbaImage, color: [u8; 3]| image.pixels().filter(|p| p.0[..3] == color).count();
    let with = draw(base(), &overlay(Some(40)), [255; 3]).into_rgba8();
    let without = draw(base(), &overlay(None), [255; 3]).into_rgba8();
    assert!(count(&with, ACCENT) > 100);
    assert_eq!(count(&without, ACCENT), 0);
    assert!(with.pixels().filter(|p| p.0 == [255, 255, 255, 255]).count() > 50);
    assert!(without.pixels().filter(|p| p.0 == [255, 255, 255, 255]).count() > 50);
}

#[test]
fn a_long_title_moves_when_it_scrolls() {
    let tile = |tick| {
        let overlay = Overlay {
            media: Some(MediaOverlay {
                title: "A very long title that cannot fit at once".into(),
                scroll: true,
                tick,
                live: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        draw(DynamicImage::new_rgb8(120, 120), &overlay, [255; 3]).into_rgba8()
    };
    assert_ne!(tile(0), tile(4));
}

/// Writes sample AI tool tiles to look at: `cargo test -p deckflux agent_samples -- --ignored`.
#[cfg(test)]
#[test]
#[ignore = "only draws pictures"]
fn agent_samples() {
    use crate::agents::Phase;
    let folder = std::env::temp_dir().join("deckflux-samples");
    std::fs::create_dir_all(&folder).unwrap();
    let cases = [
        ("pixel_buddy", Phase::Working, "Pracuje…", (112, 112), false),
        ("code_cloud", Phase::Waiting, "Czeka na Ciebie", (176, 112), false),
        ("shiba", Phase::Done, "Gotowe", (112, 112), false),
        ("cat_black", Phase::NoData, "Codex", (112, 112), false),
        ("fox", Phase::Idle, "Codex · Gotowe", (112, 112), true),
    ];
    for (i, (name, phase, status, (w, h), usage)) in cases.into_iter().enumerate() {
        let overlay = Overlay {
            agent: Some(AgentOverlay {
                status: status.into(),
                status_color: [235; 3],
                mascot: (!usage).then(|| crate::mascot::picture(name, phase, 0, true)).flatten(),
                bars: vec![("5h 83%".into(), 83, 83), ("7d 12% · 5d 2h".into(), 12, 12)],
                note: usage.then(|| "13.8M tok".into()),
            }),
            ..Overlay::default()
        };
        let image = draw(DynamicImage::new_rgb8(w, h), &overlay, [255; 3]);
        image.save(folder.join(format!("{i}.png"))).unwrap();
    }
}

/// A clip of the mascots moving as they do on a deck:
/// `cargo test -p deckflux agent_clip -- --ignored`
#[cfg(test)]
#[test]
#[ignore = "writes a GIF to the temp folder"]
fn agent_clip() {
    use crate::agents::Phase;
    let states = [
        (Phase::Idle, "Claude Code"),
        (Phase::Working, "Pracuje…"),
        (Phase::Waiting, "Czeka na Ciebie"),
        (Phase::Done, "Gotowe"),
    ];
    let file = std::fs::File::create(std::env::temp_dir().join("deckflux-clip.gif")).unwrap();
    let mut gif = image::codecs::gif::GifEncoder::new_with_speed(file, 10);
    gif.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
    for frame in 0..200u128 {
        let mut sheet = RgbaImage::new(4 * 180, 2 * 180);
        for (row, name) in ["pixel_buddy", "code_cloud"].into_iter().enumerate() {
            for (column, (phase, status)) in states.iter().enumerate() {
                let overlay = Overlay {
                    agent: Some(AgentOverlay {
                        status: status.to_string(),
                        status_color: [235; 3],
                        mascot: crate::mascot::picture(name, *phase, frame * 40, false),
                        bars: Vec::new(),
                        note: None,
                    }),
                    ..Overlay::default()
                };
                let tile = draw(DynamicImage::new_rgb8(176, 176), &overlay, [255; 3]);
                let (x, y) = (column as i64 * 180, row as i64 * 180);
                image::imageops::overlay(&mut sheet, &tile.to_rgba8(), x, y);
            }
        }
        let delay = image::Delay::from_numer_denom_ms(40, 1);
        gif.encode_frame(image::Frame::from_parts(sheet, 0, 0, delay)).unwrap();
    }
}

#[cfg(test)]
#[test]
fn a_discord_switch_shows_muted_and_talking() {
    let has = |headset, off, speaking, color: [u8; 3]| {
        let voice = Some(Voice { headset, off, speaking });
        let overlay = Overlay { voice, ..Overlay::default() };
        let image = draw(DynamicImage::new_rgb8(112, 112), &overlay, [255; 3]).into_rgba8();
        image.pixels().any(|p| p.0[..3] == color)
    };
    for headset in [false, true] {
        assert!(has(headset, true, None, [242, 63, 67]));
        assert!(!has(headset, false, None, [242, 63, 67]));
        assert!(has(headset, false, Some(true), [35, 165, 90]));
        assert!(!has(headset, false, Some(false), [35, 165, 90]));
    }
}

/// Writes the Discord switches to look at: `cargo test -p deckflux voice_samples -- --ignored`.
#[cfg(test)]
#[test]
#[ignore = "only draws pictures"]
fn voice_samples() {
    let mut sheet = RgbaImage::new(112 * 4 + 30, 112 * 2 + 10);
    let states = [(false, Some(false)), (false, Some(true)), (true, None), (false, None)];
    for (row, headset) in [false, true].into_iter().enumerate() {
        for (i, (off, speaking)) in states.into_iter().enumerate() {
            let voice = Some(Voice { headset, off, speaking });
            let overlay = Overlay { voice, ..Overlay::default() };
            let tile = draw(DynamicImage::new_rgb8(112, 112), &overlay, [255; 3]);
            image::imageops::replace(
                &mut sheet,
                &tile.into_rgba8(),
                i as i64 * 122,
                row as i64 * 122,
            );
        }
    }
    sheet.save(std::env::temp_dir().join("deckflux-voice.png")).unwrap();
}

/// Made-up people for the channel tile's test and samples.
#[cfg(test)]
fn crowd(count: usize, talking: bool) -> Overlay {
    let people = ["Ala", "Bartek", "Celina", "Dominik z długą nazwą", "Ela", "Franek"];
    let people = people.iter().take(count).enumerate().map(|(i, name)| deckflux_platform::Person {
        name: (*name).into(),
        picture: None,
        speaking: talking && i < 2,
        muted: (i == 1 || i == 2) && !talking,
        deaf: i == 2 && !talking,
    });
    Overlay { people: Some(std::sync::Arc::new(people.collect())), ..Overlay::default() }
}

#[cfg(test)]
#[test]
fn the_channel_tile_rings_only_a_talker() {
    let green = |overlay| {
        let image = draw(DynamicImage::new_rgb8(112, 112), &overlay, [255; 3]).into_rgba8();
        image.pixels().any(|p| p.0[..3] == [35, 165, 90])
    };
    assert!(green(crowd(3, true)));
    assert!(!green(crowd(6, false)));
}

/// Writes channel tiles to look at: `cargo test -p deckflux people_samples -- --ignored`.
#[cfg(test)]
#[test]
#[ignore = "only draws pictures"]
fn people_samples() {
    let mut sheet = RgbaImage::new(4 * 186, 2 * 122);
    for (row, width) in [112, 176].into_iter().enumerate() {
        for (i, overlay) in [crowd(6, true), crowd(6, false), crowd(3, false), crowd(1, false)]
            .into_iter()
            .enumerate()
        {
            let tile = draw(DynamicImage::new_rgb8(width, 112), &overlay, [255; 3]);
            image::imageops::replace(
                &mut sheet,
                &tile.into_rgba8(),
                i as i64 * 186,
                row as i64 * 122,
            );
        }
    }
    sheet.save(std::env::temp_dir().join("deckflux-people.png")).unwrap();
}

#[cfg(test)]
#[test]
fn a_card_is_black_around_and_keeps_its_middle() {
    let white = DynamicImage::ImageRgba8(RgbaImage::from_pixel(112, 112, Rgba([200; 4])));
    let card = card(white).into_rgba8();
    assert_eq!(card.get_pixel(0, 0).0[..3], [0; 3]);
    assert_eq!(card.get_pixel(56, 56).0[..3], [200; 3]);
}
