//! Executes actions through the operating system.

#[cfg(windows)]
mod audio;
mod dial;
pub mod discord;
mod feeds;
#[cfg(windows)]
mod gpu;
mod home;
#[cfg(windows)]
mod icon;
pub mod live;
mod media;
mod obs;
mod paste;
mod plugin;
#[cfg(windows)]
mod programs;
mod sensors;
pub use feeds::{Place, command_output, favicon, find_places, json_value, url_status, weather};
#[cfg(windows)]
pub use icon::file_icon;

// shortcut: no program icons outside Windows, add them with macOS support.
#[cfg(not(windows))]
pub fn file_icon(_: &str) -> Option<(u32, u32, Vec<u8>)> {
    None
}
#[cfg(windows)]
pub use programs::{Installed, installed_programs};

// shortcut: no list of programs outside Windows, add it with macOS support.
#[cfg(not(windows))]
#[derive(Debug, serde::Serialize)]
pub struct Installed {}
#[cfg(not(windows))]
pub fn installed_programs() -> Vec<Installed> {
    Vec::new()
}
pub use plugin::{Plugin, plugins, run_plugin};
pub use sensors::{battery, cpu_temperature, disk_free, disk_used, memory, uptime};
mod sound;
pub use dial::{DialReading, view as dial_view};
pub use home::home_assistant;
pub use live::{LiveState, Person, Picture, Tone, Wanted, live};
pub use media::{MediaCommand, MediaSession, MediaSource, MediaState};
pub use sound::sound_devices;

/// What the media sessions play right now.
pub fn media_state() -> MediaState {
    media::state()
}

/// Plays, pauses, skips or seeks the current media session.
pub fn media_command(command: MediaCommand) -> Result<(), ExecuteError> {
    media::command(command).map_err(|e| e.into())
}

/// Sessions that could be followed, for the editor's list.
pub fn media_sources() -> Vec<MediaSource> {
    media::sources()
}

/// A readable name for a media application id.
pub fn media_source_name(source: &str) -> String {
    media::source_name(source)
}
mod update;
pub use obs::{obs, obs_bridge, obs_lists};
pub use update::{RELEASES, newer_release};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use crate::windows::{foreground_program, idle_time, locked, now_playing, open_programs};

use std::{process::Command, thread, time::Duration};

#[cfg(windows)]
use deckflux_core::Volume;
use deckflux_core::{ACTIVE_PROGRAM, Action, Media, Mouse, PLAYING_PROGRAM, System};
use enigo::{Axis, Button, Direction, Enigo, Key, Keyboard, Mouse as _, Settings};

pub type ExecuteError = Box<dyn std::error::Error + Send + Sync>;

/// Runs one action. Navigation and sequences are handled by the core engine.
pub fn execute(action: &Action) -> Result<(), ExecuteError> {
    match action {
        Action::Hotkey { keys } => hotkey(keys)?,
        Action::Text { text } => paste::write(text)?,
        Action::Sound { path, device } => sound::play(path, device)?,
        Action::Media { command } => enigo()?.key(media_key(*command), Direction::Click)?,
        Action::Run { program, args, switch } => {
            if !(*switch && switch_to(program)?) {
                spawn(program, args)?;
            }
        }
        Action::Mouse { command } => mouse(*command)?,
        Action::System { command } => system(*command)?,
        Action::Microphone { command } => microphone(*command)?,
        Action::AppVolume { program, command, step } => {
            program_volume(&named(program)?, *command, *step)?
        }
        Action::AudioOutput { devices } => next_output(devices)?,
        Action::AudioInput { devices } => next_input(devices)?,
        Action::CloseProgram { program } => close(program)?,
        Action::Webhook { url, body } => webhook(url, body)?,
        Action::Open { target } => open::that_detached(target)?,
        Action::Status { url } => {
            // Only a web address: a profile from elsewhere must not start a file.
            if url.starts_with("https://") || url.starts_with("http://") {
                open::that_detached(url)?;
            }
        }
        Action::NowPlaying { source, .. } => {
            media::command(MediaCommand::Toggle { source: source.clone() }).map_err(|e| -> ExecuteError { e.into() })?
        }
        Action::SkipTrack { source, next } => {
            let command = if *next {
                MediaCommand::Next { source: source.clone() }
            } else {
                MediaCommand::Previous { source: source.clone() }
            };
            media::command(command).map_err(|e| -> ExecuteError { e.into() })?
        }
        Action::DialTurn { dial, mode, steps } => dial::turn(dial, mode, *steps)?,
        Action::DialMixerNext { dial } => dial::mixer_next(dial)?,
        Action::Agent { tool, .. } => raise_agent(tool)?,
        Action::SwitchProfile { .. }
        | Action::OpenFolder { .. }
        | Action::Back
        | Action::Wait { .. }
        | Action::Brightness { .. }
        | Action::Toggle { .. }
        | Action::Clock { .. }
        | Action::Timer { .. }
        | Action::Monitor { .. }
        | Action::Counter { .. }
        | Action::Page { .. }
        | Action::Command { .. }
        | Action::Value { .. }
        | Action::Weather { .. }
        | Action::Dial { .. }
        // Needs the server settings, so it has its own function.
        | Action::Obs { .. }
        | Action::Discord { .. }
        | Action::HomeAssistant { .. }
        | Action::Plugin { .. }
        | Action::Sequence { .. } => {}
    }
    Ok(())
}

