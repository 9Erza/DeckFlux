//! Dials: a knob with modes. Turning changes a value, pressing is handled by the
//! engine (or moves the mixer to the next program).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

use deckflux_core::{Action, DialFunction, DialMode, Media, Volume};
use enigo::{Axis, Direction, Key, Keyboard, Mouse as _};

use crate::{
    ExecuteError,
    live::Picture,
    media::{self, MediaCommand},
    named,
};

/// What a dial shows on its strip zone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DialReading {
    /// The value: a percentage, a scene or a program name.
    pub value: String,
    /// How full the bar is, in percent.
    pub bar: Option<u8>,
    pub muted: bool,
    pub picture: Option<Arc<Picture>>,
}

struct DialState {
    /// The program chosen on each mixer dial, by the dial's key.
    mixer: HashMap<String, String>,
    icons: HashMap<String, Option<Arc<Picture>>>,
    /// Last monitor brightness set or read, so `view` never blocks the device loop on DDC/CI.
    monitor: Option<u8>,
    monitor_asked: Option<Instant>,
    monitor_busy: bool,
    monitor_epoch: u64,
}

fn state() -> &'static Mutex<DialState> {
    static STATE: OnceLock<Mutex<DialState>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(DialState {
            mixer: HashMap::new(),
            icons: HashMap::new(),
            monitor: None,
            monitor_asked: None,
            monitor_busy: false,
            monitor_epoch: 0,
        })
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(not(windows))]
fn unsupported() -> ExecuteError {
    "error.unsupported".into()
}

pub fn turn(dial: &str, mode: &DialMode, steps: i32) -> Result<(), ExecuteError> {
    if steps == 0 {
        return Ok(());
    }
    let amount = steps * mode.step() as i32;
    let delta = amount as f32 / 100.0;
    match &mode.function {
        DialFunction::Volume => adjust_output(delta),
        DialFunction::AppVolume { program } => {
            let program = named(program)?;
            adjust_program(&program, delta)
        }
        DialFunction::ActiveVolume => {
            let program = crate::foreground_program().ok_or("error.noProgram")?;
            adjust_program(&program, delta)
        }
        DialFunction::Mixer => {
            let programs = sound_programs();
            let selected = pick_mixer(dial, &programs).ok_or("error.noSound")?;
            adjust_program(&selected, delta)
        }
        DialFunction::MicGain => adjust_input(delta),
        DialFunction::Seek { source } => media::command(MediaCommand::SeekBy {
            source: source.clone(),
            delta_ms: i64::from(amount) * 1000,
        })
        .map_err(|e| e.into()),
        DialFunction::Track { source } => {
            let source = source.clone();
            let command = if steps < 0 {
                MediaCommand::Previous { source }
            } else {
                MediaCommand::Next { source }
            };
            media::command(command).map_err(|e| e.into())
        }
        DialFunction::ObsVolume { input } => {
            crate::live().obs_adjust_volume(input, delta).map_err(|e| e.into())
        }
        DialFunction::ObsScene => {
            let direction = steps.signum();
            for _ in 0..steps.abs().min(4) {
                crate::live()
                    .obs_step_scene(direction)
                    .map_err(|e| -> ExecuteError { e.into() })?;
            }
            Ok(())
        }
        DialFunction::DiscordMic => crate::live().discord_adjust_mic(delta).map_err(|e| e.into()),
        DialFunction::DiscordOutput => {
            crate::live().discord_adjust_output(delta).map_err(|e| e.into())
        }
        DialFunction::DiscordMemberVolume { slot } => {
            crate::live().discord_adjust_member(*slot, delta).map_err(|e| e.into())
        }
        DialFunction::Zoom => {
            let repeat = steps.abs().clamp(1, 6);
            let wheel = if steps > 0 { -repeat } else { repeat };
            let modifier = if cfg!(target_os = "macos") { Key::Meta } else { Key::Control };
            let mut enigo = crate::enigo()?;
            enigo.key(modifier, Direction::Press)?;
            let result = enigo.scroll(wheel, Axis::Vertical);
            let release = enigo.key(modifier, Direction::Release);
            result?;
            release?;
            Ok(())
        }
        DialFunction::Scroll => {
            let mut enigo = crate::enigo()?;
            enigo.scroll(amount, Axis::Vertical)?;
            Ok(())
        }
        DialFunction::History => repeat_hotkey(&history_keys(steps), amount.abs().clamp(1, 8)),
        DialFunction::Shortcuts { left, right } => {
            let keys = if steps < 0 { left } else { right };
            if keys.is_empty() {
                return Ok(());
            }
            repeat_hotkey(keys, amount.abs().clamp(1, 10))
        }
        DialFunction::MonitorBrightness => adjust_monitor_brightness(delta),
        // Handled in the engine, which owns brightness and dial timers.
        DialFunction::Brightness | DialFunction::Timer => Ok(()),
    }
}

