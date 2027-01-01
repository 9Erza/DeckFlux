//! Live state of AI coding tools, fed by their hooks through a loopback endpoint,
//! and the Claude Code hook/status-line installation helpers.

use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::log;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    NoData,
    Idle,
    Working,
    Waiting,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limit {
    pub label: String,
    pub percent: u32,
    /// When the window starts over, in Unix seconds.
    pub resets_at: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AgentState {
    pub phase: Phase,
    pub limits: Vec<Limit>,
    #[serde(skip)]
    pub updated: Option<Instant>,
}

/// A tool that stopped reporting (closed window, crash) is not working for ever.
const STALE: Duration = Duration::from_secs(3600);

/// What Claude Code's settings currently hold of ours.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ClaudeState {
    pub hooks: bool,
    pub statusline: bool,
    pub codex: bool,
    pub antigravity: bool,
    pub opencode: bool,
    pub stale: bool,
    pub error: Option<String>,
}

struct Shared {
    states: Mutex<HashMap<String, AgentState>>,
    server: Mutex<Option<Running>>,
    bind_error: Mutex<Option<String>>,
}

struct Running {
    port: u16,
    stop: Arc<AtomicBool>,
    token: Arc<Mutex<String>>,
    handle: Option<thread::JoinHandle<()>>,
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| Shared {
        states: Mutex::new(HashMap::new()),
        server: Mutex::new(None),
        bind_error: Mutex::new(None),
    })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn listener_error() -> Option<String> {
    lock(&shared().bind_error).clone()
}

pub fn state(tool: &str) -> AgentState {
    let mut state = lock(&shared().states).get(tool).cloned().unwrap_or_default();
    // shortcut: sessions of one tool share a state, the last event wins; keep one
    // per session id if people run several side by side.
    if matches!(state.phase, Phase::Working | Phase::Waiting)
        && state.updated.is_some_and(|at| at.elapsed() > STALE)
    {
        state.phase = Phase::Idle;
    }
    state
}

/// Starts, stops or moves the loopback endpoint that receives hooks.
pub fn configure(port: u16, token: String, enabled: bool) {
    let shared = shared();
    let old = {
        let mut server = lock(&shared.server);
        if let Some(running) = server.as_mut() {
            if enabled && !token.is_empty() && running.port == port {
                *lock(&running.token) = token;
                return;
            }
            running.stop.store(true, Ordering::Relaxed);
        }
        server.take()
    };
    if let Some(running) = old
        && let Some(handle) = running.handle
    {
        let _ = handle.join();
    }
    if !enabled || token.is_empty() {
        *lock(&shared.bind_error) = None;
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let shared_token = Arc::new(Mutex::new(token));
    let thread_stop = stop.clone();
    let thread_token = shared_token.clone();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name("deckflux-agents".into())
        .spawn(move || serve(thread_stop, port, thread_token, ready_tx))
        .ok();
    match ready_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(Ok(())) => {
            *lock(&shared.bind_error) = None;
            *lock(&shared.server) = Some(Running { port, stop, token: shared_token, handle });
        }
        Ok(Err(e)) => {
            *lock(&shared.bind_error) = Some(format!("error.claudeSettings|port {port}: {e}"));
            if let Some(h) = handle {
                let _ = h.join();
            }
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            *lock(&shared.bind_error) = Some(format!("error.claudeSettings|port {port}"));
        }
    }
}

fn serve(
    stop: Arc<AtomicBool>,
    port: u16,
    token: Arc<Mutex<String>>,
    ready: mpsc::SyncSender<Result<(), String>>,
) {
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => {
            let _ = ready.send(Ok(()));
            listener
        }
        Err(e) => {
            let msg = e.to_string();
            log::line(&format!("AI hooks endpoint cannot listen on port {port}: {msg}"));
            let _ = ready.send(Err(msg));
            return;
        }
    };
    if listener.set_nonblocking(true).is_err() {
        return;
    }
    let active = Arc::new(AtomicUsize::new(0));
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let token = lock(&token).clone();
                let slot = active
                    .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| (n < 8).then_some(n + 1));
                if slot.is_ok() {
                    let active = active.clone();
                    let _ =
                        thread::Builder::new().name("deckflux-agent-req".into()).spawn(move || {
                            let _ = handle(stream, &token);
                            active.fetch_sub(1, Ordering::Relaxed);
                        });
                } else {
                    respond(stream, 503);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(40));
            }
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn find_double_newline(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|w| w == b"\r\n\r\n")
}

