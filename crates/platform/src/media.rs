//! Media sessions that Windows publishes (GSMTC): what is playing, how far it
//! is, its album art and controls. One worker polls while a key or dial asks.

use std::{
    sync::{Arc, atomic::AtomicU64},
    time::Instant,
};

use crate::live::Picture;

/// One media session, as published by a program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaSession {
    /// The application's id, used to follow it.
    pub source: String,
    /// A readable name for the program.
    pub program_name: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    /// When the position was read, for moving it on between polls.
    pub at: Option<Instant>,
    /// Album art, downscaled for a key.
    pub art: Option<Arc<Picture>>,
    /// The program's own icon.
    pub icon: Option<Arc<Picture>>,
}

impl MediaSession {
    pub fn has_session(&self) -> bool {
        !self.title.is_empty() || self.playing
    }

    pub fn has_timeline(&self) -> bool {
        self.duration_ms > 0
    }

    /// The title, or the program's name when the title is empty.
    pub fn display_title(&self) -> String {
        if self.title.is_empty() { self.program_name.clone() } else { self.title.clone() }
    }

    /// How far it is now, between the worker's polls.
    pub fn position_now(&self) -> u64 {
        let extra =
            if self.playing { self.at.map_or(0, |at| at.elapsed().as_millis() as u64) } else { 0 };
        let position = self.position_ms.saturating_add(extra);
        if self.duration_ms > 0 { position.min(self.duration_ms) } else { position }
    }
}

/// Picks the best media session index using consistent priority for display and controls:
/// playing current > any playing > paused current > any active session.
fn choose_session_index(items: &[(String, bool, bool)], current_source: &str) -> Option<usize> {
    let is_current = |src: &str| !current_source.is_empty() && src.eq_ignore_ascii_case(current_source);
    items
        .iter()
        .position(|(src, playing, _)| *playing && is_current(src))
        .or_else(|| items.iter().position(|(_, playing, has)| *playing && *has))
        .or_else(|| items.iter().position(|(src, _, has)| *has && is_current(src)))
        .or_else(|| items.iter().position(|(_, _, has)| *has))
}

/// What the media sessions show right now: the default session at the top and
/// every session a key can follow in `sessions`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub source: String,
    pub program_name: String,
    pub icon: Option<Arc<Picture>>,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub at: Option<Instant>,
    pub art: Option<Arc<Picture>>,
    pub sessions: Vec<MediaSession>,
}

impl MediaState {
    pub fn has_session(&self) -> bool {
        !self.title.is_empty() || self.playing
    }

    pub fn has_timeline(&self) -> bool {
        self.duration_ms > 0
    }

    pub fn position_now(&self) -> u64 {
        let extra =
            if self.playing { self.at.map_or(0, |at| at.elapsed().as_millis() as u64) } else { 0 };
        let position = self.position_ms.saturating_add(extra);
        if self.duration_ms > 0 { position.min(self.duration_ms) } else { position }
    }

    /// The session a key follows, or the default one for an empty name.
    pub fn pick(&self, source: &str) -> Option<MediaSession> {
        if source.is_empty() {
            return self.has_session().then(|| MediaSession {
                source: self.source.clone(),
                program_name: self.program_name.clone(),
                title: self.title.clone(),
                artist: self.artist.clone(),
                playing: self.playing,
                position_ms: self.position_ms,
                duration_ms: self.duration_ms,
                at: self.at,
                art: self.art.clone(),
                icon: self.icon.clone(),
            });
        }
        self.sessions.iter().find(|s| s.source.eq_ignore_ascii_case(source)).cloned()
    }