// shortcut: profiles follow programs on Windows only, add macOS with NSWorkspace.
#[cfg(not(windows))]
pub fn foreground_program() -> Option<String> {
    None
}

// shortcut: the deck stays lit on a locked Mac, add it with macOS support.
#[cfg(not(windows))]
pub fn locked() -> bool {
    false
}

// shortcut: the deck never sleeps on a Mac, add it with macOS support.
#[cfg(not(windows))]
pub fn idle_time() -> Duration {
    Duration::ZERO
}

#[cfg(not(windows))]
pub fn now_playing() -> Option<(String, String)> {
    None
}

/// Whether the program has a window, to mark its button.
#[cfg(windows)]
pub fn is_open(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    crate::windows::window_of(name).is_some()
}

#[cfg(not(windows))]
pub fn is_open(_: &str) -> bool {
    false
}

#[cfg(not(windows))]
pub fn open_programs() -> Vec<String> {
    Vec::new()
}

/// Whether what the action switches is currently on: muted, for the mute
/// actions. Anything that cannot be read is off.
#[cfg(windows)]
pub fn is_on(action: &Action) -> bool {
    let muted = match action {
        Action::Microphone { .. } => audio::microphone_muted(),
        Action::AppVolume { program, command: Volume::Mute, .. } => {
            named(program).and_then(|p| audio::program_muted(&p))
        }
        Action::Media { command: Media::Mute } => audio::output_muted(),
        _ => return false,
    };
    muted.unwrap_or(false)
}

#[cfg(not(windows))]
pub fn is_on(_: &Action) -> bool {
    false
}

/// How busy the processor and memory are.
pub struct Load(Option<sysinfo::System>);

impl Default for Load {
    fn default() -> Self {
        Self(sysinfo::System::new().ok())
    }
}

impl Load {
    /// Percent of processor and memory in use. Processor use is measured since
    /// the previous call, so leave about a second between calls.
    /// `None` on a system that cannot be asked.
    pub fn read(&mut self) -> Option<(u8, u8)> {
        let system = self.0.as_mut()?;
        system.refresh_cpu_usage();
        system.refresh_memory();
        let memory = system.used_memory() * 100 / system.total_memory().max(1);
        Some((system.global_cpu_usage().round() as u8, memory as u8))
    }
}

#[cfg(windows)]
pub use gpu::{Card, Gpu, card};

/// What the graphics card reports; a field it does not report is `None`.
#[cfg(not(windows))]
#[derive(Clone, Copy, Default)]
pub struct Card {
    pub temperature: Option<u8>,
    pub power: Option<u8>,
    pub fan: Option<u32>,
    pub memory: Option<u64>,
}

// shortcut: no card readings outside Windows, add them with macOS support.
#[cfg(not(windows))]
#[derive(Default)]
pub struct Gpu;

#[cfg(not(windows))]
impl Gpu {
    pub fn usage(&mut self) -> Option<u8> {
        None
    }