fn respond(mut stream: TcpStream, status: u16) {
    let reason = match status {
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        _ => "OK",
    };
    let text =
        format!("HTTP/1.1 {status} {reason}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
    let _ = stream.write_all(text.as_bytes());
}

fn handle(mut stream: TcpStream, token: &str) -> Result<(), ()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let mut head = Vec::new();
    let mut buffer = [0u8; 1024];
    let mut split = None;
    while head.len() < 8192 {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            respond(stream, 400);
            return Ok(());
        };
        let _ = stream.set_read_timeout(Some(left));
        let read = stream.read(&mut buffer).map_err(|_| ())?;
        if read == 0 {
            break;
        }
        head.extend_from_slice(&buffer[..read]);
        if let Some(pos) = find_double_newline(&head) {
            split = Some(pos + 4);
            break;
        }
    }
    let Some(split) = split else {
        respond(stream, 400);
        return Ok(());
    };
    let header_text = String::from_utf8_lossy(&head[..split]).to_string();
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let path = parts.next().unwrap_or_default();
    let mut content_length = 0usize;
    let mut provided_token = "";
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim();
            if name == "content-length" {
                content_length = value.parse().unwrap_or(0);
            }
            if name == "x-deckflux-token" {
                provided_token = value;
            }
        }
    }
    if method != "POST" || !path.starts_with("/event") || provided_token != token {
        respond(stream, 403);
        return Ok(());
    }
    if content_length > 32768 {
        respond(stream, 413);
        return Ok(());
    }
    let mut body = head[split..].to_vec();
    while body.len() < content_length {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            respond(stream, 400);
            return Ok(());
        };
        let _ = stream.set_read_timeout(Some(left));
        let need = (content_length - body.len()).min(buffer.len());
        let read = stream.read(&mut buffer[..need]).map_err(|_| ())?;
        if read == 0 {
            respond(stream, 400);
            return Ok(());
        }
        body.extend_from_slice(&buffer[..read]);
    }
    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
        respond(stream, 400);
        return Ok(());
    };
    apply(&value);
    respond(stream, 204);
    Ok(())
}

/// Updates a tool's state from one event; anything malformed is ignored.
pub fn apply(value: &Value) {
    let Some(tool) = value["tool"].as_str() else { return };
    if tool.is_empty()
        || tool.len() > 32
        || !tool.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return;
    }
    let mut states = lock(&shared().states);
    if value["clear"].as_bool() == Some(true) {
        let changed = states.remove(tool).is_some();
        drop(states);
        if changed {
            deckflux_platform::live().touch();
        }
        return;
    }
    let entry = states.entry(tool.to_string()).or_default();
    let mut changed = false;
    if let Some(phase) = value["phase"].as_str() {
        entry.updated = Some(Instant::now());
        let next = match phase {
            "working" => Some(Phase::Working),
            "waiting" => Some(Phase::Waiting),
            "done" => Some(Phase::Done),
            "idle" => Some(Phase::Idle),
            _ => None,
        };
        if let Some(next) = next
            && entry.phase != next
        {
            entry.phase = next;
            changed = true;
        }
    }
    if let Some(limits) = value["limits"].as_array() {
        let parsed: Vec<Limit> = limits
            .iter()
            .filter_map(|item| {
                let label: String = item["label"]
                    .as_str()?
                    .chars()
                    .filter(|c| c.is_ascii_graphic())
                    .take(8)
                    .collect();
                if label.is_empty() {
                    return None;
                }
                let percent = item["percent"].as_f64()?.round().clamp(0.0, 999.0) as u32;
                Some(Limit { label, percent, resets_at: item["resets_at"].as_u64() })
            })
            .collect();
        if entry.limits != parsed {
            entry.limits = parsed;
            changed = true;
        }
    }
    drop(states);
    if changed {
        deckflux_platform::live().touch();
    }
}

// ---------------------------------------------------------------------------
// Claude Code hooks and status line.

