//! Native Discord Desktop RPC over local IPC using OAuth2 PKCE (public client).
//!
//! Confirmed by live spike on 2027-01-01: `AUTHORIZE` accepts `code_challenge`
//! (`S256`), `/oauth2/token` accepts exchanges and refreshes without a client
//! secret (with Public Client enabled) and without `redirect_uri`, and the app
//! owner needs no App Testers entry.
//!
//! Privacy: member names, user IDs, channel names and avatars never hit disk,
//! logs, or config exports.

pub mod oauth;
mod transport;

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use deckflux_core::{DiscordCmd, DiscordSettings};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    dial::DialReading,
    live::{LiveState, Person, Picture, Tone},
};

pub use oauth::{OAuthError, TokenBundle, TokenStore};
use transport::{Connection, OP_CLOSE, OP_FRAME, OP_HANDSHAKE, make_pkce};

const SCOPES: [&str; 4] = ["identify", "rpc", "rpc.voice.read", "rpc.voice.write"];
const MAX_AGE: Duration = Duration::from_millis(800);
const COALESCE_INTERVAL: Duration = Duration::from_millis(50);
const TARGET_LOCK_DURATION: Duration = Duration::from_secs(3);
const MUTE_VERIFY_DELAY: Duration = Duration::from_millis(400);
const MAX_AVATAR_CACHE: usize = 64;
const AVATAR_RETRY_DELAY: Duration = Duration::from_secs(60);
const MAX_MUTE_RETRIES: u8 = 3;

/// Validates a Discord application Client ID (snowflake: digits only).
pub fn is_valid_client_id(id: &str) -> bool {
    let id = id.trim();
    (17..=22).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// Distinct connection states exposed to keys and the Settings wizard (P05).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscordStatus {
    #[default]
    NotConfigured,
    NeedsAuth,
    Authorizing,
    Offline,
    Connecting,
    Ready,
    /// Authorized with tokens stored, idle because no Discord key/dial is visible.
    Standby,
    Error,
}

/// RAM-only voice channel participant. Debug output redacts personal fields.
#[derive(Clone, PartialEq)]
pub struct DiscordMember {
    pub user_id: String,
    pub name: String,
    /// Local volume in percent (0..=200).
    pub volume: u8,
    /// Local mute state set by this user (`SET_USER_VOICE_SETTINGS`).
    pub muted: bool,
    pub self_muted: bool,
    pub server_muted: bool,
    pub suppressed: bool,
    /// Hears nothing: deafened by themselves or by the server.
    pub deaf: bool,
    pub speaking: bool,
    pub is_self: bool,
    pub avatar_hash: Option<String>,
    pub avatar: Option<Arc<Picture>>,
}

impl fmt::Debug for DiscordMember {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiscordMember")
            .field("volume", &self.volume)
            .field("muted", &self.muted)
            .field("self_muted", &self.self_muted)
            .field("server_muted", &self.server_muted)
            .field("speaking", &self.speaking)
            .field("is_self", &self.is_self)
            .finish()
    }
}

impl DiscordMember {
    fn silenced(&self) -> bool {
        self.muted || self.self_muted || self.server_muted || self.suppressed
    }

    pub fn display_name(&self, index: usize, hide_names: bool) -> String {
        if hide_names || self.name.trim().is_empty() {
            format!("#{}", index + 1)
        } else {
            self.name.clone()
        }
    }
}

/// Sanitized snapshot safe to clone for the deck loop and Settings UI.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiscordState {
    pub status: DiscordStatus,
    /// Interface text key describing the current failure, if any.
    pub error: Option<&'static str>,
    pub pipe_index: Option<u8>,
    /// Whether the user is currently in any voice channel (channel name is never stored).
    pub in_channel: bool,
    /// Discord voice connection state string (e.g. `VOICE_CONNECTED`).
    pub connection_state: Option<String>,
    pub ping_ms: Option<u32>,
    /// Confirmed self mute state from Discord. Never set optimistically (P04).
    pub mute: Option<bool>,
    /// Confirmed self deafen state from Discord. Never set optimistically (P04).
    pub deaf: Option<bool>,
    /// Confirmed input volume (0.0..=100.0).
    pub input_volume: Option<f32>,
    /// Confirmed output volume (0.0..=200.0).
    pub output_volume: Option<f32>,
    /// Whether the local user is speaking right now. Cleared on mute/leave/disconnect (P08).
    pub speaking: bool,
    /// Other members (or all members, self last) when member subscription is active.
    pub members: Vec<DiscordMember>,
    /// Voice channel member count (even when member details are disabled).
    pub member_count: usize,
    /// Whether the app has a token pair stored (checked at worker start / auth changes).
    pub authorized: bool,
    /// Last user_id currently locked for dial adjustments (never logged).
    pub locked_user_id: Option<String>,
}

impl DiscordState {
    fn clear_channel(&mut self) {
        self.in_channel = false;
        self.connection_state = None;
        self.ping_ms = None;
        self.speaking = false;
        self.members.clear();
        self.member_count = 0;
        self.locked_user_id = None;
    }

    fn clear_speaking(&mut self) {
        self.speaking = false;
        for m in &mut self.members {
            m.speaking = false;
        }
    }

    fn member_by_slot(&self, slot: usize) -> Option<(usize, &DiscordMember)> {
        self.members.get(slot).map(|m| (slot, m))
    }

    fn set_self_mute(&mut self, muted: bool) {
        self.mute = Some(muted);
        if muted {
            self.speaking = false;
        }
        for m in &mut self.members {
            if m.is_self {
                m.self_muted = muted;
                if muted {
                    m.speaking = false;
                }
            }
        }
    }
}

/// Sanitized status sent to the Settings UI (zero tokens, IDs, names or channels).
#[derive(Clone, Debug, Serialize)]
pub struct DiscordStatusView {
    pub status: DiscordStatus,
    pub error: Option<&'static str>,
    pub authorized: bool,
    pub in_channel: bool,
    pub member_count: usize,
    pub ping_ms: Option<u32>,
    pub pipe_index: Option<u8>,
}