/// Undo and redo shortcut for the History dial.
fn history_keys(steps: i32) -> Vec<String> {
    let keys: &[&str] = match (cfg!(target_os = "macos"), steps < 0) {
        (true, true) => &["meta", "z"],
        (true, false) => &["meta", "shift", "z"],
        (false, true) => &["ctrl", "z"],
        (false, false) => &["ctrl", "y"],
    };
    keys.iter().map(|key| (*key).to_string()).collect()
}

fn repeat_hotkey(keys: &[String], times: i32) -> Result<(), ExecuteError> {
    for _ in 0..times.max(1) {
        crate::hotkey(keys)?;
    }
    Ok(())
}

/// A program with a sound session, as the mixer sees it.
#[derive(Clone, Debug)]
struct SoundProgram {
    name: String,
    path: String,
    volume: u8,
    muted: bool,
}

/// Moves a mixer dial to the next program playing sound.
pub fn mixer_next(dial: &str) -> Result<(), ExecuteError> {
    let programs = sound_programs();
    if programs.is_empty() {
        return Ok(());
    }
    let current = pick_mixer(dial, &programs);
    let index = current
        .as_ref()
        .and_then(|name| programs.iter().position(|p| p.name == *name))
        .unwrap_or(programs.len() - 1);
    let next = programs[(index + 1) % programs.len()].name.clone();
    lock(state()).mixer.insert(dial.to_string(), next);
    Ok(())
}

/// The selected program if it is still playing sound, else the first one.
fn pick_mixer(dial: &str, programs: &[SoundProgram]) -> Option<String> {
    let mut state = lock(state());
    let chosen = state
        .mixer
        .get(dial)
        .filter(|name| programs.iter().any(|p| p.name == **name))
        .cloned()
        .or_else(|| programs.first().map(|p| p.name.clone()));
    if let Some(name) = &chosen {
        state.mixer.insert(dial.to_string(), name.clone());
    }
    chosen
}

