//! Hardware probe for the AJAZZ AKP05E: draws a numbered test image in every
//! screen slot and prints raw input codes.
//!
//! Usage: `cargo run -p deckflux-probe -- [seconds]` (default 60).
//! The protocol constants were learned from LateralHen/opendeck-akp05 (GPL-3.0).

use std::time::{Duration, Instant};

use image::{DynamicImage, Rgb, RgbImage};
use mirajazz::{
    device::{Device, DeviceQuery, list_devices},
    error::MirajazzError,
    types::{DeviceInput, ImageFormat, ImageMirroring, ImageMode, ImageRotation},
};

/// Vendor interface of the AKP05E.
const AKP05E: DeviceQuery = DeviceQuery::new(0xFFA0, 1, 0x0300, 0x3004);

/// 3x5 digit bitmaps, one row per 3 bits, top row first.
const DIGITS: [u16; 10] =
    [0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757, 0o75717];

/// The number `n` in white, plus a red square marking the top-left corner.
fn test_image(n: u8, width: u32, height: u32) -> DynamicImage {
    let mut img = RgbImage::from_pixel(width, height, Rgb([0, 40, 110]));
    let cell = height / 10;
    let mut fill = |x0: u32, y0: u32, color: Rgb<u8>| {
        for y in y0..y0 + cell {
            for x in x0..x0 + cell {
                img.put_pixel(x, y, color);
            }
        }
    };
    fill(0, 0, Rgb([220, 0, 0]));
    let text = n.to_string();
    let left = (width - cell * (4 * text.len() as u32 - 1)) / 2;
    for (i, digit) in text.bytes().enumerate() {
        let bits = DIGITS[usize::from(digit - b'0')];
        for bit in 0..15 {
            if bits & (1 << (14 - bit)) != 0 {
                let x = left + cell * (i as u32 * 4 + bit % 3);
                fill(x, cell * (bit / 3) + cell * 5 / 2, Rgb([255, 255, 255]));
            }
        }
    }
    img.into()
}

fn print_input(code: u8, state: u8) -> Result<DeviceInput, MirajazzError> {
    println!("input code={code:#04x} state={state}");
    Ok(DeviceInput::NoData)
}

#[tokio::main]
async fn main() -> Result<(), MirajazzError> {
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    let Some(info) = list_devices(&[AKP05E]).await?.into_iter().next() else {
        eprintln!("AKP05E (0300:3004) not found");
        std::process::exit(1);
    };
    println!("found {info:?}");
    println!("firmware {:?}", Device::read_firmware_version(&info).await?);

    let device = Device::connect(&info, 3, 10, 4).await?;
    device.set_brightness(60).await?;
    device.clear_all_button_images().await?;

    // Protocol slots 1-4 are expected to be the touch strip, 6-15 the keys.
    for slot in 1..=15u8 {
        let size = match slot {
            1..=4 => (176, 112),
            6.. => (120, 120),
            _ => continue,
        };
        let format = ImageFormat {
            mode: ImageMode::JPEG,
            size,
            rotation: ImageRotation::Rot180,
            mirror: ImageMirroring::None,
        };
        let image = test_image(slot, size.0 as u32, size.1 as u32);
        device.set_button_image(slot - 1, format, image).await?;
    }
    device.flush().await?;
    println!("images sent; listening for {seconds} s");

    let reader = device.get_reader(print_input);
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut keep_alive = Instant::now();
    while Instant::now() < end {
        if keep_alive.elapsed() >= Duration::from_secs(10) {
            device.keep_alive().await?;
            keep_alive = Instant::now();
        }
        reader.read(Some(Duration::from_secs(1))).await?;
    }
    Ok(())
}
