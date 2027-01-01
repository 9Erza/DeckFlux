//! Windows message pipes. One request in flight, one complete snapshot per reply.
use super::*;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use windows::Win32::{
    Foundation::{HANDLE, HLOCAL, LocalFree},
    Security::{
        Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT},
        *,
    },
    Storage::FileSystem::SECURITY_SQOS_PRESENT,
    System::Pipes::{PIPE_NOWAIT, PIPE_READMODE_MESSAGE, SetNamedPipeHandleState},
};

#[cfg(not(test))]
const PIPE: &str = r"\\.\pipe\DeckFlux.OBS.v1";
#[cfg(test)]
const PIPE: &str = r"\\.\pipe\DeckFlux.OBS.test";
const OFFLINE: &str = "error.obsUnreachable";
const INVALID: &str = "error.obsProtocol";

fn configure(file: &File) -> windows::core::Result<()> {
    let pipe = HANDLE(file.as_raw_handle());
    let mut buffer = [0usize; 32];
    let mut len = 0;
    let mut owner = PSID::default();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the aligned buffer holds TOKEN_USER and the maximum SID. The process
    // token pseudo-handle is borrowed. Both SIDs live until after EqualSid.
    unsafe {
        GetTokenInformation(
            HANDLE(-4isize as _),
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            std::mem::size_of_val(&buffer) as u32,
            &mut len,
        )?;
        GetSecurityInfo(
            pipe,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut sd),
        )
        .ok()?;
        let same = EqualSid(owner, (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid);
        LocalFree(Some(HLOCAL(sd.0)));
        same?;
        SetNamedPipeHandleState(pipe, Some(&(PIPE_NOWAIT | PIPE_READMODE_MESSAGE)), None, None)
    }
}

