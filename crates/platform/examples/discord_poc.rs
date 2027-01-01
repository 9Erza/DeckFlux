//! Interactive proof-of-concept for Discord RPC over local IPC with OAuth2 PKCE.
//!
//! Run with:
//!   $env:DECKFLUX_DISCORD_CLIENT_ID = "<your public Client ID>"
//!   cargo run -p deckflux-platform --example discord_poc
//!
//! Optional flags:
//!   --listen <secs>   How long to listen for speaking/settings events (default: 15)
//!   --skip-write      Skip SET_VOICE_SETTINGS and SET_USER_VOICE_SETTINGS checks
//!   --revoke          At the end, revoke the token and verify invalid_grant on refresh
//!   --optional-scopes Include undocumented rpc.video.* / rpc.screenshare.* in AUTHORIZE
//!
//! Privacy: never prints tokens, secrets, user IDs, nicknames, channel names or guild names.

use std::{
    env,
    io::{self, Read, Write},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

const TOKEN_URL: &str = "https://discord.com/api/oauth2/token";
const REVOKE_URL: &str = "https://discord.com/api/oauth2/token/revoke";
const DEFAULT_REDIRECT: &str = "http://localhost";

struct Opts {
    client_id: String,
    listen_secs: u64,
    skip_write: bool,
    revoke: bool,
    optional_scopes: bool,
}

fn parse_opts() -> Result<Opts, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut listen_secs = 15u64;
    let mut skip_write = false;
    let mut revoke = false;
    let mut optional_scopes = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--listen" => {
                i += 1;
                listen_secs = args
                    .get(i)
                    .ok_or("--listen requires seconds")?
                    .parse()
                    .map_err(|_| "invalid --listen value")?;
            }
            "--skip-write" => skip_write = true,
            "--revoke" => revoke = true,
            "--optional-scopes" => optional_scopes = true,
            other => return Err(format!("unknown flag: {other}")),
        }
        i += 1;
    }
    let client_id = match env::var("DECKFLUX_DISCORD_CLIENT_ID") {
        Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => {
            eprint!("Enter Discord Client ID (public, not the secret): ");
            let _ = io::stderr().flush();
            let mut line = String::new();
            io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
            line.trim().to_string()
        }
    };
    if client_id.is_empty() || !client_id.chars().all(|c| c.is_ascii_digit()) {
        return Err("Client ID must contain digits only".into());
    }
    Ok(Opts { client_id, listen_secs, skip_write, revoke, optional_scopes })
}

#[cfg(windows)]
mod transport {
    use std::{
        fs::{File, OpenOptions},
        io::{self, Read, Write},
        os::windows::io::AsRawHandle,
        time::{Duration, Instant},
    };
    use windows::Win32::{Foundation::HANDLE, System::Pipes::PeekNamedPipe};

    pub struct Pipe {
        file: File,
        pub index: u8,
    }

    impl Pipe {
        pub fn open() -> io::Result<Self> {
            let mut last = None;
            for index in 0..10 {
                let path = format!(r"\\?\pipe\discord-ipc-{index}");
                match OpenOptions::new().read(true).write(true).open(&path) {
                    Ok(file) => return Ok(Self { file, index }),
                    Err(e) => last = Some(e),
                }
            }
            Err(last.unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no discord ipc")))
        }

        pub fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
            self.file.write_all(buf)?;
            self.file.flush()
        }

        fn available(&self) -> io::Result<usize> {
            let mut avail = 0u32;
            // SAFETY: handle belongs to `self.file` and outlives this call.
            unsafe {
                PeekNamedPipe(
                    HANDLE(self.file.as_raw_handle()),
                    None,
                    0,
                    None,
                    Some(&mut avail),
                    None,
                )
                .map_err(|e| io::Error::other(e.to_string()))?;
            }
            Ok(avail as usize)
        }