/// How the dial's current mode reads on its strip zone.
pub fn view(dial: &str, mode: &DialMode) -> DialReading {
    match &mode.function {
        DialFunction::Volume => {
            level_view(crate::level(&Action::Media { command: Media::VolumeUp }))
        }
        DialFunction::AppVolume { program } => {
            let Ok(program) = named(program) else {
                return DialReading { value: "-".into(), ..DialReading::default() };
            };
            level_view(crate::level(&Action::AppVolume { program, command: Volume::Up, step: 1 }))
        }
        DialFunction::ActiveVolume => {
            let Some(program) = crate::foreground_program() else {
                return DialReading { value: "-".into(), ..DialReading::default() };
            };
            level_view(crate::level(&Action::AppVolume { program, command: Volume::Up, step: 1 }))
        }
        DialFunction::Mixer => {
            let programs = sound_programs();
            let Some(name) = pick_mixer(dial, &programs) else {
                return DialReading { value: "-".into(), ..DialReading::default() };
            };
            let program = programs.iter().find(|p| p.name == name);
            let picture = program.and_then(|p| icon_for_cached(&p.path));
            DialReading {
                value: pretty_name(&name),
                bar: program.map(|p| p.volume),
                muted: program.is_some_and(|p| p.muted),
                picture,
            }
        }
        DialFunction::MicGain => {
            let (level, muted) = input_level();
            DialReading {
                value: level.map_or_else(|| "-".into(), |v| format!("{v}%")),
                bar: level,
                muted,
                picture: None,
            }
        }
        DialFunction::Seek { source } => {
            let media = media::state();
            let Some(session) = media.pick(source).filter(|s| s.has_session()) else {
                return DialReading { value: "-".into(), ..DialReading::default() };
            };
            let position = session.position_now();
            let bar = (session.duration_ms > 0)
                .then(|| (position * 100 / session.duration_ms).min(100) as u8);
            let value = if session.duration_ms > 0 {
                format!("{} / {}", clock(position), clock(session.duration_ms))
            } else {
                clock(position)
            };
            DialReading { value, bar, muted: false, picture: None }
        }
        DialFunction::Track { source } => {
            let media = media::state();
            let value = media
                .pick(source)
                .filter(|s| s.has_session())
                .map(|s| s.title.chars().take(28).collect())
                .unwrap_or_else(|| "-".into());
            DialReading { value, ..DialReading::default() }
        }
        DialFunction::ObsVolume { input } => {
            let Some(snapshot) = crate::live().obs_snapshot() else {
                return DialReading { value: "-".into(), ..DialReading::default() };
            };
            if !snapshot.connected {
                return DialReading { value: "-".into(), ..DialReading::default() };
            }
            let volume = snapshot
                .inputs
                .iter()
                .find(|i| i.name == *input)
                .map(|i| (i.volume * 100.0).round() as u8);
            let level = snapshot.levels.get(input).copied().unwrap_or(0.0);
            DialReading {
                value: volume.map_or_else(|| "-".into(), |v| format!("{v}%")),
                bar: Some(crate::obs::level_percent(level)),
                ..DialReading::default()
            }
        }
        DialFunction::ObsScene => {
            let value = crate::live()
                .obs_snapshot()
                .filter(|s| s.connected)
                .map(|s| s.scene)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "-".into());
            DialReading { value, ..DialReading::default() }
        }
        DialFunction::DiscordMic => {
            let Some((snapshot, hide)) = crate::live().discord_snapshot() else {
                return DialReading { value: "-".into(), ..DialReading::default() };
            };
            crate::discord::dial_view(&snapshot, crate::discord::DiscordDialView::Mic, hide)
        }
        DialFunction::DiscordOutput => {
            let Some((snapshot, hide)) = crate::live().discord_snapshot() else {
                return DialReading { value: "-".into(), ..DialReading::default() };
            };
            crate::discord::dial_view(&snapshot, crate::discord::DiscordDialView::Output, hide)
        }
        DialFunction::DiscordMemberVolume { slot } => {
            let Some((snapshot, hide)) = crate::live().discord_snapshot() else {
                return DialReading { value: "-".into(), ..DialReading::default() };
            };
            crate::discord::dial_view(
                &snapshot,
                crate::discord::DiscordDialView::Member(*slot),
                hide,
            )
        }
        DialFunction::MonitorBrightness => {
            let value = cached_monitor_brightness();
            DialReading {
                value: value.map_or_else(|| "-".into(), |v| format!("{v}%")),
                bar: value,
                ..DialReading::default()
            }
        }
        DialFunction::Timer
        | DialFunction::Zoom
        | DialFunction::Scroll
        | DialFunction::History
        | DialFunction::Brightness
        | DialFunction::Shortcuts { .. } => DialReading::default(),
    }
}

fn level_view(level: Option<(u8, bool)>) -> DialReading {
    match level {
        Some((percent, muted)) => {
            DialReading { value: format!("{percent}%"), bar: Some(percent), muted, picture: None }
        }
        None => DialReading { value: "-".into(), ..DialReading::default() },
    }
}

fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

fn pretty_name(name: &str) -> String {
    let base = name.strip_suffix(".exe").unwrap_or(name);
    let mut chars = base.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => base.to_string(),
    }
}

