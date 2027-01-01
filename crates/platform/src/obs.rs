//! Local OBS Bridge and obs-websocket 5 transports.
//! Protocol: <https://github.com/obsproject/obs-websocket>.
//!
//! One background session runs while an OBS key is on a deck. It subscribes to
//! events, keeps a snapshot of OBS's state for live keys and forwards presses.
//! A short direct connection stays as a fallback when no session runs.

use std::{
    collections::HashMap,
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use deckflux_core::{Obs, ObsMode, ObsServer};
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod native;

#[cfg(windows)]
pub fn obs_bridge(task: &str, image: &[u8]) -> Result<Value, &'static str> {
    install::setup(task, image)
}
#[cfg(not(windows))]
pub fn obs_bridge(_: &str, _: &[u8]) -> Result<Value, &'static str> {
    Err("error.obsUnsupported")
}
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tungstenite::{Error as WsError, Message, WebSocket};

use crate::ExecuteError;
use crate::live::{LiveState, Tone};

const TIMEOUT: Duration = Duration::from_secs(3);

/// The proof of the password that OBS asks for.
fn authentication(password: &str, salt: &str, challenge: &str) -> String {
    let hash = |text: String| STANDARD.encode(Sha256::digest(text));
    hash(hash(format!("{password}{salt}")) + challenge)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------
// What the live keys know about OBS.

#[derive(Clone, Debug, PartialEq)]
pub struct InputState {
    pub name: String,
    pub kind: String,
    pub muted: bool,
    pub volume: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObsState {
    pub connected: bool,
    /// Why it is not connected, as an interface text key.
    pub error: Option<&'static str>,
    pub scenes: Vec<String>,
    pub scene: String,
    pub inputs: Vec<InputState>,
    /// Peak linear level of each input, as OBS reports it.
    pub levels: HashMap<String, f32>,
    /// Sources in the current scene and whether they are shown.
    pub scene_items: HashMap<String, bool>,
    pub recording: bool,
    pub recording_paused: bool,
    pub recording_ms: u64,
    pub recording_at: Option<Instant>,
    pub streaming: bool,
    pub streaming_ms: u64,
    pub streaming_at: Option<Instant>,
    pub replay: bool,
    pub native: bool,
    save: Save,
    pub virtual_cam: bool,
    pub studio_mode: bool,
    pub skipped_frames: u32,
    pub total_frames: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum Save {
    #[default]
    Idle,
    Pending(Instant),
    Confirmed(Instant),
    Failed,
    Timeout,
}
impl Save {
    fn check(&mut self, saved: bool, active: bool) {
        if let Self::Pending(at) = self {
            if at.elapsed() >= Duration::from_secs(8) {
                *self = Self::Timeout
            } else if saved {
                *self = Self::Confirmed(Instant::now())
            } else if !active {
                *self = Self::Failed
            }
        }
    }
}

impl ObsState {
    fn input(&self, name: &str) -> Option<&InputState> {
        self.inputs.iter().find(|i| i.name == name)
    }

    fn recording_ms(&self) -> u64 {
        match self.recording_at {
            Some(at) if self.recording && !self.recording_paused => {
                self.recording_ms + at.elapsed().as_millis() as u64
            }
            _ => self.recording_ms,
        }
    }

    fn streaming_ms(&self) -> u64 {
        match self.streaming_at {
            Some(at) if self.streaming => self.streaming_ms + at.elapsed().as_millis() as u64,
            _ => self.streaming_ms,
        }
    }
}

/// One input is heard above this linear level.
const SPEAK_LEVEL: f32 = 0.008;

/// Maps a linear level to a meter from 0 to 100, over 60 dB.
pub(crate) fn level_percent(level: f32) -> u8 {
    if level <= 0.0 {
        return 0;
    }
    let db = 20.0 * level.log10();
    (((db + 60.0) / 60.0).clamp(0.0, 1.0) * 100.0).round() as u8
}

fn elapsed_text(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// What an OBS action shows on a key.
pub fn live_state(state: &ObsState, command: Obs, name: &str, speak: bool) -> LiveState {
    if !state.connected {
        let note = match state.error {
            Some("error.obsPassword") => "tile.obsPassword",
            Some(_) => "tile.obsOff",
            None => "tile.obsConnecting",
        };
        return LiveState {
            note: Some(note),
            tone: state.error.map(|_| Tone::Alarm),
            online: Some(false),
            ..LiveState::default()
        };
    }
    let level = state.levels.get(name).copied().unwrap_or(0.0);
    let mut live = LiveState { online: Some(true), ..LiveState::default() };
    match command {
        Obs::Mute => {
            live.on = Some(state.input(name).is_some_and(|i| i.muted));
            if speak {
                live.speaking = Some(level > SPEAK_LEVEL);
            }
        }
        Obs::Level => {
            live.bar = Some(level_percent(level));
            live.speaking = Some(level > SPEAK_LEVEL);
        }
        Obs::Scene => live.on = Some(!name.is_empty() && state.scene == name),
        Obs::Record => {
            live.on = Some(state.recording);
            if state.recording {
                live.text = Some(elapsed_text(state.recording_ms()));
            }
        }
        Obs::Stream => {
            live.on = Some(state.streaming);
            if state.streaming {
                live.text = Some(elapsed_text(state.streaming_ms()));
            }
        }
        Obs::Replay => live.on = Some(state.replay),
        Obs::SaveReplay => {
            live.on = Some(state.replay);
            match state.save {
                Save::Pending(_) => {
                    live.text = Some("…".into());
                    live.tone = Some(Tone::Warn);
                }
                Save::Confirmed(at) if at.elapsed() < Duration::from_secs(2) => {
                    live.text = Some("✓".into());
                    live.tone = Some(Tone::Good);
                }
                Save::Failed | Save::Timeout => {
                    live.note = Some(if state.save == Save::Timeout {
                        "tile.obsTimeout"
                    } else {
                        "tile.obsFailed"
                    });
                    live.tone = Some(Tone::Alarm);
                }
                _ => {}
            }
        }
        Obs::VirtualCamera => live.on = Some(state.virtual_cam),
        Obs::PauseRecording => live.on = Some(state.recording && state.recording_paused),
        Obs::StudioTransition => live.on = Some(state.studio_mode),
        Obs::Source => live.on = state.scene_items.get(name).copied(),
    }
    live
}

fn update(
    state: &Arc<Mutex<ObsState>>,
    changed: &Arc<AtomicU64>,
    change: impl FnOnce(&mut ObsState),
) {
    let mut guard = lock(state);
    let before = guard.clone();
    change(&mut guard);
    if *guard != before {
        changed.fetch_add(1, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// The background session.

type Reply = SyncSender<Result<(), String>>;

// An accepted save keeps its reply slot until the actual output event.
// The worker stays free to handle other controls meanwhile.
fn finish_save(slot: &mut Option<Reply>, save: Save) {
    if matches!(save, Save::Pending(_)) {
        return;
    }
    if let Some(reply) = slot.take() {
        let result = match save {
            Save::Confirmed(_) => Ok(()),
            Save::Timeout => Err("error.obsTimeout".into()),
            _ => Err("error.obsTarget".into()),
        };
        let _ = reply.send(result);
    }
}

pub type Queued = (Instant, Request);
const MAX_AGE: Duration = Duration::from_millis(800);
pub enum Request {
    Action { command: Obs, name: String, reply: SyncSender<Result<(), String>> },
    AdjustVolume { input: String, delta: f32, reply: SyncSender<Result<(), String>> },
    StepScene { direction: i32, reply: SyncSender<Result<(), String>> },
}

pub struct ObsWorker {
    stop: Arc<AtomicBool>,
    meters: Arc<AtomicBool>,
    tx: SyncSender<Queued>,
}

impl ObsWorker {
    pub fn start(server: ObsServer, state: Arc<Mutex<ObsState>>, changed: Arc<AtomicU64>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let meters = Arc::new(AtomicBool::new(false));
        let (tx, rx) = sync_channel(16);
        let (thread_stop, thread_meters) = (stop.clone(), meters.clone());
        let _ = thread::Builder::new()
            .name("deckflux-obs".into())
            .spawn(move || worker(server, thread_stop, thread_meters, state, changed, rx));
        Self { stop, meters, tx }
    }

    pub fn set_meters(&self, on: bool) {
        self.meters.store(on, Ordering::Relaxed);
    }

    pub fn sender(&self) -> SyncSender<Queued> {
        self.tx.clone()
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Sends one action to a running session and waits briefly for its answer.
pub fn request_on(tx: &SyncSender<Queued>, command: Obs, name: &str) -> Result<(), String> {
    let (reply, rx) = sync_channel(1);
    let timeout = if command == Obs::SaveReplay {
        Duration::from_secs(11)
    } else {
        Duration::from_millis(1800)
    };
    tx.try_send((Instant::now(), Request::Action { command, name: name.to_string(), reply }))
        .map_err(|_| "error.obsUnreachable".to_string())?;
    rx.recv_timeout(timeout).map_err(|_| "error.obsUnreachable".to_string())?
}

pub fn adjust_volume_on(tx: &SyncSender<Queued>, input: &str, delta: f32) -> Result<(), String> {
    let (reply, rx) = sync_channel(1);
    tx.try_send((Instant::now(), Request::AdjustVolume { input: input.to_string(), delta, reply }))
        .map_err(|_| "error.obsUnreachable".to_string())?;
    rx.recv_timeout(Duration::from_millis(1800)).map_err(|_| "error.obsUnreachable".to_string())?
}

pub fn step_scene_on(tx: &SyncSender<Queued>, direction: i32) -> Result<(), String> {
    let (reply, rx) = sync_channel(1);
    tx.try_send((Instant::now(), Request::StepScene { direction, reply }))
        .map_err(|_| "error.obsUnreachable".to_string())?;
    rx.recv_timeout(Duration::from_millis(1800)).map_err(|_| "error.obsUnreachable".to_string())?
}

fn set_disconnected(
    state: &Arc<Mutex<ObsState>>,
    changed: &Arc<AtomicU64>,
    error: Option<&'static str>,
) {
    update(state, changed, |s| {
        *s = ObsState { error, ..ObsState::default() };
    });
}

fn disconnect(
    state: &Arc<Mutex<ObsState>>,
    changed: &Arc<AtomicU64>,
    session: &mut Option<Session>,
    backoff: &mut Duration,
    next_try: &mut Instant,
) {
    *session = None;
    set_disconnected(state, changed, Some("error.obsUnreachable"));
    *next_try = Instant::now() + *backoff;
    *backoff = (*backoff * 2).min(Duration::from_secs(5));
}

fn worker(
    server: ObsServer,
    stop: Arc<AtomicBool>,
    meters: Arc<AtomicBool>,
    state: Arc<Mutex<ObsState>>,
    changed: Arc<AtomicU64>,
    rx: Receiver<Queued>,
) {
    let mut session: Option<Session> = None;
    let mut saving = None;
    let mut backoff = Duration::from_millis(400);
    let mut next_try = Instant::now();
    #[cfg(windows)]
    let mut probe = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if saving.is_some() {
            finish_save(&mut saving, lock(&state).save);
        }
        if let Some(current) = &mut session {
            let want = meters.load(Ordering::Relaxed);
            if current.meters != want {
                current.set_meters(want);
            }
        }
        // Yield regularly to events even under a burst of dial turns.
        for _ in 0..16 {
            let Ok((at, request)) = rx.try_recv() else { break };
            if at.elapsed() > MAX_AGE || stop.load(Ordering::Relaxed) {
                continue;
            }
            match request {
                Request::Action { command, name, reply } => {
                    let answer = match &mut session {
                        Some(s) => {
                            let want = meters.load(Ordering::Relaxed);
                            if s.meters != want {
                                s.set_meters(want);
                            }
                            s.action(command, &name)
                        }
                        None => Err("error.obsUnreachable".to_string()),
                    };
                    if command == Obs::SaveReplay && answer.is_ok() {
                        saving = Some(reply);
                    } else {
                        let _ = reply.send(answer);
                    }
                }
                Request::AdjustVolume { input, delta, reply } => {
                    let answer = match &mut session {
                        Some(s) => s.adjust_volume(&input, delta),
                        None => Err("error.obsUnreachable".to_string()),
                    };
                    let _ = reply.send(answer);
                }
                Request::StepScene { direction, reply } => {
                    let answer = match &mut session {
                        Some(s) => s.step_scene(direction),
                        None => Err("error.obsUnreachable".to_string()),
                    };
                    let _ = reply.send(answer);
                }
            }
            if saving.is_some() {
                finish_save(&mut saving, lock(&state).save);
            }
            if session.as_ref().is_some_and(|s| s.dead) {
                disconnect(&state, &changed, &mut session, &mut backoff, &mut next_try);
            }
        }
        #[cfg(windows)]
        if server.mode != ObsMode::Websocket
            && Instant::now() >= probe
            && (session.is_some() || Instant::now() >= next_try)
            && saving.is_none()
        {
            probe = Instant::now() + Duration::from_secs(3);
            match native::Bridge::open() {
                Ok(bridge) => {
                    drop(session.take());
                    bridge.run(&stop, &meters, &state, &changed, &rx);
                    disconnect(&state, &changed, &mut session, &mut backoff, &mut next_try);
                    probe = next_try;
                    continue;
                }
                Err(error) if server.mode == ObsMode::Native => {
                    set_disconnected(&state, &changed, Some(error));
                    probe = Instant::now() + Duration::from_millis(800);
                }
                _ => {}
            }
        }
        if server.mode == ObsMode::Native {
            #[cfg(not(windows))]
            set_disconnected(&state, &changed, Some("error.obsUnsupported"));
            #[cfg(windows)]
            let wait =
                probe.saturating_duration_since(Instant::now()).min(Duration::from_millis(200));
            #[cfg(not(windows))]
            let wait = Duration::from_millis(200);
            if let Ok((at, request)) = rx.recv_timeout(wait)
                && at.elapsed() <= MAX_AGE
                && !stop.load(Ordering::Relaxed)
            {
                let reply = match request {
                    Request::Action { reply, .. }
                    | Request::AdjustVolume { reply, .. }
                    | Request::StepScene { reply, .. } => reply,
                };
                let _ = reply.send(Err("error.obsUnreachable".to_string()));
            }
            continue;
        }
        if session.is_none() {
            if Instant::now() >= next_try {
                match Session::open(&server, &state, &changed) {
                    Ok(mut fresh) => match fresh.refresh_initial() {
                        Ok(()) => {
                            if stop.load(Ordering::Relaxed) {
                                break;
                            }
                            backoff = Duration::from_millis(400);
                            session = Some(fresh);
                        }
                        Err(error) => {
                            set_disconnected(&state, &changed, Some(error));
                            next_try = Instant::now() + backoff;
                            backoff = (backoff * 2).min(Duration::from_secs(5));
                        }
                    },
                    Err(error) => {
                        set_disconnected(&state, &changed, Some(error));
                        next_try = Instant::now() + backoff;
                        backoff = (backoff * 2).min(Duration::from_secs(5));
                    }
                }
            } else {
                let wait = next_try
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(200));
                if let Ok((at, request)) = rx.recv_timeout(wait)
                    && at.elapsed() <= MAX_AGE
                    && !stop.load(Ordering::Relaxed)
                {
                    let reply = match request {
                        Request::Action { reply, .. }
                        | Request::AdjustVolume { reply, .. }
                        | Request::StepScene { reply, .. } => reply,
                    };
                    let _ = reply.send(Err("error.obsUnreachable".to_string()));
                }
                continue;
            }
        }
        let Some(current) = &mut session else { continue };
        match current.poll() {
            Ok(worked) => {
                if current.dead {
                    disconnect(&state, &changed, &mut session, &mut backoff, &mut next_try);
                } else if !worked {
                    thread::sleep(Duration::from_millis(8));
                }
            }
            Err(()) => disconnect(&state, &changed, &mut session, &mut backoff, &mut next_try),
        }
    }
}

/// Event categories we listen to: general, scenes, inputs, outputs, scene items and UI.
const BASE_EVENTS: i64 = 1 | 4 | 8 | 64 | 128 | 1024;
/// High-rate level meters for audio inputs.
const METER_EVENTS: i64 = 1 << 16;

struct Session {
    ws: WebSocket<TcpStream>,
    state: Arc<Mutex<ObsState>>,
    changed: Arc<AtomicU64>,
    next_id: u64,
    meters: bool,
    dead: bool,
    last_poll: Instant,
    status_timeouts: u8,
    dirty_items: bool,
    dirty_inputs: bool,
}

impl Session {
    fn open(
        server: &ObsServer,
        state: &Arc<Mutex<ObsState>>,
        changed: &Arc<AtomicU64>,
    ) -> Result<Self, &'static str> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, server.port));
        let stream = TcpStream::connect_timeout(&address, Duration::from_millis(1000))
            .map_err(|_| "error.obsUnreachable")?;
        stream.set_read_timeout(Some(Duration::from_millis(1500))).ok();
        stream.set_write_timeout(Some(Duration::from_millis(1500))).ok();
        let url = format!("ws://{address}");
        let (mut ws, _) = tungstenite::client(url, stream).map_err(|_| "error.obsUnreachable")?;
        let hello = blocking_receive(&mut ws, 0).map_err(|_| "error.obsUnreachable")?;
        let ask = &hello["authentication"];
        let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": BASE_EVENTS });
        let needs_password = if let (Some(salt), Some(challenge)) =
            (ask["salt"].as_str(), ask["challenge"].as_str())
        {
            identify["authentication"] = authentication(&server.password, salt, challenge).into();
            true
        } else {
            false
        };
        ws.send(Message::text(json!({ "op": 1, "d": identify }).to_string()))
            .map_err(|_| "error.obsUnreachable")?;
        // OBS closes the connection when the password is wrong.
        if blocking_receive(&mut ws, 2).is_err() {
            return Err(if needs_password { "error.obsPassword" } else { "error.obsUnreachable" });
        }
        ws.get_mut().set_nonblocking(true).map_err(|_| "error.obsUnreachable")?;
        Ok(Self {
            ws,
            state: state.clone(),
            changed: changed.clone(),
            next_id: 0,
            meters: false,
            dead: false,
            last_poll: Instant::now(),
            status_timeouts: 0,
            dirty_items: false,
            dirty_inputs: false,
        })
    }

    fn send(&mut self, value: Value) -> Result<(), String> {
        let text = value.to_string();
        match self.ws.write(Message::text(text)) {
            Ok(()) => {}
            Err(WsError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
            Err(_) => {
                self.dead = true;
                return Err("error.obsUnreachable".into());
            }
        }
        let deadline = Instant::now() + Duration::from_millis(400);
        loop {
            match self.ws.flush() {
                Ok(()) => return Ok(()),
                Err(WsError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        self.dead = true;
                        return Err("error.obsUnreachable".into());
                    }
                    thread::sleep(Duration::from_millis(1));
                }
                Err(_) => {
                    self.dead = true;
                    return Err("error.obsUnreachable".into());
                }
            }
        }
    }

    fn try_read(&mut self) -> Result<Option<Value>, ()> {
        match self.ws.read() {
            Ok(Message::Text(text)) => serde_json::from_str(&text).map(Some).map_err(|_| ()),
            Ok(Message::Close(_)) => Err(()),
            Ok(_) => Ok(None),
            Err(WsError::Io(e)) if e.kind() == ErrorKind::WouldBlock => Ok(None),
            Err(_) => Err(()),
        }
    }

    fn handle_message(&mut self, message: Value) {
        if message["op"].as_u64() == Some(5) {
            let event = &message["d"];
            let kind = event["eventType"].as_str().unwrap_or_default().to_string();
            let data = event["eventData"].clone();
            self.event(&kind, &data);
        }
    }

    /// Sends a request and waits for its response, handling events meanwhile.
    fn call_inner(
        &mut self,
        kind: &str,
        data: Value,
        timeout: Duration,
        fatal_on_timeout: bool,
    ) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id.to_string();
        self.send(json!({
            "op": 6,
            "d": { "requestType": kind, "requestId": id, "requestData": data }
        }))?;
        let deadline = Instant::now() + timeout;
        loop {
            if Instant::now() >= deadline {
                if fatal_on_timeout {
                    self.dead = true;
                }
                return Err("error.obsUnreachable".into());
            }
            match self.try_read() {
                Ok(Some(message)) => {
                    if message["op"] == 7 && message["d"]["requestId"] == id.as_str() {
                        let status = &message["d"]["requestStatus"];
                        if status["result"] != true {
                            let reason = status["comment"].as_str().unwrap_or(kind);
                            return Err(format!("error.obsRefused|{reason}"));
                        }
                        return Ok(message["d"]["responseData"].clone());
                    }
                    self.handle_message(message);
                }
                Ok(None) => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(()) => {
                    self.dead = true;
                    return Err("error.obsUnreachable".into());
                }
            }
        }
    }

    fn call(&mut self, kind: &str, data: Value, timeout: Duration) -> Result<Value, String> {
        self.call_inner(kind, data, timeout, true)
    }

    fn call_quiet(&mut self, kind: &str, data: Value, timeout: Duration) -> Option<Value> {
        self.call_inner(kind, data, timeout, false).ok()
    }

    fn set_meters(&mut self, on: bool) {
        let subscriptions = BASE_EVENTS + if on { METER_EVENTS } else { 0 };
        if self.send(json!({ "op": 3, "d": { "eventSubscriptions": subscriptions } })).is_ok() {
            self.meters = on;
            if !on {
                update(&self.state, &self.changed, |s| s.levels.clear());
            }
        }
    }

    fn poll(&mut self) -> Result<bool, ()> {
        let mut worked = false;
        if matches!(lock(&self.state).save,Save::Pending(at) if at.elapsed()>=Duration::from_secs(8))
        {
            update(&self.state, &self.changed, |s| s.save.check(false, s.replay));
        }
        // Drain what is ready, but leave room to answer queued requests.
        for _ in 0..128 {
            match self.try_read()? {
                Some(message) => {
                    self.handle_message(message);
                    worked = true;
                }
                None => break,
            }
        }
        match self.ws.flush() {
            Ok(()) => {}
            Err(WsError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
            Err(_) => return Err(()),
        }
        if self.dirty_items {
            self.dirty_items = false;
            self.refresh_items();
        }
        if self.dirty_inputs {
            self.dirty_inputs = false;
            self.refresh_inputs();
        }
        if self.last_poll.elapsed() >= Duration::from_secs(1) {
            self.last_poll = Instant::now();
            self.refresh_status();
            worked = true;
        }
        Ok(worked)
    }

    fn scenes_from(list: &Value) -> Vec<String> {
        let mut scenes: Vec<(i64, String)> = list["scenes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                Some((s["sceneIndex"].as_i64().unwrap_or(0), s["sceneName"].as_str()?.to_string()))
            })
            .collect();
        // OBS counts scene indices from the bottom; the list shows the top first.
        scenes.sort_by_key(|(i, _)| *i);
        scenes.into_iter().rev().map(|(_, name)| name).collect()
    }

    fn refresh_initial(&mut self) -> Result<(), &'static str> {
        let list = self
            .call("GetSceneList", json!({}), Duration::from_millis(900))
            .map_err(|_| "error.obsUnreachable")?;
        let scenes = Self::scenes_from(&list);
        let scene = list["currentProgramSceneName"].as_str().unwrap_or_default().to_string();
        let inputs = self.fetch_inputs();
        let record = self.call_quiet("GetRecordStatus", json!({}), Duration::from_millis(600));
        let stream = self.call_quiet("GetStreamStatus", json!({}), Duration::from_millis(600));
        let replay =
            self.call_quiet("GetReplayBufferStatus", json!({}), Duration::from_millis(600));
        let vcam = self.call_quiet("GetVirtualCamStatus", json!({}), Duration::from_millis(600));
        let studio = self.call_quiet("GetStudioModeEnabled", json!({}), Duration::from_millis(600));
        let items = self.fetch_scene_items(&scene);
        let now = Instant::now();
        let fresh = {
            let mut state = lock(&self.state);
            let levels = std::mem::take(&mut state.levels);
            let save = state.save;
            ObsState {
                connected: true,
                error: None,
                scenes,
                scene,
                inputs,
                levels,
                scene_items: items,
                recording: record.as_ref().is_some_and(|r| r["outputActive"] == true),
                recording_paused: record.as_ref().is_some_and(|r| r["outputPaused"] == true),
                recording_ms: record
                    .as_ref()
                    .and_then(|r| r["outputDuration"].as_u64())
                    .unwrap_or(0),
                recording_at: record
                    .as_ref()
                    .is_some_and(|r| r["outputActive"] == true)
                    .then_some(now),
                streaming: stream.as_ref().is_some_and(|r| r["outputActive"] == true),
                streaming_ms: stream
                    .as_ref()
                    .and_then(|r| r["outputDuration"].as_u64())
                    .unwrap_or(0),
                streaming_at: stream
                    .as_ref()
                    .is_some_and(|r| r["outputActive"] == true)
                    .then_some(now),
                replay: replay.as_ref().is_some_and(|r| r["outputActive"] == true),
                save,
                native: false,
                virtual_cam: vcam.as_ref().is_some_and(|r| r["outputActive"] == true),
                studio_mode: studio.as_ref().is_some_and(|r| r["studioModeEnabled"] == true),
                skipped_frames: stream
                    .as_ref()
                    .and_then(|r| r["outputSkippedFrames"].as_u64())
                    .unwrap_or(0) as u32,
                total_frames: stream
                    .as_ref()
                    .and_then(|r| r["outputTotalFrames"].as_u64())
                    .unwrap_or(0) as u32,
            }
        };
        *lock(&self.state) = fresh;
        self.changed.fetch_add(1, Ordering::Relaxed);
        self.last_poll = Instant::now();
        Ok(())
    }

    fn fetch_inputs(&mut self) -> Vec<InputState> {
        let Some(list) = self.call_quiet("GetInputList", json!({}), Duration::from_millis(600))
        else {
            return Vec::new();
        };
        let mut inputs = Vec::new();
        for item in list["inputs"].as_array().into_iter().flatten() {
            let Some(name) = item["inputName"].as_str() else { continue };
            let kind = item["inputKind"].as_str().unwrap_or_default().to_string();
            let muted = self
                .call_quiet(
                    "GetInputMute",
                    json!({ "inputName": name }),
                    Duration::from_millis(300),
                )
                .is_some_and(|r| r["inputMuted"] == true);
            let volume = self
                .call_quiet(
                    "GetInputVolume",
                    json!({ "inputName": name }),
                    Duration::from_millis(300),
                )
                .and_then(|r| r["inputVolumeMul"].as_f64())
                .unwrap_or(0.0) as f32;
            inputs.push(InputState { name: name.to_string(), kind, muted, volume });
        }
        inputs
    }

    fn refresh_inputs(&mut self) {
        let inputs = self.fetch_inputs();
        update(&self.state, &self.changed, |s| {
            s.levels.retain(|name, _| inputs.iter().any(|i| &i.name == name));
            s.inputs = inputs;
        });
    }

    fn fetch_scene_items(&mut self, scene: &str) -> HashMap<String, bool> {
        let mut out = HashMap::new();
        if scene.is_empty() {
            return out;
        }
        let list = self.call_quiet(
            "GetSceneItemList",
            json!({ "sceneName": scene }),
            Duration::from_millis(500),
        );
        if let Some(list) = list {
            for item in list["sceneItems"].as_array().into_iter().flatten() {
                if let Some(name) = item["sourceName"].as_str() {
                    out.insert(name.to_string(), item["sceneItemEnabled"] == true);
                }
            }
        }
        out
    }

    fn refresh_items(&mut self) {
        let scene = lock(&self.state).scene.clone();
        let items = self.fetch_scene_items(&scene);
        update(&self.state, &self.changed, |s| s.scene_items = items);
    }

    fn refresh_status(&mut self) {
        let timeout = Duration::from_millis(800);
        let record = self.call_quiet("GetRecordStatus", json!({}), timeout);
        let stream = self.call_quiet("GetStreamStatus", json!({}), timeout);
        let replay = self.call_quiet("GetReplayBufferStatus", json!({}), timeout);
        let vcam = self.call_quiet("GetVirtualCamStatus", json!({}), timeout);
        if self.dead {
            return;
        }
        if record.is_none() && stream.is_none() && replay.is_none() && vcam.is_none() {
            self.status_timeouts = self.status_timeouts.saturating_add(1);
            if self.status_timeouts >= 3 {
                self.dead = true;
            }
            return;
        }
        self.status_timeouts = 0;
        let now = Instant::now();
        update(&self.state, &self.changed, |s| {
            if let Some(record) = &record {
                s.recording = record["outputActive"] == true;
                s.recording_paused = record["outputPaused"] == true;
                s.recording_ms = record["outputDuration"].as_u64().unwrap_or(0);
                s.recording_at = s.recording.then_some(now);
            }
            if let Some(stream) = &stream {
                s.streaming = stream["outputActive"] == true;
                s.streaming_ms = stream["outputDuration"].as_u64().unwrap_or(0);
                s.streaming_at = s.streaming.then_some(now);
                s.skipped_frames = stream["outputSkippedFrames"].as_u64().unwrap_or(0) as u32;
                s.total_frames = stream["outputTotalFrames"].as_u64().unwrap_or(0) as u32;
            }
            if let Some(replay) = &replay {
                s.replay = replay["outputActive"] == true;
                s.save.check(false, s.replay);
            }
            if let Some(vcam) = &vcam {
                s.virtual_cam = vcam["outputActive"] == true;
            }
        });
    }

    /// Changes one audio input's volume by `delta`, where 1 is the whole scale.
    fn adjust_volume(&mut self, input: &str, delta: f32) -> Result<(), String> {
        let current = lock(&self.state)
            .inputs
            .iter()
            .find(|i| i.name == input)
            .map(|i| i.volume)
            .ok_or_else(|| format!("error.obsRefused|no input named {input}"))?;
        let target = (current + delta).clamp(0.0, 1.0);
        let request = json!({ "inputName": input, "inputVolumeMul": target });
        self.call("SetInputVolume", request, Duration::from_millis(1200))?;
        let name = input.to_string();
        update(&self.state, &self.changed, |s| {
            if let Some(item) = s.inputs.iter_mut().find(|i| i.name == name) {
                item.volume = target;
            }
        });
        Ok(())
    }

    /// Steps to the next or previous scene, around the ends.
    fn step_scene(&mut self, direction: i32) -> Result<(), String> {
        let (scenes, scene) = {
            let state = lock(&self.state);
            (state.scenes.clone(), state.scene.clone())
        };
        if scenes.is_empty() {
            return Err("error.obsRefused|no scenes".into());
        }
        let index = scenes.iter().position(|s| *s == scene).unwrap_or(0) as i32;
        let next = scenes[(index + direction).rem_euclid(scenes.len() as i32) as usize].clone();
        self.call(
            "SetCurrentProgramScene",
            json!({ "sceneName": next }),
            Duration::from_millis(1200),
        )?;
        let name = next.clone();
        update(&self.state, &self.changed, |s| s.scene = name);
        self.refresh_items();
        Ok(())
    }

    /// Runs the action a press asked for and updates the snapshot at once.
    fn action(&mut self, command: Obs, name: &str) -> Result<(), String> {
        let timeout = Duration::from_millis(1500);
        match command {
            Obs::Scene => {
                self.call("SetCurrentProgramScene", json!({ "sceneName": name }), timeout)?;
                let scene = name.to_string();
                update(&self.state, &self.changed, |s| s.scene = scene.clone());
                self.refresh_items();
            }
            Obs::Record => {
                self.call("ToggleRecord", json!({}), timeout)?;
                self.refresh_status();
            }
            Obs::Stream => {
                self.call("ToggleStream", json!({}), timeout)?;
                self.refresh_status();
            }
            Obs::Mute => {
                let response =
                    self.call("ToggleInputMute", json!({ "inputName": name }), timeout)?;
                if let Some(muted) = response["inputMuted"].as_bool() {
                    let name = name.to_string();
                    update(&self.state, &self.changed, |s| {
                        if let Some(input) = s.inputs.iter_mut().find(|i| i.name == name) {
                            input.muted = muted;
                        }
                    });
                }
            }
            Obs::VirtualCamera => {
                self.call("ToggleVirtualCam", json!({}), timeout)?;
                self.refresh_status();
            }
            Obs::SaveReplay => {
                if matches!(lock(&self.state).save, Save::Pending(_)) {
                    return Err("error.obsPending".into());
                }
                update(&self.state, &self.changed, |s| s.save = Save::Pending(Instant::now()));
                if let Err(e) = self.call("SaveReplayBuffer", json!({}), timeout) {
                    update(&self.state, &self.changed, |s| s.save = Save::Failed);
                    return Err(e);
                }
            }
            Obs::Replay => {
                let status = self.call("GetReplayBufferStatus", json!({}), timeout)?;
                let kind = if status["outputActive"] == true {
                    "StopReplayBuffer"
                } else {
                    "StartReplayBuffer"
                };
                self.call(kind, json!({}), timeout)?;
                self.refresh_status();
            }
            Obs::Level => {}
            Obs::PauseRecording => {
                self.call("ToggleRecordPause", json!({}), timeout)?;
                self.refresh_status();
            }
            Obs::StudioTransition => {
                self.call("TriggerStudioModeTransition", json!({}), timeout)?;
            }
            Obs::Source => {
                let scene = self.call("GetCurrentProgramScene", json!({}), timeout)?;
                let scene = scene["currentProgramSceneName"].clone();
                let item = json!({ "sceneName": scene, "sourceName": name });
                let id = self.call("GetSceneItemId", item, timeout)?["sceneItemId"].clone();
                let item = json!({ "sceneName": scene, "sceneItemId": id });
                let shown =
                    self.call("GetSceneItemEnabled", item, timeout)?["sceneItemEnabled"] == true;
                let change =
                    json!({ "sceneName": scene, "sceneItemId": id, "sceneItemEnabled": !shown });
                self.call("SetSceneItemEnabled", change, timeout)?;
                let source = name.to_string();
                let now_shown = !shown;
                update(&self.state, &self.changed, |s| {
                    s.scene_items.insert(source.clone(), now_shown);
                });
            }
        }
        Ok(())
    }

    fn event(&mut self, kind: &str, data: &Value) {
        match kind {
            "CurrentProgramSceneChanged" => {
                let scene = data["sceneName"].as_str().unwrap_or_default().to_string();
                update(&self.state, &self.changed, |s| s.scene = scene);
                self.dirty_items = true;
            }
            "SceneListChanged" => {
                let scenes = Self::scenes_from(data);
                update(&self.state, &self.changed, |s| s.scenes = scenes);
            }
            "InputMuteStateChanged" => {
                let name = data["inputName"].as_str().unwrap_or_default();
                let muted = data["inputMuted"] == true;
                update(&self.state, &self.changed, |s| {
                    if let Some(input) = s.inputs.iter_mut().find(|i| i.name == name) {
                        input.muted = muted;
                    }
                });
            }
            "InputVolumeChanged" => {
                let name = data["inputName"].as_str().unwrap_or_default();
                let volume = data["inputVolumeMul"].as_f64().unwrap_or(0.0) as f32;
                update(&self.state, &self.changed, |s| {
                    if let Some(input) = s.inputs.iter_mut().find(|i| i.name == name) {
                        input.volume = volume;
                    }
                });
            }
            "InputCreated" => self.dirty_inputs = true,
            "InputRemoved" => {
                let name = data["inputName"].as_str().unwrap_or_default().to_string();
                update(&self.state, &self.changed, |s| {
                    s.inputs.retain(|i| i.name != name);
                    s.levels.remove(&name);
                });
            }
            "InputNameChanged" => {
                self.dirty_items = true;
                let old = data["oldInputName"].as_str().unwrap_or_default();
                let new = data["inputName"].as_str().unwrap_or_default().to_string();
                update(&self.state, &self.changed, |s| {
                    if let Some(input) = s.inputs.iter_mut().find(|i| i.name == old) {
                        input.name = new.clone();
                    }
                    if let Some(level) = s.levels.remove(old) {
                        s.levels.insert(new.clone(), level);
                    }
                });
            }
            "RecordStateChanged" => {
                let active = data["outputActive"] == true;
                let paused = data["outputState"].as_str() == Some("OBS_WEBSOCKET_OUTPUT_PAUSED");
                let now = Instant::now();
                update(&self.state, &self.changed, |s| {
                    s.recording = active;
                    s.recording_paused = active && paused;
                    if active {
                        if s.recording_at.is_none() {
                            s.recording_at = Some(now);
                        }
                    } else {
                        s.recording_ms = 0;
                        s.recording_at = None;
                    }
                });
            }
            "StreamStateChanged" => {
                let active = data["outputActive"] == true;
                let now = Instant::now();
                update(&self.state, &self.changed, |s| {
                    s.streaming = active;
                    if active {
                        if s.streaming_at.is_none() {
                            s.streaming_at = Some(now);
                        }
                    } else {
                        s.streaming_ms = 0;
                        s.streaming_at = None;
                    }
                });
            }
            "ReplayBufferSaved" => {
                update(&self.state, &self.changed, |s| s.save.check(true, s.replay))
            }
            "ReplayBufferStateChanged" => {
                let active = data["outputActive"] == true;
                update(&self.state, &self.changed, |s| s.replay = active);
            }
            "VirtualcamStateChanged" => {
                let active = data["outputActive"] == true;
                update(&self.state, &self.changed, |s| s.virtual_cam = active);
            }
            "StudioModeStateChanged" => {
                let on = data["studioModeEnabled"] == true;
                update(&self.state, &self.changed, |s| s.studio_mode = on);
            }
            "SceneItemEnableStateChanged"
            | "SceneItemCreated"
            | "SceneItemRemoved"
            | "SceneItemListReindexed" => {
                let scene = data["sceneName"].as_str().unwrap_or_default();
                if lock(&self.state).scene == scene {
                    self.dirty_items = true;
                }
            }
            "InputVolumeMeters" if self.meters => {
                let mut peaks: Vec<(String, f32)> = Vec::new();
                for input in data["inputs"].as_array().into_iter().flatten() {
                    let Some(name) = input["inputName"].as_str() else { continue };
                    // [[magnitude, peak, inputPeak], ...] per channel; the loudest channel speaks.
                    let peak = input["inputLevelsMul"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|channel| channel.as_array()?.get(1)?.as_f64())
                        .fold(0.0f64, f64::max) as f32;
                    peaks.push((name.to_string(), peak));
                }
                update(&self.state, &self.changed, |s| s.levels = peaks.into_iter().collect());
            }
            _ => {}
        }
    }
}

fn blocking_receive(ws: &mut WebSocket<TcpStream>, op: u8) -> Result<Value, ()> {
    loop {
        match ws.read() {
            Ok(Message::Text(text)) => {
                let mut message: Value = serde_json::from_str(&text).map_err(|_| ())?;
                if message["op"] == op {
                    return Ok(message["d"].take());
                }
            }
            Ok(Message::Close(_)) | Err(_) => return Err(()),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// The one-shot client, used when no session runs.

struct Client(WebSocket<TcpStream>);

impl Client {
    fn connect(server: &ObsServer) -> Result<Self, ExecuteError> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, server.port));
        let stream =
            TcpStream::connect_timeout(&address, TIMEOUT).map_err(|_| "error.obsUnreachable")?;
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let url = format!("ws://{address}");
        let (socket, _) = tungstenite::client(url, stream).map_err(|_| "error.obsUnreachable")?;
        let mut client = Self(socket);

        let hello = client.receive(0)?;
        let mut identify = json!({ "rpcVersion": 1, "eventSubscriptions": 0 });
        let ask = &hello["authentication"];
        if let (Some(salt), Some(challenge)) = (ask["salt"].as_str(), ask["challenge"].as_str()) {
            identify["authentication"] = authentication(&server.password, salt, challenge).into();
        }
        client.send(1, identify)?;
        // OBS closes the connection when the password is wrong.
        client.receive(2).map_err(|_| "error.obsPassword")?;
        Ok(client)
    }

    fn send(&mut self, op: u8, data: Value) -> Result<(), ExecuteError> {
        let message = json!({ "op": op, "d": data }).to_string();
        Ok(self.0.send(Message::text(message))?)
    }

    /// The data of the next message with this operation code.
    fn receive(&mut self, op: u8) -> Result<Value, ExecuteError> {
        loop {
            if let Message::Text(text) = self.0.read()? {
                let mut message: Value = serde_json::from_str(&text)?;
                if message["op"] == op {
                    return Ok(message["d"].take());
                }
            }
        }
    }

    fn request(&mut self, kind: &str, data: Value) -> Result<Value, ExecuteError> {
        self.send(6, json!({ "requestType": kind, "requestId": kind, "requestData": data }))?;
        let mut response = self.receive(7)?;
        let status = &response["requestStatus"];
        if status["result"] != true {
            let reason = status["comment"].as_str().unwrap_or(kind);
            return Err(format!("error.obsRefused|{reason}").into());
        }
        Ok(response["responseData"].take())
    }
}

pub fn obs(server: &ObsServer, command: Obs, name: &str) -> Result<(), ExecuteError> {
    if let Some(answer) = crate::live::obs_request(command, name) {
        return answer.map_err(|e| e.into());
    }
    direct(server, command, name)
}

fn direct(server: &ObsServer, command: Obs, name: &str) -> Result<(), ExecuteError> {
    #[cfg(windows)]
    if server.mode != ObsMode::Websocket
        && let Ok(mut bridge) = native::Bridge::open()
    {
        return bridge.direct(command, name);
    }
    if server.mode == ObsMode::Native {
        return Err("error.obsUnreachable".into());
    }
    if command == Obs::SaveReplay {
        let state = Arc::default();
        let mut session = Session::open(server, &state, &Arc::default())?;
        session.action(command, name)?;
        loop {
            session.poll().map_err(|_| "error.obsUnreachable")?;
            match lock(&state).save {
                Save::Confirmed(_) => return Ok(()),
                Save::Pending(_) => thread::sleep(Duration::from_millis(10)),
                _ => return Err("error.obsTimeout".into()),
            }
        }
    }
    let mut client = Client::connect(server)?;
    match command {
        Obs::Scene => {
            client.request("SetCurrentProgramScene", json!({ "sceneName": name }))?;
        }
        Obs::Record => {
            client.request("ToggleRecord", json!({}))?;
        }
        Obs::Stream => {
            client.request("ToggleStream", json!({}))?;
        }
        Obs::Mute => {
            client.request("ToggleInputMute", json!({ "inputName": name }))?;
        }
        Obs::VirtualCamera => {
            client.request("ToggleVirtualCam", json!({}))?;
        }
        Obs::SaveReplay => unreachable!(),
        Obs::Replay => {
            let active =
                client.request("GetReplayBufferStatus", json!({}))?["outputActive"] == true;
            let kind = if active { "StopReplayBuffer" } else { "StartReplayBuffer" };
            client.request(kind, json!({}))?;
        }
        Obs::Level => {}
        Obs::PauseRecording => {
            client.request("ToggleRecordPause", json!({}))?;
        }
        Obs::StudioTransition => {
            client.request("TriggerStudioModeTransition", json!({}))?;
        }
        Obs::Source => toggle_source(&mut client, name)?,
    }
    Ok(())
}

/// Shows the source if it is hidden in the current scene, else hides it.
fn toggle_source(client: &mut Client, name: &str) -> Result<(), ExecuteError> {
    let scene = client.request("GetCurrentProgramScene", json!({}))?;
    let scene = scene["currentProgramSceneName"].clone();
    let item = json!({ "sceneName": scene, "sourceName": name });
    let id = client.request("GetSceneItemId", item)?["sceneItemId"].clone();
    let item = json!({ "sceneName": scene, "sceneItemId": id });
    let shown = client.request("GetSceneItemEnabled", item)?["sceneItemEnabled"] == true;
    let change = json!({ "sceneName": scene, "sceneItemId": id, "sceneItemEnabled": !shown });
    client.request("SetSceneItemEnabled", change)?;
    Ok(())
}

/// Scene and input names, for the editor's lists.
pub fn obs_lists(server: &ObsServer) -> Result<(Vec<String>, Vec<String>), ExecuteError> {
    let snapshot = crate::live().obs_snapshot().filter(|s| s.connected);
    #[cfg(windows)]
    let snapshot = snapshot.or_else(|| {
        if server.mode != ObsMode::Websocket {
            native::Bridge::open().ok().map(|b| b.state)
        } else {
            None
        }
    });
    if let Some(s) = snapshot {
        return Ok((s.scenes, s.inputs.into_iter().map(|i| i.name).collect()));
    }
    if server.mode == ObsMode::Native {
        return Err("error.obsUnreachable".into());
    }
    let mut client = Client::connect(server)?;
    let names = |list: &Value, key: &str| {
        let items = list.as_array().into_iter().flatten();
        items.filter_map(|item| item[key].as_str().map(String::from)).collect::<Vec<_>>()
    };
    let mut scenes = names(&client.request("GetSceneList", json!({}))?["scenes"], "sceneName");
    // OBS lists them from the bottom of its own list up.
    scenes.reverse();
    let inputs = names(&client.request("GetInputList", json!({}))?["inputs"], "inputName");
    Ok((scenes, inputs))
}

#[cfg(test)]
mod tests {
    use std::{net::TcpListener, thread};

    use super::*;

    const SALT: &str = "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=";
    const CHALLENGE: &str = "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY=";

    #[test]
    fn save_needs_a_fresh_event() {
        let (reply, rx) = sync_channel(1);
        let mut slot = Some(reply);
        let mut save = Save::Pending(Instant::now());
        save.check(false, true);
        finish_save(&mut slot, save);
        assert!(rx.try_recv().is_err());
        save = Save::Pending(Instant::now() - Duration::from_secs(9));
        save.check(false, true);
        save.check(true, true);
        assert_eq!(save, Save::Timeout);
        finish_save(&mut slot, save);
        assert!(rx.try_recv().unwrap().is_err());
    }

    #[test]
    fn old_servers_keep_websocket() {
        let s: ObsServer = serde_json::from_str(r#"{"port":1234,"password":"test"}"#).unwrap();
        assert_eq!(s.mode, ObsMode::Websocket);
        assert_eq!(ObsServer::default().mode, ObsMode::Auto);
    }

    #[test]
    fn signs_the_challenge() {
        // Computed independently from the protocol's description.
        assert_eq!(
            authentication("supersecretpassword", SALT, CHALLENGE),
            "1Ct943GAT+6YQUUX47Ia/ncufilbe6+oD6lY+5kaCu4="
        );
    }

    /// A stand-in for OBS that takes one connection and reports what it was asked.
    #[test]
    fn identifies_and_sends_a_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut socket = Client(tungstenite::accept(listener.accept().unwrap().0).unwrap());
            let ask = json!({ "salt": SALT, "challenge": CHALLENGE });
            socket.send(0, json!({ "rpcVersion": 1, "authentication": ask })).unwrap();
            let identify = socket.receive(1).unwrap();
            socket.send(2, json!({ "negotiatedRpcVersion": 1 })).unwrap();
            let request = socket.receive(6).unwrap();
            let status = json!({ "result": false, "comment": "no such scene" });
            socket.send(7, json!({ "requestStatus": status })).unwrap();
            (identify, request)
        });
        let settings = ObsServer {
            mode: deckflux_core::ObsMode::Websocket,
            port,
            password: "supersecretpassword".into(),
        };
        let error = direct(&settings, Obs::Scene, "Game").unwrap_err();
        assert_eq!(error.to_string(), "error.obsRefused|no such scene");
        let (identify, request) = server.join().unwrap();
        assert_eq!(
            identify["authentication"],
            authentication("supersecretpassword", SALT, CHALLENGE)
        );
        assert_eq!(request["requestType"], "SetCurrentProgramScene");
        assert_eq!(request["requestData"]["sceneName"], "Game");
    }

    #[test]
    fn shows_the_state_of_each_command() {
        let mut state = ObsState {
            connected: true,
            scene: "Game".into(),
            inputs: vec![InputState {
                name: "Mic".into(),
                kind: "wasapi_input_capture".into(),
                muted: true,
                volume: 1.0,
            }],
            replay: true,
            ..ObsState::default()
        };
        assert_eq!(live_state(&state, Obs::Mute, "Mic", false).on, Some(true));
        assert_eq!(live_state(&state, Obs::Scene, "Game", false).on, Some(true));
        assert_eq!(live_state(&state, Obs::Scene, "Chat", false).on, Some(false));
        assert_eq!(live_state(&state, Obs::Replay, "", false).on, Some(true));
        state.levels.insert("Mic".into(), 0.05);
        let level = live_state(&state, Obs::Level, "Mic", false);
        assert!(level.bar.is_some_and(|b| b > 50 && b < 100), "{level:?}");
        assert_eq!(level.speaking, Some(true));
        assert_eq!(live_state(&state, Obs::Mute, "Mic", true).speaking, Some(true));
        state.connected = false;
        let offline = live_state(&state, Obs::Record, "", false);
        assert_eq!(offline.online, Some(false));
        assert_eq!(offline.note, Some("tile.obsConnecting"));
        state.error = Some("error.obsPassword");
        assert_eq!(live_state(&state, Obs::Record, "", false).note, Some("tile.obsPassword"));
    }

    /// A stand-in server that speaks enough of obs-websocket to follow one key.
    fn stand_in(listener: TcpListener) {
        let (stream, _) = listener.accept().unwrap();
        let mut ws = tungstenite::accept(stream).unwrap();
        ws.send(Message::text(json!({ "op": 0, "d": { "rpcVersion": 1 } }).to_string())).unwrap();
        let identify = ws.read().unwrap();
        let Message::Text(text) = identify else { panic!("no identify") };
        let identify: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(identify["d"]["rpcVersion"], 1);
        ws.send(Message::text(json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } }).to_string()))
            .unwrap();
        let mut added = false;
        while let Ok(message) = ws.read() {
            let Message::Text(text) = message else { break };
            let message: Value = serde_json::from_str(&text).unwrap();
            if message["op"] != 6 {
                continue;
            }
            let kind = message["d"]["requestType"].as_str().unwrap();
            let id = message["d"]["requestId"].clone();
            let data = match kind {
                "GetSceneList" => json!({
                    "currentProgramSceneName": "Game",
                    "scenes": [
                        { "sceneName": "Game", "sceneIndex": 1 },
                        { "sceneName": "Intro", "sceneIndex": 0 }
                    ]
                }),
                "GetInputList" => json!({
                    "inputs": [{ "inputName": "Mic", "inputKind": "wasapi_input_capture" }]
                }),
                "GetInputMute" => json!({ "inputMuted": false }),
                "GetInputVolume" => json!({ "inputVolumeMul": 0.8, "inputVolumeDb": -1.9 }),
                "GetRecordStatus" => {
                    json!({ "outputActive": false, "outputPaused": false, "outputDuration": 0 })
                }
                "GetStreamStatus" => json!({ "outputActive": false, "outputDuration": 0 }),
                "GetReplayBufferStatus" => json!({ "outputActive": true }),
                "GetVirtualCamStatus" => json!({ "outputActive": false }),
                "GetStudioModeEnabled" => json!({ "studioModeEnabled": false }),
                "GetSceneItemList" if added => {
                    json!({"sceneItems":[{"sourceName":"Overlay","sceneItemEnabled":true}]})
                }
                "GetSceneItemList" => json!({ "sceneItems": [] }),
                "SaveReplayBuffer" => {
                    added = true;
                    ws.send(Message::text(json!({"op":5,"d":{"eventType":"SceneItemCreated","eventData":{"sceneName":"Game"}}}).to_string())).unwrap();
                    ws.send(Message::text(
                        json!({"op":5,"d":{"eventType":"ReplayBufferSaved","eventData":{}}})
                            .to_string(),
                    ))
                    .unwrap();
                    json!({})
                }
                "ToggleInputMute" => {
                    let mut frame = json!({ "op": 5, "d": {
                        "eventType": "InputMuteStateChanged",
                        "eventData": { "inputName": "Mic", "inputMuted": true }
                    } });
                    ws.send(Message::text(frame.to_string())).unwrap();
                    frame = json!({ "op": 5, "d": {
                        "eventType": "InputVolumeMeters",
                        "eventData": { "inputs": [{ "inputName": "Mic", "inputLevelsMul": [[0.2, 0.3, 0.2]] }] }
                    } });
                    ws.send(Message::text(frame.to_string())).unwrap();
                    json!({ "inputMuted": true })
                }
                _ => json!({}),
            };
            let response = json!({ "op": 7, "d": {
                "requestType": kind,
                "requestId": id,
                "requestStatus": { "result": true, "code": 100 },
                "responseData": data
            } });
            ws.send(Message::text(response.to_string())).unwrap();
        }
    }

    #[test]
    fn a_late_status_reply_does_not_kill_the_session() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            ws.send(Message::text(json!({"op":0,"d":{"rpcVersion":1}}).to_string())).unwrap();
            ws.read().unwrap();
            ws.send(Message::text(json!({"op":2,"d":{}}).to_string())).unwrap();
            for index in 0..2 {
                let request: Value =
                    serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
                if index == 0 {
                    thread::sleep(Duration::from_millis(100));
                }
                ws.send(Message::text(
                    json!({"op":7,"d":{
                        "requestId":request["d"]["requestId"],"requestStatus":{"result":true},
                        "responseData":{"index":index}
                    }})
                    .to_string(),
                ))
                .unwrap();
            }
        });
        let mut session = Session::open(
            &ObsServer { port, ..Default::default() },
            &Arc::default(),
            &Arc::default(),
        )
        .unwrap();
        assert!(
            session.call_quiet("GetRecordStatus", json!({}), Duration::from_millis(20)).is_none()
        );
        assert!(!session.dead);
        let next =
            session.call_quiet("GetStreamStatus", json!({}), Duration::from_secs(2)).unwrap();
        assert_eq!(next["index"], 1);
        server.join().unwrap();
        assert!(session.poll().is_err());
    }

    #[test]
    fn a_session_follows_events_and_forwards_presses() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let _server = thread::spawn(move || stand_in(listener));
        let state = Arc::new(Mutex::new(ObsState::default()));
        let changed = Arc::new(AtomicU64::new(0));
        let worker = ObsWorker::start(
            ObsServer { mode: deckflux_core::ObsMode::Websocket, port, password: String::new() },
            state.clone(),
            changed.clone(),
        );
        // Wait until the first snapshot arrived.
        let deadline = Instant::now() + Duration::from_secs(3);
        while !lock(&state).connected && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let snapshot = lock(&state).clone();
        assert!(snapshot.connected);
        assert_eq!(snapshot.scene, "Game");
        assert_eq!(snapshot.scenes, ["Game", "Intro"]);
        assert_eq!(snapshot.inputs[0].name, "Mic");
        assert!(!snapshot.inputs[0].muted);
        assert!(snapshot.replay);
        let before = changed.load(Ordering::Relaxed);
        worker.set_meters(true);
        request_on(&worker.sender(), Obs::Mute, "Mic").unwrap();
        // The mute action toggles and the speaker event updates the level.
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let s = lock(&state);
            if s.inputs[0].muted && s.levels.get("Mic").copied().unwrap_or(0.0) > 0.0 {
                break;
            }
            drop(s);
            thread::sleep(Duration::from_millis(10));
        }
        let s = lock(&state).clone();
        assert!(s.inputs[0].muted);
        assert_eq!(s.levels["Mic"], 0.3);
        assert!(changed.load(Ordering::Relaxed) > before);
        request_on(&worker.sender(), Obs::SaveReplay, "").unwrap();
        assert!(matches!(lock(&state).save, Save::Confirmed(_)));
        worker.set_meters(false);
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            let snapshot = lock(&state).clone();
            if snapshot.levels.is_empty() && snapshot.scene_items.contains_key("Overlay") {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(lock(&state).levels.is_empty());
        assert_eq!(lock(&state).scene_items.get("Overlay"), Some(&true));
        worker.stop();
        drop(worker);
    }
}