        pub fn read_exact_timeout(
            &mut self,
            buf: &mut [u8],
            timeout: Duration,
        ) -> io::Result<bool> {
            let deadline = Instant::now() + timeout;
            let mut done = 0;
            while done < buf.len() {
                if self.available()? > 0 {
                    let n = self.file.read(&mut buf[done..])?;
                    if n == 0 {
                        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "pipe closed"));
                    }
                    done += n;
                } else if Instant::now() >= deadline {
                    if done == 0 {
                        return Ok(false);
                    }
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "partial frame timeout"));
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            Ok(true)
        }
    }
}

#[cfg(unix)]
mod transport {
    use std::{
        env,
        io::{self, Read, Write},
        os::unix::net::UnixStream,
        path::PathBuf,
        time::{Duration, Instant},
    };

    pub struct Pipe {
        stream: UnixStream,
        pub index: u8,
    }

    fn socket_dirs() -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        for key in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
            if let Some(v) = env::var_os(key) {
                dirs.push(PathBuf::from(v));
            }
        }
        dirs.push(PathBuf::from("/tmp"));
        dirs
    }

    impl Pipe {
        pub fn open() -> io::Result<Self> {
            let mut last = None;
            for dir in socket_dirs() {
                for index in 0..10 {
                    let path = dir.join(format!("discord-ipc-{index}"));
                    match UnixStream::connect(&path) {
                        Ok(stream) => {
                            stream.set_nonblocking(true)?;
                            return Ok(Self { stream, index });
                        }
                        Err(e) => last = Some(e),
                    }
                }
            }
            Err(last.unwrap_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no discord ipc")))
        }

        pub fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
            self.stream.write_all(buf)?;
            self.stream.flush()
        }

        pub fn read_exact_timeout(
            &mut self,
            buf: &mut [u8],
            timeout: Duration,
        ) -> io::Result<bool> {
            let deadline = Instant::now() + timeout;
            let mut done = 0;
            while done < buf.len() {
                match self.stream.read(&mut buf[done..]) {
                    Ok(0) => {
                        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "socket closed"));
                    }
                    Ok(n) => done += n,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        if Instant::now() >= deadline {
                            if done == 0 {
                                return Ok(false);
                            }
                            return Err(io::Error::new(
                                io::ErrorKind::TimedOut,
                                "partial frame timeout",
                            ));
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok(true)
        }
    }
}

#[cfg(windows)]
fn random_bytes(out: &mut [u8]) -> Result<(), String> {
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(
            h_algorithm: *mut core::ffi::c_void,
            pb_buffer: *mut u8,
            cb_buffer: u32,
            dw_flags: u32,
        ) -> i32;
    }
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 2;
    // SAFETY: `out` is a valid writable slice and null handle selects the OS RNG.
    let status = unsafe {
        BCryptGenRandom(
            core::ptr::null_mut(),
            out.as_mut_ptr(),
            out.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status == 0 { Ok(()) } else { Err(format!("BCryptGenRandom failed: {status:#x}")) }
}

#[cfg(unix)]
fn random_bytes(out: &mut [u8]) -> Result<(), String> {
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(out))
        .map_err(|e| format!("urandom failed: {e}"))
}

fn make_pkce() -> Result<(String, String), String> {
    let mut raw = [0u8; 64];
    random_bytes(&mut raw)?;
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    Ok((verifier, challenge))
}

struct Client {
    pipe: transport::Pipe,
    next_nonce: u64,
}

impl Client {
    fn connect() -> Result<Self, String> {
        let pipe = transport::Pipe::open().map_err(|e| format!("IPC open failed: {e}"))?;
        Ok(Self { pipe, next_nonce: 1 })
    }

