//! The user's own icon sets: pictures in the `icons` folder beside the configuration.
//! A folder in it is a set, so an unpacked icon pack works as it is.

use std::{collections::BTreeMap, path::Component, path::Path};

use base64::{Engine as _, engine::general_purpose::STANDARD};

/// Larger files are not icons, and would fill the window's memory.
const LARGEST: u64 = 2 * 1024 * 1024;

fn kind(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

/// Set name to the pictures in it, as paths inside `folder`. Pictures lying
/// loose in `folder` are the set with an empty name.
pub fn list(folder: &Path) -> BTreeMap<String, Vec<String>> {
    let mut sets = BTreeMap::new();
    walk(folder, "", 0, &mut sets);
    sets.values_mut().for_each(|files| files.sort());
    sets
}

fn walk(folder: &Path, inside: &str, depth: u8, sets: &mut BTreeMap<String, Vec<String>>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue };
        let relative = format!("{inside}{name}");
        let path = entry.path();
        if path.is_dir() {
            // Deep enough for `Pack.sdIconPack/icons/picture.png`.
            if depth < 3 {
                walk(&path, &format!("{relative}/"), depth + 1, sets);
            }
        } else if kind(&path).is_some() {
            let set = relative.split_once('/').map_or("", |(set, _)| set);
            sets.entry(set.to_string()).or_default().push(relative);
        }
    }
}

/// One listed picture as a data URL.
pub fn read(folder: &Path, relative: &str) -> Option<String> {
    // The window names the file, so it must not lead out of the folder.
    if !Path::new(relative).components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let path = folder.join(relative);
    let kind = kind(&path)?;
    if std::fs::metadata(&path).ok()?.len() > LARGEST {
        return None;
    }
    Some(format!("data:{kind};base64,{}", STANDARD.encode(std::fs::read(path).ok()?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_sets_and_reads_only_inside_the_folder() {
        let root = std::env::temp_dir().join(format!("deckflux-icons-{}", std::process::id()));
        let folder = root.join("icons");
        std::fs::create_dir_all(folder.join("Pack/icons")).unwrap();
        for file in ["loose.png", "Pack/icons/b.SVG", "Pack/icons/a.png", "Pack/manifest.json"] {
            std::fs::write(folder.join(file), "x").unwrap();
        }
        std::fs::write(root.join("outside.png"), "x").unwrap();

        let sets = list(&folder);
        assert_eq!(sets[""], ["loose.png"]);
        assert_eq!(sets["Pack"], ["Pack/icons/a.png", "Pack/icons/b.SVG"]);
        assert_eq!(read(&folder, "Pack/icons/a.png").unwrap(), "data:image/png;base64,eA==");
        assert_eq!(read(&folder, "../outside.png"), None);
        assert_eq!(read(&folder, "Pack/manifest.json"), None);
        std::fs::remove_dir_all(root).unwrap();
    }
}