impl From<&DiscordState> for DiscordStatusView {
    fn from(s: &DiscordState) -> Self {
        Self {
            status: s.status,
            error: s.error,
            authorized: s.authorized,
            in_channel: s.in_channel,
            member_count: s.members.len().max(s.member_count),
            ping_ms: s.ping_ms,
            pipe_index: s.pipe_index,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn rpc_error(msg: &Value) -> Option<(i64, String)> {
    if msg.get("evt").and_then(Value::as_str) == Some("ERROR") {
        let code = msg.pointer("/data/code").and_then(Value::as_i64).unwrap_or(0);
        let text = msg.pointer("/data/message").and_then(Value::as_str).unwrap_or("").to_string();
        Some((code, text))
    } else {
        None
    }
}

fn map_rpc_error(code: i64) -> &'static str {
    match code {
        4000 => "error.discordInvalidClient",
        4006 => "error.discordScopes",
        4009 => "error.discordNeedsAuth",
        5000 => "error.discordDenied",
        5011 => "error.discordRateLimited",
        _ => "error.discordRpc",
    }
}

/// What a Discord action shows on a key. Distinguishes NotConfigured, NeedsAuth,
/// Offline, NoData, Error and Ready states (P05).
pub fn live_state(
    state: &DiscordState,
    command: DiscordCmd,
    speak: bool,
    hide_names: bool,
) -> LiveState {
    match state.status {
        DiscordStatus::NotConfigured => {
            return LiveState {
                note: Some("tile.discordSetup"),
                online: Some(false),
                ..LiveState::default()
            };
        }
        DiscordStatus::NeedsAuth => {
            return LiveState {
                note: Some("tile.discordAuth"),
                tone: Some(Tone::Warn),
                online: Some(false),
                ..LiveState::default()
            };
        }
        DiscordStatus::Authorizing => {
            return LiveState {
                note: Some("tile.discordApprove"),
                tone: Some(Tone::Warn),
                online: Some(false),
                ..LiveState::default()
            };
        }
        DiscordStatus::Offline => {
            return LiveState {
                note: Some("tile.discordOff"),
                tone: Some(Tone::Alarm),
                online: Some(false),
                ..LiveState::default()
            };
        }
        DiscordStatus::Connecting => {
            return LiveState {
                note: Some("tile.discordConnecting"),
                online: Some(false),
                ..LiveState::default()
            };
        }
        DiscordStatus::Error => {
            return LiveState {
                note: Some(state.error.unwrap_or("tile.discordOff")),
                tone: Some(Tone::Alarm),
                online: Some(false),
                ..LiveState::default()
            };
        }
        DiscordStatus::Ready | DiscordStatus::Standby => {}
    }

    let mut live = LiveState { online: Some(true), ..LiveState::default() };
    match command {
        DiscordCmd::Mute => match state.mute {
            Some(muted) => {
                // Deafened includes muted, and the key says so as Discord does.
                live.deaf = state.deaf == Some(true);
                live.on = Some(muted || live.deaf);
                if speak {
                    live.speaking =
                        Some(state.speaking && !muted && !live.deaf && state.in_channel);
                }
            }
            None => live.note = Some("tile.discordNoData"),
        },
        DiscordCmd::Deafen => match state.deaf {
            Some(deaf) => live.on = Some(deaf),
            None => live.note = Some("tile.discordNoData"),
        },
        DiscordCmd::Status => {
            if state.in_channel {
                live.on = Some(true);
                live.text = Some(match state.ping_ms {
                    Some(ms) => format!("{ms} ms"),
                    None => state.members.len().max(state.member_count).to_string(),
                });
            } else {
                live.on = Some(false);
                live.note = Some("tile.discordIdle");
            }
        }
        DiscordCmd::Member => {
            if !state.in_channel {
                live.note = Some("tile.discordIdle");
            } else if state.members.is_empty() {
                // Discord always lists at least the user, unless the list is switched off here.
                live.note = Some("tile.discordEmpty");
            } else {
                let people = state.members.iter().enumerate().map(|(i, m)| Person {
                    name: m.display_name(i, hide_names),
                    picture: (!hide_names).then(|| m.avatar.clone()).flatten(),
                    speaking: m.speaking && !m.silenced(),
                    muted: m.silenced(),
                    deaf: m.deaf || (m.is_self && state.deaf == Some(true)),
                });
                live.people = Some(Arc::new(people.collect()));
            }
        }
    }
    live
}

/// What a Discord dial shows on its strip zone.
pub fn dial_view(state: &DiscordState, kind: DiscordDialView, hide_names: bool) -> DialReading {
    if state.status != DiscordStatus::Ready {
        return DialReading { value: "-".into(), ..DialReading::default() };
    }
    match kind {
        DiscordDialView::Mic => match state.input_volume {
            Some(v) => {
                let pct = v.round().clamp(0.0, 100.0) as u8;
                DialReading {
                    value: format!("{pct}%"),
                    bar: Some(pct),
                    muted: state.mute.unwrap_or(false),
                    picture: None,
                }
            }
            None => DialReading { value: "-".into(), ..DialReading::default() },
        },
        DiscordDialView::Output => match state.output_volume {
            Some(v) => {
                let pct = v.round().clamp(0.0, 200.0) as u16;
                DialReading {
                    value: format!("{pct}%"),
                    bar: Some((pct / 2).min(100) as u8),
                    muted: state.deaf.unwrap_or(false),
                    picture: None,
                }
            }
            None => DialReading { value: "-".into(), ..DialReading::default() },
        },
        DiscordDialView::Member(slot) => {
            if !state.in_channel {
                return DialReading { value: "-".into(), ..DialReading::default() };
            }
            let Some((idx, member)) = state.member_by_slot(slot) else {
                return DialReading { value: "-".into(), ..DialReading::default() };
            };
            DialReading {
                value: format!("{} {}%", member.display_name(idx, hide_names), member.volume),
                bar: Some(member.volume.min(200) / 2),
                muted: member.muted,
                picture: (!hide_names).then(|| member.avatar.clone()).flatten(),
            }
        }
    }
}

pub enum DiscordDialView {
    Mic,
    Output,
    Member(usize),
}

// ---------------------------------------------------------------------------
// Interactive OAuth2 PKCE authorize & disconnect (run off the UI thread).

/// Performs IPC HANDSHAKE + AUTHORIZE (PKCE S256) + token exchange without a
/// client secret, storing tokens in `store`. Returns sanitized status view.
pub fn authorize(
    client_id: &str,
    store: &dyn TokenStore,
    state: Option<&Arc<Mutex<DiscordState>>>,
    changed: Option<&Arc<AtomicU64>>,
) -> Result<(), &'static str> {
    let client_id = client_id.trim();
    if !is_valid_client_id(client_id) {
        return Err("error.discordInvalidClient");
    }
    let set_status = |status: DiscordStatus, error: Option<&'static str>| {
        if let (Some(st), Some(ch)) = (state, changed) {
            update(st, ch, |s| {
                s.status = status;
                s.error = error;
                if status != DiscordStatus::Ready {
                    s.clear_channel();
                }
            });
        }
    };

    set_status(DiscordStatus::Authorizing, None);
    let mut conn = match Connection::open() {
        Ok(c) => c,
        Err(e) => {
            set_status(DiscordStatus::Offline, Some(e));
            return Err(e);
        }
    };
    if let Err(e) = conn.send(OP_HANDSHAKE, &json!({ "v": 1, "client_id": client_id })) {
        set_status(DiscordStatus::Offline, Some(e));
        return Err(e);
    }
    let ready = match conn.recv(Duration::from_secs(5)) {
        Ok(Some((OP_CLOSE, msg))) => {
            let code = msg.get("code").and_then(Value::as_i64).unwrap_or(0);
            let err = map_rpc_error(code);
            set_status(DiscordStatus::Error, Some(err));
            return Err(err);
        }
        Ok(Some((OP_FRAME, msg))) if msg.get("evt").and_then(Value::as_str) == Some("READY") => msg,
        _ => {
            set_status(DiscordStatus::Offline, Some("error.discordOffline"));
            return Err("error.discordOffline");
        }
    };
    if ready.pointer("/data/user/id").and_then(Value::as_str).is_none() {
        set_status(DiscordStatus::Error, Some("error.discordProtocol"));
        return Err("error.discordProtocol");
    }

    let (verifier, challenge) = make_pkce()?;
    let nonce = "auth-1";
    let auth_req = json!({
        "cmd": "AUTHORIZE",
        "args": {
            "client_id": client_id,
            "scopes": SCOPES,
            "code_challenge": challenge,
            "code_challenge_method": "S256"
        },
        "nonce": nonce
    });
    if let Err(e) = conn.send(OP_FRAME, &auth_req) {
        set_status(DiscordStatus::Offline, Some(e));
        return Err(e);
    }