    fn send(&mut self, op: u32, payload: &Value) -> Result<(), String> {
        let body = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&op.to_le_bytes());
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        self.pipe.write_all(&frame).map_err(|e| format!("IPC write failed: {e}"))
    }

    fn recv(&mut self, timeout: Duration) -> Result<Option<(u32, Value)>, String> {
        let mut header = [0u8; 8];
        if !self.pipe.read_exact_timeout(&mut header, timeout).map_err(|e| e.to_string())? {
            return Ok(None);
        }
        let op = u32::from_le_bytes(header[0..4].try_into().unwrap());
        let len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        if len > 1024 * 1024 {
            return Err(format!("frame too large: {len} bytes"));
        }
        let mut body = vec![0u8; len];
        if !self
            .pipe
            .read_exact_timeout(&mut body, Duration::from_secs(5))
            .map_err(|e| e.to_string())?
        {
            return Err("timeout reading frame body".into());
        }
        let value: Value = serde_json::from_slice(&body)
            .map_err(|e| format!("invalid JSON in frame (op={op}): {e}"))?;
        if op == OP_PING {
            let _ = self.send(OP_PONG, &value);
        }
        Ok(Some((op, value)))
    }

    fn request(&mut self, cmd: &str, args: Value, timeout: Duration) -> Result<Value, String> {
        let nonce = format!("poc-{}", self.next_nonce);
        self.next_nonce += 1;
        let payload = json!({ "cmd": cmd, "args": args, "nonce": nonce });
        self.send(OP_FRAME, &payload)?;
        self.wait_nonce(&nonce, timeout)
    }

    fn subscribe(
        &mut self,
        evt: &str,
        args: Option<Value>,
        timeout: Duration,
    ) -> Result<Value, String> {
        let nonce = format!("poc-{}", self.next_nonce);
        self.next_nonce += 1;
        let mut payload = json!({ "cmd": "SUBSCRIBE", "evt": evt, "nonce": nonce });
        if let Some(a) = args {
            payload["args"] = a;
        }
        self.send(OP_FRAME, &payload)?;
        self.wait_nonce(&nonce, timeout)
    }

    fn wait_nonce(&mut self, nonce: &str, timeout: Duration) -> Result<Value, String> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("timeout waiting for nonce {nonce}"));
            }
            let Some((op, msg)) = self.recv(left)? else {
                return Err(format!("timeout waiting for nonce {nonce}"));
            };
            if op == OP_CLOSE {
                let code = msg.get("code").and_then(Value::as_i64);
                let message = msg.get("message").and_then(Value::as_str).unwrap_or("");
                return Err(format!("CLOSE code={code:?} message={message}"));
            }
            if msg.get("nonce").and_then(Value::as_str) == Some(nonce) {
                return Ok(msg);
            }
        }
    }
}

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into()
}

fn post_form(url: &str, form: &[(&str, &str)]) -> Result<(u16, Value), String> {
    let mut res = http_agent()
        .post(url)
        .send_form(form.iter().copied())
        .map_err(|e| format!("HTTP error: {e}"))?;
    let status = res.status().as_u16();
    let mut body = String::new();
    res.body_mut().as_reader().read_to_string(&mut body).map_err(|e| e.to_string())?;
    let json = serde_json::from_str(&body).unwrap_or_else(|_| json!({ "raw_len": body.len() }));
    Ok((status, json))
}

