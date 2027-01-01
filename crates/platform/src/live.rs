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

use deckflux_core::{Action, Obs, ObsServer};

use crate::obs::{self, ObsState, ObsWorker};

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
    /// Whether it reaches the server or application it controls.
    pub online: Option<bool>,
    /// A picture for the key (album art).
    pub picture: Option<Arc<Picture>>,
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
}

struct Inner {
    wants: HashMap<String, Wanted>,
    obs_server: ObsServer,
    obs: Option<ObsWorker>,
    obs_tx: Option<SyncSender<obs::Queued>>,
}

pub struct Live {
    inner: Mutex<Inner>,
    changed: Arc<AtomicU64>,
    obs_state: Mutex<Arc<Mutex<ObsState>>>,
    obs_running: AtomicBool,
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
            }),
            changed: Arc::new(AtomicU64::new(0)),
            obs_state: Mutex::default(),
            obs_running: AtomicBool::new(false),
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
            _ => None,
        }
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
}