    let deadline = Instant::now() + Duration::from_secs(120);
    let auth_resp = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            set_status(DiscordStatus::Error, Some("error.discordDenied"));
            return Err("error.discordDenied");
        }
        match conn.recv(left) {
            Ok(Some((OP_CLOSE, msg))) => {
                let code = msg.get("code").and_then(Value::as_i64).unwrap_or(0);
                let err = map_rpc_error(code);
                set_status(DiscordStatus::Error, Some(err));
                return Err(err);
            }
            Ok(Some((OP_FRAME, msg)))
                if msg.get("nonce").and_then(Value::as_str) == Some(nonce) =>
            {
                break msg;
            }
            Ok(Some(_)) => continue,
            Ok(None) => {
                set_status(DiscordStatus::Error, Some("error.discordDenied"));
                return Err("error.discordDenied");
            }
            Err(e) => {
                set_status(DiscordStatus::Offline, Some(e));
                return Err(e);
            }
        }
    };

    if let Some((code, _)) = rpc_error(&auth_resp) {
        let err = map_rpc_error(code);
        set_status(DiscordStatus::Error, Some(err));
        return Err(err);
    }
    let Some(code) = auth_resp.pointer("/data/code").and_then(Value::as_str) else {
        set_status(DiscordStatus::Error, Some("error.discordDenied"));
        return Err("error.discordDenied");
    };

    let bundle = match oauth::exchange_code(client_id, code, &verifier) {
        Ok(b) => b,
        Err(e) => {
            let key = e.key();
            set_status(DiscordStatus::Error, Some(key));
            return Err(key);
        }
    };
    if !oauth::has_scopes(&bundle.scope, &SCOPES) {
        set_status(DiscordStatus::Error, Some("error.discordScopes"));
        return Err("error.discordScopes");
    }
    if !store.write(&bundle) {
        set_status(DiscordStatus::Error, Some("error.discordVault"));
        return Err("error.discordVault");
    }
    if let (Some(st), Some(ch)) = (state, changed) {
        update(st, ch, |s| {
            s.authorized = true;
            s.status = DiscordStatus::Connecting;
            s.error = None;
        });
    }
    Ok(())
}

/// Revokes stored tokens on Discord (best-effort) and deletes them from the OS store.
pub fn disconnect(
    client_id: &str,
    store: &dyn TokenStore,
    state: Option<&Arc<Mutex<DiscordState>>>,
    changed: Option<&Arc<AtomicU64>>,
) {
    if let Some(tokens) = store.read()
        && is_valid_client_id(client_id)
    {
        let token = tokens.refresh_token.as_deref().unwrap_or(&tokens.access_token);
        let _ = oauth::revoke(client_id.trim(), token);
    }
    store.delete();
    if let (Some(st), Some(ch)) = (state, changed) {
        update(st, ch, |s| {
            *s = DiscordState {
                status: if is_valid_client_id(client_id) {
                    DiscordStatus::NeedsAuth
                } else {
                    DiscordStatus::NotConfigured
                },
                authorized: false,
                ..DiscordState::default()
            };
        });
    }
}

// ---------------------------------------------------------------------------
// Background worker following the OBS worker pattern.

pub type Queued = (Instant, Request);

pub enum Request {
    Action { command: DiscordCmd, slot: usize, reply: SyncSender<Result<(), String>> },
    AdjustMic { delta: f32, reply: SyncSender<Result<(), String>> },
    AdjustOutput { delta: f32, reply: SyncSender<Result<(), String>> },
    AdjustMember { slot: usize, delta: f32, reply: SyncSender<Result<(), String>> },
    ReloadAuth(SyncSender<()>),
    Disconnect(SyncSender<()>),
}

#[derive(Default)]
struct WantFlags {
    speaking: AtomicBool,
    members: AtomicBool,
    avatars: AtomicBool,
}

pub struct DiscordWorker {
    stop: Arc<AtomicBool>,
    want: Arc<WantFlags>,
    tx: SyncSender<Queued>,
}

impl DiscordWorker {
    pub fn start(
        settings: DiscordSettings,
        store: Arc<dyn TokenStore>,
        state: Arc<Mutex<DiscordState>>,
        changed: Arc<AtomicU64>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let want = Arc::new(WantFlags::default());
        let (tx, rx) = sync_channel(32);
        let (t_stop, t_want) = (stop.clone(), want.clone());
        let _ = thread::Builder::new()
            .name("deckflux-discord".into())
            .spawn(move || worker(settings, store, t_stop, t_want, state, changed, rx));
        Self { stop, want, tx }
    }

    pub fn set_wants(&self, speaking: bool, members: bool, avatars: bool) {
        self.want.speaking.store(speaking, Ordering::Relaxed);
        self.want.members.store(members, Ordering::Relaxed);
        self.want.avatars.store(avatars, Ordering::Relaxed);
    }

