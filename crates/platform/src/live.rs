//! Live state of integrations: one place for actions that show more than a
//! press. A worker runs only while a visible key asks for it and pushes its
//! snapshot here; the deck loop reads it without waiting.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::SyncSender,
    },
};

use deckflux_core::{Action, DiscordCmd, DiscordSettings, Obs, ObsServer};

use crate::{
    discord::{self, DiscordState, DiscordStatus, DiscordStatusView, DiscordWorker, TokenStore},
    obs::{self, ObsState, ObsWorker},
};

/// What a key shows on top of its own picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveState {
    /// The action is on (muted, recording, the chosen scene).
    pub on: Option<bool>,
    /// A short text (time, ✓), drawn over the key.
    pub text: Option<String>,
    /// An interface text key, shown while something is wrong.
    pub note: Option<&'static str>,
    /// Colours the frame.
    pub tone: Option<Tone>,
    /// A bar along the bottom, in percent.
    pub bar: Option<u8>,
    /// Whether the input is heard right now (speaking indicator).
    pub speaking: Option<bool>,
    /// A microphone switch whose owner hears nothing either.
    pub deaf: bool,
    /// Whether it reaches the server or application it controls.
    pub online: Option<bool>,
    /// A picture for the key (album art).
    pub picture: Option<Arc<Picture>>,
    /// The people of a voice channel, for the tile showing who talks. Kept in RAM only.
    pub people: Option<Arc<Vec<Person>>>,
}

#[derive(Clone, PartialEq)]
pub struct Person {
    pub name: String,
    pub picture: Option<Arc<Picture>>,
    pub speaking: bool,
    pub muted: bool,
    pub deaf: bool,
}

/// Never shows a name, so that logs cannot carry one.
impl std::fmt::Debug for Person {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Person(speaking: {}, muted: {})", self.speaking, self.muted)
    }
}

#[derive(Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.width, self.height)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Alarm,
    Live,
}

/// What the visible keys of one deck ask of the integrations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    pub obs: bool,
    pub obs_meters: bool,
    pub media: bool,
    /// An AI tool tile is visible and wants the faster attention pulse.
    pub agents: bool,
    pub discord: bool,
    pub discord_speaking: bool,
    pub discord_members: bool,
}

struct Inner {
    wants: HashMap<String, Wanted>,
    obs_server: ObsServer,
    obs: Option<ObsWorker>,
    obs_tx: Option<SyncSender<obs::Queued>>,
    discord_settings: DiscordSettings,
    discord_store: Option<Arc<dyn TokenStore>>,
    discord: Option<DiscordWorker>,
    discord_tx: Option<SyncSender<discord::Queued>>,
}

