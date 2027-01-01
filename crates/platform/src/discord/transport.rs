//! Local Discord IPC transport (Named Pipe on Windows, Unix domain socket elsewhere)
//! and OAuth2 PKCE S256 generation using only OS randomness.

use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;

const MAX_FRAME_BYTES: usize = 1024 * 1024;

pub fn encode_frame(op: u32, payload: &Value) -> Result<Vec<u8>, String> {
    let body = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    if body.len() > MAX_FRAME_BYTES {
        return Err("error.discordProtocol".into());
    }
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    Ok(frame)
}

pub fn decode_header(header: [u8; 8]) -> Result<(u32, usize), &'static str> {
    let op = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if len > MAX_FRAME_BYTES {
        return Err("error.discordProtocol");
    }
    Ok((op, len))
}

#[cfg(windows)]
fn random_bytes(out: &mut [u8]) -> Result<(), &'static str> {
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
    // SAFETY: `out` is valid for writes and a null handle selects the OS CSPRNG.
    let status = unsafe {
        BCryptGenRandom(
            core::ptr::null_mut(),
            out.as_mut_ptr(),
            out.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status == 0 { Ok(()) } else { Err("error.discordAuth") }
}

#[cfg(unix)]
fn random_bytes(out: &mut [u8]) -> Result<(), &'static str> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(out))
        .map_err(|_| "error.discordAuth")
}

/// Generates a PKCE `(verifier, challenge)` pair using S256.
pub fn make_pkce() -> Result<(String, String), &'static str> {
    let mut raw = [0u8; 64];
    random_bytes(&mut raw)?;
    let verifier = URL_SAFE_NO_PAD.encode(raw);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    Ok((verifier, challenge))
}

#[cfg(any(windows, test))]
pub fn is_discord_exe_name(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "discord.exe" | "discordptb.exe" | "discordcanary.exe" | "discorddevelopment.exe"
    )
}