    pub fn sender(&self) -> SyncSender<Queued> {
        self.tx.clone()
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn action_on(tx: &SyncSender<Queued>, command: DiscordCmd, slot: usize) -> Result<(), String> {
    let (reply, rx) = sync_channel(1);
    tx.try_send((Instant::now(), Request::Action { command, slot, reply }))
        .map_err(|_| "error.discordOffline".to_string())?;
    rx.recv_timeout(Duration::from_millis(1800)).map_err(|_| "error.discordOffline".to_string())?
}

pub fn adjust_mic_on(tx: &SyncSender<Queued>, delta: f32) -> Result<(), String> {
    let (reply, rx) = sync_channel(1);
    tx.try_send((Instant::now(), Request::AdjustMic { delta, reply }))
        .map_err(|_| "error.discordOffline".to_string())?;
    rx.recv_timeout(Duration::from_millis(1000)).map_err(|_| "error.discordOffline".to_string())?
}

pub fn adjust_output_on(tx: &SyncSender<Queued>, delta: f32) -> Result<(), String> {
    let (reply, rx) = sync_channel(1);
    tx.try_send((Instant::now(), Request::AdjustOutput { delta, reply }))
        .map_err(|_| "error.discordOffline".to_string())?;
    rx.recv_timeout(Duration::from_millis(1000)).map_err(|_| "error.discordOffline".to_string())?
}

pub fn adjust_member_on(tx: &SyncSender<Queued>, slot: usize, delta: f32) -> Result<(), String> {
    let (reply, rx) = sync_channel(1);
    tx.try_send((Instant::now(), Request::AdjustMember { slot, delta, reply }))
        .map_err(|_| "error.discordOffline".to_string())?;
    rx.recv_timeout(Duration::from_millis(1000)).map_err(|_| "error.discordOffline".to_string())?
}

fn update(
    state: &Arc<Mutex<DiscordState>>,
    changed: &Arc<AtomicU64>,
    change: impl FnOnce(&mut DiscordState),
) {
    let mut guard = lock(state);
    let before = guard.clone();
    change(&mut guard);
    if *guard != before {
        changed.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct PendingUser {
    target_mute: Option<bool>,
    target_volume: Option<u8>,
    last_sent: Option<Instant>,
    mute_verify_at: Option<Instant>,
    mute_retries: u8,
}

#[derive(Default)]
struct VolumeTarget {
    pending: Option<f32>,
    sent: Option<(f32, Instant)>,
}

impl VolumeTarget {
    fn base(&self, reported: Option<f32>, now: Instant) -> Option<f32> {
        // A second batch can start before Discord echoes the first one.
        self.pending
            .or_else(|| {
                self.sent
                    .filter(|(_, at)| now.duration_since(*at) < MAX_AGE)
                    .map(|(value, _)| value)
            })
            .or(reported)
    }

    fn take(&mut self, now: Instant) -> Option<f32> {
        let value = self.pending.take()?;
        self.sent = Some((value, now));
        Some(value)
    }
}

#[derive(Default)]
struct PendingSelf {
    input_volume: VolumeTarget,
    output_volume: VolumeTarget,
    last_sent: Option<Instant>,
}

struct TargetLock {
    user_id: String,
    until: Instant,
}

type AvatarResult = ((String, String), Option<Arc<Picture>>);

struct Session {
    conn: Connection,
    own_id: String,
    cdn_host: String,
    next_nonce: u64,
    channel_id: Option<String>,
    sub_channel: Option<String>,
    sub_members: bool,
    sub_speaking: bool,
    pending_users: HashMap<String, PendingUser>,
    pending_self: PendingSelf,
    target_lock: Option<TargetLock>,
    avatars: HashMap<(String, String), Arc<Picture>>,
    failed_avatars: HashMap<(String, String), Instant>,
    inflight_avatars: HashSet<(String, String)>,
    avatar_tx: SyncSender<AvatarResult>,
    avatar_rx: Receiver<AvatarResult>,
    /// Tracks nonces of `SET_VOICE_SETTINGS` / `GET_*` replies so we handle events inline.
    pending_replies: HashMap<String, ReplyKind>,
}

enum ReplyKind {
    VoiceSettings(Option<SyncSender<Result<(), String>>>),
    SelectedChannel,
    UserMuteCheck(String, bool),
    Ignore,
}

impl Session {
    fn next_nonce(&mut self) -> String {
        let n = self.next_nonce;
        self.next_nonce += 1;
        format!("df-{n}")
    }

    fn send_cmd(&mut self, cmd: &str, args: Value, kind: ReplyKind) -> Result<(), &'static str> {
        let nonce = self.next_nonce();
        self.conn.send(OP_FRAME, &json!({ "cmd": cmd, "args": args, "nonce": nonce }))?;
        if !matches!(kind, ReplyKind::Ignore) {
            self.pending_replies.insert(nonce, kind);
        }
        Ok(())
    }

    fn set_sub(&mut self, cmd: &str, evt: &str, args: Option<Value>) -> Result<(), &'static str> {
        let nonce = self.next_nonce();
        let mut msg = json!({ "cmd": cmd, "evt": evt, "nonce": nonce });
        if let Some(a) = args {
            msg["args"] = a;
        }
        self.conn.send(OP_FRAME, &msg)
    }

    fn sync_subscriptions(
        &mut self,
        want_speaking: bool,
        want_members: bool,
    ) -> Result<(), &'static str> {
        let target_ch = self.channel_id.clone();
        // If channel changed or neither speaking nor members are needed, unsubscribe old channel.
        if self.sub_channel.is_some()
            && (self.sub_channel != target_ch || (!want_speaking && !want_members))
            && let Some(old) = self.sub_channel.take()
        {
            let args = json!({ "channel_id": old });
            if self.sub_members {
                for evt in ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE"] {
                    let _ = self.set_sub("UNSUBSCRIBE", evt, Some(args.clone()));
                }
                self.sub_members = false;
            }
            if self.sub_speaking {
                for evt in ["SPEAKING_START", "SPEAKING_STOP"] {
                    let _ = self.set_sub("UNSUBSCRIBE", evt, Some(args.clone()));
                }
                self.sub_speaking = false;
            }
        }
        let Some(cid) = target_ch else { return Ok(()) };
        let args = json!({ "channel_id": cid });
        if want_members && !self.sub_members {
            for evt in ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE"] {
                self.set_sub("SUBSCRIBE", evt, Some(args.clone()))?;
            }
            self.sub_members = true;
            self.sub_channel = Some(cid.clone());
        } else if !want_members && self.sub_members {
            for evt in ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE"] {
                let _ = self.set_sub("UNSUBSCRIBE", evt, Some(args.clone()));
            }
            self.sub_members = false;
        }
        if want_speaking && !self.sub_speaking {
            for evt in ["SPEAKING_START", "SPEAKING_STOP"] {
                self.set_sub("SUBSCRIBE", evt, Some(args.clone()))?;
            }
            self.sub_speaking = true;
            self.sub_channel = Some(cid);
        } else if !want_speaking && self.sub_speaking {
            for evt in ["SPEAKING_START", "SPEAKING_STOP"] {
                let _ = self.set_sub("UNSUBSCRIBE", evt, Some(args.clone()));
            }
            self.sub_speaking = false;
        }
        if !self.sub_members && !self.sub_speaking {
            self.sub_channel = None;
        }
        Ok(())
    }

    fn resolve_target(&mut self, state: &DiscordState, slot: usize) -> Option<String> {
        let now = Instant::now();
        if let Some(lock) = &self.target_lock
            && lock.until > now
            && state.members.iter().any(|m| m.user_id == lock.user_id)
        {
            return Some(lock.user_id.clone());
        }
        let member = state.members.get(slot)?;
        self.target_lock =
            Some(TargetLock { user_id: member.user_id.clone(), until: now + TARGET_LOCK_DURATION });
        Some(member.user_id.clone())
    }

    fn queue_avatars(&mut self, want_avatars: bool, state: &mut DiscordState) {
        if !want_avatars {
            return;
        }
        let current: HashSet<(String, String)> = state
            .members
            .iter()
            .filter_map(|m| Some((m.user_id.clone(), m.avatar_hash.clone()?)))
            .collect();
        self.failed_avatars.retain(|key, _| current.contains(key));
        let now = Instant::now();
        for m in &mut state.members {
            let Some(hash) = m.avatar_hash.clone() else { continue };
            let key = (m.user_id.clone(), hash.clone());
            if let Some(pic) = self.avatars.get(&key) {
                m.avatar = Some(pic.clone());
                continue;
            }
            if self.failed_avatars.get(&key).is_some_and(|until| now < *until) {
                continue;
            }
            if self.inflight_avatars.len() >= 2 || !self.inflight_avatars.insert(key.clone()) {
                continue;
            }
            let host = self.cdn_host.clone();
            let uid = m.user_id.clone();
            let tx = self.avatar_tx.clone();
            thread::spawn(move || {
                let pic = oauth::download_avatar(&host, &uid, &hash);
                let _ = tx.send(((uid, hash), pic));
            });
        }
    }

    fn flush_pending(&mut self, state: &Arc<Mutex<DiscordState>>) -> Result<(), &'static str> {
        let now = Instant::now();
        // Flush coalesced self input/output volume changes.
        if (self.pending_self.input_volume.pending.is_some()
            || self.pending_self.output_volume.pending.is_some())
            && self
                .pending_self
                .last_sent
                .is_none_or(|t| now.duration_since(t) >= COALESCE_INTERVAL)
        {
            let mut args = json!({});
            if let Some(v) = self.pending_self.input_volume.take(now) {
                args["input"] = json!({ "volume": v.clamp(0.0, 100.0) });
            }
            if let Some(v) = self.pending_self.output_volume.take(now) {
                args["output"] = json!({ "volume": v.clamp(0.0, 200.0) });
            }
            self.pending_self.last_sent = Some(now);
            self.send_cmd("SET_VOICE_SETTINGS", args, ReplyKind::VoiceSettings(None))?;
        }

        // Flush per-user voice settings: ALWAYS send `mute` in its own frame BEFORE `volume`,
        // verify mute after 400 ms, and never target own user_id (4010).
        let keys: Vec<String> = self.pending_users.keys().cloned().collect();
        for uid in keys {
            if uid == self.own_id {
                self.pending_users.remove(&uid);
                continue;
            }
            let mut send_mute = None;
            let mut send_vol = None;
            let mut verify_mute = None;
            let mut remove = false;
            if let Some(p) = self.pending_users.get_mut(&uid) {
                let ready_to_send =
                    p.last_sent.is_none_or(|t| now.duration_since(t) >= COALESCE_INTERVAL);
                if let Some(m) = p.target_mute {
                    if p.mute_verify_at.is_none() && ready_to_send {
                        send_mute = Some(m);
                        p.last_sent = Some(now);
                        p.mute_verify_at = Some(now + MUTE_VERIFY_DELAY);
                    } else if p.mute_verify_at.is_some_and(|at| now >= at) {
                        let actual = lock(state)
                            .members
                            .iter()
                            .find(|mem| mem.user_id == uid)
                            .map(|mem| mem.muted);
                        if actual == Some(m) || p.mute_retries >= MAX_MUTE_RETRIES {
                            p.target_mute = None;
                            p.mute_verify_at = None;
                            p.mute_retries = 0;
                        } else {
                            p.mute_retries += 1;
                            verify_mute = Some(m);
                            p.last_sent = Some(now);
                            p.mute_verify_at = Some(now + MUTE_VERIFY_DELAY);
                        }
                    }
                } else if let Some(v) = p.target_volume
                    && ready_to_send
                {
                    send_vol = Some(v);
                    p.target_volume = None;
                    p.last_sent = Some(now);
                }
                if p.target_mute.is_none() && p.target_volume.is_none() {
                    remove = true;
                }
            }
            if let Some(m) = send_mute.or(verify_mute) {
                self.send_cmd(
                    "SET_USER_VOICE_SETTINGS",
                    json!({ "user_id": uid, "mute": m }),
                    ReplyKind::UserMuteCheck(uid.clone(), m),
                )?;
            } else if let Some(v) = send_vol {
                self.send_cmd(
                    "SET_USER_VOICE_SETTINGS",
                    json!({ "user_id": uid, "volume": v.clamp(0, 200) }),
                    ReplyKind::Ignore,
                )?;
            }
            if remove {
                self.pending_users.remove(&uid);
            }
        }
        Ok(())
    }

    fn apply_frame(
        &mut self,
        msg: &Value,
        state: &Arc<Mutex<DiscordState>>,
        changed: &Arc<AtomicU64>,
        want_members: bool,
        want_avatars: bool,
    ) -> Option<i64> {
        let nonce = msg.get("nonce").and_then(Value::as_str);
        if let Some(n) = nonce
            && let Some(kind) = self.pending_replies.remove(n)
        {
            if let Some((code, _)) = rpc_error(msg) {
                if let ReplyKind::VoiceSettings(Some(reply)) = kind {
                    let _ = reply.send(Err(map_rpc_error(code).to_string()));
                }
                return Some(code);
            }
            match kind {
                ReplyKind::VoiceSettings(reply) => {
                    if let Some(data) = msg.get("data") {
                        apply_voice_settings(data, state, changed);
                    }
                    if let Some(reply) = reply {
                        let _ = reply.send(Ok(()));
                    }
                }
                ReplyKind::SelectedChannel => {
                    self.apply_selected_channel(
                        msg.get("data"),
                        state,
                        changed,
                        want_members,
                        want_avatars,
                    );
                }
                ReplyKind::UserMuteCheck(uid, expected) => {
                    let confirmed = msg.pointer("/data/mute").and_then(Value::as_bool);
                    if let Some(actual) = confirmed {
                        update(state, changed, |s| {
                            if let Some(m) = s.members.iter_mut().find(|m| m.user_id == uid) {
                                m.muted = actual;
                                if actual {
                                    m.speaking = false;
                                }
                            }
                        });
                        if actual == expected
                            && let Some(p) = self.pending_users.get_mut(&uid)
                        {
                            p.target_mute = None;
                            p.mute_verify_at = None;
                            p.mute_retries = 0;
                        }
                    }
                }
                ReplyKind::Ignore => {}
            }
            return None;
        }

        // Unsolicited events (never dropped even when waiting on nonces).
        let evt = msg.get("evt").and_then(Value::as_str)?;
        let data = msg.get("data").unwrap_or(&Value::Null);
        match evt {
            "VOICE_SETTINGS_UPDATE" => apply_voice_settings(data, state, changed),
            "VOICE_CONNECTION_STATUS" => {
                let cs = data.get("state").and_then(Value::as_str).map(str::to_string);
                let ping = data
                    .get("average_ping")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .map(|v| v.round() as u32);
                update(state, changed, |s| {
                    if cs.as_deref() == Some("DISCONNECTED") {
                        s.clear_speaking();
                    }
                    s.connection_state = cs;
                    s.ping_ms = ping;
                });
            }
            "VOICE_CHANNEL_SELECT" => {
                let cid = data.get("channel_id").and_then(Value::as_str).map(str::to_string);
                if cid != self.channel_id {
                    self.channel_id = cid.clone();
                    self.avatars.clear();
                    self.failed_avatars.clear();
                    self.pending_users.clear();
                    self.target_lock = None;
                    update(state, changed, |s| {
                        s.clear_channel();
                        s.in_channel = cid.is_some();
                    });
                    if cid.is_some() {
                        let _ = self.send_cmd(
                            "GET_SELECTED_VOICE_CHANNEL",
                            json!({}),
                            ReplyKind::SelectedChannel,
                        );
                    }
                }
            }
            "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" => {
                if !want_members {
                    return None;
                }
                if let Some(member) = parse_member(data, &self.own_id) {
                    update(state, changed, |s| {
                        if let Some(existing) =
                            s.members.iter_mut().find(|m| m.user_id == member.user_id)
                        {
                            let keep_avatar = existing.avatar.clone();
                            let keep_speaking = existing.speaking;
                            *existing = member;
                            if existing.avatar.is_none() {
                                existing.avatar = keep_avatar;
                            }
                            existing.speaking = keep_speaking && !existing.silenced();
                        } else {
                            s.members.push(member);
                        }
                        s.member_count = s.members.len();
                        self.queue_avatars(want_avatars, s);
                    });
                }
            }
            "VOICE_STATE_DELETE" => {
                if let Some(uid) = data.pointer("/user/id").and_then(Value::as_str) {
                    update(state, changed, |s| {
                        if uid == self.own_id {
                            s.speaking = false;
                        }
                        s.members.retain(|m| m.user_id != uid);
                        s.member_count = if want_members {
                            s.members.len()
                        } else {
                            s.member_count.saturating_sub(1)
                        };
                        if s.locked_user_id.as_deref() == Some(uid) {
                            s.locked_user_id = None;
                        }
                    });
                }
            }
            "SPEAKING_START" => {
                if let Some(uid) = data.get("user_id").and_then(Value::as_str) {
                    update(state, changed, |s| {
                        if uid == self.own_id && !s.mute.unwrap_or(false) && s.in_channel {
                            s.speaking = true;
                        }
                        if let Some(m) = s.members.iter_mut().find(|m| m.user_id == uid)
                            && !m.silenced()
                        {
                            m.speaking = true;
                        }
                    });
                }
            }
            "SPEAKING_STOP" => {
                if let Some(uid) = data.get("user_id").and_then(Value::as_str) {
                    update(state, changed, |s| {
                        if uid == self.own_id {
                            s.speaking = false;
                        }
                        if let Some(m) = s.members.iter_mut().find(|m| m.user_id == uid) {
                            m.speaking = false;
                        }
                    });
                }
            }
            _ => {}
        }
        None
    }

    fn apply_selected_channel(
        &mut self,
        data: Option<&Value>,
        state: &Arc<Mutex<DiscordState>>,
        changed: &Arc<AtomicU64>,
        want_members: bool,
        want_avatars: bool,
    ) {
        let Some(data) = data.filter(|v| !v.is_null()) else {
            self.channel_id = None;
            update(state, changed, DiscordState::clear_channel);
            return;
        };
        let cid = data.get("id").and_then(Value::as_str).map(str::to_string);
        self.channel_id = cid;
        let states = data.get("voice_states").and_then(Value::as_array);
        let raw_count = states.map_or(0, Vec::len);
        if !want_members {
            update(state, changed, |s| {
                s.in_channel = self.channel_id.is_some();
                s.member_count = raw_count;
                s.members.clear();
                s.locked_user_id = None;
            });
            return;
        }
        let members: Vec<DiscordMember> = states
            .map(|arr| arr.iter().filter_map(|v| parse_member(v, &self.own_id)).collect())
            .unwrap_or_default();
        update(state, changed, |s| {
            s.in_channel = self.channel_id.is_some();
            // Put other participants first, self last.
            let mut others = Vec::new();
            let mut myself = Vec::new();
            for m in members {
                if m.is_self { myself.push(m) } else { others.push(m) }
            }
            others.extend(myself);
            s.member_count = others.len();
            s.members = others;
            self.queue_avatars(want_avatars, s);
        });
    }
}

