//! The programs in the Start menu, so one can be picked instead of searched for.

use std::path::{Path, PathBuf};

use ::windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            IPersistFile, STGM_READ,
        },
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{HSTRING, Interface},
};

#[derive(Debug, serde::Serialize)]
pub struct Installed {
    /// The name in the Start menu.
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
}

pub fn installed_programs() -> Vec<Installed> {
    // SAFETY: plain COM setup for this thread.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut shortcuts = Vec::new();
    for base in ["APPDATA", "ProgramData"] {
        if let Some(base) = std::env::var_os(base) {
            let menu = PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs");
            walk(&menu, 0, &mut shortcuts);
        }
    }
    let mut found: Vec<Installed> = shortcuts.iter().filter_map(|path| follow(path)).collect();
    found.sort_by_key(|p| p.name.to_lowercase());
    found.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    found
}

fn walk(folder: &Path, depth: u8, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth < 3 {
            walk(&path, depth + 1, found);
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            found.push(path);
        }
    }
}

/// What a shortcut starts, if that is a program that exists.
fn follow(shortcut: &Path) -> Option<Installed> {
    let name = shortcut.file_stem()?.to_str()?.to_string();
    if name.to_lowercase().contains("uninstall") {
        return None;
    }
    let (mut target, mut args) = ([0u16; 1024], [0u16; 1024]);
    // SAFETY: COM is set up by the caller, and the buffers are as long as said.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(shortcut), STGM_READ).ok()?;
        link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
        link.GetArguments(&mut args).ok()?;
    }
    let text = |wide: &[u16]| {
        String::from_utf16_lossy(&wide[..wide.iter().position(|c| *c == 0).unwrap_or(wide.len())])
    };
    let program = text(&target);
    (program.to_lowercase().ends_with(".exe") && Path::new(&program).is_file()).then(|| Installed {
        name,
        program,
        args: split(&text(&args)),
    })
}

/// A shortcut keeps its arguments as one line; spaces part them outside quotes.
fn split(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let (mut part, mut quoted, mut any) = (String::new(), false, false);
    for c in line.chars() {
        match c {
            '"' => (quoted, any) = (!quoted, true),
            ' ' | '\t' if !quoted => {
                if any {
                    parts.push(std::mem::take(&mut part));
                    any = false;
                }
            }
            _ => {
                part.push(c);
                any = true;
            }
        }
    }
    if any {
        parts.push(part);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_arguments_and_finds_programs() {
        assert_eq!(split(r#"--a  "b c" --d="e f" """#), ["--a", "b c", "--d=e f", ""]);
        assert!(installed_programs().iter().all(|p| !p.name.is_empty()));
    }
}