fn icon_for_cached(path: &str) -> Option<Arc<Picture>> {
    {
        let state = lock(state());
        if let Some(found) = state.icons.get(path) {
            return found.clone();
        }
    }
    let picture = crate::file_icon(path)
        .map(|(width, height, rgba)| Arc::new(Picture { width, height, rgba }));
    let mut s = lock(state());
    if s.icons.len() >= 64 {
        s.icons.clear();
    }
    s.icons.insert(path.to_string(), picture.clone());
    picture
}

fn cached_monitor_brightness() -> Option<u8> {
    let (cached, refresh, epoch) = {
        let mut s = lock(state());
        let due = !s.monitor_busy
            && s.monitor_asked.is_none_or(|at| at.elapsed() >= Duration::from_secs(10));
        if due {
            s.monitor_busy = true;
            s.monitor_asked = Some(Instant::now());
        }
        (s.monitor, due, s.monitor_epoch)
    };
    if refresh {
        std::thread::spawn(move || {
            let reading = monitor_brightness_percent();
            let changed = {
                let mut s = lock(state());
                s.monitor_busy = false;
                if s.monitor_epoch == epoch && reading.is_some() && s.monitor != reading {
                    s.monitor = reading;
                    true
                } else {
                    false
                }
            };
            if changed {
                crate::live().touch();
            }
        });
    }
    cached
}

// ---------------------------------------------------------------------------
// Windows sound, microphone and monitor calls, with stand-ins elsewhere.

#[cfg(windows)]
fn sound_programs() -> Vec<SoundProgram> {
    crate::audio::sound_programs()
        .unwrap_or_default()
        .into_iter()
        .map(|p| SoundProgram { name: p.name, path: p.path, volume: p.volume, muted: p.muted })
        .collect()
}

#[cfg(not(windows))]
fn sound_programs() -> Vec<SoundProgram> {
    Vec::new()
}

#[cfg(windows)]
fn adjust_output(delta: f32) -> Result<(), ExecuteError> {
    crate::audio::adjust_output(delta)?;
    Ok(())
}

#[cfg(not(windows))]
fn adjust_output(_: f32) -> Result<(), ExecuteError> {
    Err(unsupported())
}

#[cfg(windows)]
fn adjust_program(program: &str, delta: f32) -> Result<(), ExecuteError> {
    crate::audio::adjust_program(program, delta)?;
    Ok(())
}

#[cfg(not(windows))]
fn adjust_program(_: &str, _: f32) -> Result<(), ExecuteError> {
    Err(unsupported())
}

#[cfg(windows)]
fn adjust_input(delta: f32) -> Result<(), ExecuteError> {
    crate::audio::adjust_input(delta)?;
    Ok(())
}

#[cfg(not(windows))]
fn adjust_input(_: f32) -> Result<(), ExecuteError> {
    Err(unsupported())
}

#[cfg(windows)]
fn input_level() -> (Option<u8>, bool) {
    match crate::audio::input_level() {
        Ok((level, muted)) => (Some(level), muted),
        Err(_) => (None, false),
    }
}

#[cfg(not(windows))]
fn input_level() -> (Option<u8>, bool) {
    (None, false)
}

/// Reads the primary monitor's brightness and lets `change` pick a new one while
/// its DDC/CI handle is open.
#[cfg(windows)]
fn with_monitor_brightness(
    change: impl FnOnce(::windows::Win32::Foundation::HANDLE, u32, u32, u32) -> Option<u32>,
) -> Option<u32> {
    use ::windows::Win32::{
        Devices::Display::{
            DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
            GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR,
        },
        Foundation::POINT,
        Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint},
    };
    // SAFETY: the monitor array is created for the count the system reports and freed below.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(monitor, &mut monitors).is_err() {
            return None;
        }
        let handle = monitors[0].hPhysicalMonitor;
        let (mut minimum, mut current, mut maximum) = (0u32, 0u32, 0u32);
        let result = if GetMonitorBrightness(handle, &mut minimum, &mut current, &mut maximum) != 0
            && maximum > minimum
        {
            change(handle, minimum, current, maximum)
        } else {
            None
        };
        let _ = DestroyPhysicalMonitors(&monitors);
        result
    }
}

