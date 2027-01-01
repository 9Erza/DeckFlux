//! Media sessions that Windows publishes (GSMTC): what is playing, how far it
//! is, and the controls. One worker polls while a key or dial asks for it.

use std::{sync::atomic::AtomicU64, time::Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    /// The application that publishes the session.
    pub source: String,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    /// When the position was read, for moving it on between polls.
    pub at: Option<Instant>,
}

impl MediaState {
    pub fn has_session(&self) -> bool {
        !self.title.is_empty() || self.playing
    }

    /// How far it is now, between the worker's polls.
    pub fn position_now(&self) -> u64 {
        let extra =
            if self.playing { self.at.map_or(0, |at| at.elapsed().as_millis() as u64) } else { 0 };
        let position = self.position_ms.saturating_add(extra);
        if self.duration_ms > 0 { position.min(self.duration_ms) } else { position }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaCommand {
    Toggle,
    Next,
    Previous,
    /// Moves the position by this many milliseconds.
    SeekBy(i64),
}

pub fn state() -> MediaState {
    imp::state()
}

pub fn set_wanted(on: bool, changed: std::sync::Arc<AtomicU64>) {
    imp::set_wanted(on, changed);
}

pub fn command(command: MediaCommand) -> Result<(), String> {
    imp::command(command)
}

#[cfg(windows)]
mod imp {
    use std::{
        sync::{
            Arc, Mutex, MutexGuard, OnceLock,
            atomic::{AtomicBool, AtomicU64, Ordering},
            mpsc::{RecvTimeoutError, Sender, SyncSender, sync_channel},
        },
        thread,
        time::{Duration, Instant},
    };

    use ::windows::{
        Media::Control::{
            GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };

    use super::{MediaCommand, MediaState};

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|e| e.into_inner())
    }

    enum Operation {
        Command { command: MediaCommand, reply: SyncSender<Result<(), String>> },
    }

    struct Worker {
        stop: Arc<AtomicBool>,
        tx: Sender<Operation>,
    }

    struct Global {
        state: Mutex<MediaState>,
        worker: Mutex<Option<Worker>>,
    }

    fn global() -> &'static Global {
        static GLOBAL: OnceLock<Global> = OnceLock::new();
        GLOBAL.get_or_init(|| Global {
            state: Mutex::new(MediaState::default()),
            worker: Mutex::new(None),
        })
    }

    pub fn state() -> MediaState {
        lock(&global().state).clone()
    }

