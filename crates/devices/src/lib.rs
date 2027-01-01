//! Device drivers. A driver describes its hardware as data and reports input as
//! [`Control`]s, so the rest of the application needs no device-specific code.

pub mod akp05e;
pub mod hsv293s;
pub mod mock;

use std::{error::Error, future::Future, time::Duration};

use deckflux_core::Control;
use image::DynamicImage;

#[derive(Clone, Copy, Debug)]
pub struct Descriptor {
    /// Stable name of the model, under which its profile is remembered.
    pub id: &'static str,
    pub name: &'static str,
    pub keys: u8,
    pub key_columns: u8,
    pub knobs: u8,
    /// Width and height of a key screen.
    pub key_image: (u32, u32),
    /// Width and height of one touch strip zone, if the deck has a strip.
    pub strip_image: Option<(u32, u32)>,
    /// Screens without buttons beside the keys, top to bottom.
    pub side: u8,
    /// Whether keys report their release, so that they can be held.
    pub holds: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Key(u8),
    Strip(u8),
    Side(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub control: Control,
    /// Controls without a release event report a press followed by a release.
    pub pressed: bool,
}

pub type DeviceError = Box<dyn Error + Send + Sync>;

/// `CRT DIS`, which wakes a sleeping screen. `mirajazz` sends it only once per
/// connection and has no call for it.
const WAKE: [u8; 9] = [0x00, b'C', b'R', b'T', 0x00, 0x00, b'D', b'I', b'S'];

pub trait Deck: Send {
    fn descriptor(&self) -> &Descriptor;

    /// Queues an upright image; [`Deck::flush`] shows it. Rotation is the driver's job.
    fn set_image(
        &mut self,
        screen: Screen,
        image: DynamicImage,
    ) -> impl Future<Output = Result<(), DeviceError>> + Send;

    fn flush(&mut self) -> impl Future<Output = Result<(), DeviceError>> + Send;

    fn set_brightness(
        &mut self,
        percent: u8,
    ) -> impl Future<Output = Result<(), DeviceError>> + Send;

    /// Turns the screens and their backlight off; input still arrives.
    /// Brightness zero is not enough: these decks keep glowing at it.
    fn sleep(&mut self) -> impl Future<Output = Result<(), DeviceError>> + Send;

    /// Turns the screens on again. Send the brightness and every image after it.
    fn wake(&mut self) -> impl Future<Output = Result<(), DeviceError>> + Send;

    /// Leaves the deck blank and dark, for when the application quits.
    fn off(&mut self) -> impl Future<Output = Result<(), DeviceError>> + Send;

    /// Waits up to `timeout` for input. An empty result means nothing happened.
    fn read(&mut self, timeout: Duration) -> impl Future<Output = Result<Vec<Input>, DeviceError>>;

    /// Has to be called about every 10 seconds on some hardware.
    fn keep_alive(&mut self) -> impl Future<Output = Result<(), DeviceError>> + Send;
}
