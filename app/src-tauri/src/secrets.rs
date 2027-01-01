//! Keeps the OBS password and the Home Assistant token in the system's credential
//! store, so the configuration file does not hold them in plain text. In memory
//! the configuration has them as before. Where the store refuses, they stay in
//! the file, so nothing is ever lost.

use deckflux_core::{Config, HomeAssistantServer, ObsServer};

const OBS: &str = "obs-password";
const HOME: &str = "home-assistant-token";
const DISCORD_TOKENS: &str = "discord-tokens";

/// OS credential store adapter for Discord OAuth2 PKCE tokens (never in config.json).
pub struct DiscordVault;

impl deckflux_platform::discord::TokenStore for DiscordVault {
    fn read(&self) -> Option<deckflux_platform::discord::TokenBundle> {
        let raw = System.read(DISCORD_TOKENS)?;
        serde_json::from_str(&raw).ok()
    }

    fn write(&self, tokens: &deckflux_platform::discord::TokenBundle) -> bool {
        let Ok(raw) = serde_json::to_string(tokens) else { return false };
        System.write(DISCORD_TOKENS, &raw)
    }

    fn delete(&self) {
        System.delete(DISCORD_TOKENS);
    }
}

pub trait Vault {
    fn read(&self, name: &str) -> Option<String>;
    /// Whether the value is now safely stored.
    fn write(&self, name: &str, value: &str) -> bool;
    fn delete(&self, name: &str);
}

/// Credential Manager on Windows, the Keychain on macOS.
pub struct System;

#[cfg(any(windows, target_os = "macos"))]
impl Vault for System {
    fn read(&self, name: &str) -> Option<String> {
        keyring::Entry::new("DeckFlux", name).ok()?.get_password().ok()
    }

    fn write(&self, name: &str, value: &str) -> bool {
        let Ok(entry) = keyring::Entry::new("DeckFlux", name) else { return false };
        entry.set_password(value).is_ok() && entry.get_password().is_ok_and(|v| v == value)
    }

    fn delete(&self, name: &str) {
        if let Ok(entry) = keyring::Entry::new("DeckFlux", name) {
            let _ = entry.delete_credential();
        }
    }
}

// shortcut: no store elsewhere, add the Secret Service with Linux support.
#[cfg(not(any(windows, target_os = "macos")))]
impl Vault for System {
    fn read(&self, _: &str) -> Option<String> {
        None
    }

    fn write(&self, _: &str, _: &str) -> bool {
        false
    }

    fn delete(&self, _: &str) {}
}

fn secret<'a>(config: &'a Config, name: &str) -> &'a str {
    match name {
        OBS => config.obs.as_ref().map_or("", |s: &ObsServer| &s.password),
        _ => config.home_assistant.as_ref().map_or("", |s: &HomeAssistantServer| &s.token),
    }
}

/// Fills in what the file leaves out. Returns whether the file still held a
/// secret, which a save then moves into the store.
pub fn restore(config: &mut Config, vault: &impl Vault) -> bool {
    let plain = !secret(config, OBS).is_empty() || !secret(config, HOME).is_empty();
    if let Some(obs) = &mut config.obs
        && obs.password.is_empty()
    {
        obs.password = vault.read(OBS).unwrap_or_default();
    }
    if let Some(home) = &mut config.home_assistant
        && home.token.is_empty()
    {
        home.token = vault.read(HOME).unwrap_or_default();
    }
    plain
}

/// The configuration as it goes to disk. `before` is the one it replaces: a
/// secret is removed from the store only when the user has cleared it.
pub fn stash(config: &Config, before: &Config, vault: &impl Vault) -> Config {
    let mut out = config.clone();
    for name in [OBS, HOME] {
        let value = secret(config, name);
        if value.is_empty() {
            if !secret(before, name).is_empty() {
                vault.delete(name);
            }
        } else if vault.write(name, value) {
            match name {
                OBS => out.obs.iter_mut().for_each(|s| s.password.clear()),
                _ => out.home_assistant.iter_mut().for_each(|s| s.token.clear()),
            }
        }
    }
    out
}

/// Removes secrets that earlier versions left in the backups.
pub fn scrub(folder: &std::path::Path) {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for path in entries.map(|e| e.path()) {
        let Ok(mut config) = Config::load(&path) else { continue };
        if secret(&config, OBS).is_empty() && secret(&config, HOME).is_empty() {
            continue;
        }
        config.obs.iter_mut().for_each(|s| s.password.clear());
        config.home_assistant.iter_mut().for_each(|s| s.token.clear());
        if let Err(e) = config.save(&path) {
            crate::log::line(&format!("cannot clean a backup: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::HashMap};

    use super::*;

    #[derive(Default)]
    struct Memory {
        kept: RefCell<HashMap<String, String>>,
        broken: bool,
    }

    impl Vault for Memory {
        fn read(&self, name: &str) -> Option<String> {
            self.kept.borrow().get(name).cloned()
        }

        fn write(&self, name: &str, value: &str) -> bool {
            if !self.broken {
                self.kept.borrow_mut().insert(name.into(), value.into());
            }
            !self.broken
        }

        fn delete(&self, name: &str) {
            self.kept.borrow_mut().remove(name);
        }
    }

    fn with_secrets() -> Config {
        Config {
            obs: Some(ObsServer {
                mode: deckflux_core::ObsMode::Websocket,
                port: 4455,
                password: "p".into(),
            }),
            home_assistant: Some(HomeAssistantServer { url: "u".into(), token: "t".into() }),
            ..Config::default()
        }
    }

    #[test]
    fn keeps_secrets_out_of_the_file_and_brings_them_back() {
        let vault = Memory::default();
        let config = with_secrets();
        let mut disk = stash(&config, &config, &vault);
        assert_eq!((secret(&disk, OBS), secret(&disk, HOME)), ("", ""));
        assert!(!restore(&mut disk, &vault));
        assert_eq!(disk, config);
    }

    /// Against the real store, which the Windows test machine has.
    #[cfg(windows)]
    #[test]
    fn the_system_store_keeps_a_value() {
        let name = format!("test-{}", std::process::id());
        assert!(System.write(&name, "żółć secret"));
        assert_eq!(System.read(&name).as_deref(), Some("żółć secret"));
        System.delete(&name);
        assert_eq!(System.read(&name), None);
    }

    #[test]
    fn leaves_them_in_the_file_when_the_store_refuses() {
        let vault = Memory { broken: true, ..Memory::default() };
        let config = with_secrets();
        assert_eq!(stash(&config, &config, &vault), config);
    }

    #[test]
    fn forgets_a_secret_only_when_it_was_cleared() {
        let vault = Memory::default();
        let before = with_secrets();
        stash(&before, &before, &vault);
        let empty = Config::default();
        stash(&empty, &empty, &vault);
        assert_eq!(vault.read(OBS).as_deref(), Some("p"));
        stash(&empty, &before, &vault);
        assert_eq!(vault.read(OBS), None);
    }
}