#[cfg(windows)]
fn adjust_monitor_brightness(delta: f32) -> Result<(), ExecuteError> {
    use ::windows::Win32::Devices::Display::SetMonitorBrightness;
    let applied = with_monitor_brightness(|handle, minimum, current, maximum| {
        let range = (maximum - minimum) as f32;
        let next =
            (current as f32 + delta * range).round().clamp(minimum as f32, maximum as f32) as u32;
        // SAFETY: the physical monitor handle stays open during this call.
        if unsafe { SetMonitorBrightness(handle, next) } != 0 {
            Some((next - minimum) * 100 / (maximum - minimum))
        } else {
            None
        }
    });
    match applied {
        Some(percent) => {
            let value = (percent.min(100)) as u8;
            {
                let mut s = lock(state());
                s.monitor = Some(value);
                s.monitor_asked = Some(Instant::now());
                s.monitor_epoch = s.monitor_epoch.wrapping_add(1);
            }
            crate::live().touch();
            Ok(())
        }
        None => Err("error.monitorBrightness".into()),
    }
}

#[cfg(not(windows))]
fn adjust_monitor_brightness(_: f32) -> Result<(), ExecuteError> {
    Err(unsupported())
}

#[cfg(windows)]
fn monitor_brightness_percent() -> Option<u8> {
    with_monitor_brightness(|_, minimum, current, maximum| {
        Some((current - minimum) * 100 / (maximum - minimum))
    })
    .map(|v| v as u8)
}

#[cfg(not(windows))]
fn monitor_brightness_percent() -> Option<u8> {
    None
}

#[cfg(test)]
mod tests {
    use deckflux_core::DialMode;
    use serde_json::json;

    #[cfg(windows)]
    fn mode(value: serde_json::Value) -> DialMode {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn reads_shortcuts_and_program_volume_modes() {
        let modes: Vec<DialMode> = serde_json::from_value(json!([
            { "function": "shortcuts", "left": ["ctrl", "z"], "right": ["ctrl", "y"] },
            { "function": "app_volume", "program": "spotify.exe", "step": 4 },
            { "function": "obs_volume", "input": "Mic" }
        ]))
        .unwrap();
        assert_eq!(modes.len(), 3);
        assert_eq!(modes[0].step(), 1);
        assert!(modes[0].accel);
        assert_eq!(modes[1].step(), 4);
    }

    #[test]
    fn names_the_mode_functions() {
        let modes: Vec<DialMode> =
            serde_json::from_value(json!([{ "function": "monitor_brightness" }])).unwrap();
        assert_eq!(modes[0].function.key(), "monitor_brightness");
    }

    #[test]
    fn media_dials_keep_or_choose_a_source() {
        let modes: Vec<DialMode> = serde_json::from_value(json!([
            { "function": "seek", "step": 5 },
            { "function": "track", "source": "spotify.exe" },
            { "function": "seek", "source": "chrome.exe" }
        ]))
        .unwrap();
        assert_eq!(modes[0].function, deckflux_core::DialFunction::Seek { source: String::new() });
        assert_eq!(
            modes[1].function,
            deckflux_core::DialFunction::Track { source: "spotify.exe".into() }
        );
        assert_eq!(
            modes[2].function,
            deckflux_core::DialFunction::Seek { source: "chrome.exe".into() }
        );
    }

    /// Changes the owner's output volume for a moment and puts it back.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn moves_the_system_volume_and_restores_it() {
        let (before, _) = crate::audio::output_level().unwrap();
        let step: i32 = if before <= 50 { 5 } else { -5 };
        super::turn("test", &mode(json!({ "function": "volume", "step": 5 })), step.signum())
            .unwrap();
        let (after, _) = crate::audio::output_level().unwrap();
        assert_eq!(after, (i32::from(before) + step).clamp(0, 100) as u8);
        crate::audio::adjust_output((f32::from(before) - f32::from(after)) / 100.0).unwrap();
        assert_eq!(crate::audio::output_level().unwrap().0, before);
    }