/// Claude Code's user settings file.
pub fn claude_settings_path() -> Option<PathBuf> {
    Some(home()?.join(".claude").join("settings.json"))
}

const HOOK_EVENTS: [&str; 9] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "PostToolUseFailure",
    "Notification",
    "Stop",
    "SessionEnd",
];

const CODEX_EVENTS: [&str; 7] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "Stop",
    "SessionEnd",
];

// No tool events: Antigravity reads their output as a permission decision.
const ANTIGRAVITY_EVENTS: [&str; 3] = ["SessionStart", "PreInvocation", "Stop"];

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

pub fn codex_hooks_path() -> Option<PathBuf> {
    let folder = std::env::var_os("CODEX_HOME").map(PathBuf::from);
    Some(folder.or_else(|| Some(home()?.join(".codex")))?.join("hooks.json"))
}

/// OpenCode loads every plugin in its config folder, on Windows under the home folder too.
pub fn opencode_plugin_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
        Some(PathBuf::from(home).join(".config"))
    })?;
    Some(config.join("opencode").join("plugins").join("deckflux.js"))
}

const OPENCODE_PLUGIN: &str = include_str!("opencode.js");
const OPENCODE_MARK: &str = "// Written by DeckFlux.";

fn is_our_plugin(path: &Path) -> bool {
    fs::read_to_string(path).is_ok_and(|text| text.starts_with(OPENCODE_MARK))
}

/// Writes the plugin; a file of that name that is not ours stays.
pub fn install_opencode_plugin(path: &Path, port: u16, token: &str) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("error.claudeSettings|{e}");
    if path.exists() && !is_our_plugin(path) {
        return Err(format!("error.claudeSettings|{}", path.display()));
    }
    let text = OPENCODE_PLUGIN.replace("__PORT__", &port.to_string()).replace("__TOKEN__", token);
    fs::create_dir_all(path.parent().unwrap_or(path)).map_err(failed)?;
    fs::write(path, text).map_err(failed)
}

pub fn remove_opencode_plugin(path: &Path) -> Result<(), String> {
    if !is_our_plugin(path) {
        return Ok(());
    }
    fs::remove_file(path).map_err(|e| format!("error.claudeSettings|{e}"))
}

pub fn antigravity_hooks_path() -> Option<PathBuf> {
    Some(home()?.join(".gemini").join("config").join("hooks.json"))
}

fn is_ours(command: &str, kind: &str, tool: &str) -> bool {
    command.contains("--agent ") && command.contains(&format!(" {kind} {tool}"))
}

fn command_matches(command: &str, kind: &str, tool: &str, port: u16, token: &str) -> bool {
    if port == 0 || token.is_empty() {
        return is_ours(command, kind, tool);
    }
    command.contains(&format!("--agent {port} {token} {kind} {tool}"))
}

fn is_our_plugin_current(path: &Path, port: u16, token: &str) -> (bool, bool) {
    let Ok(text) = fs::read_to_string(path) else { return (false, false) };
    if !text.starts_with(OPENCODE_MARK) {
        return (false, false);
    }
    if port == 0 || token.is_empty() {
        return (true, false);
    }
    let current =
        text.contains(&format!("127.0.0.1:{port}/event")) && text.contains(&format!("\"{token}\""));
    (current, !current)
}

fn read_settings(path: &Path) -> Result<Value, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("error.claudeSettings|{e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(format!("error.claudeSettings|{e}")),
    }
}