    #[cfg(windows)]
    fn from_current(session: MediaSession, sessions: Vec<MediaSession>) -> Self {
        Self {
            title: session.title,
            artist: session.artist,
            source: session.source,
            program_name: session.program_name,
            icon: session.icon,
            playing: session.playing,
            position_ms: session.position_ms,
            duration_ms: session.duration_ms,
            at: session.at,
            art: session.art,
            sessions,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaCommand {
    Toggle {
        source: String,
    },
    Next {
        source: String,
    },
    Previous {
        source: String,
    },
    /// Moves the position by this many milliseconds.
    SeekBy {
        source: String,
        delta_ms: i64,
    },
}

/// A session a key could follow, for the editor's list.
#[derive(Clone, Debug, serde::Serialize)]
pub struct MediaSource {
    pub source: String,
    pub name: String,
    pub title: String,
    pub playing: bool,
}

/// A readable name for an application id, such as `Spotify` or `Chrome`.
pub fn source_name(source: &str) -> String {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let tail = trimmed.rsplit('!').next().unwrap_or(trimmed);
    let file = tail.rsplit(['\\', '/']).next().unwrap_or(tail);
    let lower = file.to_lowercase();
    let base = if lower.ends_with(".exe") { &file[..file.len() - 4] } else { file };
    let mut chars = base.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => trimmed.to_string(),
    }
}

/// The program file behind an application id, as the volume mixer names it.
pub fn program_of_source(source: &str) -> String {
    let tail = source.rsplit('!').next().unwrap_or(source);
    let file = tail.rsplit(['\\', '/']).next().unwrap_or(tail).to_lowercase();
    if file.ends_with(".exe") { file } else { format!("{file}.exe") }
}

pub fn state() -> MediaState {
    imp::state()
}

pub fn set_wanted(on: bool, changed: Arc<AtomicU64>) {
    imp::set_wanted(on, changed);
}

pub fn command(command: MediaCommand) -> Result<(), String> {
    imp::command(command)
}

/// Sessions that could be followed right now, for the editor.
pub fn sources() -> Vec<MediaSource> {
    imp::sources()
}

#[cfg(windows)]
mod imp {
    use std::{
        collections::HashMap,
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
            GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        Storage::Streams::DataReader,
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };

    use super::{MediaCommand, MediaSession, MediaSource, MediaState, source_name};
    use crate::live::Picture;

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
        generation: AtomicU64,
        icons: Mutex<HashMap<String, Option<Arc<Picture>>>>,
    }

    fn global() -> &'static Global {
        static GLOBAL: OnceLock<Global> = OnceLock::new();
        GLOBAL.get_or_init(|| Global {
            state: Mutex::new(MediaState::default()),
            worker: Mutex::new(None),
            generation: AtomicU64::new(0),
            icons: Mutex::new(HashMap::new()),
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
            let generation = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
            let stop = Arc::new(AtomicBool::new(false));
            let (tx, rx) = std::sync::mpsc::channel();
            *worker = Some(Worker { stop: stop.clone(), tx });
            drop(worker);
            let _ = thread::Builder::new()
                .name("deckflux-media".into())
                .spawn(move || worker_loop(stop, generation, changed, global(), rx));
        } else {
            shared.generation.fetch_add(1, Ordering::SeqCst);
            if let Some(worker) = worker.take() {
                worker.stop.store(true, Ordering::Relaxed);
                let empty = MediaState::default();
                let mut guard = lock(&shared.state);
                if *guard != empty {
                    *guard = empty;
                    changed.fetch_add(1, Ordering::Relaxed);
                }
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

    pub fn sources() -> Vec<MediaSource> {
        let Some(media) = WindowsMedia::open() else { return Vec::new() };
        let mut out: Vec<MediaSource> = Vec::new();
        for session in media.sessions() {
            let source =
                session.SourceAppUserModelId().map(|id| id.to_string()).unwrap_or_default();
            if source.is_empty() || out.iter().any(|s| s.source.eq_ignore_ascii_case(&source)) {
                continue;
            }
            let title = session
                .TryGetMediaPropertiesAsync()
                .ok()
                .and_then(|op| op.get().ok())
                .and_then(|props| props.Title().ok())
                .map(|t| t.to_string())
                .unwrap_or_default();
            let playing =
                session.GetPlaybackInfo().ok().and_then(|info| info.PlaybackStatus().ok())
                    == Some(Status::Playing);
            if title.is_empty() && !playing {
                continue;
            }
            out.push(MediaSource { name: source_name(&source), source, title, playing });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name).then(a.title.cmp(&b.title)));
        out
    }

    fn source_candidates(source: &str) -> Vec<String> {
        let tail = source.rsplit('!').next().unwrap_or(source);
        let file = tail.rsplit(['\\', '/']).next().unwrap_or(tail);
        let lower = file.to_lowercase();
        let mut out = Vec::new();
        if lower.ends_with(".exe") {
            out.push(file.to_string());
        } else {
            out.push(format!("{file}.exe"));
            out.push(file.to_string());
        }
        out
    }

    fn icon_for_source(source: &str) -> Option<Arc<Picture>> {
        let shared = global();
        if let Some(found) = lock(&shared.icons).get(source) {
            return found.clone();
        }
        let mut picture = None;
        for candidate in source_candidates(source) {
            if let Some(path) = crate::windows::program_path_of(&candidate)
                && let Some((width, height, rgba)) = crate::file_icon(&path)
            {
                picture = Some(Arc::new(Picture { width, height, rgba }));
                break;
            }
        }
        let mut icons = lock(&shared.icons);
        if icons.len() >= 64 {
            icons.clear();
        }
        icons.insert(source.to_string(), picture.clone());
        picture
    }

    struct WindowsMedia {
        manager: Manager,
        art: HashMap<String, Option<Arc<Picture>>>,
    }

    fn media_error(_: ::windows::core::Error) -> String {
        "error.mediaUnavailable".into()
    }

    impl WindowsMedia {
        fn open() -> Option<Self> {
            // SAFETY: plain COM setup for this thread.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let manager = Manager::RequestAsync().ok()?.get().ok()?;
            Some(Self { manager, art: HashMap::new() })
        }

        fn sessions(&self) -> Vec<Session> {
            let mut out: Vec<Session> = Vec::new();
            if let Ok(sessions) = self.manager.GetSessions() {
                for session in sessions {
                    out.push(session);
                }
            }
            if let Ok(current) = self.manager.GetCurrentSession()
                && !out.iter().any(|s| same_session(s, &current))
            {
                out.push(current);
            }
            out
        }

        fn source_of(session: &Session) -> String {
            session.SourceAppUserModelId().map(|id| id.to_string()).unwrap_or_default()
        }

        fn current_source(&self) -> String {
            self.manager
                .GetCurrentSession()
                .ok()
                .map(|session| Self::source_of(&session))
                .unwrap_or_default()
        }

        fn session_for(&self, source: &str) -> Option<Session> {
            let sessions = self.sessions();
            if source.is_empty() {
                let current = self.current_source();
                let meta: Vec<(String, bool, bool)> = sessions
                    .iter()
                    .map(|s| {
                        let is_playing = playing(s);
                        let has = is_playing
                            || s.TryGetMediaPropertiesAsync()
                                .ok()
                                .and_then(|op| op.get().ok())
                                .and_then(|p| p.Title().ok())
                                .is_some_and(|t| !t.is_empty());
                        (Self::source_of(s), is_playing, has)
                    })
                    .collect();
                if let Some(idx) = super::choose_session_index(&meta, &current) {
                    return sessions.into_iter().nth(idx);
                }
                self.manager.GetCurrentSession().ok().or_else(|| sessions.into_iter().next())
            } else {
                sessions.into_iter().find(|s| Self::source_of(s).eq_ignore_ascii_case(source))
            }
        }

        fn read_all(&mut self) -> MediaState {
            let raw = self.sessions();
            let mut sessions: Vec<MediaSession> = Vec::new();
            for session in &raw {
                let Some(found) = self.read_session(session) else { continue };
                if found.source.is_empty() {
                    continue;
                }
                if sessions.iter().any(|s| s.source.eq_ignore_ascii_case(&found.source)) {
                    continue;
                }
                sessions.push(found);
            }
            let current = self.current_source();
            let meta: Vec<(String, bool, bool)> = sessions
                .iter()
                .map(|s| (s.source.clone(), s.playing, s.has_session()))
                .collect();
            let chosen = super::choose_session_index(&meta, &current)
                .and_then(|idx| sessions.get(idx))
                .cloned();
            match chosen {
                Some(session) => MediaState::from_current(session, sessions),
                None => MediaState { sessions, ..MediaState::default() },
            }
        }

        fn read_session(&mut self, session: &Session) -> Option<MediaSession> {
            let source = Self::source_of(session);
            let program_name = source_name(&source);
            let properties = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
            let title = properties.Title().ok()?.to_string();
            let artist = properties.Artist().ok()?.to_string();
            let playing = playing(session);
            if title.is_empty() && !playing {
                return None;
            }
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
            let art = if title.is_empty() {
                None
            } else {
                let key = format!("{source}|{title}|{artist}");
                if let Some(found) = self.art.get(&key) {
                    found.clone()
                } else {
                    let loaded = load_thumbnail(&properties);
                    if self.art.len() > 24 {
                        self.art.clear();
                    }
                    self.art.insert(key, loaded.clone());
                    loaded
                }
            };
            let icon = icon_for_source(&source);
            Some(MediaSession {
                source,
                program_name,
                title,
                artist,
                playing,
                position_ms,
                duration_ms,
                at: Some(Instant::now()),
                art,
                icon,
            })
        }

        fn run(&self, command: MediaCommand, state: &Mutex<MediaState>) -> Result<(), String> {
            match command {
                MediaCommand::Toggle { source } => {
                    let session = self
                        .session_for(&source)
                        .ok_or_else(|| "error.notPlaying".to_string())?;
                    let ok = session
                        .TryTogglePlayPauseAsync()
                        .map_err(media_error)?
                        .get()
                        .map_err(media_error)?;
                    if ok { Ok(()) } else { Err("error.mediaUnavailable".into()) }
                }
                MediaCommand::Next { source } => {
                    let session = self
                        .session_for(&source)
                        .ok_or_else(|| "error.notPlaying".to_string())?;
                    let ok = session
                        .TrySkipNextAsync()
                        .map_err(media_error)?
                        .get()
                        .map_err(media_error)?;
                    if ok { Ok(()) } else { Err("error.mediaUnavailable".into()) }
                }
                MediaCommand::Previous { source } => {
                    let session = self
                        .session_for(&source)
                        .ok_or_else(|| "error.notPlaying".to_string())?;
                    let ok = session
                        .TrySkipPreviousAsync()
                        .map_err(media_error)?
                        .get()
                        .map_err(media_error)?;
                    if ok { Ok(()) } else { Err("error.mediaUnavailable".into()) }
                }
                MediaCommand::SeekBy { source, delta_ms } => {
                    let guard = lock(state);
                    let current =
                        guard.pick(&source).ok_or_else(|| "error.notPlaying".to_string())?;
                    drop(guard);
                    let session = self
                        .session_for(&current.source)
                        .ok_or_else(|| "error.notPlaying".to_string())?;
                    let target = (current.position_now() as i64 + delta_ms).max(0);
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
                    set_position(state, &current.source, target);
                    Ok(())
                }
            }
        }
    }

    fn same_session(a: &Session, b: &Session) -> bool {
        match (
            a.SourceAppUserModelId().map(|s| s.to_string()),
            b.SourceAppUserModelId().map(|s| s.to_string()),
        ) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
    }

    fn playing(session: &Session) -> bool {
        session.GetPlaybackInfo().ok().and_then(|info| info.PlaybackStatus().ok())
            == Some(Status::Playing)
    }

    fn decode_art(bytes: &[u8]) -> Option<Arc<Picture>> {
        let image = image::load_from_memory(bytes).ok()?;
        let rgba = image.to_rgba8();
        let (width, height) = (rgba.width(), rgba.height());
        let longest = width.max(height);
        let scaled = if longest > 160 {
            let scale = 160.0 / longest as f32;
            image::imageops::thumbnail(
                &rgba,
                ((width as f32 * scale).round() as u32).max(1),
                ((height as f32 * scale).round() as u32).max(1),
            )
        } else {
            rgba
        };
        Some(Arc::new(Picture {
            width: scaled.width(),
            height: scaled.height(),
            rgba: scaled.into_raw(),
        }))
    }

    fn load_thumbnail(properties: &Properties) -> Option<Arc<Picture>> {
        let thumbnail = properties.Thumbnail().ok()?;
        let stream = thumbnail.OpenReadAsync().ok()?.get().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > 8 * 1024 * 1024 {
            return None;
        }
        let input = stream.GetInputStreamAt(0).ok()?;
        let reader = DataReader::CreateDataReader(&input).ok()?;
        let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()?;
        if loaded == 0 {
            let _ = reader.Close();
            return None;
        }
        let mut bytes = vec![0u8; loaded as usize];
        let read = reader.ReadBytes(&mut bytes).is_ok();
        let _ = reader.Close();
        if !read {
            return None;
        }
        decode_art(&bytes)
    }

    fn set_position(state: &Mutex<MediaState>, source: &str, target: u64) {
        let mut guard = lock(state);
        let now = Instant::now();
        let top = guard.source.eq_ignore_ascii_case(source);
        if top {
            guard.position_ms = target;
            guard.at = Some(now);
        }
        if let Some(session) =
            guard.sessions.iter_mut().find(|s| s.source.eq_ignore_ascii_case(source))
        {
            session.position_ms = target;
            session.at = Some(now);
        }
    }

    type Hold = (String, u64, Instant, Instant);

    fn worker_loop(
        stop: Arc<AtomicBool>,
        generation: u64,
        changed: Arc<AtomicU64>,
        global: &'static Global,
        rx: std::sync::mpsc::Receiver<Operation>,
    ) {
        let mut media: Option<WindowsMedia> = None;
        let mut next_poll = Instant::now();
        let mut next_open = Instant::now();
        let mut hold: Option<Hold> = None;
        while !stop.load(Ordering::Relaxed) {
            let now = Instant::now();
            let wake = if media.is_some() { next_poll } else { next_open };
            let wait = wake.saturating_duration_since(now).min(Duration::from_millis(100));
            match rx.recv_timeout(wait) {
                Ok(Operation::Command { command, reply }) => {
                    let result = match &mut media {
                        Some(m) => {
                            let source = match &command {
                                MediaCommand::Toggle { source }
                                | MediaCommand::Next { source }
                                | MediaCommand::Previous { source }
                                | MediaCommand::SeekBy { source, .. } => source.clone(),
                            };
                            let result = m.run(command.clone(), &global.state);
                            if result.is_ok() {
                                if matches!(command, MediaCommand::SeekBy { .. }) {
                                    let target = lock(&global.state)
                                        .pick(&source)
                                        .map(|s| s.position_ms)
                                        .unwrap_or(0);
                                    let actual = lock(&global.state)
                                        .pick(&source)
                                        .map(|s| s.source)
                                        .unwrap_or(source);
                                    let now = Instant::now();
                                    hold = Some((
                                        actual,
                                        target,
                                        now,
                                        now + Duration::from_millis(900),
                                    ));
                                }
                                refresh(m, &stop, generation, global, &changed, &mut hold);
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
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let now = Instant::now();
            if media.is_none() && now >= next_open {
                media = WindowsMedia::open();
                if media.is_none() {
                    next_open = now + Duration::from_secs(2);
                }
            }
            if let Some(m) = &mut media
                && now >= next_poll
            {
                refresh(m, &stop, generation, global, &changed, &mut hold);
                next_poll = now + Duration::from_millis(500);
            }
        }
    }

    fn refresh(
        media: &mut WindowsMedia,
        stop: &AtomicBool,
        generation: u64,
        global: &'static Global,
        changed: &Arc<AtomicU64>,
        hold: &mut Option<Hold>,
    ) {
        let mut fresh = media.read_all();
        if let Some((source, target, since, until)) = hold.clone() {
            if Instant::now() < until {
                let expected = |playing: bool, duration: u64| {
                    let extra = if playing { since.elapsed().as_millis() as u64 } else { 0 };
                    let value = target.saturating_add(extra);
                    if duration > 0 { value.min(duration) } else { value }
                };
                if fresh.source.eq_ignore_ascii_case(&source) {
                    let want = expected(fresh.playing, fresh.duration_ms);
                    if fresh.position_ms.abs_diff(want) > 900 {
                        fresh.position_ms = want;
                    }
                }
                for session in &mut fresh.sessions {
                    if session.source.eq_ignore_ascii_case(&source) {
                        let want = expected(session.playing, session.duration_ms);
                        if session.position_ms.abs_diff(want) > 900 {
                            session.position_ms = want;
                        }
                    }
                }
            } else {
                *hold = None;
            }
        }
        let mut guard = lock(&global.state);
        if stop.load(Ordering::Relaxed) || global.generation.load(Ordering::SeqCst) != generation {
            return;
        }
        let old = guard.clone();
        let meaningful = old.title != fresh.title
            || old.artist != fresh.artist
            || old.source != fresh.source
            || old.program_name != fresh.program_name
            || old.playing != fresh.playing
            || old.duration_ms != fresh.duration_ms
            || old.icon != fresh.icon
            || old.art != fresh.art
            || old.sessions.len() != fresh.sessions.len()
            || old.sessions.iter().zip(&fresh.sessions).any(|(a, b)| {
                a.source != b.source
                    || a.title != b.title
                    || a.artist != b.artist
                    || a.playing != b.playing
                    || a.duration_ms != b.duration_ms
                    || a.icon != b.icon
                    || a.art != b.art
            });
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

    use super::{MediaCommand, MediaSource, MediaState};

    pub fn state() -> MediaState {
        MediaState::default()
    }

    pub fn set_wanted(_: bool, _: Arc<AtomicU64>) {}

    pub fn command(_: MediaCommand) -> Result<(), String> {
        Err("error.unsupported".into())
    }

    pub fn sources() -> Vec<MediaSource> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_media_sources_readably() {
        assert_eq!(source_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(source_name("chrome.exe"), "Chrome");
        assert_eq!(source_name(r"C:\Program Files\App\app.exe"), "App");
        assert_eq!(source_name(""), "");
    }

    #[test]
    fn picks_a_session_and_knows_whether_it_has_a_timeline() {
        let session = |source: &str, duration_ms: u64| MediaSession {
            source: source.into(),
            program_name: source_name(source),
            title: "Song".into(),
            artist: "Band".into(),
            playing: true,
            position_ms: 1000,
            duration_ms,
            at: None,
            art: None,
            icon: None,
        };
        let first = session("a.exe", 5000);
        let state = MediaState {
            title: first.title.clone(),
            artist: first.artist.clone(),
            source: first.source.clone(),
            program_name: first.program_name.clone(),
            icon: first.icon.clone(),
            playing: first.playing,
            position_ms: first.position_ms,
            duration_ms: first.duration_ms,
            at: first.at,
            art: first.art.clone(),
            sessions: vec![first, session("b.exe", 0)],
        };
        assert_eq!(state.pick("").unwrap().source, "a.exe");
        assert_eq!(state.pick("B.EXE").unwrap().source, "b.exe");
        assert_eq!(state.pick("c.exe"), None);
        assert!(state.has_timeline());
        assert!(!state.pick("b.exe").unwrap().has_timeline());
        assert_eq!(state.position_now(), 1000);
    }

    #[test]
    fn prefers_current_session_consistently_when_paused() {
        let sessions = vec![
            ("chrome.exe".into(), false, true),
            ("spotify.exe".into(), false, true),
        ];
        assert_eq!(choose_session_index(&sessions, "spotify.exe"), Some(1));
        assert_eq!(choose_session_index(&sessions, ""), Some(0));
        let playing = vec![
            ("chrome.exe".into(), false, true),
            ("spotify.exe".into(), true, true),
        ];
        assert_eq!(choose_session_index(&playing, "chrome.exe"), Some(1));
    }
}

#[cfg(test)]
#[test]
fn an_application_id_names_its_program() {
    assert_eq!(program_of_source("Spotify.exe"), "spotify.exe");
    assert_eq!(program_of_source("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "spotify.exe");
    assert_eq!(program_of_source("MSEdge"), "msedge.exe");
}