pub struct Live {
    inner: Mutex<Inner>,
    changed: Arc<AtomicU64>,
    obs_state: Mutex<Arc<Mutex<ObsState>>>,
    obs_running: AtomicBool,
    discord_state: Mutex<Arc<Mutex<DiscordState>>>,
    discord_running: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Live {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                wants: HashMap::new(),
                obs_server: ObsServer::default(),
                obs: None,
                obs_tx: None,
                discord_settings: DiscordSettings::default(),
                discord_store: None,
                discord: None,
                discord_tx: None,
            }),
            changed: Arc::new(AtomicU64::new(0)),
            obs_state: Mutex::default(),
            obs_running: AtomicBool::new(false),
            discord_state: Mutex::default(),
            discord_running: AtomicBool::new(false),
        }
    }

    /// Bumped whenever any live state changes, so the deck redraws soon.
    pub fn revision(&self) -> u64 {
        self.changed.load(Ordering::Relaxed)
    }

    /// Lets state kept outside the platform ask for a redraw.
    pub fn touch(&self) {
        self.bump();
    }

    fn bump(&self) {
        self.changed.fetch_add(1, Ordering::Relaxed);
    }

    fn clear_obs(&self) {
        *lock(&self.obs_state) = Arc::default();
    }

    fn clear_discord(&self) {
        *lock(&self.discord_state) = Arc::default();
    }

    /// Injects the OS-backed token store before Discord connects.
    pub fn set_discord_store(&self, store: Arc<dyn TokenStore>) {
        lock(&self.inner).discord_store = Some(store);
    }

    /// Updates Discord settings, restarting the worker only if its client ID changed.
    pub fn set_discord(&self, settings: DiscordSettings) {
        let mut inner = lock(&self.inner);
        if inner.discord_settings == settings {
            return;
        }
        let client_changed = inner.discord_settings.client_id != settings.client_id;
        inner.discord_settings = settings;
        if client_changed && let Some(worker) = inner.discord.take() {
            worker.stop();
            inner.discord_tx = None;
            self.discord_running.store(false, Ordering::Relaxed);
            self.clear_discord();
            self.bump();
        }
        self.apply(&mut inner);
    }

    /// Records what one deck shows and starts or stops the workers it needs.
    pub fn want(&self, deck: &str, wanted: Wanted) {
        let mut inner = lock(&self.inner);
        if let Some(previous) = inner.wants.insert(deck.to_string(), wanted)
            && previous == wanted
        {
            return;
        }
        self.apply(&mut inner);
    }

    /// The OBS server settings the workers connect to.
    pub fn set_obs(&self, server: ObsServer) {
        let mut inner = lock(&self.inner);
        if inner.obs_server == server {
            return;
        }
        inner.obs_server = server;
        if let Some(worker) = inner.obs.take() {
            worker.stop();
            inner.obs_tx = None;
            self.obs_running.store(false, Ordering::Relaxed);
            self.clear_obs();
            self.bump();
        }
        self.apply(&mut inner);
    }

    fn apply(&self, inner: &mut Inner) {
        let mut merged = Wanted::default();
        for wanted in inner.wants.values() {
            merged.obs |= wanted.obs;
            merged.obs_meters |= wanted.obs_meters;
            merged.media |= wanted.media;
            merged.discord |= wanted.discord;
            merged.discord_speaking |= wanted.discord_speaking;
            merged.discord_members |= wanted.discord_members;
        }
        if merged.obs && inner.obs.is_none() {
            let worker = ObsWorker::start(
                inner.obs_server.clone(),
                lock(&self.obs_state).clone(),
                self.changed.clone(),
            );
            inner.obs_tx = Some(worker.sender());
            inner.obs = Some(worker);
            self.obs_running.store(true, Ordering::Relaxed);
            self.bump();
        } else if !merged.obs && inner.obs.is_some() {
            if let Some(worker) = inner.obs.take() {
                worker.stop();
            }
            inner.obs_tx = None;
            self.obs_running.store(false, Ordering::Relaxed);
            self.clear_obs();
            self.bump();
        }
        if let Some(worker) = &inner.obs {
            worker.set_meters(merged.obs_meters);
        }

        if merged.discord
            && inner.discord.is_none()
            && let Some(store) = inner.discord_store.clone()
        {
            let worker = DiscordWorker::start(
                inner.discord_settings.clone(),
                store,
                lock(&self.discord_state).clone(),
                self.changed.clone(),
            );
            inner.discord_tx = Some(worker.sender());
            inner.discord = Some(worker);
            self.discord_running.store(true, Ordering::Relaxed);
            self.bump();
        } else if !merged.discord && inner.discord.is_some() {
            if let Some(worker) = inner.discord.take() {
                worker.stop();
            }
            inner.discord_tx = None;
            self.discord_running.store(false, Ordering::Relaxed);
            self.clear_discord();
            self.bump();
        }
        if let Some(worker) = &inner.discord {
            let members = merged.discord_members && inner.discord_settings.show_members;
            let avatars = members
                && inner.discord_settings.show_avatars
                && !inner.discord_settings.hide_names;
            worker.set_wants(merged.discord_speaking, members, avatars);
        }
        crate::media::set_wanted(merged.media, self.changed.clone());
    }

    /// What the action shows right now, or `None` for an action without live state.
    pub fn state(&self, action: &Action) -> Option<LiveState> {
        match action {
            Action::Obs { command, name, speak } => {
                if !self.obs_running.load(Ordering::Relaxed) {
                    return None;
                }
                let snapshot = lock(&self.obs_state);
                let state = lock(&snapshot);
                Some(obs::live_state(&state, *command, name, *speak))
            }
            Action::Discord { command, speak, .. } => {
                let (configured, hide_names, has_token) = {
                    let inner = lock(&self.inner);
                    (
                        discord::is_valid_client_id(&inner.discord_settings.client_id),
                        inner.discord_settings.hide_names,
                        inner.discord_store.as_ref().is_some_and(|s| s.read().is_some()),
                    )
                };
                if !self.discord_running.load(Ordering::Relaxed) {
                    let status = if !configured {
                        DiscordStatus::NotConfigured
                    } else if !has_token {
                        DiscordStatus::NeedsAuth
                    } else {
                        DiscordStatus::Connecting
                    };
                    let state =
                        DiscordState { status, authorized: has_token, ..Default::default() };
                    return Some(discord::live_state(&state, *command, *speak, hide_names));
                }
                let snapshot = lock(&self.discord_state);
                let state = lock(&snapshot);
                Some(discord::live_state(&state, *command, *speak, hide_names))
            }
            _ => None,
        }
    }

    pub fn discord_snapshot(&self) -> Option<(DiscordState, bool)> {
        if !self.discord_running.load(Ordering::Relaxed) {
            return None;
        }
        let hide_names = lock(&self.inner).discord_settings.hide_names;
        let snapshot = lock(&self.discord_state);
        Some((lock(&snapshot).clone(), hide_names))
    }

    pub fn discord_status(&self) -> DiscordStatusView {
        let (configured, has_token) = {
            let inner = lock(&self.inner);
            (
                discord::is_valid_client_id(&inner.discord_settings.client_id),
                inner.discord_store.as_ref().is_some_and(|s| s.read().is_some()),
            )
        };
        if self.discord_running.load(Ordering::Relaxed) {
            let snapshot = lock(&self.discord_state);
            let mut view = DiscordStatusView::from(&*lock(&snapshot));
            if !configured {
                view.status = DiscordStatus::NotConfigured;
            }
            return view;
        }
        DiscordStatusView {
            status: if !configured {
                DiscordStatus::NotConfigured
            } else if has_token {
                DiscordStatus::Standby
            } else {
                DiscordStatus::NeedsAuth
            },
            error: None,
            authorized: has_token,
            in_channel: false,
            member_count: 0,
            ping_ms: None,
            pipe_index: None,
        }
    }

    /// Forgets the Discord worker and its state so a stuck session cannot publish.
    fn reset_discord(&self, inner: &mut Inner) {
        if let Some(worker) = inner.discord.take() {
            worker.stop();
        }
        inner.discord_tx = None;
        self.discord_running.store(false, Ordering::Relaxed);
        self.clear_discord();
    }

    pub fn discord_authorize(&self, client_id: &str) -> Result<(), &'static str> {
        let (store, state_arc, tx) = {
            let inner = lock(&self.inner);
            (
                inner.discord_store.clone().ok_or("error.discordVault")?,
                lock(&self.discord_state).clone(),
                inner.discord_tx.clone(),
            )
        };
        let res =
            discord::authorize(client_id, store.as_ref(), Some(&state_arc), Some(&self.changed));
        if res.is_ok()
            && let Some(tx) = tx
        {
            let (reply, rx) = std::sync::mpsc::sync_channel(1);
            let confirmed = tx
                .try_send((std::time::Instant::now(), discord::Request::ReloadAuth(reply)))
                .is_ok()
                && rx.recv_timeout(std::time::Duration::from_millis(500)).is_ok();
            if !confirmed {
                // A busy session must not keep the old credentials; start a fresh worker.
                let mut inner = lock(&self.inner);
                self.reset_discord(&mut inner);
                self.apply(&mut inner);
            }
        }
        res
    }

    pub fn discord_disconnect(&self) {
        let (client_id, store, tx) = {
            let inner = lock(&self.inner);
            (
                inner.discord_settings.client_id.clone(),
                inner.discord_store.clone(),
                inner.discord_tx.clone(),
            )
        };
        let confirmed = if let Some(tx) = tx {
            let (reply, rx) = std::sync::mpsc::sync_channel(1);
            tx.try_send((std::time::Instant::now(), discord::Request::Disconnect(reply))).is_ok()
                && rx.recv_timeout(std::time::Duration::from_millis(1000)).is_ok()
        } else {
            false
        };
        if !confirmed {
            let mut inner = lock(&self.inner);
            self.reset_discord(&mut inner);
        }
        let state_arc = lock(&self.discord_state).clone();
        if let Some(store) = store {
            discord::disconnect(&client_id, store.as_ref(), Some(&state_arc), Some(&self.changed));
        }
        if !confirmed {
            let mut inner = lock(&self.inner);
            self.apply(&mut inner);
        }
    }

    pub fn discord_action(&self, command: DiscordCmd, slot: usize) -> Result<(), String> {
        let tx = self.discord_tx()?;
        discord::action_on(&tx, command, slot)
    }

    pub fn discord_adjust_mic(&self, delta: f32) -> Result<(), String> {
        let tx = self.discord_tx()?;
        discord::adjust_mic_on(&tx, delta)
    }

    pub fn discord_adjust_output(&self, delta: f32) -> Result<(), String> {
        let tx = self.discord_tx()?;
        discord::adjust_output_on(&tx, delta)
    }

    pub fn discord_adjust_member(&self, slot: usize, delta: f32) -> Result<(), String> {
        let tx = self.discord_tx()?;
        discord::adjust_member_on(&tx, slot, delta)
    }

    fn discord_tx(&self) -> Result<SyncSender<discord::Queued>, String> {
        if !self.discord_running.load(Ordering::Relaxed) {
            return Err("error.discordOffline".into());
        }
        lock(&self.inner).discord_tx.clone().ok_or_else(|| "error.discordOffline".into())
    }

    /// Sends an OBS action to the running session. `None` when no session runs,
    /// so the caller opens a direct connection instead.
    pub fn obs_request(&self, command: Obs, name: &str) -> Option<Result<(), String>> {
        if !self.obs_running.load(Ordering::Relaxed) {
            return None;
        }
        let connected = lock(&lock(&self.obs_state)).connected;
        if !connected {
            return Some(Err("error.obsUnreachable".into()));
        }
        let tx = lock(&self.inner).obs_tx.clone()?;
        Some(obs::request_on(&tx, command, name))
    }

    fn obs_tx(&self) -> Result<SyncSender<obs::Queued>, String> {
        if !self.obs_running.load(Ordering::Relaxed) || !lock(&lock(&self.obs_state)).connected {
            return Err("error.obsUnreachable".into());
        }
        lock(&self.inner).obs_tx.clone().ok_or_else(|| "error.obsUnreachable".into())
    }

    /// An OBS snapshot for dials, or `None` while no OBS worker runs.
    pub fn obs_snapshot(&self) -> Option<ObsState> {
        if !self.obs_running.load(Ordering::Relaxed) {
            return None;
        }
        Some(lock(&lock(&self.obs_state)).clone())
    }

    /// Turns an OBS input's volume by `delta`, where 1 is the whole scale.
    pub fn obs_adjust_volume(&self, input: &str, delta: f32) -> Result<(), String> {
        let tx = self.obs_tx()?;
        obs::adjust_volume_on(&tx, input, delta)
    }

    /// Steps to the next or previous OBS scene.
    pub fn obs_step_scene(&self, direction: i32) -> Result<(), String> {
        let tx = self.obs_tx()?;
        obs::step_scene_on(&tx, direction)
    }
}