    pub fn watts(&mut self) -> Option<u32> {
        None
    }

    pub fn memory_used(&mut self) -> Option<u64> {
        None
    }
}

#[cfg(not(windows))]
pub fn card() -> Card {
    Card::default()
}

/// Network traffic of the busiest connection, so that a VPN is not counted twice.
#[derive(Default)]
pub struct Network(Option<(sysinfo::Networks, std::time::Instant)>);

impl Network {
    /// Bytes a second received and sent since the previous call, so the first
    /// one returns `None`.
    pub fn read(&mut self) -> Option<(u64, u64)> {
        let Some((networks, since)) = &mut self.0 else {
            self.0 = Some((
                sysinfo::Networks::new_with_refreshed_list().ok()?,
                std::time::Instant::now(),
            ));
            return None;
        };
        networks.refresh(true);
        let seconds = since.elapsed().as_secs_f64().max(0.1);
        *since = std::time::Instant::now();
        let most = |of: fn(&sysinfo::NetworkData) -> u64| {
            let bytes = networks.values().map(of).max().unwrap_or(0);
            (bytes as f64 / seconds) as u64
        };
        Some((most(|n| n.received()), most(|n| n.transmitted())))
    }
}

/// The program an action means, looking up the one in front or the one playing if asked for.
fn named(program: &str) -> Result<String, ExecuteError> {
    match program {
        ACTIVE_PROGRAM => Ok(foreground_program().ok_or("error.noProgram")?),
        PLAYING_PROGRAM => {
            let source = media::state().pick("").map(|s| s.source).unwrap_or_default();
            if source.is_empty() {
                return Err("error.noProgram".into());
            }
            Ok(media::program_of_source(&source))
        }
        _ => Ok(program.into()),
    }
}

/// Brings the AI tool's own window forward, when it has one.
fn raise_agent(tool: &str) -> Result<(), ExecuteError> {
    let candidates: &[&str] = match tool {
        "claude" | "claude_app" => &["claude.exe"],
        "codex" => &["codex.exe"],
        "antigravity" => &["antigravity.exe"],
        "chatgpt" => &["chatgpt.exe"],
        _ => &[],
    };
    for program in candidates {
        if switch_to(program)? {
            return Ok(());
        }
    }
    Err("error.agentWindow".into())
}

/// Brings up the program's window if it has one.
#[cfg(windows)]
fn switch_to(program: &str) -> Result<bool, ExecuteError> {
    let Some(window) = crate::windows::window_of(program) else { return Ok(false) };
    // Windows lets only the program that got the last input take the front, so
    // hold Alt, which counts as input, while asking.
    let mut enigo = enigo()?;
    enigo.key(Key::Alt, Direction::Press)?;
    crate::windows::raise(window);
    enigo.key(Key::Alt, Direction::Release)?;
    Ok(true)
}

// shortcut: macOS activates a running app on `open -a` anyway, wire that up there.
#[cfg(not(windows))]
fn switch_to(_: &str) -> Result<bool, ExecuteError> {
    Ok(false)
}

/// The volume a knob with this action changes, in percent, and whether muted.
#[cfg(windows)]
pub fn level(action: &Action) -> Option<(u8, bool)> {
    match action {
        Action::Media { command: Media::VolumeUp | Media::VolumeDown | Media::Mute } => {
            audio::output_level().ok()
        }
        Action::AppVolume { program, .. } => audio::program_level(&named(program).ok()?).ok()?,
        _ => None,
    }
}

#[cfg(not(windows))]
pub fn level(_: &Action) -> Option<(u8, bool)> {
    None
}

fn spawn<S: AsRef<std::ffi::OsStr>>(program: &str, args: &[S]) -> Result<(), ExecuteError> {
    let mut child = Command::new(program).args(args).spawn()?;
    // Reap the process when it exits, so macOS keeps no zombie around.
    thread::spawn(move || child.wait());
    Ok(())
}

