use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// An action as stored in the configuration. It is referenced by id and version
/// so that actions from future plugins survive a load and save untouched.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionRef {
    pub id: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub params: Value,
}

/// Stands for whichever program is in front.
pub const ACTIVE_PROGRAM: &str = "@active";

/// The built-in actions, all at version 1.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "id", content = "params", rename_all = "snake_case")]
pub enum Action {
    /// Keys pressed together, modifiers first, for example `["ctrl", "shift", "m"]`.
    Hotkey {
        keys: Vec<String>,
    },
    Text {
        text: String,
    },
    Run {
        program: String,
        #[serde(default)]
        args: Vec<String>,
        /// Bring its window up instead, if it already has one.
        #[serde(default)]
        switch: bool,
    },
    /// A URL or a file path, opened with the system default application.
    Open {
        target: String,
    },
    Media {
        command: Media,
    },
    Microphone {
        command: Microphone,
    },
    /// The volume of one program, named by its file, for example `spotify.exe`,
    /// or [`ACTIVE_PROGRAM`] for the one in front.
    AppVolume {
        program: String,
        command: Volume,
    },
    /// Makes one of these sound outputs the default, cycling if there are several.
    AudioOutput {
        devices: Vec<String>,
    },
    /// The same as `AudioOutput`, for the default microphone.
    AudioInput {
        devices: Vec<String>,
    },
    CloseProgram {
        program: String,
    },
    /// An HTTP request sent in the background.
    Webhook {
        url: String,
        #[serde(default)]
        body: String,
    },
    /// Runs `first` and `second` in turns.
    Toggle {
        first: ActionRef,
        second: ActionRef,
    },
    /// A live tile: the screen shows the time. Pressing does nothing.
    Clock {
        #[serde(default)]
        seconds: bool,
        /// Show the day and month instead.
        #[serde(default)]
        date: bool,
        /// A time zone such as `Asia/Tokyo`; empty means the computer's own.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        zone: String,
        /// Write the date as plain text instead of drawing a calendar page.
        #[serde(default)]
        plain: bool,
        /// Leave holidays and other occasions off the calendar page.
        #[serde(default)]
        no_occasions: bool,
    },
    /// A live tile: a countdown from `minutes`, or a stopwatch for 0. Presses
    /// start, stop and reset it.
    Timer {
        #[serde(default)]
        minutes: u32,
        /// Added to the minutes.
        #[serde(default)]
        seconds: u32,
        /// Minutes of rest after each countdown; with these the two take turns
        /// until stopped.
        #[serde(default)]
        rest: u32,
        /// A sound file played when a countdown or a rest ends; empty is silent.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        sound: String,
    },
    /// A live tile that counts presses; holding the key, or `reset`, starts over.
    Counter {
        #[serde(default)]
        reset: bool,
    },
    /// Turns to the page `step` places further, around the end.
    Page {
        step: i8,
    },
    /// A live tile: how busy the computer is, as a number or a gauge, coloured
    /// once the value passes `warn` or `alarm`.
    Monitor {
        source: Stat,
        #[serde(default)]
        gauge: Gauge,
        #[serde(default)]
        warn: Option<u32>,
        #[serde(default)]
        alarm: Option<u32>,
    },
    /// A live tile: the first lines a program prints, asked again every
    /// `every` seconds while the tile is shown.
    Command {
        program: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        every: u32,
    },
    /// A live tile: whether a web address answers, and how fast. A press opens it.
    Status {
        url: String,
    },
    /// A live tile: one value from a JSON document on the web. `path` names it,
    /// for example `data.0.price`.
    Value {
        url: String,
        #[serde(default)]
        path: String,
        #[serde(default)]
        unit: String,
        #[serde(default)]
        every: u32,
    },
    /// A live tile: the weather in a town, from Open-Meteo.
    Weather {
        city: String,
        /// `latitude,longitude` of the place chosen for `city`, so a name that
        /// several places have means the one the user saw.
        #[serde(default)]
        at: String,
    },
    /// A live tile: the track playing now. A press pauses or resumes it.
    NowPlaying,
    /// Controls OBS Studio through its WebSocket server. `name` is the scene or
    /// audio source for the commands that need one.
    Obs {
        command: Obs,
        #[serde(default)]
        name: String,
    },
    /// Plays a sound file, on the named output or the default one. With no
    /// file it stops every sound.
    Sound {
        #[serde(default)]
        path: String,
        #[serde(default)]
        device: String,
    },
    /// Calls a Home Assistant service, for example `light.toggle`.
    HomeAssistant {
        service: String,
        #[serde(default)]
        entity: String,
    },
    /// An action of a plugin installed on this computer.
    Plugin {
        plugin: String,
        action: String,
        #[serde(default)]
        values: std::collections::BTreeMap<String, String>,
    },
    Mouse {
        command: Mouse,
    },
    System {
        command: System,
    },
    /// Makes the deck brighter or dimmer by `step` percent.
    Brightness {
        step: i8,
    },
    SwitchProfile {
        profile: String,
    },
    OpenFolder {
        folder: String,
    },
    Back,
    /// A pause, for use inside a sequence.
    Wait {
        ms: u64,
    },
    Sequence {
        steps: Vec<ActionRef>,
        #[serde(default)]
        delay_ms: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    PlayPause,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    Mute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stat {
    Cpu,
    Ram,
    /// How full the system drive is.
    Disk,
    /// How busy the graphics card is.
    Gpu,
    GpuTemp,
    /// Network speed, received and sent.
    Download,
    Upload,
    /// Memory in use, in gigabytes.
    RamUsed,
    /// Graphics memory in use.
    Vram,
    /// Power the graphics card draws, in percent of its limit.
    GpuPower,
    GpuFan,
    /// From LibreHardwareMonitor, if it runs.
    CpuTemp,
    DiskFree,
    Battery,
    /// Time since the computer started.
    Uptime,
}

impl Stat {
    /// Whether it is a low value that needs attention.
    pub fn low_is_bad(self) -> bool {
        matches!(self, Self::Battery | Self::DiskFree)
    }
}

/// How a statistic is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gauge {
    #[default]
    Number,
    /// The last readings.
    Graph,
    Ring,
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Obs {
    Scene,
    Record,
    Stream,
    Mute,
    VirtualCamera,
    SaveReplay,
    PauseRecording,
    StudioTransition,
    /// Shows or hides the source `name` in the current scene.
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mouse {
    LeftClick,
    MiddleClick,
    RightClick,
    DoubleClick,
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
}

/// Things every desktop system can do, each in its own way.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum System {
    Lock,
    Screenshot,
    ShowDesktop,
    TaskManager,
    Calculator,
    FileManager,
    Sleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Microphone {
    Toggle,
    Mute,
    Unmute,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Volume {
    Up,
    Down,
    Mute,
}

impl ActionRef {
    /// Returns `None` for an unknown id, a newer version or invalid parameters.
    pub fn resolve(&self) -> Option<Action> {
        if self.version != 1 {
            return None;
        }
        let mut value = json!({ "id": self.id });
        if !self.params.is_null() {
            value["params"] = self.params.clone();
        }
        serde_json::from_value(value).ok()
    }
}
