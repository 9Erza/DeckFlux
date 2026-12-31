//! A small log file, because the windowed build has nowhere to print to.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

/// The size at which the log starts over; the one before is kept.
const LIMIT: u64 = 256 * 1024;

static FILE: OnceLock<Mutex<PathBuf>> = OnceLock::new();

/// Writes to `deckflux.log` in `folder` from now on, panics included.
pub fn start(folder: &Path) {
    let _ = fs::create_dir_all(folder);
    let _ = FILE.set(Mutex::new(folder.join("deckflux.log")));
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        line(&info.to_string());
        usual(info);
    }));
}

/// Adds a line with the time. Never put a password or a token in it.
pub fn line(text: &str) {
    eprintln!("{text}");
    let Some(file) = FILE.get() else { return };
    let path = file.lock().unwrap_or_else(|e| e.into_inner());
    let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    append(&path, &format!("{time} {text}"), LIMIT);
}

fn append(path: &Path, text: &str, limit: u64) {
    if fs::metadata(path).is_ok_and(|m| m.len() > limit) {
        let _ = fs::rename(path, path.with_extension("old.log"));
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{text}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_over_when_full() {
        let folder = std::env::temp_dir().join(format!("deckflux-log-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("deckflux.log");
        append(&path, "first", 3);
        append(&path, "second", 3);
        assert_eq!(fs::read_to_string(&path).unwrap(), "second\n");
        assert_eq!(fs::read_to_string(path.with_extension("old.log")).unwrap(), "first\n");
        fs::remove_dir_all(folder).unwrap();
    }
}