fn mouse(command: Mouse) -> Result<(), ExecuteError> {
    let mut enigo = enigo()?;
    match command {
        Mouse::LeftClick => enigo.button(Button::Left, Direction::Click)?,
        Mouse::MiddleClick => enigo.button(Button::Middle, Direction::Click)?,
        Mouse::RightClick => enigo.button(Button::Right, Direction::Click)?,
        Mouse::DoubleClick => {
            enigo.button(Button::Left, Direction::Click)?;
            enigo.button(Button::Left, Direction::Click)?;
        }
        Mouse::ScrollUp => enigo.scroll(-3, Axis::Vertical)?,
        Mouse::ScrollDown => enigo.scroll(3, Axis::Vertical)?,
        Mouse::ScrollLeft => enigo.scroll(-3, Axis::Horizontal)?,
        Mouse::ScrollRight => enigo.scroll(3, Axis::Horizontal)?,
    }
    Ok(())
}

#[cfg(windows)]
fn system(command: System) -> Result<(), ExecuteError> {
    match command {
        // Windows ignores a simulated Win+L.
        System::Lock => spawn("rundll32.exe", &["user32.dll,LockWorkStation"]),
        System::Screenshot => hotkey(&["meta", "shift", "s"].map(String::from)),
        System::ShowDesktop => hotkey(&["meta", "d"].map(String::from)),
        System::TaskManager => hotkey(&["ctrl", "shift", "esc"].map(String::from)),
        System::Calculator => spawn("calc.exe", &[] as &[&str]),
        System::FileManager => spawn("explorer.exe", &[] as &[&str]),
        System::Sleep => spawn("rundll32.exe", &["powrprof.dll,SetSuspendState", "0,1,0"]),
    }
}

#[cfg(target_os = "macos")]
fn system(command: System) -> Result<(), ExecuteError> {
    match command {
        System::Lock => spawn("pmset", &["displaysleepnow"]),
        System::Screenshot => hotkey(&["meta", "shift", "4"].map(String::from)),
        System::ShowDesktop => spawn("open", &["-a", "Mission Control", "--args", "1"]),
        System::TaskManager => spawn("open", &["-a", "Activity Monitor"]),
        System::Calculator => spawn("open", &["-a", "Calculator"]),
        System::FileManager => spawn("open", &["-a", "Finder"]),
        System::Sleep => spawn("pmset", &["sleepnow"]),
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system(command: System) -> Result<(), ExecuteError> {
    let _ = command;
    Err("error.unsupported".into())
}

#[cfg(windows)]
use audio::{microphone, next_input, next_output, program_volume};

/// Sound outputs, microphones and the programs playing sound, for the editor's lists.
pub type AudioLists = (Vec<String>, Vec<String>, Vec<String>);

#[cfg(windows)]
pub fn audio_lists() -> Result<AudioLists, ExecuteError> {
    Ok((audio::outputs()?, audio::inputs()?, audio::programs()?))
}

#[cfg(not(windows))]
pub fn audio_lists() -> Result<AudioLists, ExecuteError> {
    Err(NO_AUDIO.into())
}

// Errors written as `error.name|detail` are translated by the window.
#[cfg(not(windows))]
const NO_AUDIO: &str = "error.unsupported";

#[cfg(not(windows))]
fn microphone(_: deckflux_core::Microphone) -> Result<(), ExecuteError> {
    Err(NO_AUDIO.into())
}

#[cfg(not(windows))]
fn program_volume(_: &str, _: deckflux_core::Volume, _: u8) -> Result<(), ExecuteError> {
    Err(NO_AUDIO.into())
}

#[cfg(not(windows))]
fn next_input(_: &[String]) -> Result<(), ExecuteError> {
    Err(NO_AUDIO.into())
}

#[cfg(not(windows))]
fn next_output(_: &[String]) -> Result<(), ExecuteError> {
    Err(NO_AUDIO.into())
}

/// Asks a program to close, so it can still offer to save.
fn close(program: &str) -> Result<(), ExecuteError> {
    // The name is one argument, never a shell line; wildcards would close too much.
    if program.is_empty() || program.contains('*') {
        return Err("error.noProgram".into());
    }
    if cfg!(windows) {
        spawn("taskkill.exe", &["/IM", program])
    } else {
        // pkill reads a pattern, so a name like `.+` must not match everything.
        spawn("pkill", &["-x", "--", &literal(program)])
    }
}

/// The text as a regular expression that matches only itself.
fn literal(text: &str) -> String {
    text.chars()
        .flat_map(|c| r"\.^$|?*+()[]{}".contains(c).then_some('\\').into_iter().chain([c]))
        .collect()
}

/// Sends a GET, or a POST when there is a body. Waits for the answer, so call it
/// where that holds nothing else up.
fn webhook(url: &str, body: &str) -> Result<(), ExecuteError> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).build().into();
    let result = if body.is_empty() {
        agent.get(url).call()
    } else {
        let json = body.trim_start().starts_with(['{', '[']);
        let kind = if json { "application/json" } else { "text/plain" };
        agent.post(url).header("content-type", kind).send(body)
    };
    result.map_err(|e| format!("error.webhook|{e}"))?;
    Ok(())
}