fn rpc_err(msg: &Value) -> Option<(Option<i64>, String)> {
    if msg.get("evt").and_then(Value::as_str) == Some("ERROR") {
        let code = msg.pointer("/data/code").and_then(Value::as_i64);
        let text = msg.pointer("/data/message").and_then(Value::as_str).unwrap_or("").to_string();
        Some((code, text))
    } else {
        None
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("FAIL: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let opts = parse_opts()?;

    // Test 1: IPC connect
    let t0 = Instant::now();
    let mut client = Client::connect()?;
    println!(
        "[1] IPC connected: pipe index={} ({:.1} ms)",
        client.pipe.index,
        t0.elapsed().as_secs_f64() * 1000.0
    );

    // Test 2: HANDSHAKE
    client.send(OP_HANDSHAKE, &json!({ "v": 1, "client_id": opts.client_id }))?;
    let (op, ready) = client.recv(Duration::from_secs(5))?.ok_or("no READY frame")?;
    if op == OP_CLOSE {
        let code = ready.get("code").and_then(Value::as_i64);
        let msg = ready.get("message").and_then(Value::as_str).unwrap_or("");
        return Err(format!("[2] HANDSHAKE CLOSE code={code:?} message={msg}"));
    }
    if ready.get("evt").and_then(Value::as_str) != Some("READY") {
        return Err(format!("[2] expected READY, got evt={:?}", ready.get("evt")));
    }
    let own_id = ready
        .pointer("/data/user/id")
        .and_then(Value::as_str)
        .ok_or("[2] missing READY.data.user.id")?
        .to_string();
    let cdn = ready.pointer("/data/config/cdn_host").and_then(Value::as_str).unwrap_or("?");
    let env_name = ready.pointer("/data/config/environment").and_then(Value::as_str).unwrap_or("?");
    println!("[2] READY ok (has_user_id=true, cdn_host={cdn}, environment={env_name})");

    // Test 3a: AUTHORIZE with PKCE S256
    let (verifier, challenge) = make_pkce()?;
    let mut scopes = vec!["identify", "rpc", "rpc.voice.read", "rpc.voice.write"];
    if opts.optional_scopes {
        scopes.extend([
            "rpc.video.read",
            "rpc.video.write",
            "rpc.screenshare.read",
            "rpc.screenshare.write",
        ]);
    }
    println!(
        "[3a] Sending AUTHORIZE (PKCE S256, scopes={scopes:?}). Approve in Discord Desktop..."
    );
    let auth_resp = client.request(
        "AUTHORIZE",
        json!({
            "client_id": opts.client_id,
            "scopes": scopes,
            "code_challenge": challenge,
            "code_challenge_method": "S256"
        }),
        Duration::from_secs(120),
    )?;
    if let Some((code, msg)) = rpc_err(&auth_resp) {
        return Err(format!("[3a] AUTHORIZE ERROR code={code:?} message={msg}"));
    }
    let code = auth_resp
        .pointer("/data/code")
        .and_then(Value::as_str)
        .ok_or("[3a] AUTHORIZE returned no data.code")?;
    println!("[3a] AUTHORIZE ok (code_len={})", code.len());

    // Test 3b: Exchange code WITHOUT client_secret
    let mut used_redirect = false;
    let (mut status, mut token_json) = post_form(
        TOKEN_URL,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", &opts.client_id),
            ("code_verifier", &verifier),
        ],
    )?;
    println!(
        "[3b] Token exchange (no redirect_uri, no secret): HTTP {status}, error={:?}, desc={:?}",
        token_json.get("error"),
        token_json.get("error_description")
    );
    if status != 200 {
        used_redirect = true;
        (status, token_json) = post_form(
            TOKEN_URL,
            &[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("client_id", &opts.client_id),
                ("code_verifier", &verifier),
                ("redirect_uri", DEFAULT_REDIRECT),
            ],
        )?;
        println!(
            "[3b] Token exchange (with redirect_uri={DEFAULT_REDIRECT}, no secret): HTTP {status}, error={:?}, desc={:?}",
            token_json.get("error"),
            token_json.get("error_description")
        );
    }
    if status != 200 {
        return Err(format!("[3b] Token exchange failed without client_secret (HTTP {status})"));
    }
    let access_token = token_json
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or("[3b] missing access_token")?
        .to_string();
    let refresh_token = token_json.get("refresh_token").and_then(Value::as_str).map(str::to_string);
    let expires_in = token_json.get("expires_in").and_then(Value::as_u64);
    let granted_scope = token_json.get("scope").and_then(Value::as_str).unwrap_or("");
    println!(
        "[3b] OK! used_redirect={used_redirect}, has_refresh={}, expires_in={expires_in:?}, scope={granted_scope}",
        refresh_token.is_some()
    );

    // Test 3c: Refresh WITHOUT client_secret (requires Public Client ON)
    let mut active_access = access_token;
    let mut active_refresh = refresh_token;
    if let Some(rt) = active_refresh.clone() {
        let (rs, rj) = post_form(
            TOKEN_URL,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &opts.client_id),
                ("refresh_token", &rt),
            ],
        )?;
        if rs == 200 {
            let rotated = rj.get("refresh_token").and_then(Value::as_str).is_some_and(|n| n != rt);
            println!(
                "[3c] Refresh without secret OK! HTTP {rs}, rotated_refresh={rotated}, scope={}",
                rj.get("scope").and_then(Value::as_str).unwrap_or("")
            );
            if let Some(at) = rj.get("access_token").and_then(Value::as_str) {
                active_access = at.to_string();
            }
            if let Some(nrt) = rj.get("refresh_token").and_then(Value::as_str) {
                active_refresh = Some(nrt.to_string());
            }
        } else {
            println!(
                "[3c] Refresh without secret FAILED: HTTP {rs}, error={:?}, desc={:?}",
                rj.get("error"),
                rj.get("error_description")
            );
        }
    } else {
        println!("[3c] Skipped (no refresh_token returned)");
    }

    // Test 4: AUTHENTICATE + GET_VOICE_SETTINGS
    let authn = client.request(
        "AUTHENTICATE",
        json!({ "access_token": active_access }),
        Duration::from_secs(10),
    )?;
    if let Some((code, msg)) = rpc_err(&authn) {
        return Err(format!("[4] AUTHENTICATE ERROR code={code:?} message={msg}"));
    }
    let authn_scopes = authn.pointer("/data/scopes").cloned().unwrap_or(Value::Null);
    let same_user = authn.pointer("/data/user/id").and_then(Value::as_str) == Some(own_id.as_str());
    println!("[4] AUTHENTICATE ok: same_user={same_user}, scopes={authn_scopes}");

    let vs = client.request("GET_VOICE_SETTINGS", json!({}), Duration::from_secs(10))?;
    if let Some((code, msg)) = rpc_err(&vs) {
        return Err(format!("[4] GET_VOICE_SETTINGS ERROR code={code:?} message={msg}"));
    }
    let orig_mute = vs.pointer("/data/mute").and_then(Value::as_bool);
    let orig_deaf = vs.pointer("/data/deaf").and_then(Value::as_bool);
    let orig_input_vol = vs.pointer("/data/input/volume").and_then(Value::as_f64);
    let orig_output_vol = vs.pointer("/data/output/volume").and_then(Value::as_f64);
    let mode_type = vs.pointer("/data/mode/type").and_then(Value::as_str);
    println!(
        "[4/6] GET_VOICE_SETTINGS ok: mute={orig_mute:?}, deaf={orig_deaf:?}, mode={mode_type:?}, input_vol={orig_input_vol:?}, output_vol={orig_output_vol:?}"
    );

    // Test 5: SUBSCRIBE global voice events
    for evt in ["VOICE_SETTINGS_UPDATE", "VOICE_CHANNEL_SELECT", "VOICE_CONNECTION_STATUS"] {
        let r = client.subscribe(evt, None, Duration::from_secs(10))?;
        match rpc_err(&r) {
            Some((c, m)) => println!("[5] SUBSCRIBE {evt} ERROR code={c:?} msg={m}"),
            None => println!("[5] SUBSCRIBE {evt} ok"),
        }
    }

    // Test 7 & 8: GET_SELECTED_VOICE_CHANNEL (anonymized!)
    let ch = client.request("GET_SELECTED_VOICE_CHANNEL", json!({}), Duration::from_secs(10))?;
    let channel_id = ch.pointer("/data/id").and_then(Value::as_str).map(str::to_string);
    if let Some(cid) = channel_id.as_deref() {
        let count = ch.pointer("/data/voice_states").and_then(Value::as_array).map_or(0, Vec::len);
        let self_vs = ch.pointer("/data/voice_states").and_then(Value::as_array).and_then(|arr| {
            arr.iter()
                .find(|s| s.pointer("/user/id").and_then(Value::as_str) == Some(own_id.as_str()))
        });
        let self_mute =
            self_vs.and_then(|s| s.pointer("/voice_state/self_mute").and_then(Value::as_bool));
        let server_mute =
            self_vs.and_then(|s| s.pointer("/voice_state/mute").and_then(Value::as_bool));
        println!(
            "[7/8] In voice channel: members={count}, own_self_mute={self_mute:?}, own_server_mute={server_mute:?}"
        );
        for evt in [
            "VOICE_STATE_CREATE",
            "VOICE_STATE_UPDATE",
            "VOICE_STATE_DELETE",
            "SPEAKING_START",
            "SPEAKING_STOP",
        ] {
            let r = client.subscribe(
                evt,
                Some(json!({ "channel_id": cid })),
                Duration::from_secs(10),
            )?;
            match rpc_err(&r) {
                Some((c, m)) => println!("[8/9] SUBSCRIBE {evt} ERROR code={c:?} msg={m}"),
                None => println!("[8/9] SUBSCRIBE {evt} ok"),
            }
        }
    } else {
        println!("[7] Not currently in a voice channel (voice_states/speaking tests skipped)");
    }

    // Test 9: Listen for live events (anonymized)
    if opts.listen_secs > 0 {
        println!(
            "[9] Listening for {}s... (speak now to test SPEAKING_START/STOP; toggle mute only if comfortable)",
            opts.listen_secs
        );
        let deadline = Instant::now() + Duration::from_secs(opts.listen_secs);
        let mut self_spoke = 0u32;
        let mut other_spoke = 0u32;
        let mut vs_updates = 0u32;
        while Instant::now() < deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            if let Some((OP_FRAME, msg)) = client.recv(left.min(Duration::from_millis(500)))? {
                match msg.get("evt").and_then(Value::as_str) {
                    Some("SPEAKING_START") => {
                        let is_self = msg.pointer("/data/user_id").and_then(Value::as_str)
                            == Some(own_id.as_str());
                        if is_self {
                            self_spoke += 1;
                        } else {
                            other_spoke += 1;
                        }
                        println!("  evt SPEAKING_START (is_self={is_self})");
                    }
                    Some("SPEAKING_STOP") => {
                        let is_self = msg.pointer("/data/user_id").and_then(Value::as_str)
                            == Some(own_id.as_str());
                        println!("  evt SPEAKING_STOP (is_self={is_self})");
                    }
                    Some("VOICE_SETTINGS_UPDATE") => {
                        vs_updates += 1;
                        let keys: Vec<&str> = msg
                            .get("data")
                            .and_then(Value::as_object)
                            .map(|o| o.keys().map(String::as_str).collect())
                            .unwrap_or_default();
                        let m = msg.pointer("/data/mute").and_then(Value::as_bool);
                        let d = msg.pointer("/data/deaf").and_then(Value::as_bool);
                        println!("  evt VOICE_SETTINGS_UPDATE mute={m:?} deaf={d:?} keys={keys:?}");
                    }
                    Some("VOICE_CONNECTION_STATUS") => {
                        let st = msg.pointer("/data/state").and_then(Value::as_str);
                        let ping = msg.pointer("/data/average_ping").and_then(Value::as_f64);
                        println!("  evt VOICE_CONNECTION_STATUS state={st:?} avg_ping={ping:?}");
                    }
                    Some(
                        other
                        @ ("VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" | "VOICE_STATE_DELETE"),
                    ) => {
                        let sm =
                            msg.pointer("/data/voice_state/self_mute").and_then(Value::as_bool);
                        let m = msg.pointer("/data/voice_state/mute").and_then(Value::as_bool);
                        let sp = msg.pointer("/data/voice_state/suppress").and_then(Value::as_bool);
                        println!("  evt {other} self_mute={sm:?} mute={m:?} suppress={sp:?}");
                    }
                    Some("VOICE_CHANNEL_SELECT") => {
                        let has = msg.pointer("/data/channel_id").is_some_and(|v| !v.is_null());
                        println!("  evt VOICE_CHANNEL_SELECT in_channel={has}");
                    }
                    _ => {}
                }
            }
        }
        println!(
            "[9] Summary: self_speaking_starts={self_spoke}, other_speaking_starts={other_spoke}, voice_settings_updates={vs_updates}"
        );
    }

    // Test 10: Safe write checks (NEVER unmute if owner was muted!)
    if !opts.skip_write {
        if orig_mute == Some(false) {
            println!("[10] Owner is unmuted -> momentary mute -> 500ms -> restore unmuted");
            let r1 = client.request(
                "SET_VOICE_SETTINGS",
                json!({ "mute": true }),
                Duration::from_secs(5),
            )?;
            println!(
                "  SET mute=true err={:?} data_mute={:?}",
                rpc_err(&r1),
                r1.pointer("/data/mute")
            );
            std::thread::sleep(Duration::from_millis(500));
            let r2 = client.request(
                "SET_VOICE_SETTINGS",
                json!({ "mute": false }),
                Duration::from_secs(5),
            )?;
            println!(
                "  SET mute=false err={:?} data_mute={:?}",
                rpc_err(&r2),
                r2.pointer("/data/mute")
            );
        } else if let Some(vol) = orig_input_vol {
            let next = if vol >= 99.0 { vol - 1.0 } else { vol + 1.0 };
            println!(
                "[10] Owner is muted (or unknown) -> NOT unmuting; nudging input.volume {vol:.1} -> {next:.1} -> {vol:.1}"
            );
            let r1 = client.request(
                "SET_VOICE_SETTINGS",
                json!({ "input": { "volume": next } }),
                Duration::from_secs(5),
            )?;
            println!(
                "  SET input.volume err={:?} got={:?}",
                rpc_err(&r1),
                r1.pointer("/data/input/volume")
            );
            std::thread::sleep(Duration::from_millis(400));
            let r2 = client.request(
                "SET_VOICE_SETTINGS",
                json!({ "input": { "volume": vol } }),
                Duration::from_secs(5),
            )?;
            println!(
                "  RESTORE input.volume err={:?} got={:?}",
                rpc_err(&r2),
                r2.pointer("/data/input/volume")
            );
        }
        // Check error 4010 on self with SET_USER_VOICE_SETTINGS (keep mute unchanged, no volume change).
        if let Some(m) = orig_mute {
            let r = client.request(
                "SET_USER_VOICE_SETTINGS",
                json!({ "user_id": own_id, "mute": m }),
                Duration::from_secs(5),
            )?;
            println!("[10] SET_USER_VOICE_SETTINGS on self: err={:?}", rpc_err(&r));
        }
    }

    // Bonus #13: read-only GET_SOUNDBOARD_SOUNDS
    let sb = client.request("GET_SOUNDBOARD_SOUNDS", json!({}), Duration::from_secs(5))?;
    match rpc_err(&sb) {
        Some((c, m)) => println!("[13] GET_SOUNDBOARD_SOUNDS ERROR code={c:?} msg={m}"),
        None => {
            let count = sb.pointer("/data/sounds").and_then(Value::as_array).map_or(0, Vec::len);
            println!("[13] GET_SOUNDBOARD_SOUNDS ok: count={count}");
        }
    }

    // Optional Test 12b: revoke and verify invalid_grant on refresh
    if opts.revoke
        && let Some(rt) = active_refresh.as_deref()
    {
        let (rs, rj) = post_form(REVOKE_URL, &[("token", rt), ("client_id", &opts.client_id)])?;
        println!("[12b] Revoke: HTTP {rs} err={:?}", rj.get("error"));
        let (rs2, rj2) = post_form(
            TOKEN_URL,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &opts.client_id),
                ("refresh_token", rt),
            ],
        )?;
        println!(
            "[12b] Refresh after revoke: HTTP {rs2} error={:?} desc={:?}",
            rj2.get("error"),
            rj2.get("error_description")
        );
    }

    Ok(())
}