    pub fn set_wanted(on: bool, changed: Arc<AtomicU64>) {
        let shared = global();
        let mut worker = lock(&shared.worker);
        if on {
            if worker.is_some() {
                return;
            }
            let stop = Arc::new(AtomicBool::new(false));
            let (tx, rx) = std::sync::mpsc::channel();
            *worker = Some(Worker { stop: stop.clone(), tx });
            drop(worker);
            let _ = thread::Builder::new()
                .name("deckflux-media".into())
                .spawn(move || worker_loop(stop, changed, global(), rx));
        } else if let Some(worker) = worker.take() {
            worker.stop.store(true, Ordering::Relaxed);
            let empty = MediaState::default();
            let mut guard = lock(&shared.state);
            if *guard != empty {
                *guard = empty;
                changed.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub fn command(command: MediaCommand) -> Result<(), String> {
        let tx = {
            let worker = lock(&global().worker);
            worker.as_ref().map(|w| w.tx.clone())
        };
        let tx = tx.ok_or_else(|| "error.mediaUnavailable".to_string())?;
        let (reply, rx) = sync_channel(1);
        tx.send(Operation::Command { command, reply })
            .map_err(|_| "error.mediaUnavailable".to_string())?;
        rx.recv_timeout(Duration::from_millis(1500))
            .map_err(|_| "error.mediaUnavailable".to_string())?
    }

    struct WindowsMedia {
        manager: Manager,
    }

    fn media_error(_: ::windows::core::Error) -> String {
        "error.mediaUnavailable".into()
    }

    impl WindowsMedia {
        fn open() -> Option<Self> {
            // SAFETY: plain COM setup for this thread.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let manager = Manager::RequestAsync().ok()?.get().ok()?;
            Some(Self { manager })
        }

        fn current(&self) -> Option<Session> {
            let current = self.manager.GetCurrentSession().ok();
            if current.as_ref().is_some_and(playing) {
                return current;
            }
            if let Ok(sessions) = self.manager.GetSessions() {
                for session in sessions {
                    if playing(&session) {
                        return Some(session);
                    }
                }
            }
            current
        }

        fn read(&self) -> MediaState {
            let Some(session) = self.current() else { return MediaState::default() };
            self.read_session(&session).unwrap_or_default()
        }

        fn read_session(&self, session: &Session) -> Option<MediaState> {
            let source =
                session.SourceAppUserModelId().ok().map(|id| id.to_string()).unwrap_or_default();
            let properties = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
            let title = properties.Title().ok()?.to_string();
            let artist = properties.Artist().ok()?.to_string();
            let status = session.GetPlaybackInfo().ok().and_then(|info| info.PlaybackStatus().ok());
            let playing = status == Some(Status::Playing);
            let (position_ms, duration_ms) = session
                .GetTimelineProperties()
                .ok()
                .map(|timeline| {
                    let start = timeline.StartTime().map(|v| v.Duration).unwrap_or(0);
                    let end = timeline.EndTime().map(|v| v.Duration).unwrap_or(0);
                    let position = timeline.Position().map(|v| v.Duration).unwrap_or(0);
                    let start = start.min(position);
                    let position_ms = ((position - start).max(0) / 10_000) as u64;
                    let duration_ms = ((end - start).max(0) / 10_000) as u64;
                    (position_ms, duration_ms)
                })
                .unwrap_or((0, 0));
            Some(MediaState {
                title,
                artist,
                source,
                playing,
                position_ms,
                duration_ms,
                at: Some(Instant::now()),
            })
        }

        fn run(&self, command: MediaCommand, state: &Mutex<MediaState>) -> Result<(), String> {
            let session = self.current().ok_or_else(|| "error.notPlaying".to_string())?;
            match command {
                MediaCommand::Toggle => {
                    let ok = session
                        .TryTogglePlayPauseAsync()
                        .map_err(media_error)?
                        .get()
                        .map_err(media_error)?;
                    if ok { Ok(()) } else { Err("error.mediaUnavailable".into()) }
                }
                MediaCommand::Next => {
                    let ok = session
                        .TrySkipNextAsync()
                        .map_err(media_error)?
                        .get()
                        .map_err(media_error)?;
                    if ok { Ok(()) } else { Err("error.mediaUnavailable".into()) }
                }
                MediaCommand::Previous => {
                    let ok = session
                        .TrySkipPreviousAsync()
                        .map_err(media_error)?
                        .get()
                        .map_err(media_error)?;
                    if ok { Ok(()) } else { Err("error.mediaUnavailable".into()) }
                }
                MediaCommand::SeekBy(delta) => {
                    let current = lock(state).clone();
                    if !current.has_session() {
                        return Err("error.notPlaying".into());
                    }
                    let target = (current.position_now() as i64 + delta).max(0);
                    let target = if current.duration_ms > 0 {
                        target.min(current.duration_ms as i64)
                    } else {
                        target
                    } as u64;
                    let ok = session
                        .TryChangePlaybackPositionAsync((target as i64) * 10_000)
                        .map_err(media_error)?
                        .get()
                        .map_err(media_error)?;
                    if !ok {
                        return Err("error.mediaUnavailable".into());
                    }
                    let mut guard = lock(state);
                    guard.position_ms = target;
                    guard.at = Some(Instant::now());
                    Ok(())
                }
            }
        }
    }

    fn playing(session: &Session) -> bool {
        session.GetPlaybackInfo().ok().and_then(|info| info.PlaybackStatus().ok())
            == Some(Status::Playing)
    }

    fn worker_loop(
        stop: Arc<AtomicBool>,
        changed: Arc<AtomicU64>,
        global: &'static Global,
        rx: std::sync::mpsc::Receiver<Operation>,
    ) {
        let mut media: Option<WindowsMedia> = None;
        let mut next_poll = Instant::now();
        let mut next_open = Instant::now();
        // After a seek the player may report the old position for a moment.
        let mut hold: Option<(u64, Instant, Instant)> = None;
        while !stop.load(Ordering::Relaxed) {
            let now = Instant::now();
            let wake = if media.is_some() { next_poll } else { next_open };
            let wait = wake.saturating_duration_since(now).min(Duration::from_millis(100));
            match rx.recv_timeout(wait) {
                Ok(Operation::Command { command, reply }) => {
                    let result = match &media {
                        Some(m) => {
                            let result = m.run(command, &global.state);
                            if result.is_ok() {
                                if matches!(command, MediaCommand::SeekBy(_)) {
                                    let position = lock(&global.state).position_ms;
                                    let now = Instant::now();
                                    hold = Some((position, now, now + Duration::from_millis(900)));
                                }
                                refresh(m, &global.state, &changed, &mut hold);
                            }
                            result
                        }
                        None => Err("error.mediaUnavailable".into()),
                    };
                    let _ = reply.send(result);
                    next_poll = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let now = Instant::now();
            if media.is_none() && now >= next_open {
                media = WindowsMedia::open();
                if media.is_none() {
                    next_open = now + Duration::from_secs(2);
                }
            }
            if let Some(m) = &media
                && now >= next_poll
            {
                refresh(m, &global.state, &changed, &mut hold);
                next_poll = now + Duration::from_millis(500);
            }
        }
    }

    fn refresh(
        media: &WindowsMedia,
        state: &Mutex<MediaState>,
        changed: &Arc<AtomicU64>,
        hold: &mut Option<(u64, Instant, Instant)>,
    ) {
        let mut fresh = media.read();
        if let Some((target, since, until)) = *hold {
            if Instant::now() < until {
                let extra = if fresh.playing { since.elapsed().as_millis() as u64 } else { 0 };
                let expected = target.saturating_add(extra);
                let expected =
                    if fresh.duration_ms > 0 { expected.min(fresh.duration_ms) } else { expected };
                if fresh.position_ms.abs_diff(expected) > 900 {
                    fresh.position_ms = expected;
                }
            } else {
                *hold = None;
            }
        }
        let mut guard = lock(state);
        let old = guard.clone();
        let meaningful = old.title != fresh.title
            || old.artist != fresh.artist
            || old.source != fresh.source
            || old.playing != fresh.playing
            || old.duration_ms != fresh.duration_ms
            || old.has_session() != fresh.has_session();
        let drift = (old.position_now() as i64 - fresh.position_ms as i64).abs() > 800;
        *guard = fresh;
        if meaningful || drift {
            changed.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::sync::{Arc, atomic::AtomicU64};

    use super::{MediaCommand, MediaState};

    pub fn state() -> MediaState {
        MediaState::default()
    }

    pub fn set_wanted(_: bool, _: Arc<AtomicU64>) {}

    pub fn command(_: MediaCommand) -> Result<(), String> {
        Err("error.unsupported".into())
    }
}
