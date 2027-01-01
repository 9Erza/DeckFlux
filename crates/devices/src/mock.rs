//! A deck that exists only in memory, for tests and for work without hardware.

use std::{collections::VecDeque, time::Duration};

use image::DynamicImage;

use crate::{Deck, Descriptor, DeviceError, Input, Screen};

const DESCRIPTOR: Descriptor = Descriptor {
    id: "mock",
    name: "Mock deck",
    keys: 15,
    key_columns: 5,
    knobs: 0,
    key_image: (72, 72),
    strip_image: None,
    side: 0,
    holds: true,
};

#[derive(Default)]
pub struct MockDeck {
    pub inputs: VecDeque<Input>,
    pub screens: Vec<Screen>,
    pub brightness: u8,
}

impl Deck for MockDeck {
    fn descriptor(&self) -> &Descriptor {
        &DESCRIPTOR
    }

    async fn set_image(&mut self, screen: Screen, _: DynamicImage) -> Result<(), DeviceError> {
        self.screens.push(screen);
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }

    async fn set_brightness(&mut self, percent: u8) -> Result<(), DeviceError> {
        self.brightness = percent;
        Ok(())
    }

    async fn read(&mut self, timeout: Duration) -> Result<Vec<Input>, DeviceError> {
        if self.inputs.is_empty() {
            tokio::time::sleep(timeout).await;
        }
        Ok(self.inputs.pop_front().into_iter().collect())
    }

    async fn sleep(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }

    async fn wake(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }

    async fn off(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }

    async fn keep_alive(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }
}