    #[cfg(windows)]
    #[test]
    #[ignore]
    fn prints_the_current_media_and_input_gain() {
        use std::sync::{Arc, atomic::AtomicU64};
        let changed = Arc::new(AtomicU64::new(0));
        crate::media::set_wanted(true, changed.clone());
        std::thread::sleep(std::time::Duration::from_secs(2));
        println!("media: {:?}", crate::media::state());
        crate::media::set_wanted(false, changed);
        println!("microphone: {:?}", crate::dial::input_level());
        println!("brightness: {:?}", crate::dial::monitor_brightness_percent());
    }

    #[test]
    fn history_shortcuts_follow_the_system() {
        if cfg!(target_os = "macos") {
            assert_eq!(super::history_keys(-1), ["meta", "z"]);
            assert_eq!(super::history_keys(1), ["meta", "shift", "z"]);
        } else {
            assert_eq!(super::history_keys(-1), ["ctrl", "z"]);
            assert_eq!(super::history_keys(1), ["ctrl", "y"]);
        }
    }

    #[test]
    fn monitor_brightness_view_returns_cached_value_without_blocking() {
        {
            let mut s = super::state().lock().unwrap();
            s.monitor = Some(77);
            s.monitor_asked = Some(std::time::Instant::now());
            s.monitor_busy = false;
        }
        let mode: deckflux_core::DialMode =
            serde_json::from_value(json!({ "function": "monitor_brightness" })).unwrap();
        let reading = super::view("test", &mode);
        assert_eq!(reading.value, "77%");
        assert_eq!(reading.bar, Some(77));
    }
}

#[cfg(all(test, windows))]
mod more_tests {
    use std::sync::{Arc, atomic::AtomicU64};

    #[test]
    #[ignore]
    fn moves_monitor_brightness_and_restores_it() {
        let Some(before) = super::monitor_brightness_percent() else {
            println!("this monitor does not report brightness");
            return;
        };
        let up: i32 = if before <= 50 { 5 } else { -5 };
        let mode: deckflux_core::DialMode = serde_json::from_value(
            serde_json::json!({ "function": "monitor_brightness", "step": 5 }),
        )
        .unwrap();
        super::turn("test", &mode, up.signum()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(250));
        let after = super::monitor_brightness_percent().unwrap();
        let restore: deckflux_core::DialMode = serde_json::from_value(
            serde_json::json!({ "function": "monitor_brightness", "step": 5 }),
        )
        .unwrap();
        super::turn("test", &restore, -up.signum()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(250));
        println!(
            "monitor brightness {before}% -> {after}% -> {:?}%",
            super::monitor_brightness_percent()
        );
        assert_ne!(before, after);
        assert!(super::monitor_brightness_percent().unwrap().abs_diff(before) <= 6);
    }

    #[test]
    #[ignore]
    fn seeks_paused_media_and_puts_it_back() {
        let changed = Arc::new(AtomicU64::new(0));
        crate::media::set_wanted(true, changed.clone());
        std::thread::sleep(std::time::Duration::from_millis(1200));
        let before = crate::media::state();
        if !before.has_session() {
            println!("no media session");
            crate::media::set_wanted(false, changed);
            return;
        }
        let seek: deckflux_core::DialMode =
            serde_json::from_value(serde_json::json!({ "function": "seek", "step": 5 })).unwrap();
        super::turn("test", &seek, 1).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let moved = crate::media::state();
        super::turn("test", &seek, -1).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let after = crate::media::state();
        println!(
            "seek: {} -> {} -> {}",
            before.position_now(),
            moved.position_now(),
            after.position_now()
        );
        assert!(moved.position_ms.abs_diff(before.position_ms) > 1000);
        assert!(after.position_ms.abs_diff(before.position_ms) < 2500);
        crate::media::set_wanted(false, changed);
    }
}
