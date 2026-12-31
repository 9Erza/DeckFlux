//! Writes the changing value of a live tile on top of its image. The window
//! draws everything else, but it may be closed while the value changes.

use std::{fs, sync::OnceLock};

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use image::{DynamicImage, Rgba};

/// A bold font every installation of the system has, so none is bundled.
// shortcut: Windows and macOS paths only, add more with Linux support.
const FONTS: &[&str] = &[
    "C:\\Windows\\Fonts\\segoeuib.ttf",
    "C:\\Windows\\Fonts\\arialbd.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
];

fn font() -> Option<&'static FontVec> {
    static FONT: OnceLock<Option<FontVec>> = OnceLock::new();
    FONT.get_or_init(|| {
        FONTS.iter().find_map(|path| FontVec::try_from_vec(fs::read(path).ok()?).ok())
    })
    .as_ref()
}

/// Draws `text` in the middle of the image, as large as fits.
pub fn draw(image: DynamicImage, text: &str, color: [u8; 3]) -> DynamicImage {
    let Some(font) = font() else { return image };
    let mut image = image.into_rgba8();
    let (width, height) = (image.width() as f32, image.height() as f32);
    let measure = |size: f32| {
        let scaled = font.as_scaled(PxScale::from(size));
        text.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum::<f32>()
    };
    let mut size = height * 0.42;
    size *= (width * 0.88 / measure(size)).min(1.0);
    let scaled = font.as_scaled(PxScale::from(size));
    let mut x = (width - measure(size)) / 2.0;
    // Digits have no descenders, so centre on the part above the baseline.
    let baseline = (height + scaled.ascent() * 0.72) / 2.0;
    for c in text.chars() {
        let id = font.glyph_id(c);
        let glyph = id.with_scale_and_position(size, point(x, baseline));
        x += scaled.h_advance(id);
        let Some(outline) = font.outline_glyph(glyph) else { continue };
        let corner = outline.px_bounds().min;
        outline.draw(|dx, dy, cover| {
            let (px, py) = (corner.x as i32 + dx as i32, corner.y as i32 + dy as i32);
            if px < 0 || py < 0 || px >= image.width() as i32 || py >= image.height() as i32 {
                return;
            }
            let pixel = image.get_pixel_mut(px as u32, py as u32);
            let cover = cover.clamp(0.0, 1.0);
            let mix = |from: u8, to: u8| {
                (f32::from(from) * (1.0 - cover) + f32::from(to) * cover).round() as u8
            };
            let [r, g, b, _] = pixel.0;
            *pixel = Rgba([mix(r, color[0]), mix(g, color[1]), mix(b, color[2]), 255]);
        });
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
    fn writes_on_the_image() {
        let blank = DynamicImage::new_rgb8(120, 120);
        let written = draw(blank, "12:34:56", color(Some("#ff0000"))).into_rgba8();
        let red = written.pixels().filter(|p| p.0 == [255, 0, 0, 255]).count();
        assert!(red > 50, "{red}");
    }
}