impl Default for Live {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn obs_request(command: Obs, name: &str) -> Option<Result<(), String>> {
    live().obs_request(command, name)
}

pub fn live() -> &'static Live {
    static LIVE: OnceLock<Live> = OnceLock::new();
    LIVE.get_or_init(Live::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn closed_port() -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    }

    #[test]
    fn starts_only_while_a_key_needs_it() {
        let live = Live::new();
        let action = Action::Obs { command: Obs::Mute, name: "Mic".into(), speak: false };
        assert!(live.state(&action).is_none());
        live.set_obs(ObsServer {
            mode: deckflux_core::ObsMode::Websocket,
            port: closed_port(),
            password: String::new(),
        });
        live.want("deck", Wanted { obs: true, ..Wanted::default() });
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Some(state) = live.state(&action)
                && state.online == Some(false)
                && state.note.is_some()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let state = live.state(&action).unwrap();
        assert_eq!(state.online, Some(false));
        assert!(state.note.is_some(), "{state:?}");
        assert!(live.obs_request(Obs::Mute, "Mic").is_some_and(|r| r.is_err()));
        live.want("deck", Wanted::default());
        assert!(live.state(&action).is_none());
        assert!(live.obs_request(Obs::Mute, "Mic").is_none());
    }

    #[test]
    fn discord_worker_starts_only_while_a_key_needs_it() {
        struct EmptyStore;
        impl TokenStore for EmptyStore {
            fn read(&self) -> Option<discord::TokenBundle> {
                None
            }
            fn write(&self, _: &discord::TokenBundle) -> bool {
                false
            }
            fn delete(&self) {}
        }
        let live = Live::new();
        live.set_discord_store(Arc::new(EmptyStore));
        assert!(!live.discord_running.load(Ordering::Relaxed));
        live.want("deck", Wanted { discord: true, ..Wanted::default() });
        assert!(live.discord_running.load(Ordering::Relaxed));
        assert_eq!(live.discord_status().status, DiscordStatus::NotConfigured);
        // A parked worker cannot acknowledge Disconnect. Its state must be detached.
        let old = lock(&live.discord_state).clone();
        live.discord_disconnect();
        assert!(!Arc::ptr_eq(&old, &lock(&live.discord_state)));
        assert!(live.discord_running.load(Ordering::Relaxed));
        live.want("deck", Wanted::default());
        assert!(!live.discord_running.load(Ordering::Relaxed));
        assert!(live.discord_snapshot().is_none());
    }

    #[test]
    fn discord_status_reports_standby_when_authorized_and_idle() {
        struct TokenPresent;
        impl TokenStore for TokenPresent {
            fn read(&self) -> Option<discord::TokenBundle> {
                Some(discord::TokenBundle {
                    access_token: "a".into(),
                    refresh_token: None,
                    expires_at: u64::MAX,
                    scope: "identify rpc rpc.voice.read rpc.voice.write".into(),
                })
            }
            fn write(&self, _: &discord::TokenBundle) -> bool {
                true
            }
            fn delete(&self) {}
        }
        let live = Live::new();
        live.set_discord_store(Arc::new(TokenPresent));
        live.set_discord(DiscordSettings {
            client_id: "123456789012345678".into(),
            show_members: true,
            show_avatars: true,
            hide_names: true,
        });
        assert_eq!(live.discord_status().status, DiscordStatus::Standby);
    }
}