fn write_settings(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("error.claudeSettings|{e}"))?;
    }
    let mut text =
        serde_json::to_string_pretty(value).map_err(|e| format!("error.claudeSettings|{e}"))?;
    text.push('\n');
    let temp = path.with_extension("json.tmp");
    let result = (|| -> Result<(), String> {
        let mut file = fs::File::create(&temp).map_err(|e| format!("error.claudeSettings|{e}"))?;
        file.write_all(text.as_bytes()).map_err(|e| format!("error.claudeSettings|{e}"))?;
        file.sync_all().map_err(|e| format!("error.claudeSettings|{e}"))?;
        drop(file);
        fs::rename(&temp, path).map_err(|e| format!("error.claudeSettings|{e}"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn strip_hooks(settings: &mut Value, kind: &str, tool: &str) {
    let empty = {
        let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
            return;
        };
        let events: Vec<String> = hooks.keys().cloned().collect();
        for event in events {
            let Some(groups) = hooks.get_mut(&event).and_then(Value::as_array_mut) else {
                continue;
            };
            for group in groups.iter_mut() {
                if let Some(list) = group.get_mut("hooks").and_then(Value::as_array_mut) {
                    list.retain(|hook| {
                        !hook
                            .get("command")
                            .and_then(Value::as_str)
                            .is_some_and(|command| is_ours(command, kind, tool))
                    });
                }
            }
            groups.retain(|group| {
                group.get("hooks").and_then(Value::as_array).is_none_or(|list| !list.is_empty())
            });
            hooks.retain(|_, value| value.as_array().is_none_or(|list| !list.is_empty()));
        }
        hooks.is_empty()
    };
    if empty && let Some(object) = settings.as_object_mut() {
        object.remove("hooks");
    }
}

/// Adds our hooks to Claude Code's settings, keeping everything else there.
pub fn install_claude_hooks(path: &Path, command: &str) -> Result<(), String> {
    install_hooks(path, command, "claude", &HOOK_EVENTS)
}

/// Codex keeps its hooks in a file of the same shape.
pub fn install_codex_hooks(path: &Path, command: &str) -> Result<(), String> {
    install_hooks(path, command, "codex", &CODEX_EVENTS)
}

fn install_hooks(path: &Path, command: &str, tool: &str, events: &[&str]) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    if !settings.is_object() {
        return Err("error.claudeSettings|settings are not a JSON object".into());
    }
    strip_hooks(&mut settings, "hook", tool);
    let Some(object) = settings.as_object_mut() else {
        return Err("error.claudeSettings|settings are not a JSON object".into());
    };
    let hooks = object.entry("hooks").or_insert_with(|| json!({}));
    let Some(hooks) = hooks.as_object_mut() else {
        return Err("error.claudeSettings|hooks is not a JSON object".into());
    };
    for event in events {
        let list = hooks.entry(*event).or_insert_with(|| json!([]));
        let Some(list) = list.as_array_mut() else {
            return Err(format!("error.claudeSettings|{event} is not an array"));
        };
        list.push(json!({ "hooks": [ { "type": "command", "command": command, "timeout": 5 } ] }));
    }
    write_settings(path, &settings)
}

/// Removes only our hooks from a Claude Code or Codex file.
pub fn remove_hooks(path: &Path, tool: &str) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut settings = read_settings(path)?;
    if !settings.is_object() {
        return Ok(());
    }
    strip_hooks(&mut settings, "hook", tool);
    write_settings(path, &settings)
}

/// Antigravity groups hooks by a name, so ours are one entry of their own.
pub fn install_antigravity_hooks(path: &Path, command: &str) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    let Some(object) = settings.as_object_mut() else {
        return Err("error.claudeSettings|settings are not a JSON object".into());
    };
    let mut ours = serde_json::Map::new();
    for event in ANTIGRAVITY_EVENTS {
        ours.insert(
            event.into(),
            json!([ { "type": "command", "command": command, "timeout": 5 } ]),
        );
    }
    object.insert("deckflux".into(), Value::Object(ours));
    write_settings(path, &settings)
}

pub fn remove_antigravity_hooks(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut settings = read_settings(path)?;
    if settings.as_object_mut().and_then(|o| o.remove("deckflux")).is_some() {
        write_settings(path, &settings)?;
    }
    Ok(())
}

