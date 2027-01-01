//! AJAZZ AKP05E: 10 screen keys, 4 knobs and a touch strip.
//!
//! The protocol constants were learned from LateralHen/opendeck-akp05 (GPL-3.0).

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use deckflux_core::Control;
use image::DynamicImage;
use mirajazz::{
    device::{Device, DeviceQuery, list_devices},
    error::MirajazzError,
    state::DeviceStateReader,
    types::{DeviceInput, ImageFormat, ImageMirroring, ImageMode, ImageRotation},
};

use crate::{Deck, Descriptor, DeviceError, Input, Screen};

const QUERY: DeviceQuery = DeviceQuery::new(0xFFA0, 1, 0x0300, 0x3004);

const DESCRIPTOR: Descriptor = Descriptor {
    id: "akp05e",
    name: "AJAZZ AKP05E",
    keys: 10,
    key_columns: 5,
    knobs: 4,
    key_image: (120, 120),
    strip_image: Some((176, 112)),
    side: 0,
    holds: true,
};

/// Raw input of the last reads. mirajazz only passes a plain function pointer to
/// its reader, and its input types cannot express the strip.
// shortcut: one AKP05E at a time, give each device its own queue for two.
static RAW: Mutex<Vec<(u8, u8)>> = Mutex::new(Vec::new());

fn collect(code: u8, state: u8) -> Result<DeviceInput, MirajazzError> {
    RAW.lock().unwrap_or_else(|e| e.into_inner()).push((code, state));
    Ok(DeviceInput::NoData)
}

fn decode(code: u8, state: u8) -> Vec<Input> {
    let tap = |control| vec![Input { control, pressed: true }, Input { control, pressed: false }];
    match code {
        0x01..=0x0A => vec![Input { control: Control::Key(code - 1), pressed: state != 0 }],
        0xA0 => tap(Control::KnobLeft(0)),
        0xA1 => tap(Control::KnobRight(0)),
        0x50 => tap(Control::KnobLeft(1)),
        0x51 => tap(Control::KnobRight(1)),
        0x90 => tap(Control::KnobLeft(2)),
        0x91 => tap(Control::KnobRight(2)),
        0x70 => tap(Control::KnobLeft(3)),
        0x71 => tap(Control::KnobRight(3)),
        0x37 => tap(Control::KnobPress(0)),
        0x35 => tap(Control::KnobPress(1)),
        0x33 => tap(Control::KnobPress(2)),
        0x36 => tap(Control::KnobPress(3)),
        0x40..=0x43 => tap(Control::StripTap(code - 0x40)),
        0x39 => tap(Control::SwipeLeft),
        0x38 => tap(Control::SwipeRight),
        _ => Vec::new(),
    }
}

/// The mirajazz image index and size of a screen: strip zones come first, then
/// the bottom row of keys, then the top row.
fn image_slot(screen: Screen) -> Option<(u8, (u32, u32))> {
    match screen {
        Screen::Key(i @ 0..5) => Some((i + 10, DESCRIPTOR.key_image)),
        Screen::Key(i @ 5..10) => Some((i, DESCRIPTOR.key_image)),
        Screen::Strip(i @ 0..4) => Some((i, DESCRIPTOR.strip_image?)),
        _ => None,
    }
}

pub struct Akp05e {
    device: Device,
    reader: Arc<DeviceStateReader>,
}

impl Akp05e {
    /// Returns `None` when no AKP05E is connected.
    pub async fn open() -> Result<Option<Self>, DeviceError> {
        let Some(info) = list_devices(&[QUERY]).await?.into_iter().next() else {
            return Ok(None);
        };
        let device = Device::connect(&info, 3, 10, 4).await?;
        device.clear_all_button_images().await?;
        // Never replay input left over from a disconnected reader.
        RAW.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let reader = device.get_reader(collect);
        Ok(Some(Self { device, reader }))
    }
}

impl Deck for Akp05e {
    fn descriptor(&self) -> &Descriptor {
        &DESCRIPTOR
    }

    async fn set_image(&mut self, screen: Screen, image: DynamicImage) -> Result<(), DeviceError> {
        let Some((index, (width, height))) = image_slot(screen) else {
            return Err(format!("no such screen: {screen:?}").into());
        };
        let format = ImageFormat {
            mode: ImageMode::JPEG,
            size: (width as usize, height as usize),
            rotation: ImageRotation::Rot180,
            mirror: ImageMirroring::None,
        };
        Ok(self.device.set_button_image(index, format, image).await?)
    }

    async fn flush(&mut self) -> Result<(), DeviceError> {
        Ok(self.device.flush().await?)
    }

    async fn set_brightness(&mut self, percent: u8) -> Result<(), DeviceError> {
        Ok(self.device.set_brightness(percent).await?)
    }

    async fn sleep(&mut self) -> Result<(), DeviceError> {
        Ok(self.device.sleep().await?)
    }

    async fn wake(&mut self) -> Result<(), DeviceError> {
        Ok(self.device.write_extended_data(&mut crate::WAKE.to_vec()).await?)
    }

    async fn off(&mut self) -> Result<(), DeviceError> {
        Ok(self.device.shutdown().await?)
    }

    async fn read(&mut self, timeout: Duration) -> Result<Vec<Input>, DeviceError> {
        self.reader.read(Some(timeout)).await?;
        let raw = std::mem::take(&mut *RAW.lock().unwrap_or_else(|e| e.into_inner()));
        Ok(raw.into_iter().flat_map(|(code, state)| decode(code, state)).collect())
    }

    async fn keep_alive(&mut self) -> Result<(), DeviceError> {
        Ok(self.device.keep_alive().await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_input_and_maps_screens() {
        let key = Input { control: Control::Key(9), pressed: false };
        assert_eq!(decode(0x0A, 0), [key]);
        assert_eq!(decode(0x41, 0).len(), 2);
        assert!(decode(0xFF, 1).is_empty());
        // Checked on the hardware: 0xA0 is a turn to the left, 0x39/0x38 swipes.
        assert_eq!(decode(0xA0, 0)[0].control, Control::KnobLeft(0));
        assert_eq!(decode(0x39, 0)[0].control, Control::SwipeLeft);
        assert_eq!(decode(0x38, 0)[0].control, Control::SwipeRight);
        assert_eq!(image_slot(Screen::Key(0)).unwrap().0, 10);
        assert_eq!(image_slot(Screen::Key(5)).unwrap().0, 5);
        assert!(image_slot(Screen::Key(10)).is_none());
    }
}