struct Frame<'a>(&'a [u8]);
impl Frame<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let (part, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(part)
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn flag(&mut self) -> Option<bool> {
        match self.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    fn number(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn float(&mut self) -> Option<f32> {
        let v = f32::from_bits(self.number()?);
        (v.is_finite() && v >= 0.).then_some(v)
    }
    fn name(&mut self) -> Option<String> {
        let n = u16::from_le_bytes(self.take(2)?.try_into().ok()?) as usize;
        if n > 1024 {
            return None;
        }
        let s = std::str::from_utf8(self.take(n)?).ok()?;
        (!s.contains('\0')).then(|| s.to_owned())
    }
    fn time(&mut self) -> Option<u64> {
        let ms = u64::from_le_bytes(self.take(8)?.try_into().ok()?);
        (ms <= i64::MAX as u64).then_some(ms)
    }
    fn decode(mut self, meters: bool) -> Option<(ObsState, bool, u32, u32)> {
        if self.take(3)? != b"DF1" {
            return None;
        }
        let ok = self.flag()?;
        let before = self.number()?;
        let after = self.number()?;
        let flags = self.byte()?;
        if flags > 63 {
            return None;
        }
        let recording_ms = self.time()?;
        self.take(8)?;
        let mut state = ObsState {
            native: true,
            connected: true,
            recording: flags & 1 != 0,
            recording_paused: flags & 2 != 0,
            streaming: flags & 4 != 0,
            replay: flags & 8 != 0,
            virtual_cam: flags & 16 != 0,
            studio_mode: flags & 32 != 0,
            recording_ms,
            streaming_ms: self.time()?,
            total_frames: self.number()?,
            skipped_frames: self.number()?,
            scene: self.name()?,
            ..Default::default()
        };
        while !self.0.is_empty() {
            let tag = self.byte()?;
            let name = self.name()?;
            match tag {
                b'S' => state.scenes.push(name),
                b'V' => {
                    state.scene_items.insert(name, self.flag()?);
                }
                b'I' => {
                    let input = InputState {
                        name,
                        kind: self.name()?,
                        muted: self.flag()?,
                        volume: self.float()?,
                    };
                    let level = self.float()?;
                    if meters {
                        state.levels.insert(input.name.clone(), level);
                    }
                    state.inputs.push(input);
                }
                _ => return None,
            }
        }
        Some((state, ok, before, after))
    }
}

pub(super) struct Bridge {
    file: File,
    pub state: ObsState,
    saved: u32,
    buffer: Vec<u8>,
}

impl Bridge {
    pub fn open() -> Result<Self, &'static str> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_SQOS_PRESENT.0)
            .open(PIPE)
            .map_err(|_| OFFLINE)?;
        configure(&file).map_err(|_| INVALID)?;
        let mut bridge =
            Self { file, state: ObsState::default(), saved: 0, buffer: vec![0; 65536] };
        bridge.exchange(b'?', "", 0., false)?;
        Ok(bridge)
    }

    fn exchange(
        &mut self,
        op: u8,
        name: &str,
        volume: f32,
        meters: bool,
    ) -> Result<(), &'static str> {
        if name.len() > 1024
            || name.contains('\0')
            || !volume.is_finite()
            || (b"SMAV".contains(&op) && name.is_empty())
        {
            return Err("error.obsTarget");
        }
        let mut msg = vec![b'D', b'F', b'1', op, meters as u8];
        msg.extend(volume.to_le_bytes());
        msg.extend(name.as_bytes());
        if self.file.write(&msg).map_err(|_| OFFLINE)? != msg.len() {
            return Err(OFFLINE);
        }
        let deadline = Instant::now() + Duration::from_millis(750);
        let n = loop {
            match self.file.read(&mut self.buffer) {
                Ok(0) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
                Ok(0) => return Err(OFFLINE),
                Ok(n) => break n,
                Err(e) if e.raw_os_error() == Some(232) && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(2))
                }
                Err(_) => return Err(OFFLINE),
            }
        };
        let (mut fresh, ok, before, after) =
            Frame(&self.buffer[..n]).decode(meters).ok_or(INVALID)?;
        fresh.save = self.state.save;
        if op == b'F' {
            self.saved = before;
            fresh.save = if ok { Save::Pending(Instant::now()) } else { Save::Failed };
        }
        fresh.save.check(after != self.saved, fresh.replay);
        self.saved = after;
        self.state = fresh;
        if ok { Ok(()) } else { Err("error.obsTarget") }
    }

    pub fn action(&mut self, command: Obs, name: &str, meters: bool) -> Result<(), &'static str> {
        let op = match command {
            Obs::Mute => b'M',
            Obs::Scene => b'S',
            Obs::Source => b'V',
            Obs::Record => b'R',
            Obs::PauseRecording => b'P',
            Obs::Stream => b'L',
            Obs::Replay => b'B',
            Obs::SaveReplay => {
                if matches!(self.state.save, Save::Pending(_)) {
                    return Err("error.obsPending");
                }
                b'F'
            }
            Obs::VirtualCamera => b'C',
            Obs::StudioTransition => b'T',
            Obs::Level => b'?',
        };
        self.exchange(op, if b"MSV".contains(&op) { name } else { "" }, 0., meters)
    }

    pub fn direct(&mut self, command: Obs, name: &str) -> Result<(), ExecuteError> {
        self.action(command, name, false)?;
        if command == Obs::SaveReplay {
            while matches!(self.state.save, Save::Pending(_)) {
                thread::sleep(Duration::from_millis(100));
                self.exchange(b'?', "", 0., false)?;
            }
            if !matches!(self.state.save, Save::Confirmed(_)) {
                return Err("error.obsTimeout".into());
            }
        }
        Ok(())
    }

    pub fn run(
        mut self,
        stop: &AtomicBool,
        meters: &AtomicBool,
        state: &Mutex<ObsState>,
        changed: &AtomicU64,
        rx: &Receiver<Queued>,
    ) {
        let mut saving = None;
        while !stop.load(Ordering::Relaxed) {
            finish_save(&mut saving, self.state.save);
            {
                let mut last = lock(state);
                if *last != self.state {
                    *last = self.state.clone();
                    changed.fetch_add(1, Ordering::Relaxed);
                }
            }
            let levels = meters.load(Ordering::Relaxed);
            let delay =
                if levels || matches!(self.state.save, Save::Pending(_)) { 90 } else { 200 };
            let (result, reply) = match rx.recv_timeout(Duration::from_millis(delay)) {
                Ok((at, req)) if at.elapsed() > MAX_AGE || stop.load(Ordering::Relaxed) => {
                    drop(req);
                    continue;
                }
                Ok((_, Request::Action { command, name, reply })) => {
                    let result = self.action(command, &name, levels);
                    if command == Obs::SaveReplay && result.is_ok() {
                        saving = Some(reply);
                        continue;
                    }
                    (result, Some(reply))
                }
                Ok((_, Request::AdjustVolume { input, delta, reply })) => {
                    let Some(current) = self.state.input(&input) else {
                        let _ = reply.send(Err("error.obsTarget".into()));
                        continue;
                    };
                    (
                        self.exchange(b'A', &input, (current.volume + delta).clamp(0., 1.), levels),
                        Some(reply),
                    )
                }
                Ok((_, Request::StepScene { direction, reply })) => {
                    let list = &self.state.scenes;
                    let Some(i) = list.iter().position(|v| v == &self.state.scene) else {
                        let _ = reply.send(Err("error.obsTarget".into()));
                        continue;
                    };
                    let name = list
                        [(i as i64 + i64::from(direction)).rem_euclid(list.len() as i64) as usize]
                        .clone();
                    (self.action(Obs::Scene, &name, levels), Some(reply))
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) => (self.exchange(b'?', "", 0., levels), None),
            };
            if let Some(reply) = reply {
                let _ = reply.send(result.map_err(String::from));
            }
            if matches!(result, Err(OFFLINE | INVALID)) {
                break;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_frames() {
        let mut frame = [0u8; 48];
        frame[..4].copy_from_slice(b"DF1\x01");
        assert!(Frame(&frame[..47]).decode(true).is_some());
        for size in 0..47 {
            assert!(Frame(&frame[..size]).decode(true).is_none());
        }
        assert!(Frame(&frame).decode(true).is_none());
        assert!(Frame(&f32::NAN.to_le_bytes()).float().is_none());
        assert!(Frame(&[1, 0, 255]).name().is_none());
    }
    #[test]
    #[ignore = "run obs-bridge/build.ps1 -Test"]
    fn bridge_host() {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        let exe = std::env::var("DECKFLUX_TEST_HOST").unwrap();
        let mut host = Command::new(&exe)
            .current_dir(std::path::Path::new(&exe).parent().unwrap())
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        println!("host {} client {}", host.id(), std::process::id());
        let connect = || {
            let start = Instant::now();
            loop {
                match Bridge::open() {
                    Ok(b) => break b,
                    Err(e) if start.elapsed() > Duration::from_secs(3) => panic!("{e}"),
                    _ => thread::sleep(Duration::from_millis(50)),
                }
            }
        };
        let mut b = connect();
        assert!(Bridge::open().is_err());
        assert!(!b.state.input("Test").unwrap().muted);
        b.action(Obs::Mute, "Test", true).unwrap();
        assert!(b.state.input("Test").unwrap().muted);
        b.action(Obs::Mute, "Test", true).unwrap();
        thread::sleep(Duration::from_millis(120));
        b.exchange(b'A', "Test", 0.5, true).unwrap();
        assert_eq!(b.state.input("Test").unwrap().volume, 0.5);
        assert!(b.state.levels["Test"] > 0.1, "{:?}", b.state.levels);
        b.exchange(b'?', "", 0., false).unwrap();
        assert!(b.state.levels.is_empty());
        assert!(b.action(Obs::SaveReplay, "", false).is_err());
        assert_eq!(b.state.save, Save::Failed);
        b.action(Obs::Replay, "", false).unwrap();
        b.action(Obs::SaveReplay, "", false).unwrap();
        assert!(matches!(b.state.save, Save::Confirmed(_)));
        b.action(Obs::SaveReplay, "", false).unwrap();
        assert!(matches!(b.state.save, Save::Pending(_)));
        assert!(b.action(Obs::SaveReplay, "", false).is_err());
        let mut times = vec![];
        for _ in 0..100 {
            let start = Instant::now();
            b.exchange(b'?', "", 0., true).unwrap();
            times.push(start.elapsed().as_micros());
        }
        times.sort();
        println!("round trip median {} p95 {} us", times[50], times[94]);
        // An unknown opcode must disconnect the client and leave state intact.
        b.file.write_all(b"DF1X\0\0\0\0\0").unwrap();
        thread::sleep(Duration::from_millis(100));
        assert!(b.exchange(b'?', "", 0., false).is_err());
        drop(b);
        let mut b = connect();
        assert!(b.state.replay);
        b.action(Obs::Replay, "", false).unwrap();
        assert!(!b.state.replay);
        let bench = std::env::var_os("DECKFLUX_BENCH").is_some();
        if bench {
            for on in [false, true] {
                println!("meters {on}");
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(15) {
                    b.exchange(b'?', "", 0., on).unwrap();
                    thread::sleep(Duration::from_millis(if on { 90 } else { 200 }));
                }
            }
        }
        drop(b);
        if bench {
            println!("idle");
            thread::sleep(Duration::from_secs(15));
        }
        // A connected client that stops reading must not stall shutdown.
        let mut slow = connect();
        slow.file.write_all(b"DF1?\0\0\0\0\0").unwrap();
        drop(host.stdin.take());
        assert!(host.wait().unwrap().success());
        assert!(slow.exchange(b'?', "", 0., false).is_err());
    }
}
