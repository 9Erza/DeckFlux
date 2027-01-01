//! Platform- and device-independent logic: controls, actions, profiles and the
//! versioned configuration file.

mod action;
mod config;
mod control;
mod engine;

pub use action::{
    ACTIVE_PROGRAM, Action, ActionRef, DialFunction, DialMode, DiscordCmd, Gauge, Media,
    Microphone, Mouse, Obs, PLAYING_PROGRAM, Stat, System, Volume,
};
pub use config::{
    AgentsSettings, Binding, Config, ConfigError, Controls, DiscordSettings, HomeAssistantServer,
    Night, ObsMode, ObsServer, Profile, ROOT_FOLDER,
};
pub use control::Control;
pub use engine::{Actions, DialTimer, DialView, Engine, Tile};
