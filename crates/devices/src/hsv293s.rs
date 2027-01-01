//! Mirabox HSV293S and its clones, such as the FHOU 15-key deck: 15 screen keys.
//! It reports a press only, never the release.
//!
//! The protocol constants were learned from 4ndv/opendeck-akp153 (GPL-3.0).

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

const QUERY: DeviceQuery = DeviceQuery::new(0xFFA0, 1, 0x5548, 0x6670);

const DESCRIPTOR: Descriptor = Descriptor {
    id: "hsv293s",
    name: "Mirabox 293S",
    keys: 15,
    key_columns: 5,
    knobs: 0,
    key_image: (85, 85),
    strip_image: None,
    side: 3,
    holds: false,
};

/// The keys and the three screens beside them, which have no buttons.
const SLOTS: usize = 18;

// shortcut: one of these decks at a time, give each device its own queue for two.
static RAW: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn collect(code: u8, _: u8) -> Result<DeviceInput, MirajazzError> {
    RAW.lock().unwrap_or_else(|e| e.into_inner()).push(code);
    Ok(DeviceInput::NoData)
}

/// The device counts down each column, starting at the right one.
fn slot(key: u8) -> u8 {
    let (row, column) = (key / 5, key % 5);
    (4 - column) * 3 + row
}

/// A press and its release for the key with this input code.
fn decode(code: u8) -> Vec<Input> {
    let Some(key) = (0..DESCRIPTOR.keys).find(|key| slot(*key) + 1 == code) else {
        return Vec::new();
    };
    let control = Control::Key(key);
    vec![Input { control, pressed: true }, Input { control, pressed: false }]
}

pub struct Hsv293s {
    device: Device,
    reader: Arc<DeviceStateReader>,
}

impl Hsv293s {
    /// Returns `None` when no such deck is connected.
    pub async fn open() -> Result<Option<Self>, DeviceError> {
        let Some(info) = list_devices(&[QUERY]).await?.into_iter().next() else {
            return Ok(None);
        };
        let device = Device::connect(&info, 1, SLOTS, 0).await?;
        device.clear_all_button_images().await?;
        // Never replay input left over from a disconnected reader.
        RAW.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let reader = device.get_reader(collect);
        Ok(Some(Self { device, reader }))
    }
}

impl Deck for Hsv293s {
    fn descriptor(&self) -> &Descriptor {
        &DESCRIPTOR
    }

    async fn set_image(&mut self, screen: Screen, image: DynamicImage) -> Result<(), DeviceError> {
        let slot = match screen {
            Screen::Key(key @ 0..15) => slot(key),
            // Top to bottom, after the key slots.
            Screen::Side(i @ 0..3) => 15 + i,
            _ => return Err(format!("no such screen: {screen:?}").into()),
        };
        let format = ImageFormat {
            mode: ImageMode::JPEG,
            size: (85, 85),
            rotation: ImageRotation::Rot90,
            mirror: ImageMirroring::Both,
        };
        Ok(self.device.set_button_image(slot, format, image).await?)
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
        Ok(raw.into_iter().flat_map(decode).collect())
    }

    /// This protocol version has no such message.
    async fn keep_alive(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_keys_to_slots_and_back() {
        // Top left, top right and bottom left, as the reference driver has them.
        assert_eq!([slot(0), slot(4), slot(10)], [12, 0, 14]);
        for key in 0..15 {
            assert_eq!(decode(slot(key) + 1)[0].control, Control::Key(key));
        }
        assert!(decode(0).is_empty());
        assert!(decode(16).is_empty());
    }
}
