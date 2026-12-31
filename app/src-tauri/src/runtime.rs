//! The background loop that owns the deck: it reconnects, draws and reacts to input.

use std::{
    collections::BTreeMap,
    future::Future,
    path::{Path, PathBuf},
    sync::mpsc::{Sender, channel},
    thread,
    time::{Duration, Instant, SystemTime},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use deckflux_core::{
    Action, Actions, Config, Control, Engine, HomeAssistantServer, ObsServer, Stat, Tile,
};
use deckflux_devices::{Deck, DeviceError, Screen, akp05e::Akp05e, hsv293s::Hsv293s};
use image::DynamicImage;
use tauri::{AppHandle, Emitter, Manager};

use crate::{App, DeckInfo, tile};

pub fn start(handle: AppHandle, app: App) {
    // Actions run on their own thread, so delays never block the deck.
    let (actions, queue) = channel::<(Actions, Servers)>();
    let window = handle.clone();
    thread::spawn(move || {
        for (batch, servers) in queue {
            // A batch that waits, or talks to something that may not answer,
            // gets its own thread, so it holds up no other key. The rest run here, in the order they were pressed.
            let slow = |(delay, action): &(u64, Action)| {
                use Action::{HomeAssistant, Obs, Plugin, Webhook};
                *delay > 0
                    || matches!(
                        action,
                        Plugin { .. } | Obs { .. } | HomeAssistant { .. } | Webhook { .. }
                    )
            };
            if batch.iter().any(slow) {
                let window = window.clone();
                thread::spawn(move || run(batch, &servers, &window));
            } else {
                run(batch, &servers, &window);
            }
        }
    });
    // Each model of deck has its own thread, so none waits for another.
    watch(Akp05e::open, handle.clone(), app.clone(), actions.clone());
    watch(Hsv293s::open, handle, app, actions);
}

/// Serves a kind of deck whenever one is plugged in.
fn watch<D: Deck, F: Future<Output = Result<Option<D>, DeviceError>>>(
    open: impl Fn() -> F + Send + 'static,
    handle: AppHandle,
    app: App,
    actions: Sender<(Actions, Servers)>,
) {
    thread::spawn(move || {
        // The image conversion needs a runtime with worker threads.
        let tokio = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("cannot start the device runtime");
        tokio.block_on(async {
            loop {
                match open().await {
                    Ok(Some(deck)) => {
                        let id = deck.descriptor().id;
                        report::<D>(&app, &handle, None);
                        if let Err(e) = serve(deck, &handle, &app, &actions).await {
                            crate::log::line(&format!("deck disconnected: {e}"));
                        }
                        app.lock().decks.remove(id);
                        let _ = handle.emit("changed", ());
                    }
                    Ok(None) => report::<D>(&app, &handle, None),
                    // Most often another program, such as the maker's, has the deck.
                    Err(e) => report::<D>(&app, &handle, Some(e.to_string())),
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    });
}

/// Keeps what the window says about a deck that cannot be opened up to date.
fn report<D>(app: &App, handle: &AppHandle, error: Option<String>) {
    let kind = std::any::type_name::<D>();
    let changed = {
        let mut shared = app.lock();
        if shared.deck_errors.get(kind) == error.as_ref() {
            false
        } else {
            match error {
                Some(e) => {
                    crate::log::line(&format!("cannot open the deck: {e}"));
                    shared.deck_errors.insert(kind, e);
                }
                None => {
                    shared.deck_errors.remove(kind);
                }
            }
            true
        }
    };
    if changed {
        let _ = handle.emit("changed", ());
    }
}

/// The settings some actions need, as they were when the key was pressed.
struct Servers {
    obs: ObsServer,
    home: HomeAssistantServer,
    plugins: PathBuf,
}

impl Servers {
    /// Plugins live beside the configuration file.
    fn of(config: &Config, path: &Path) -> Self {
        Self {
            plugins: path.with_file_name("plugins"),
            obs: config.obs.clone().unwrap_or_default(),
            home: config.home_assistant.clone().unwrap_or_default(),
        }
    }
}

/// Executes one press's actions.
fn run(batch: Actions, servers: &Servers, window: &AppHandle) {
    for (delay, action) in batch {
        thread::sleep(Duration::from_millis(delay));
        let result = match &action {
            Action::Obs { command, name } => deckflux_platform::obs(&servers.obs, *command, name),
            Action::HomeAssistant { service, entity } => {
                deckflux_platform::home_assistant(&servers.home, service, entity)
            }
            Action::Plugin { plugin, action, values } => {
                deckflux_platform::run_plugin(&servers.plugins, plugin, action, values)
            }
            other => deckflux_platform::execute(other),
        };
        if let Err(e) = result {
            crate::log::line(&format!("action failed: {e}"));
            // The window shows it, if it is open.
            let _ = window.emit("action-failed", e.to_string());
        }
    }
}

async fn serve(
    mut deck: impl Deck,
    handle: &AppHandle,
    app: &App,
    actions: &Sender<(Actions, Servers)>,
) -> Result<(), DeviceError> {
    let d = *deck.descriptor();
    {
        let mut shared = app.lock();
        let info = DeckInfo {
            id: d.id,
            name: d.name,
            keys: d.keys,
            key_columns: d.key_columns,
            knobs: d.knobs,
            strip: d.strip_image.is_some(),
            holds: d.holds,
            side: d.side,
        };
        shared.decks.insert(d.id, info);
    }
    let _ = handle.emit("changed", ());

    let mut keep_alive = Instant::now();
    // What can change by itself (a mute from elsewhere, the time) is read again
    // regularly and after any input.
    let mut check = Instant::now();
    // The system's mute state costs more to read than the rest, so less often.
    let mut lit: Vec<Control> = Vec::new();
    // The volume each knob changes, shown on the strip above it.
    let mut levels: Vec<Option<(u8, bool)>> = Vec::new();
    let mut ask = Instant::now();
    let mut locked = false;
    // Dark after a while without input, from the deck or the computer.
    let mut asleep = false;
    let mut touched = Instant::now();
    let mut awake = SystemTime::now();
    let mut front = String::new();
    let mut load = Load::default();
    // The revision last drawn; none yet.
    let mut seen = 0;
    // What each screen shows, so only changes are sent.
    let mut shown: BTreeMap<Control, Face> = BTreeMap::new();
    loop {
        let due = check <= Instant::now();
        if due {
            check = Instant::now() + Duration::from_millis(500);
            // A long gap means the computer slept, and the deck may have lost
            // its images.
            let slept = awake.elapsed().is_ok_and(|gap| gap > Duration::from_secs(5));
            awake = SystemTime::now();
            let now = deckflux_platform::locked();
            if now != locked || slept {
                locked = now;
                shown.clear();
                seen = 0;
            }
            let minutes = app.lock().engine.config().sleep_after;
            let limit = Duration::from_secs(u64::from(minutes) * 60);
            let idle = deckflux_platform::idle_time().min(touched.elapsed());
            let now = minutes > 0 && idle >= limit;
            if now != asleep {
                asleep = now;
                // Sends the brightness again.
                seen = 0;
            }
            follow_front(handle, app, d.id, &mut front);
        }
        let redraw = {
            let mut shared = app.lock();
            let dirty = shared.revision != std::mem::replace(&mut seen, shared.revision);
            ((due && !locked && !asleep) || dirty).then(|| {
                shared.engine.on_deck(d.id, |engine| {
                    let keys = (0..d.keys).map(|i| (Screen::Key(i), d.key_image, Control::Key(i)));
                    let strip = d.strip_image.into_iter().flat_map(|size| {
                        (0..d.knobs).map(move |i| (Screen::Strip(i), size, Control::StripTap(i)))
                    });
                    let side =
                        (0..d.side).map(|i| (Screen::Side(i), d.key_image, Control::Side(i)));
                    if dirty || ask <= Instant::now() {
                        lit = engine.lit(deckflux_platform::is_on);
                        if d.strip_image.is_some() {
                            levels = (0..d.knobs).map(|i| level(engine, i)).collect();
                        }
                        ask = Instant::now() + Duration::from_secs(2);
                    }
                    let changed: Vec<_> = keys
                        .chain(strip)
                        .chain(side)
                        .filter_map(|(screen, size, control)| {
                            let mut face = face(engine, control, &lit, &mut load);
                            if let Control::StripTap(i) = control {
                                face.level = levels.get(usize::from(i)).copied().flatten();
                            }
                            (shown.get(&control) != Some(&face)).then(|| {
                                shown.insert(control, face.clone());
                                (control, screen, size, face)
                            })
                        })
                        .collect();
                    // Dark while locked, so nothing is on show.
                    let brightness = if locked || asleep { 0 } else { engine.config().brightness };
                    (changed, dirty.then_some(brightness))
                })
            })
        };
        if let Some((screens, brightness)) = redraw {
            if let Some(brightness) = brightness {
                deck.set_brightness(brightness).await?;
            }
            let any = !screens.is_empty();
            if any {
                let mut shared = app.lock();
                let values = shared.values.entry(d.id).or_default();
                for (control, _, _, face) in &screens {
                    match &face.value {
                        Some(value) => values.insert(control.to_string(), value.clone()),
                        None => values.remove(&control.to_string()),
                    };
                }
            }
            for (_, screen, (width, height), face) in screens {
                let picture = face.image.as_deref().and_then(decode_data_url);
                let mut picture = picture.unwrap_or_else(|| DynamicImage::new_rgb8(width, height));
                if let Some((percent, muted)) = face.level {
                    picture = tile::bar(picture, percent, muted);
                }
                if let Some(value) = &face.value {
                    picture = tile::draw(picture, value, face.color);
                }
                deck.set_image(screen, picture).await?;
            }
            if any {
                deck.flush().await?;
            }
        }

        // Input ends the wait at once; the timeout only paces redraws and holds.
        let pending = app.lock().engine.on_deck(d.id, |e| e.pending());
        let wait = Duration::from_millis(if pending { 25 } else { 100 });
        let inputs = deck.read(wait).await?;
        if !inputs.is_empty() {
            touched = Instant::now();
            if asleep {
                // The first touch only wakes the deck.
                check = Instant::now();
                continue;
            }
        }
        for input in inputs {
            // A locked computer takes no input from the deck.
            if locked {
                continue;
            }
            // The window, only when open, lights up what was touched.
            if handle.get_webview_window("main").is_some() {
                let control = input.control.to_string();
                let _ = handle.emit("input", (d.id, control, input.pressed));
            }
            // Soon enough for the action to have run.
            let soon = Instant::now() + Duration::from_millis(100);
            (check, ask) = (check.min(soon), ask.min(soon));
            act(handle, app, actions, d.id, |e| {
                e.input(input.control, input.pressed, Instant::now())
            });
        }
        // Looking for changes copies the visible bindings, so only when due.
        if app.lock().engine.on_deck(d.id, |e| e.pending()) {
            act(handle, app, actions, d.id, |e| e.tick(Instant::now()));
        }

        if keep_alive.elapsed() >= Duration::from_secs(10) {
            deck.keep_alive().await?;
            keep_alive = Instant::now();
        }
    }
}

/// Everything a screen shows.
#[derive(Clone, PartialEq)]
struct Face {
    image: Option<String>,
    /// The text of a live tile, written over the image.
    value: Option<String>,
    color: [u8; 3],
    level: Option<(u8, bool)>,
}

/// The volume that turning or pressing knob `i` changes, if it changes one.
fn level(engine: &Engine, i: u8) -> Option<(u8, bool)> {
    let controls = engine.visible()?;
    [Control::KnobRight(i), Control::KnobLeft(i), Control::KnobPress(i)]
        .iter()
        .find_map(|c| deckflux_platform::level(&controls.get(c)?.action.as_ref()?.resolve()?))
}

fn face(engine: &Engine, control: Control, lit: &[Control], load: &mut Load) -> Face {
    let binding = engine.visible().and_then(|v| v.get(&control));
    let tile = engine.tile(control, Instant::now());
    let on = lit.contains(&control) || matches!(tile, Some(Tile::Timer { done: true, .. }));
    let image = binding.and_then(|b| {
        if on && b.on_image.is_some() { b.on_image.clone() } else { b.image.clone() }
    });
    let value = tile.map(|tile| match tile {
        Tile::Clock { seconds, date } => {
            let format = match (date, seconds) {
                (true, _) => "%d.%m",
                (false, true) => "%H:%M:%S",
                (false, false) => "%H:%M",
            };
            chrono::Local::now().format(format).to_string()
        }
        Tile::Timer { time, .. } => duration(time),
        Tile::Counter(count) => count.to_string(),
        Tile::Monitor(Stat::Disk) => load.disk().map_or_else(|| "-".into(), |p| format!("{p}%")),
        Tile::Monitor(stat @ (Stat::Download | Stat::Upload)) => match load.network() {
            Some((down, up)) => speed(if stat == Stat::Download { down } else { up }),
            None => "-".into(),
        },
        Tile::Monitor(Stat::Gpu) => load.gpu().map_or_else(|| "-".into(), |p| format!("{p}%")),
        Tile::Monitor(Stat::GpuTemp) => {
            load.gpu_temp().map_or_else(|| "-".into(), |t| format!("{t}°C"))
        }
        Tile::Monitor(stat) => match (load.read(), stat) {
            (Some((cpu, _)), Stat::Cpu) => format!("{cpu}%"),
            (Some((_, ram)), Stat::Ram) => format!("{ram}%"),
            _ => "-".into(),
        },
    });
    let style = binding.and_then(|b| b.style.as_ref());
    let color = tile::color(style.and_then(|s| s["text_color"].as_str()));
    Face { image, value, color, level: None }
}

/// `4:05`, or `1:02:03` from an hour up. A started second counts, so a countdown
/// reaches zero only when it is over.
fn duration(time: Duration) -> String {
    let s = time.as_millis().div_ceil(1000);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Bytes a second in the largest unit that keeps the number short.
fn speed(bytes: u64) -> String {
    match bytes {
        1_000_000.. => format!("{:.1} MB/s", bytes as f64 / 1e6),
        _ => format!("{} kB/s", bytes / 1000),
    }
}

/// The last reading if it is younger than `seconds`, else a new one.
fn cached(
    last: &mut Option<(Instant, Option<u8>)>,
    seconds: u64,
    read: impl FnOnce() -> Option<u8>,
) -> Option<u8> {
    match *last {
        Some((at, value)) if at.elapsed() < Duration::from_secs(seconds) => value,
        _ => {
            let value = read();
            *last = Some((Instant::now(), value));
            value
        }
    }
}

/// What the live tiles of a deck read, each only while one shows it.
#[derive(Default)]
struct Load {
    source: deckflux_platform::Load,
    last: Option<(Instant, Option<(u8, u8)>)>,
    drive: Option<(Instant, Option<u8>)>,
    card: deckflux_platform::Gpu,
    network: deckflux_platform::Network,
    traffic: Option<(Instant, Option<(u64, u64)>)>,
    busy: Option<(Instant, Option<u8>)>,
    heat: Option<(Instant, Option<u8>)>,
}

impl Load {
    /// The drive fills slowly and costs more to ask, so every ten seconds.
    fn disk(&mut self) -> Option<u8> {
        cached(&mut self.drive, 10, deckflux_platform::disk_used)
    }

    fn network(&mut self) -> Option<(u64, u64)> {
        match self.traffic {
            Some((at, value)) if at.elapsed() < Duration::from_secs(2) => value,
            _ => {
                let value = self.network.read();
                self.traffic = Some((Instant::now(), value));
                value
            }
        }
    }

    fn gpu(&mut self) -> Option<u8> {
        cached(&mut self.busy, 2, || self.card.usage())
    }

    fn gpu_temp(&mut self) -> Option<u8> {
        cached(&mut self.heat, 2, deckflux_platform::gpu_temperature)
    }

    fn read(&mut self) -> Option<(u8, u8)> {
        match self.last {
            Some((at, value)) if at.elapsed() < Duration::from_secs(1) => value,
            _ => {
                let value = self.source.read();
                self.last = Some((Instant::now(), value));
                value
            }
        }
    }
}

/// Switches profiles with the program in front. Our own window does not count,
/// so the profile stays put while it is being edited.
fn follow_front(handle: &AppHandle, app: &App, deck: &str, front: &mut String) {
    // Nothing to follow unless a profile asks for it.
    if app.lock().engine.config().profiles.values().all(|p| p.apps.is_empty()) {
        return;
    }
    let Some(program) = deckflux_platform::foreground_program() else { return };
    let own = std::env::current_exe().ok();
    if program == *front
        || own
            .as_deref()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n.eq_ignore_ascii_case(&program))
    {
        return;
    }
    front.clone_from(&program);
    // Not saved: the profile chosen by hand is the one to start with.
    let mut shared = app.lock();
    if shared.engine.on_deck(deck, |e| e.focus(&program)) {
        shared.revision += 1;
        drop(shared);
        let _ = handle.emit("changed", ());
    }
}

/// Lets the engine react, then saves, redraws and executes whatever that caused.
fn act(
    handle: &AppHandle,
    app: &App,
    actions: &Sender<(Actions, Servers)>,
    deck: &str,
    react: impl FnOnce(&mut Engine) -> Actions,
) {
    let (batch, servers, changed) = {
        let mut shared = app.lock();
        let before = shared.engine.config().clone();
        let (batch, changed, save) = shared.engine.on_deck(deck, |engine| {
            let profile = engine.config().active_profile.clone();
            let before = engine.visible().cloned();
            let brightness = engine.config().brightness;
            let batch = react(engine);
            let switched = profile != engine.config().active_profile;
            let dimmed = brightness != engine.config().brightness;
            let changed = switched || dimmed || before.as_ref() != engine.visible();
            (batch, changed, switched || dimmed)
        });
        if save && let Err(e) = shared.save(&before) {
            crate::log::line(&e);
        }
        shared.revision += u64::from(changed);
        let servers = Servers::of(shared.engine.config(), &shared.path);
        (batch, servers, changed)
    };
    if changed {
        let _ = handle.emit("changed", ());
    }
    if !batch.is_empty() {
        let _ = actions.send((batch, servers));
    }
}

fn decode_data_url(url: &str) -> Option<DynamicImage> {
    let data = url.strip_prefix("data:image/png;base64,")?;
    image::load_from_memory(&STANDARD.decode(data).ok()?).ok()
}