pub(crate) fn enigo() -> Result<Enigo, ExecuteError> {
    Ok(Enigo::new(&Settings::default())?)
}

pub(crate) fn hotkey(names: &[String]) -> Result<(), ExecuteError> {
    let keys = names
        .iter()
        .map(|name| parse_key(name).ok_or_else(|| format!("error.unknownKey|{name}")))
        .collect::<Result<Vec<_>, _>>()?;
    let mut enigo = enigo()?;
    let mut held = Vec::new();
    let mut result = Ok(());
    for key in keys {
        result = enigo.key(key, Direction::Press);
        if result.is_err() {
            break;
        }
        held.push(key);
    }
    // Always release what was pressed, or a modifier stays stuck.
    for key in held.into_iter().rev() {
        result = result.and(enigo.key(key, Direction::Release));
    }
    Ok(result?)
}

fn media_key(command: Media) -> Key {
    match command {
        Media::PlayPause => Key::MediaPlayPause,
        Media::Next => Key::MediaNextTrack,
        Media::Previous => Key::MediaPrevTrack,
        Media::VolumeUp => Key::VolumeUp,
        Media::VolumeDown => Key::VolumeDown,
        Media::Mute => Key::VolumeMute,
    }
}

fn parse_key(name: &str) -> Option<Key> {
    let lower = name.to_lowercase();
    let mut chars = lower.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(Key::Unicode(c));
    }
    const F_KEYS: [Key; 12] = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
    ];
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<usize>().ok()) {
        return F_KEYS.get(n.checked_sub(1)?).copied();
    }
    Some(match lower.as_str() {
        "ctrl" => Key::Control,
        "shift" => Key::Shift,
        "alt" => Key::Alt,
        // Windows key or Command.
        "meta" => Key::Meta,
        "enter" => Key::Return,
        "esc" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the real sound system; run by hand with `--ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn lists_sound_outputs_and_programs() {
        let (outputs, inputs, programs) = audio_lists().unwrap();
        println!("outputs: {outputs:?}\ninputs: {inputs:?}\nprograms: {programs:?}");
        assert!(!outputs.is_empty());
        println!("front: {:?}\nopen: {:?}", foreground_program(), open_programs());
        println!("locked: {}", locked());
        println!("speaker level: {:?}", audio::output_level());
        println!("speakers muted: {:?}", audio::output_muted());
        println!("microphone muted: {:?}", audio::microphone_muted());
    }

    #[test]
    fn a_program_name_is_not_a_pattern() {
        assert_eq!(literal("a.+ (b)"), r"a\.\+ \(b\)");
    }

    #[test]
    fn reports_a_webhook_that_cannot_be_sent() {
        // Nothing listens on this port.
        let error = webhook("http://127.0.0.1:1", "").unwrap_err().to_string();
        assert!(error.starts_with("error.webhook|"), "{error}");
    }

    #[test]
    fn parses_key_names() {
        assert_eq!(parse_key("Ctrl"), Some(Key::Control));
        assert_eq!(parse_key("M"), Some(Key::Unicode('m')));
        assert_eq!(parse_key("f"), Some(Key::Unicode('f')));
        assert_eq!(parse_key("F12"), Some(Key::F12));
        assert_eq!(parse_key("f0"), None);
        assert_eq!(parse_key("f13"), None);
        assert_eq!(parse_key("hyper"), None);
    }
}