fn apply_voice_settings(data: &Value, state: &Arc<Mutex<DiscordState>>, changed: &Arc<AtomicU64>) {
    update(state, changed, |s| {
        if let Some(m) = data.get("mute").and_then(Value::as_bool) {
            s.set_self_mute(m);
        }
        if let Some(d) = data.get("deaf").and_then(Value::as_bool) {
            s.deaf = Some(d);
            if d {
                s.speaking = false;
            }
        }
        if let Some(v) = data.pointer("/input/volume").and_then(Value::as_f64)
            && v.is_finite()
        {
            s.input_volume = Some((v as f32).clamp(0.0, 100.0));
        }
        if let Some(v) = data.pointer("/output/volume").and_then(Value::as_f64)
            && v.is_finite()
        {
            s.output_volume = Some((v as f32).clamp(0.0, 200.0));
        }
    });
}

fn parse_member(data: &Value, own_id: &str) -> Option<DiscordMember> {
    let user_id = data.pointer("/user/id").and_then(Value::as_str)?.to_string();
    let name = data
        .get("nick")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| data.pointer("/user/global_name").and_then(Value::as_str))
        .or_else(|| data.pointer("/user/username").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let volume = data
        .get("volume")
        .and_then(Value::as_f64)
        .map(|v| v.round().clamp(0.0, 200.0) as u8)
        .unwrap_or(100);
    let muted = data.get("mute").and_then(Value::as_bool).unwrap_or(false);
    let self_muted =
        data.pointer("/voice_state/self_mute").and_then(Value::as_bool).unwrap_or(false);
    let server_muted = data.pointer("/voice_state/mute").and_then(Value::as_bool).unwrap_or(false);
    let suppressed =
        data.pointer("/voice_state/suppress").and_then(Value::as_bool).unwrap_or(false);
    let deaf = ["/voice_state/self_deaf", "/voice_state/deaf"]
        .iter()
        .any(|at| data.pointer(at).and_then(Value::as_bool) == Some(true));
    let avatar_hash = data.pointer("/user/avatar").and_then(Value::as_str).map(str::to_string);
    let is_self = user_id == own_id;
    Some(DiscordMember {
        user_id,
        name,
        volume,
        muted,
        self_muted,
        server_muted,
        suppressed,
        deaf,
        speaking: false,
        is_self,
        avatar_hash,
        avatar: None,
    })
}

