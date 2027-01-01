//! The few texts the native side shows. They come from the same files as the
//! interface's, see `app/src/locales`.

use std::collections::HashMap;
use std::sync::LazyLock;

const LOCALES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/locales.rs"));

pub fn system_language() -> String {
    sys_locale::get_locale().unwrap_or_else(|| "en".into())
}

/// Every language, read once: screens ask for words many times a second.
fn texts(code: &str) -> Option<&'static HashMap<String, String>> {
    static TEXTS: LazyLock<HashMap<&str, HashMap<String, String>>> = LazyLock::new(|| {
        LOCALES
            .iter()
            .filter_map(|(code, json)| Some((*code, serde_json::from_str(json).ok()?)))
            .collect()
    });
    TEXTS.get(code)
}

/// The text for `key` in the chosen language, else the system's, else English.
pub fn text(choice: Option<&str>, system: &str, key: &str) -> String {
    let short = system.split(['-', '_']).next().unwrap_or(system);
    [choice, Some(system), Some(short), Some("en")]
        .into_iter()
        .flatten()
        .find_map(|code| texts(code)?.get(key).cloned())
        .unwrap_or_else(|| key.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_the_same_keys_as_english() {
        let keys = |code| {
            let mut keys: Vec<String> = texts(code).unwrap().keys().cloned().collect();
            keys.sort();
            keys
        };
        for (code, _) in LOCALES {
            assert_eq!(keys(code), keys("en"), "{code}");
        }
    }

    #[test]
    fn falls_back_to_the_system_language_and_then_english() {
        assert_eq!(text(None, "pl-PL", "tray.quit"), "Zakończ");
        assert_eq!(text(None, "de-DE", "tray.quit"), "Quit");
        assert_eq!(text(Some("en"), "pl-PL", "tray.quit"), "Quit");
    }
}
