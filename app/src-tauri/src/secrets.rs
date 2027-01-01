//! Keeps the OBS password and the Home Assistant token in the system's credential
//! store, so the configuration file does not hold them in plain text. In memory
//! the configuration has them as before. Where the store refuses, they reach the
//! file only if the owner allowed it; otherwise they last until the program ends.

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

/// Pending secret store changes so disk write failures never drop or desync secrets.
pub struct Staged {
    pub disk: Config,
    /// The store refused a secret.
    pub refused: bool,
    rollback: Vec<(&'static str, String)>,
    deletes: Vec<&'static str>,
}

impl Staged {
    pub fn finish(self, saved: bool, vault: &impl Vault) {
        if saved {
            for name in self.deletes {
                vault.delete(name);
            }
        } else {
            for (name, previous) in self.rollback {
                if previous.is_empty() {
                    vault.delete(name);
                } else {
                    vault.write(name, &previous);
                }
            }
        }
    }
}

#[cfg(test)]
fn holds_plain(config: &Config) -> bool {
    !secret(config, OBS).is_empty() || !secret(config, HOME).is_empty()
}

/// Stages secrets into `vault` and returns the stripped `disk` config. Call
/// [`Staged::finish`] after the disk write succeeds or fails.
pub fn prepare(config: &Config, before: &Config, vault: &impl Vault) -> Staged {
    let mut disk = config.clone();
    let mut rollback = Vec::new();
    let mut deletes = Vec::new();
    let mut refused = false;
    for name in [OBS, HOME] {
        let value = secret(config, name);
        let prev = secret(before, name);
        if value.is_empty() {
            if !prev.is_empty() {
                deletes.push(name);
            }
            continue;
        }
        let stored = vault.read(name);
        if stored.as_deref() != Some(value) {
            if vault.write(name, value) {
                rollback.push((name, stored.unwrap_or_default()));
            } else {
                refused = true;
                if config.plain_secrets {
                    continue;
                }
            }
        }
        match name {
            OBS => disk.obs.iter_mut().for_each(|s| s.password.clear()),
            _ => disk.home_assistant.iter_mut().for_each(|s| s.token.clear()),
        }
    }
    Staged { disk, refused, rollback, deletes }
}

/// The configuration as it goes to disk. `before` is the one it replaces: a
/// secret is removed from the store only when the user has cleared it.
#[cfg(test)]
fn stash(config: &Config, before: &Config, vault: &impl Vault) -> Config {
    let staged = prepare(config, before, vault);
    let disk = staged.disk.clone();
    staged.finish(true, vault);
    disk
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
    fn a_refusing_store_leaves_them_out_of_the_file_unless_allowed() {
        let vault = Memory { broken: true, ..Memory::default() };
        let mut config = with_secrets();
        assert!(!holds_plain(&stash(&config, &config, &vault)));
        config.plain_secrets = true;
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

    #[test]
    fn failed_save_rolls_back_secret_changes_and_keeps_cleared_ones() {
        let vault = Memory::default();
        let before = with_secrets();
        stash(&before, &before, &vault);

        // Changing a secret and clearing another, then rolling back on disk failure.
        let mut next = with_secrets();
        next.obs.as_mut().unwrap().password = "new-p".into();
        next.home_assistant.as_mut().unwrap().token.clear();
        let staged = prepare(&next, &before, &vault);
        assert_eq!(vault.read(OBS).as_deref(), Some("new-p"));
        assert_eq!(vault.read(HOME).as_deref(), Some("t"));
        staged.finish(false, &vault);
        assert_eq!(vault.read(OBS).as_deref(), Some("p"));
        assert_eq!(vault.read(HOME).as_deref(), Some("t"));

        // Committing deletes removes only the cleared secret.
        let staged = prepare(&next, &before, &vault);
        staged.finish(true, &vault);
        assert_eq!(vault.read(OBS).as_deref(), Some("new-p"));
        assert_eq!(vault.read(HOME), None);
    }

    #[test]
    fn unchanged_secrets_already_in_the_store_are_not_written_again() {
        struct Counting {
            inner: Memory,
            writes: std::cell::Cell<usize>,
        }
        impl Vault for Counting {
            fn read(&self, name: &str) -> Option<String> {
                self.inner.read(name)
            }
            fn write(&self, name: &str, value: &str) -> bool {
                self.writes.set(self.writes.get() + 1);
                self.inner.write(name, value)
            }
            fn delete(&self, name: &str) {
                self.inner.delete(name)
            }
        }
        let vault = Counting { inner: Memory::default(), writes: Default::default() };
        let config = with_secrets();
        stash(&config, &config, &vault);
        assert_eq!(vault.writes.get(), 2);
        let staged = prepare(&config, &config, &vault);
        assert_eq!(vault.writes.get(), 2);
        assert!(!staged.refused);
        assert!(!holds_plain(&staged.disk));
        staged.finish(true, &vault);

        let broken = Memory { broken: true, ..Memory::default() };
        let staged = prepare(&config, &Config::default(), &broken);
        assert!(staged.refused);
        assert!(!holds_plain(&staged.disk));
    }
}