fn connect_session(
    client_id: &str,
    store: &dyn TokenStore,
    state: &Arc<Mutex<DiscordState>>,
    changed: &Arc<AtomicU64>,
) -> Result<Session, (DiscordStatus, &'static str)> {
    let mut tokens = store.read().ok_or((DiscordStatus::NeedsAuth, "error.discordNeedsAuth"))?;
    if tokens.expires_soon(oauth::now_secs()) {
        let Some(rt) = tokens.refresh_token.as_deref() else {
            store.delete();
            return Err((DiscordStatus::NeedsAuth, "error.discordNeedsAuth"));
        };
        match oauth::refresh(client_id, rt) {
            Ok(fresh) => {
                if !store.write(&fresh) {
                    return Err((DiscordStatus::Error, "error.discordVault"));
                }
                tokens = fresh;
            }
            Err(OAuthError::InvalidGrant) => {
                store.delete();
                return Err((DiscordStatus::NeedsAuth, "error.discordNeedsAuth"));
            }
            Err(e) => return Err((DiscordStatus::Error, e.key())),
        }
    }

    let mut conn = Connection::open().map_err(|e| (DiscordStatus::Offline, e))?;
    let pipe_index = conn.index();
    conn.send(OP_HANDSHAKE, &json!({ "v": 1, "client_id": client_id }))
        .map_err(|e| (DiscordStatus::Offline, e))?;
    let ready = match conn.recv(Duration::from_secs(5)) {
        Ok(Some((OP_CLOSE, msg))) => {
            let code = msg.get("code").and_then(Value::as_i64).unwrap_or(0);
            return Err((DiscordStatus::Error, map_rpc_error(code)));
        }
        Ok(Some((OP_FRAME, msg))) if msg.get("evt").and_then(Value::as_str) == Some("READY") => msg,
        _ => return Err((DiscordStatus::Offline, "error.discordOffline")),
    };
    let own_id = ready
        .pointer("/data/user/id")
        .and_then(Value::as_str)
        .ok_or((DiscordStatus::Error, "error.discordProtocol"))?
        .to_string();
    let cdn_host = ready
        .pointer("/data/config/cdn_host")
        .and_then(Value::as_str)
        .unwrap_or("cdn.discordapp.com")
        .to_string();

    let (avatar_tx, avatar_rx) = sync_channel(8);
    let mut session = Session {
        conn,
        own_id,
        cdn_host,
        next_nonce: 1,
        channel_id: None,
        sub_channel: None,
        sub_members: false,
        sub_speaking: false,
        pending_users: HashMap::new(),
        pending_self: PendingSelf::default(),
        target_lock: None,
        avatars: HashMap::new(),
        failed_avatars: HashMap::new(),
        inflight_avatars: HashSet::new(),
        avatar_tx,
        avatar_rx,
        pending_replies: HashMap::new(),
    };

    // AUTHENTICATE (try one silent refresh on 4009).
    let authn_nonce = session.next_nonce();
    session
        .conn
        .send(
            OP_FRAME,
            &json!({ "cmd": "AUTHENTICATE", "args": { "access_token": tokens.access_token }, "nonce": authn_nonce }),
        )
        .map_err(|e| (DiscordStatus::Offline, e))?;
    let authn = wait_for_nonce(&mut session.conn, &authn_nonce, Duration::from_secs(5))
        .map_err(|e| (DiscordStatus::Offline, e))?;
    if let Some((code, _)) = rpc_error(&authn) {
        if code == 4009
            && let Some(rt) = tokens.refresh_token.as_deref()
        {
            match oauth::refresh(client_id, rt) {
                Ok(fresh) => {
                    let _ = store.write(&fresh);
                    let retry_nonce = session.next_nonce();
                    session
                        .conn
                        .send(
                            OP_FRAME,
                            &json!({ "cmd": "AUTHENTICATE", "args": { "access_token": fresh.access_token }, "nonce": retry_nonce }),
                        )
                        .map_err(|e| (DiscordStatus::Offline, e))?;
                    let retry_resp =
                        wait_for_nonce(&mut session.conn, &retry_nonce, Duration::from_secs(5))
                            .map_err(|e| (DiscordStatus::Offline, e))?;
                    if let Some((rc, _)) = rpc_error(&retry_resp) {
                        store.delete();
                        return Err((DiscordStatus::NeedsAuth, map_rpc_error(rc)));
                    }
                }
                Err(OAuthError::InvalidGrant) => {
                    store.delete();
                    return Err((DiscordStatus::NeedsAuth, "error.discordNeedsAuth"));
                }
                Err(e) => return Err((DiscordStatus::Error, e.key())),
            }
        } else {
            return Err((
                if code == 4009 { DiscordStatus::NeedsAuth } else { DiscordStatus::Error },
                map_rpc_error(code),
            ));
        }
    }

    // Subscribe to global voice events and request initial state.
    for evt in ["VOICE_SETTINGS_UPDATE", "VOICE_CHANNEL_SELECT", "VOICE_CONNECTION_STATUS"] {
        session.set_sub("SUBSCRIBE", evt, None).map_err(|e| (DiscordStatus::Offline, e))?;
    }
    session
        .send_cmd("GET_VOICE_SETTINGS", json!({}), ReplyKind::VoiceSettings(None))
        .map_err(|e| (DiscordStatus::Offline, e))?;
    session
        .send_cmd("GET_SELECTED_VOICE_CHANNEL", json!({}), ReplyKind::SelectedChannel)
        .map_err(|e| (DiscordStatus::Offline, e))?;

    update(state, changed, |s| {
        s.status = DiscordStatus::Ready;
        s.error = None;
        s.authorized = true;
        s.pipe_index = Some(pipe_index);
    });
    Ok(session)
}

fn wait_for_nonce(
    conn: &mut Connection,
    nonce: &str,
    timeout: Duration,
) -> Result<Value, &'static str> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("error.discordOffline");
        }
        match conn.recv(left)? {
            Some((OP_CLOSE, _)) => return Err("error.discordOffline"),
            Some((OP_FRAME, msg)) if msg.get("nonce").and_then(Value::as_str) == Some(nonce) => {
                return Ok(msg);
            }
            Some(_) => continue,
            None => return Err("error.discordOffline"),
        }
    }
}