/// Sets Claude Code's status line to our command, remembering what was there.
pub fn install_claude_statusline(path: &Path, backup: &Path, command: &str) -> Result<(), String> {
    let mut settings = read_settings(path)?;
    if !settings.is_object() {
        return Err("error.claudeSettings|settings are not a JSON object".into());
    }
    let ours = settings
        .get("statusLine")
        .and_then(|line| line.get("command"))
        .and_then(Value::as_str)
        .is_some_and(|line| is_ours(line, "statusline", "claude"));
    if !ours {
        let previous = settings.get("statusLine").cloned().unwrap_or(Value::Null);
        if let Some(parent) = backup.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("error.claudeSettings|{e}"))?;
        }
        let text =
            serde_json::to_string(&previous).map_err(|e| format!("error.claudeSettings|{e}"))?;
        let temp = backup.with_extension("json.tmp");
        let result = (|| -> Result<(), String> {
            let mut file =
                fs::File::create(&temp).map_err(|e| format!("error.claudeSettings|{e}"))?;
            file.write_all(text.as_bytes()).map_err(|e| format!("error.claudeSettings|{e}"))?;
            file.sync_all().map_err(|e| format!("error.claudeSettings|{e}"))?;
            drop(file);
            fs::rename(&temp, backup).map_err(|e| format!("error.claudeSettings|{e}"))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result?;
    }
    settings["statusLine"] = json!({ "type": "command", "command": command });
    write_settings(path, &settings)
}

/// Restores the status line that was there before ours, or removes it.
pub fn remove_claude_statusline(path: &Path, backup: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut settings = read_settings(path)?;
    if !settings.is_object() {
        return Ok(());
    }
    let ours = settings
        .get("statusLine")
        .and_then(|line| line.get("command"))
        .and_then(Value::as_str)
        .is_some_and(|line| is_ours(line, "statusline", "claude"));
    if ours {
        let text = fs::read_to_string(backup)
            .map_err(|_| "error.claudeSettings|status line backup is missing".to_string())?;
        let previous: Value = serde_json::from_str(&text)
            .map_err(|_| "error.claudeSettings|status line backup is damaged".to_string())?;
        match previous {
            Value::Null => {
                if let Some(object) = settings.as_object_mut() {
                    object.remove("statusLine");
                }
            }
            value => settings["statusLine"] = value,
        }
    }
    write_settings(path, &settings)?;
    let _ = fs::remove_file(backup);
    Ok(())
}

#[cfg(test)]
pub fn claude_state(path: &Path) -> ClaudeState {
    claude_state_for(path, 0, "")
}

pub fn claude_state_for(path: &Path, port: u16, token: &str) -> ClaudeState {
    let settings = match read_settings(path) {
        Ok(settings) => settings,
        Err(error) => return ClaudeState { error: Some(error), ..Default::default() },
    };
    let (hooks, stale_hooks) = hook_status(&settings, "claude", port, token);
    let line_cmd =
        settings.get("statusLine").and_then(|line| line.get("command")).and_then(Value::as_str);
    let statusline =
        line_cmd.is_some_and(|c| command_matches(c, "statusline", "claude", port, token));
    let stale_line = !statusline && line_cmd.is_some_and(|c| is_ours(c, "statusline", "claude"));
    ClaudeState {
        hooks,
        statusline,
        stale: stale_hooks || stale_line,
        error: listener_error(),
        ..Default::default()
    }
}

fn hook_status(settings: &Value, tool: &str, port: u16, token: &str) -> (bool, bool) {
    let cmds: Vec<&str> = settings
        .get("hooks")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(_, v)| v.as_array())
        .flatten()
        .filter_map(|group| group.get("hooks").and_then(Value::as_array))
        .flatten()
        .filter_map(|hook| hook.get("command").and_then(Value::as_str))
        .collect();
    let current = cmds.iter().any(|c| command_matches(c, "hook", tool, port, token));
    let stale = !current && cmds.iter().any(|c| is_ours(c, "hook", tool));
    (current, stale)
}

#[cfg(test)]
fn has_hooks(settings: &Value, tool: &str) -> bool {
    hook_status(settings, tool, 0, "").0
}

