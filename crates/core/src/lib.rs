//! Platform- and device-independent logic: controls, actions, profiles and the
//! versioned configuration file.

mod action;
mod config;
mod control;
mod engine;

pub use action::{
    ACTIVE_PROGRAM, Action, ActionRef, Media, Microphone, Mouse, Obs, Stat, System, Volume,
};
pub use config::{
    Binding, Config, ConfigError, Controls, HomeAssistantServer, ObsServer, Profile, ROOT_FOLDER,
};
pub use control::Control;
pub use engine::{Actions, Engine, Tile};