fn worker(
    settings: DiscordSettings,
    store: Arc<dyn TokenStore>,
    stop: Arc<AtomicBool>,
    want: Arc<WantFlags>,
    state: Arc<Mutex<DiscordState>>,
    changed: Arc<AtomicU64>,
    rx: Receiver<Queued>,
) {
    let client_id = settings.client_id.trim().to_string();
    if !is_valid_client_id(&client_id) {
        update(&state, &changed, |s| {
            *s = DiscordState { status: DiscordStatus::NotConfigured, ..DiscordState::default() };
        });
        // Park until stopped so a visible key with no Client ID costs ~0% CPU.
        while !stop.load(Ordering::Relaxed) {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                _ => continue,
            }
        }
        return;
    }

    let mut session: Option<Session> = None;
    let mut backoff = Duration::from_secs(1);
    let mut next_try = Instant::now();
    let mut needs_auth_park = false;
    let mut prev_members = false;
    let mut prev_avatars = false;

    while !stop.load(Ordering::Relaxed) {
        let want_speaking = want.speaking.load(Ordering::Relaxed);
        let want_members = want.members.load(Ordering::Relaxed);
        let want_avatars = want.avatars.load(Ordering::Relaxed);

        if !want_members && prev_members {
            if let Some(s) = session.as_mut() {
                s.avatars.clear();
                s.failed_avatars.clear();
                s.pending_users.clear();
                s.target_lock = None;
            }
            update(&state, &changed, |s| {
                s.members.clear();
                s.locked_user_id = None;
            });
        } else if want_members
            && !prev_members
            && let Some(s) = session.as_mut()
            && s.channel_id.is_some()
            && s.send_cmd("GET_SELECTED_VOICE_CHANNEL", json!({}), ReplyKind::SelectedChannel)
                .is_err()
        {
            session = None;
        }
        if !want_avatars && prev_avatars {
            if let Some(s) = session.as_mut() {
                s.avatars.clear();
                s.failed_avatars.clear();
            }
            update(&state, &changed, |s| {
                for m in &mut s.members {
                    m.avatar = None;
                }
            });
        }
        prev_members = want_members;
        prev_avatars = want_avatars;

        // Drain incoming commands/requests.
        for _ in 0..16 {
            let Ok((at, req)) = rx.try_recv() else { break };
            if stop.load(Ordering::Relaxed) {
                break;
            }
            match req {
                Request::ReloadAuth(reply) => {
                    session = None;
                    needs_auth_park = false;
                    backoff = Duration::from_secs(1);
                    next_try = Instant::now();
                    update(&state, &changed, |s| {
                        s.clear_channel();
                    });
                    let _ = reply.send(());
                    continue;
                }
                Request::Disconnect(reply) => {
                    session = None;
                    needs_auth_park = true;
                    update(&state, &changed, |s| {
                        *s = DiscordState {
                            status: if is_valid_client_id(&client_id) {
                                DiscordStatus::NeedsAuth
                            } else {
                                DiscordStatus::NotConfigured
                            },
                            authorized: false,
                            ..DiscordState::default()
                        };
                    });
                    let _ = reply.send(());
                    continue;
                }
                _ => {}
            }
            if at.elapsed() > MAX_AGE {
                continue;
            }
            match req {
                Request::Action { command, reply, .. } => {
                    let Some(s) = session.as_mut() else {
                        let _ = reply.send(Err("error.discordOffline".into()));
                        continue;
                    };
                    match command {
                        DiscordCmd::Mute => {
                            let Some(cur) = lock(&state).mute else {
                                let _ = reply.send(Err("error.discordNoData".into()));
                                continue;
                            };
                            let args = if lock(&state).deaf == Some(true) {
                                // As Discord's own button: the microphone brings the sound back too.
                                json!({ "mute": false, "deaf": false })
                            } else {
                                json!({ "mute": !cur })
                            };
                            if let Err(e) = s.send_cmd(
                                "SET_VOICE_SETTINGS",
                                args,
                                ReplyKind::VoiceSettings(Some(reply.clone())),
                            ) {
                                let _ = reply.send(Err(e.into()));
                                session = None;
                            }
                        }
                        DiscordCmd::Deafen => {
                            let Some(cur) = lock(&state).deaf else {
                                let _ = reply.send(Err("error.discordNoData".into()));
                                continue;
                            };
                            if let Err(e) = s.send_cmd(
                                "SET_VOICE_SETTINGS",
                                json!({ "deaf": !cur }),
                                ReplyKind::VoiceSettings(Some(reply.clone())),
                            ) {
                                let _ = reply.send(Err(e.into()));
                                session = None;
                            }
                        }
                        DiscordCmd::Member => {
                            let _ = reply.send(Ok(()));
                        }
                        DiscordCmd::Status => {
                            let _ = reply.send(Ok(()));
                        }
                    }
                }
                Request::AdjustMic { delta, reply } => {
                    let Some(s) = session.as_mut() else {
                        let _ = reply.send(Err("error.discordOffline".into()));
                        continue;
                    };
                    let cur =
                        s.pending_self.input_volume.base(lock(&state).input_volume, Instant::now());
                    if let Some(base) = cur {
                        s.pending_self.input_volume.pending =
                            Some((base + delta * 100.0).clamp(0.0, 100.0));
                        let _ = reply.send(Ok(()));
                    } else {
                        let _ = reply.send(Err("error.discordNoData".into()));
                    }
                }
                Request::AdjustOutput { delta, reply } => {
                    let Some(s) = session.as_mut() else {
                        let _ = reply.send(Err("error.discordOffline".into()));
                        continue;
                    };
                    let cur = s
                        .pending_self
                        .output_volume
                        .base(lock(&state).output_volume, Instant::now());
                    if let Some(base) = cur {
                        s.pending_self.output_volume.pending =
                            Some((base + delta * 200.0).clamp(0.0, 200.0));
                        let _ = reply.send(Ok(()));
                    } else {
                        let _ = reply.send(Err("error.discordNoData".into()));
                    }
                }
                Request::AdjustMember { slot, delta, reply } => {
                    let Some(s) = session.as_mut() else {
                        let _ = reply.send(Err("error.discordOffline".into()));
                        continue;
                    };
                    let snap = lock(&state).clone();
                    let Some(uid) = s.resolve_target(&snap, slot) else {
                        let _ = reply.send(Err("error.discordEmpty".into()));
                        continue;
                    };
                    // Self-guard: redirect own volume to SET_VOICE_SETTINGS output.
                    if uid == s.own_id {
                        let _ = reply.send(Err("error.discordSelfVolume".into()));
                        continue;
                    }
                    let base = s
                        .pending_users
                        .get(&uid)
                        .and_then(|p| p.target_volume)
                        .or_else(|| {
                            snap.members.iter().find(|m| m.user_id == uid).map(|m| m.volume)
                        })
                        .unwrap_or(100);
                    let next =
                        (i32::from(base) + (delta * 200.0).round() as i32).clamp(0, 200) as u8;
                    s.pending_users.entry(uid.clone()).or_default().target_volume = Some(next);
                    update(&state, &changed, |st| {
                        st.locked_user_id = Some(uid);
                    });
                    let _ = reply.send(Ok(()));
                }
                Request::ReloadAuth(_) | Request::Disconnect(_) => {}
            }
        }

        if session.is_none() {
            if needs_auth_park {
                thread::sleep(Duration::from_millis(200));
                continue;
            }
            if Instant::now() >= next_try {
                update(&state, &changed, |s| {
                    if s.status != DiscordStatus::Authorizing {
                        s.status = DiscordStatus::Connecting;
                        s.error = None;
                    }
                });
                match connect_session(&client_id, store.as_ref(), &state, &changed) {
                    Ok(s) => {
                        session = Some(s);
                        backoff = Duration::from_secs(1);
                    }
                    Err((status, err)) => {
                        update(&state, &changed, |s| {
                            s.status = status;
                            s.error = Some(err);
                            s.authorized = status != DiscordStatus::NeedsAuth;
                            s.pipe_index = None;
                            s.clear_channel();
                        });
                        if status == DiscordStatus::NeedsAuth {
                            needs_auth_park = true;
                        } else {
                            next_try = Instant::now() + backoff;
                            backoff = match backoff.as_secs() {
                                0..=1 => Duration::from_secs(2),
                                2..=4 => Duration::from_secs(5),
                                5..=14 => Duration::from_secs(15),
                                _ => Duration::from_secs(30),
                            };
                        }
                    }
                }
            } else {
                thread::sleep(Duration::from_millis(100));
            }
            continue;
        }

        let mut drop_session: Option<(DiscordStatus, &'static str)> = None;
        if let Some(s) = session.as_mut() {
            // Pull completed RAM-only avatar downloads.
            while let Ok((key, pic)) = s.avatar_rx.try_recv() {
                s.inflight_avatars.remove(&key);
                if !want_avatars {
                    continue;
                }
                if let Some(pic) = pic {
                    s.failed_avatars.remove(&key);
                    if s.avatars.len() >= MAX_AVATAR_CACHE {
                        s.avatars.clear();
                    }
                    s.avatars.insert(key.clone(), pic.clone());
                    update(&state, &changed, |st| {
                        if let Some(m) = st.members.iter_mut().find(|m| {
                            m.user_id == key.0 && m.avatar_hash.as_deref() == Some(&key.1)
                        }) {
                            m.avatar = Some(pic.clone());
                        }
                    });
                } else {
                    s.failed_avatars.insert(key, Instant::now() + AVATAR_RETRY_DELAY);
                }
            }

            // Only two download at a time, and nothing else would ask for the rest.
            if want_avatars
                && lock(&state)
                    .members
                    .iter()
                    .any(|m| m.avatar.is_none() && m.avatar_hash.is_some())
            {
                update(&state, &changed, |st| s.queue_avatars(true, st));
            }

            if let Err(e) = s.sync_subscriptions(want_speaking || want_members, want_members) {
                drop_session = Some((DiscordStatus::Offline, e));
            } else if let Err(e) = s.flush_pending(&state) {
                drop_session = Some((DiscordStatus::Offline, e));
            } else {
                match s.conn.recv(Duration::from_millis(40)) {
                    Ok(Some((OP_CLOSE, msg))) => {
                        let code = msg.get("code").and_then(Value::as_i64).unwrap_or(0);
                        drop_session = Some((DiscordStatus::Offline, map_rpc_error(code)));
                    }
                    Ok(Some((OP_FRAME, msg))) => {
                        if let Some(code) =
                            s.apply_frame(&msg, &state, &changed, want_members, want_avatars)
                            && code == 4009
                        {
                            drop_session =
                                Some((DiscordStatus::Connecting, "error.discordNeedsAuth"));
                        }
                    }
                    Ok(Some(_)) | Ok(None) => {}
                    Err(e) => drop_session = Some((DiscordStatus::Offline, e)),
                }
            }
        }

        if let Some((status, err)) = drop_session {
            session = None;
            update(&state, &changed, |s| {
                s.status = status;
                s.error = Some(err);
                s.pipe_index = None;
                s.clear_channel();
            });
            next_try = Instant::now() + backoff;
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    }
    // Worker exiting (P07): clear RAM-only speaking/member/avatar state.
    update(&state, &changed, |s| {
        s.clear_channel();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_volume_echo_does_not_lose_the_previous_batch() {
        let now = Instant::now();
        let mut target = VolumeTarget { pending: Some(50.0), sent: None };
        assert_eq!(target.take(now), Some(50.0));
        assert_eq!(target.base(Some(45.0), now + COALESCE_INTERVAL), Some(50.0));
        assert_eq!(target.base(Some(42.0), now + MAX_AGE), Some(42.0));
    }

    #[test]
    fn validates_client_id_digits_only() {
        assert!(is_valid_client_id("123456789012345678"));
        assert!(!is_valid_client_id(""));
        assert!(!is_valid_client_id("12345"));
        assert!(!is_valid_client_id("12345678901234567a"));
    }

    #[test]
    fn distinct_live_states_for_every_status() {
        let mut s = DiscordState::default();
        assert_eq!(live_state(&s, DiscordCmd::Mute, false, true).note, Some("tile.discordSetup"));

        s.status = DiscordStatus::NeedsAuth;
        assert_eq!(live_state(&s, DiscordCmd::Mute, false, true).note, Some("tile.discordAuth"));

        s.status = DiscordStatus::Offline;
        assert_eq!(live_state(&s, DiscordCmd::Mute, false, true).note, Some("tile.discordOff"));

        s.status = DiscordStatus::Ready;
        assert_eq!(live_state(&s, DiscordCmd::Mute, false, true).note, Some("tile.discordNoData"));

        s.mute = Some(true);
        s.speaking = true;
        s.in_channel = true;
        let muted = live_state(&s, DiscordCmd::Mute, true, true);
        assert_eq!(muted.on, Some(true));
        assert_eq!(muted.speaking, Some(false));

        s.mute = Some(false);
        let talking = live_state(&s, DiscordCmd::Mute, true, true);
        assert_eq!(talking.on, Some(false));
        assert_eq!(talking.speaking, Some(true));
    }

    #[test]
    fn clears_speaking_on_mute_and_channel_leave() {
        let mut s = DiscordState {
            status: DiscordStatus::Ready,
            in_channel: true,
            speaking: true,
            mute: Some(false),
            members: vec![DiscordMember {
                user_id: "1".into(),
                name: "Alice".into(),
                volume: 100,
                muted: false,
                self_muted: false,
                server_muted: false,
                suppressed: false,
                deaf: false,
                speaking: true,
                is_self: true,
                avatar_hash: None,
                avatar: None,
            }],
            ..DiscordState::default()
        };
        s.set_self_mute(true);
        assert!(!s.speaking);
        assert!(!s.members[0].speaking);

        s.speaking = true;
        s.members[0].speaking = true;
        s.clear_channel();
        assert!(!s.in_channel);
        assert!(!s.speaking);
        assert!(s.members.is_empty());
    }

    #[test]
    fn member_debug_and_hide_names_protect_privacy() {
        let m = DiscordMember {
            user_id: "999888777".into(),
            name: "SecretFriend".into(),
            volume: 120,
            muted: false,
            self_muted: false,
            server_muted: false,
            suppressed: false,
            deaf: false,
            speaking: true,
            is_self: false,
            avatar_hash: Some("hash".into()),
            avatar: None,
        };
        let dbg = format!("{m:?}");
        assert!(!dbg.contains("999888777"));
        assert!(!dbg.contains("SecretFriend"));
        assert_eq!(m.display_name(0, true), "#1");
        assert_eq!(m.display_name(0, false), "SecretFriend");
    }

    #[test]
    fn status_view_never_exposes_names_or_ids() {
        let s = DiscordState {
            status: DiscordStatus::Ready,
            in_channel: true,
            ping_ms: Some(12),
            authorized: true,
            members: vec![DiscordMember {
                user_id: "123".into(),
                name: "Bob".into(),
                volume: 80,
                muted: false,
                self_muted: false,
                server_muted: false,
                suppressed: false,
                deaf: false,
                speaking: false,
                is_self: false,
                avatar_hash: None,
                avatar: None,
            }],
            ..DiscordState::default()
        };
        let json = serde_json::to_string(&DiscordStatusView::from(&s)).unwrap();
        assert!(!json.contains("Bob"));
        assert!(!json.contains("123"));
        assert!(json.contains("\"member_count\":1"));
    }

    #[test]
    fn disables_member_details_without_storing_names_while_keeping_status_count() {
        let mut s = DiscordState {
            status: DiscordStatus::Ready,
            in_channel: true,
            member_count: 3,
            ..DiscordState::default()
        };
        let status = live_state(&s, DiscordCmd::Status, false, false);
        assert_eq!(status.text.as_deref(), Some("3"));
        assert!(s.members.is_empty());

        s.ping_ms = Some(15);
        assert_eq!(live_state(&s, DiscordCmd::Status, false, false).text.as_deref(), Some("15 ms"));
    }
}