/// Fills in what Codex's and Antigravity's files hold of ours.
pub fn other_state_for(state: &mut ClaudeState, port: u16, token: &str) {
    let read = |path: Option<PathBuf>| path.and_then(|p| read_settings(&p).ok());
    let (codex, codex_stale) =
        read(codex_hooks_path()).map_or((false, false), |s| hook_status(&s, "codex", port, token));
    state.codex = codex;
    let ag = read(antigravity_hooks_path());
    let ag_cmds: Vec<&str> = ag
        .as_ref()
        .and_then(|s| s.get("deckflux").and_then(Value::as_object))
        .into_iter()
        .flatten()
        .filter_map(|(_, v)| v.as_array())
        .flatten()
        .filter_map(|h| h.get("command").and_then(Value::as_str))
        .collect();
    state.antigravity =
        ag_cmds.iter().any(|c| command_matches(c, "hook", "antigravity", port, token));
    let ag_stale = !state.antigravity && ag_cmds.iter().any(|c| is_ours(c, "hook", "antigravity"));
    let (opencode, opencode_stale) =
        opencode_plugin_path().map_or((false, false), |p| is_our_plugin_current(&p, port, token));
    state.opencode = opencode;
    state.stale |= codex_stale || ag_stale || opencode_stale;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("deckflux-agents-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn writes_the_opencode_plugin_and_removes_only_its_own() {
        let dir = std::env::temp_dir().join(format!("deckflux-opencode-{}", std::process::id()));
        let path = dir.join("plugins").join("deckflux.js");
        install_opencode_plugin(&path, 45870, "secret").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("127.0.0.1:45870/event") && text.contains("\"secret\""));
        remove_opencode_plugin(&path).unwrap();
        assert!(!path.exists());
        fs::write(&path, "export default {}").unwrap();
        assert!(install_opencode_plugin(&path, 1, "x").is_err());
        remove_opencode_plugin(&path).unwrap();
        assert!(path.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn adds_and_removes_codex_and_antigravity_hooks_beside_others() {
        let dir = temp_dir("others");
        let codex = dir.join("hooks.json");
        let theirs = json!({ "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "other" } ] } ] } });
        write_settings(&codex, &theirs).unwrap();
        install_codex_hooks(&codex, "\"d.exe\" --agent 1 t hook codex").unwrap();
        assert!(has_hooks(&read_settings(&codex).unwrap(), "codex"));
        assert!(!has_hooks(&read_settings(&codex).unwrap(), "claude"));
        remove_hooks(&codex, "codex").unwrap();
        assert_eq!(read_settings(&codex).unwrap(), theirs);

        let gemini = dir.join("gemini.json");
        write_settings(&gemini, &json!({ "mine": {} })).unwrap();
        install_antigravity_hooks(&gemini, "x").unwrap();
        assert!(read_settings(&gemini).unwrap()["deckflux"]["Stop"].is_array());
        remove_antigravity_hooks(&gemini).unwrap();
        assert_eq!(read_settings(&gemini).unwrap(), json!({ "mine": {} }));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn applies_phases_and_limits() {
        assert_eq!(state("test_phase").phase, Phase::NoData);
        apply(&json!({ "tool": "test_phase", "phase": "working" }));
        assert_eq!(state("test_phase").phase, Phase::Working);
        apply(&json!({
            "tool": "test_phase",
            "phase": "waiting",
            "limits": [ { "label": "5h", "percent": 23.4 }, { "label": "7d", "percent": 41 } ]
        }));
        let waiting = state("test_phase");
        assert_eq!(waiting.phase, Phase::Waiting);
        assert_eq!(
            waiting.limits,
            [
                Limit { label: "5h".into(), percent: 23, resets_at: None },
                Limit { label: "7d".into(), percent: 41, resets_at: None },
            ]
        );
        apply(&json!({ "tool": "test_phase", "phase": "working" }));
        assert_eq!(state("test_phase").phase, Phase::Working);
        // Closing the session clears the phase and the limits.
        apply(&json!({ "tool": "test_phase", "clear": true }));
        assert_eq!(state("test_phase"), AgentState::default());
        assert_eq!(state("test_phase").phase, Phase::NoData);
        // Unknown tools, phases and malformed labels change nothing.
        apply(&json!({ "tool": "bad tool!", "phase": "working" }));
        assert_eq!(state("bad tool!").phase, Phase::NoData);
        apply(&json!({ "tool": "test_phase", "phase": "nonsense" }));
        assert_eq!(state("test_phase").phase, Phase::NoData);
    }

    #[test]
    fn installs_and_removes_claude_hooks_and_statusline() {
        let dir = temp_dir("claude");
        let path = dir.join(".claude").join("settings.json");
        let backup = dir.join("backup.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{
              "theme": "dark",
              "hooks": {
                "UserPromptSubmit": [
                  { "hooks": [ { "type": "command", "command": "other-tool" } ] }
                ],
                "PreToolUse": [
                  { "matcher": "Bash", "hooks": [ { "type": "command", "command": "guard" } ] }
                ]
              },
              "statusLine": { "type": "command", "command": "old-line" }
            }"#,
        )
        .unwrap();
        let hooks_command = "\"C:\\DeckFlux\\deckflux.exe\" --agent 45870 tok hook claude";
        let status_command = "\"C:\\DeckFlux\\deckflux.exe\" --agent 45870 tok statusline claude";
        assert!(!claude_state(&path).hooks);
        install_claude_hooks(&path, hooks_command).unwrap();
        let settings: Value = read_settings(&path).unwrap();
        assert_eq!(settings["theme"], "dark");
        assert_eq!(settings["hooks"]["PreToolUse"][0]["matcher"], "Bash");
        let submit = settings["hooks"]["UserPromptSubmit"].as_array().unwrap();
        assert_eq!(submit.len(), 2);
        assert_eq!(submit[0]["hooks"][0]["command"], "other-tool");
        for event in HOOK_EVENTS {
            assert!(
                settings["hooks"][event]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|group| group["hooks"][0]["command"] == hooks_command),
                "{event}"
            );
        }
        // Installing twice does not duplicate our hooks.
        install_claude_hooks(&path, hooks_command).unwrap();
        let settings: Value = read_settings(&path).unwrap();
        assert_eq!(settings["hooks"]["UserPromptSubmit"].as_array().unwrap().len(), 2);
        assert!(claude_state(&path).hooks);
        assert!(!claude_state(&path).statusline);

        install_claude_statusline(&path, &backup, status_command).unwrap();
        assert!(claude_state(&path).statusline);
        assert_eq!(read_settings(&path).unwrap()["statusLine"]["command"], status_command);
        // Installing again keeps the original backup.
        install_claude_statusline(&path, &backup, status_command).unwrap();
        remove_claude_statusline(&path, &backup).unwrap();
        assert_eq!(read_settings(&path).unwrap()["statusLine"]["command"], "old-line");

        remove_hooks(&path, "claude").unwrap();
        let settings: Value = read_settings(&path).unwrap();
        let submit = settings["hooks"]["UserPromptSubmit"].as_array().unwrap();
        assert_eq!(submit.len(), 1);
        assert_eq!(submit[0]["hooks"][0]["command"], "other-tool");
        assert!(settings["hooks"].get("PermissionRequest").is_none());
        assert_eq!(settings["hooks"]["PreToolUse"][0]["hooks"][0]["command"], "guard");
        assert_eq!(settings["theme"], "dark");

        // On settings that held only our hooks, removing leaves no empty hooks object.
        fs::write(&path, "{}").unwrap();
        install_claude_hooks(&path, hooks_command).unwrap();
        remove_hooks(&path, "claude").unwrap();
        assert!(read_settings(&path).unwrap().get("hooks").is_none());

        // A status line with no earlier one is removed without a trace.
        fs::write(&path, "{}").unwrap();
        install_claude_statusline(&path, &backup, status_command).unwrap();
        remove_claude_statusline(&path, &backup).unwrap();
        assert!(read_settings(&path).unwrap().get("statusLine").is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn writes_settings_through_a_temporary_file_without_leaving_it() {
        let dir = temp_dir("atomic");
        let path = dir.join(".claude").join("settings.json");
        let value = json!({ "theme": "dark" });
        write_settings(&path, &value).unwrap();
        assert_eq!(read_settings(&path).unwrap(), value);
        assert!(!path.with_extension("json.tmp").exists());

        // A failed replacement leaves no temporary file and no half-written settings.
        let blocked = dir.join("blocked.json");
        fs::create_dir(&blocked).unwrap();
        assert!(write_settings(&blocked, &value).is_err());
        assert!(!blocked.with_extension("json.tmp").exists());
        assert!(blocked.is_dir());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn removes_status_line_only_with_a_valid_backup() {
        let dir = temp_dir("backup");
        let path = dir.join(".claude").join("settings.json");
        let backup = dir.join("backup.json");
        let status_command = "\"C:\\DeckFlux\\deckflux.exe\" --agent 45870 tok statusline claude";
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let settings = json!({
            "theme": "dark",
            "statusLine": { "type": "command", "command": status_command }
        });
        write_settings(&path, &settings).unwrap();

        // A missing backup is an error, not permission to delete the status line.
        assert!(remove_claude_statusline(&path, &backup).is_err());
        assert_eq!(read_settings(&path).unwrap(), settings);

        // A damaged backup is also an error and leaves both files untouched.
        fs::write(&backup, "{").unwrap();
        assert!(remove_claude_statusline(&path, &backup).is_err());
        assert_eq!(read_settings(&path).unwrap(), settings);
        assert_eq!(fs::read_to_string(&backup).unwrap(), "{");

        // A valid null backup removes our line.
        fs::write(&backup, "null").unwrap();
        remove_claude_statusline(&path, &backup).unwrap();
        assert!(read_settings(&path).unwrap().get("statusLine").is_none());
        assert!(!backup.exists());

        // A valid earlier line is restored.
        write_settings(&path, &settings).unwrap();
        fs::write(&backup, r#"{"type":"command","command":"old-line"}"#).unwrap();
        remove_claude_statusline(&path, &backup).unwrap();
        assert_eq!(read_settings(&path).unwrap()["statusLine"]["command"], "old-line");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn receives_an_authenticated_event_over_loopback() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let token = "test-token-123";
        configure(port, token.into(), true);
        let send = |body: &str, token: &str| -> bool {
            let Ok(mut stream) = TcpStream::connect_timeout(
                &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
                Duration::from_millis(300),
            ) else {
                return false;
            };
            let request = format!(
                "POST /event HTTP/1.1\r\nhost: 127.0.0.1\r\nx-deckflux-token: {token}\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(request.as_bytes());
            let mut reply = [0u8; 64];
            let _ = stream.read(&mut reply);
            true
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut sent = false;
        while Instant::now() < deadline {
            if send(&json!({"tool":"test_http","phase":"done"}).to_string(), token) {
                sent = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(sent, "server did not start");
        let deadline = Instant::now() + Duration::from_secs(1);
        while state("test_http").phase != Phase::Done && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(state("test_http").phase, Phase::Done);
        // A wrong token is refused.
        let _ = send(&json!({"tool":"test_http","phase":"working"}).to_string(), "wrong");
        thread::sleep(Duration::from_millis(80));
        assert_eq!(state("test_http").phase, Phase::Done);
        // An incomplete request cannot monopolize the listener.
        let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
        slow.write_all(b"POST /event HTTP/1.1\r\n").unwrap();
        // Saving settings with the same port keeps the listener and takes the new token.
        configure(port, "token-two".into(), true);
        assert!(send(&json!({"tool":"test_http","phase":"waiting"}).to_string(), "token-two"));
        let deadline = Instant::now() + Duration::from_secs(1);
        while state("test_http").phase != Phase::Waiting && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(state("test_http").phase, Phase::Waiting);

        // An occupied port surfaces a bind error instead of pretending to run.
        let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
        let busy_port = occupied.local_addr().unwrap().port();
        configure(busy_port, "tok".into(), true);
        assert!(listener_error().is_some());

        configure(port, String::new(), false);
        assert!(listener_error().is_none());
    }

    #[test]
    fn detects_stale_hooks_and_expires_waiting_phase() {
        let dir = temp_dir("stale");
        let path = dir.join(".claude").join("settings.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let old_cmd = "\"C:\\DeckFlux\\deckflux.exe\" --agent 45870 oldtok hook claude";
        install_claude_hooks(&path, old_cmd).unwrap();
        let s = claude_state_for(&path, 45871, "newtok");
        assert!(!s.hooks);
        assert!(s.stale);
        let current = claude_state_for(&path, 45870, "oldtok");
        assert!(current.hooks);
        assert!(!current.stale);
        let _ = fs::remove_dir_all(dir);

        {
            let mut map = lock(&shared().states);
            map.insert(
                "test_wait_expiry".into(),
                AgentState {
                    phase: Phase::Waiting,
                    limits: Vec::new(),
                    updated: Instant::now().checked_sub(STALE + Duration::from_secs(5)),
                },
            );
        }
        assert_eq!(state("test_wait_expiry").phase, Phase::Idle);
    }
}