#[cfg(windows)]
mod platform {
    use std::{
        fs::{File, OpenOptions},
        io::{self, Read, Write},
        os::windows::io::AsRawHandle,
        path::Path,
        time::{Duration, Instant},
    };
    use windows::{
        Win32::{
            Foundation::{CloseHandle, HANDLE},
            Security::{EqualSid, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser},
            System::{
                Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe},
                Threading::{
                    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
                    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
                },
            },
        },
        core::PWSTR,
    };

    struct OwnedHandle(HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            // SAFETY: handle was returned by Win32 and is owned here.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    fn token_user_sid(token: HANDLE) -> io::Result<Vec<u8>> {
        let mut needed = 0u32;
        // SAFETY: querying required buffer size for TokenUser.
        let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
        if needed == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = vec![0u8; needed as usize];
        // SAFETY: `buf` has `needed` bytes for TOKEN_USER.
        unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(buf.as_mut_ptr().cast()),
                needed,
                &mut needed,
            )
            .map_err(|e| io::Error::other(e.to_string()))?;
        }
        Ok(buf)
    }

    fn same_user_as_current(process: HANDLE) -> io::Result<bool> {
        let mut own_tok = HANDLE::default();
        let mut peer_tok = HANDLE::default();
        // SAFETY: opening process tokens with read-only TOKEN_QUERY.
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut own_tok)
                .map_err(|e| io::Error::other(e.to_string()))?;
        }
        let _own_guard = OwnedHandle(own_tok);
        unsafe {
            OpenProcessToken(process, TOKEN_QUERY, &mut peer_tok)
                .map_err(|e| io::Error::other(e.to_string()))?;
        }
        let _peer_guard = OwnedHandle(peer_tok);
        let own_buf = token_user_sid(own_tok)?;
        let peer_buf = token_user_sid(peer_tok)?;
        // SAFETY: buffers hold valid TOKEN_USER structs returned by GetTokenInformation.
        unsafe {
            let own_sid = (*own_buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            let peer_sid = (*peer_buf.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            Ok(EqualSid(own_sid, peer_sid).is_ok())
        }
    }

    pub(super) fn verify_peer(file: &File) -> io::Result<()> {
        let mut pid = 0u32;
        // SAFETY: `file` handle is open and valid.
        unsafe {
            GetNamedPipeServerProcessId(HANDLE(file.as_raw_handle()), &mut pid)
                .map_err(|e| io::Error::other(e.to_string()))?;
        }
        if pid == 0 || pid == std::process::id() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "unexpected pipe peer"));
        }
        // SAFETY: opening server process strictly for limited identity queries.
        let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
            .map_err(|e| io::Error::other(e.to_string()))?;
        let _proc_guard = OwnedHandle(proc_handle);
        if !same_user_as_current(proc_handle)? {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "pipe user mismatch"));
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` is writable for `len` u16 code units.
        unsafe {
            QueryFullProcessImageNameW(
                proc_handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .map_err(|e| io::Error::other(e.to_string()))?;
        }
        let exe = String::from_utf16_lossy(&buf[..len as usize]);
        let name = Path::new(&exe).file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !super::is_discord_exe_name(name) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "pipe peer is not Discord",
            ));
        }
        Ok(())
    }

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
                    Ok(file) => match verify_peer(&file) {
                        Ok(()) => return Ok(Self { file, index }),
                        Err(e) => last = Some(e),
                    },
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
                    return if done == 0 {
                        Ok(false)
                    } else {
                        Err(io::Error::new(io::ErrorKind::TimedOut, "partial frame timeout"))
                    };
                } else {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            Ok(true)
        }
    }
}

#[cfg(unix)]
mod platform {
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
            use std::os::unix::fs::MetadataExt;
            let own_uid = std::fs::metadata("/proc/self").ok().map(|m| m.uid());
            let mut last = None;
            for dir in socket_dirs() {
                for index in 0..10 {
                    let path = dir.join(format!("discord-ipc-{index}"));
                    let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
                    if meta.file_type().is_symlink() || own_uid.is_some_and(|uid| meta.uid() != uid)
                    {
                        continue;
                    }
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
                            return if done == 0 {
                                Ok(false)
                            } else {
                                Err(io::Error::new(
                                    io::ErrorKind::TimedOut,
                                    "partial frame timeout",
                                ))
                            };
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok(true)
        }
    }
}

pub struct Connection {
    pipe: platform::Pipe,
}

impl Connection {
    pub fn open() -> Result<Self, &'static str> {
        let pipe = platform::Pipe::open().map_err(|_| "error.discordOffline")?;
        Ok(Self { pipe })
    }

    pub fn index(&self) -> u8 {
        self.pipe.index
    }

    pub fn send(&mut self, op: u32, payload: &Value) -> Result<(), &'static str> {
        let frame = encode_frame(op, payload).map_err(|_| "error.discordProtocol")?;
        self.pipe.write_all(&frame).map_err(|_| "error.discordOffline")
    }

    /// Reads one frame up to `timeout`, replying to `PING` automatically.
    /// Returns `Ok(None)` when no frame arrived before the timeout.
    pub fn recv(&mut self, timeout: Duration) -> Result<Option<(u32, Value)>, &'static str> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let mut header = [0u8; 8];
            let got = self
                .pipe
                .read_exact_timeout(&mut header, left)
                .map_err(|_| "error.discordOffline")?;
            if !got {
                return Ok(None);
            }
            let (op, len) = decode_header(header)?;
            let mut body = vec![0u8; len];
            if !self
                .pipe
                .read_exact_timeout(&mut body, Duration::from_secs(5))
                .map_err(|_| "error.discordOffline")?
            {
                return Err("error.discordOffline");
            }
            let value: Value =
                serde_json::from_slice(&body).map_err(|_| "error.discordProtocol")?;
            if op == OP_PING {
                let _ = self.send(OP_PONG, &value);
                continue;
            }
            if op == OP_PONG {
                continue;
            }
            return Ok(Some((op, value)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn encodes_and_decodes_frame_header() {
        let payload = json!({ "v": 1, "client_id": "123" });
        let bytes = encode_frame(OP_HANDSHAKE, &payload).unwrap();
        let header: [u8; 8] = bytes[..8].try_into().unwrap();
        let (op, len) = decode_header(header).unwrap();
        assert_eq!(op, OP_HANDSHAKE);
        assert_eq!(len, bytes.len() - 8);
        assert_eq!(serde_json::from_slice::<Value>(&bytes[8..]).unwrap(), payload);
    }

    #[test]
    fn rejects_oversized_frame() {
        let mut header = [0u8; 8];
        header[0..4].copy_from_slice(&OP_FRAME.to_le_bytes());
        header[4..8].copy_from_slice(&(2 * 1024 * 1024u32).to_le_bytes());
        assert_eq!(decode_header(header), Err("error.discordProtocol"));
    }

    #[test]
    fn generates_valid_pkce_s256_pair() {
        let (verifier, challenge) = make_pkce().unwrap();
        assert!((43..=128).contains(&verifier.len()));
        assert_eq!(challenge, URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())));
    }

    #[test]
    fn accepts_only_discord_executable_names() {
        assert!(is_discord_exe_name("Discord.exe"));
        assert!(is_discord_exe_name("discordptb.exe"));
        assert!(is_discord_exe_name("DiscordCanary.exe"));
        assert!(!is_discord_exe_name("evil.exe"));
        assert!(!is_discord_exe_name("discord.exe.bat"));
    }

    #[cfg(windows)]
    #[test]
    fn rejects_pipe_served_by_non_discord_process() {
        use std::fs::OpenOptions;
        use windows::{
            Win32::{
                Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
                Storage::FileSystem::PIPE_ACCESS_DUPLEX,
                System::Pipes::{CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT},
            },
            core::PCWSTR,
        };
        let name = format!(r"\\.\pipe\deckflux-test-ipc-{}", std::process::id());
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: local test pipe owned by this process and closed below.
        let server = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                1024,
                1024,
                0,
                None,
            )
        };
        assert_ne!(server, INVALID_HANDLE_VALUE);
        let client = OpenOptions::new().read(true).write(true).open(&name).unwrap();
        let err = platform::verify_peer(&client).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        drop(client);
        let _ = unsafe { CloseHandle(server) };
    }
}
