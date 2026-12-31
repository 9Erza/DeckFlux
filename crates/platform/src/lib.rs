//! Executes actions through the operating system.

use std::{process::Command, thread};

use deckflux_core::{Action, Media, Mouse, System};
use enigo::{Axis, Button, Direction, Enigo, Key, Keyboard, Mouse as _, Settings};

pub type ExecuteError = Box<dyn std::error::Error + Send + Sync>;

/// Runs one action. Navigation and sequences are handled by the core engine.
pub fn execute(action: &Action) -> Result<(), ExecuteError> {
    match action {
        Action::Hotkey { keys } => hotkey(keys)?,
        Action::Text { text } => enigo()?.text(text)?,
        Action::Media { command } => enigo()?.key(media_key(*command), Direction::Click)?,
        Action::Run { program, args } => spawn(program, args)?,
        Action::Mouse { command } => mouse(*command)?,
        Action::System { command } => system(*command)?,
        Action::Open { target } => open::that_detached(target)?,
        Action::SwitchProfile { .. }
        | Action::OpenFolder { .. }
        | Action::Back
        | Action::Wait { .. }
        | Action::Brightness { .. }
        | Action::Sequence { .. } => {}
    }
    Ok(())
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
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system(command: System) -> Result<(), ExecuteError> {
    Err(format!("{command:?} is not supported on this system yet").into())
}

fn enigo() -> Result<Enigo, ExecuteError> {
    Ok(Enigo::new(&Settings::default())?)
}

fn hotkey(names: &[String]) -> Result<(), ExecuteError> {
    let keys = names
        .iter()
        .map(|name| parse_key(name).ok_or_else(|| format!("unknown key: {name}")))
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
