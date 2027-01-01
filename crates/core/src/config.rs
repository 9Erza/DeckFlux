use std::{collections::BTreeMap, fmt, fs, io, io::Write, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{ActionRef, Control};

const VERSION: u32 = 1;
pub const ROOT_FOLDER: &str = "root";

pub type Controls = BTreeMap<Control, Binding>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Background colour of the screen, as `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Look of the screen (text colour, label position and so on). Owned by the
    /// interface, which draws the image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<serde_json::Value>,
    /// The finished screen image (icon and label) as a PNG data URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// How the screen looks while the action is on (muted, toggled). Owned by
    /// the interface, like `style`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<serde_json::Value>,
    /// The finished image for that state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<ActionRef>,
    /// Run when a key is held instead of pressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_action: Option<ActionRef>,
    /// Run when a key is pressed twice quickly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_action: Option<ActionRef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// Programs, by file name, that bring this profile up when they are in front.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<String>,
    /// The only deck that follows `apps`, by id; none means every deck.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck: Option<String>,
    /// Folders that are further pages after the first, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<String>,
    /// Folder id to its bindings. [`ROOT_FOLDER`] is shown first.
    pub folders: BTreeMap<String, Controls>,
}

/// Where Home Assistant is, and the long-lived access token for it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeAssistantServer {
    pub url: String,
    pub token: String,
}

/// Hours during which the decks are dimmer, for example from 22 to 7.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Night {
    pub from: u8,
    pub to: u8,
    pub brightness: u8,
}

/// Existing saved server settings predate the optional local bridge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObsMode {
    Auto,
    Native,
    #[default]
    Websocket,
}

/// Local OBS transport and optional WebSocket credentials.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObsServer {
    #[serde(default)]
    pub mode: ObsMode,
    pub port: u16,
    /// Kept as plain text, as OBS itself keeps it.
    pub password: String,
}

impl Default for ObsServer {
    fn default() -> Self {
        Self { mode: ObsMode::Auto, port: 4455, password: String::new() }
    }
}

/// Receiving hooks from AI tools on this computer's loopback address.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentsSettings {
    pub enabled: bool,
    pub port: u16,
    /// Generated for this computer and checked on every hook request.
    pub token: String,
}

impl Default for AgentsSettings {
    fn default() -> Self {
        Self { enabled: false, port: 45870, token: String::new() }
    }
}

/// Settings for the optional Discord IPC integration. Tokens live only in the
/// system's credential store, never in this file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscordSettings {
    /// Public application Client ID from the Discord Developer Portal.
    pub client_id: String,
    /// Subscribe to voice channel members and speaking states.
    pub show_members: bool,
    /// Fetch member avatars (128 px, RAM only, never saved to disk).
    pub show_avatars: bool,
    /// Hide member names and avatars in the editor UI.
    pub hide_names: bool,
}

// A tile or knob about people is the request for them, so both lists start switched on.
impl Default for DiscordSettings {
    fn default() -> Self {
        Self { client_id: String::new(), show_members: true, show_avatars: true, hide_names: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub version: u32,
    pub brightness: u8,
    /// Minutes without input after which the decks go dark; 0 is never.
    #[serde(default)]
    pub sleep_after: u32,
    /// A swipe on the strip leaves the pages alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed_pages: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub night: Option<Night>,
    /// The owner lets passwords be written into this file when the system's
    /// credential store refuses them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain_secrets: bool,
    /// Interface language; `None` follows the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// How to reach OBS Studio; `None` means its default port without a password.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obs: Option<ObsServer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_assistant: Option<HomeAssistantServer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<AgentsSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discord: Option<DiscordSettings>,
    pub active_profile: String,
    /// The deck that `active_profile` is on, once one has been connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck: Option<String>,
    /// The profiles chosen on the other decks, by deck id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub decks: BTreeMap<String, String>,
    /// Names the user gave their decks, by deck id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deck_names: BTreeMap<String, String>,
    /// Profile id to profile.
    pub profiles: BTreeMap<String, Profile>,
}

impl Default for Config {
    fn default() -> Self {
        let profile = Profile {
            name: "Default".into(),
            apps: Vec::new(),
            deck: None,
            pages: Vec::new(),
            folders: BTreeMap::from([(ROOT_FOLDER.into(), starter_controls())]),
        };
        Self {
            version: VERSION,
            brightness: 60,
            sleep_after: 0,
            fixed_pages: false,
            night: None,
            plain_secrets: false,
            language: None,
            obs: None,
            home_assistant: None,
            agents: None,
            discord: None,
            active_profile: "default".into(),
            deck: None,
            decks: BTreeMap::new(),
            deck_names: BTreeMap::new(),
            profiles: BTreeMap::from([("default".into(), profile)]),
        }
    }
}

/// What a new installation shows: a link to support the author on the first key,
/// which the user can change or remove like any other.
fn starter_controls() -> Controls {
    let support = Binding {
        icon: Some("lucide:cup".into()),
        color: Some("#ffdd00".into()),
        action: Some(ActionRef {
            id: "open".into(),
            version: 1,
            params: json!({ "target": "https://buymeacoffee.com/9erza" }),
        }),
        ..Binding::default()
    };
    Controls::from([(Control::Key(0), support)])
}

#[derive(Debug)]
pub enum ConfigError {
    Io(io::Error),
    Parse(serde_json::Error),
    /// Written by a newer DeckFlux; loading and saving it would lose data.
    NewerVersion(u32),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "configuration file: {e}"),
            Self::Parse(e) => write!(f, "invalid configuration: {e}"),
            Self::NewerVersion(v) => write!(f, "configuration version {v} is newer than {VERSION}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<io::Error> for ConfigError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for ConfigError {
    fn from(e: serde_json::Error) -> Self {
        Self::Parse(e)
    }
}

impl Config {
    /// The deck brightness at `hour` of the day.
    pub fn brightness_at(&self, hour: u8) -> u8 {
        match self.night {
            Some(n) if self.is_night(hour) => n.brightness,
            _ => self.brightness,
        }
    }

    /// Whether `hour` falls in the night hours, which may run over midnight.
    pub fn is_night(&self, hour: u8) -> bool {
        self.night.is_some_and(|n| {
            if n.from <= n.to {
                (n.from..n.to).contains(&hour)
            } else {
                hour >= n.from || hour < n.to
            }
        })
    }

    /// A missing file gives the default configuration. Any other problem is an
    /// error, so a damaged file is never silently replaced.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let value: serde_json::Value = serde_json::from_str(&text)?;
        if let Some(version) = value["version"].as_u64()
            && version > u64::from(VERSION)
        {
            return Err(ConfigError::NewerVersion(version as u32));
        }
        Ok(serde_json::from_value(value)?)
    }

    /// Keeps a copy of the file as it was before the first change of `day`, in a
    /// `backups` folder beside it, and only the `keep` newest of them.
    pub fn back_up(path: &Path, day: &str, keep: usize) -> Result<(), ConfigError> {
        if !path.exists() {
            return Ok(());
        }
        let folder = path.with_file_name("backups");
        let copy = folder.join(format!("config-{day}.json"));
        if copy.exists() {
            return Ok(());
        }
        // A fallback password must not spread to daily copies.
        let mut backup = Self::load(path)?;
        if let Some(obs) = &mut backup.obs {
            obs.password.clear();
        }
        if let Some(home) = &mut backup.home_assistant {
            home.token.clear();
        }
        if let Some(agents) = &mut backup.agents {
            agents.token.clear();
        }
        backup.save(&copy)?;
        // Only our own files are counted and removed; their names sort by date.
        let ours = |name: &str| name.starts_with("config-") && name.ends_with(".json");
        let mut copies: Vec<_> = fs::read_dir(&folder)?
            .flatten()
            .filter(|entry| entry.file_name().to_str().is_some_and(ours))
            .map(|entry| entry.path())
            .collect();
        copies.sort();
        for old in &copies[..copies.len().saturating_sub(keep)] {
            fs::remove_file(old)?;
        }
        Ok(())
    }

    /// Writes a temporary file first, so a crash cannot leave a half-written configuration.
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("json.tmp");
        // May hold fallback secrets, so keep it private to the user.
        #[cfg(unix)]
        let mut file = {
            use std::os::unix::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&temp)?
        };
        #[cfg(not(unix))]
        let mut file = fs::File::create(&temp)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        Ok(())
    }
}
