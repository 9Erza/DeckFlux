//! The background loop that owns the deck: it reconnects, draws and reacts to input.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::mpsc::{Sender, channel},
    thread,
    time::{Duration, Instant, SystemTime},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use deckflux_core::{
    Action, Actions, Config, Control, Engine, HomeAssistantServer, ObsServer, Stat, Tile,
};
use deckflux_devices::{Deck, DeviceError, Screen, akp05e::Akp05e};
use image::DynamicImage;
use tauri::{AppHandle, Emitter};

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
                use Action::{HomeAssistant, Obs, Plugin};
                *delay > 0 || matches!(action, Plugin { .. } | Obs { .. } | HomeAssistant { .. })
            };
            if batch.iter().any(slow) {
                let window = window.clone();
                thread::spawn(move || run(batch, &servers, &window));
            } else {
                run(batch, &servers, &window);
            }
        }
    });
    thread::spawn(move || {
        let tokio = tokio::runtime::Runtime::new().expect("cannot start the device runtime");
        tokio.block_on(async {
            loop {
                let found = Akp05e::open().await;
                // Most often another program, such as the maker's, has the deck.
                let error = found.as_ref().err().map(ToString::to_string);
                if app.lock().deck_error != error {
                    if let Some(e) = &error {
                        eprintln!("cannot open the deck: {e}");
                    }
                    app.lock().deck_error = error;
                    let _ = handle.emit("changed", ());
                }
                if let Ok(Some(deck)) = found {
                    if let Err(e) = serve(deck, &handle, &app, &actions).await {
                        eprintln!("deck disconnected: {e}");
                    }
                    app.lock().deck = None;
                    let _ = handle.emit("changed", ());
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    });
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
        shared.deck = Some(DeckInfo {
            name: d.name,
            keys: d.keys,
            key_columns: d.key_columns,
            knobs: d.knobs,
            key_image: d.key_image,
            strip_image: d.strip_image,
        });
        shared.dirty = true;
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
    let mut awake = SystemTime::now();
    let mut front = String::new();
    let mut load = Load::default();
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
                app.lock().dirty = true;
            }
            follow_front(handle, app, &mut front);
        }
        let redraw = {
            let mut shared = app.lock();
            let dirty = std::mem::take(&mut shared.dirty);
            ((due && !locked) || dirty).then(|| {
                let keys = (0..d.keys).map(|i| (Screen::Key(i), d.key_image, Control::Key(i)));
                let strip = d.strip_image.into_iter().flat_map(|size| {
                    (0..d.knobs).map(move |i| (Screen::Strip(i), size, Control::StripTap(i)))
                });
                if dirty || ask <= Instant::now() {
                    lit = shared.engine.lit(deckflux_platform::is_on);
                    if d.strip_image.is_some() {
                        levels = (0..d.knobs).map(|i| level(&shared.engine, i)).collect();
                    }
                    ask = Instant::now() + Duration::from_secs(1);
                }
                let changed: Vec<_> = keys
                    .chain(strip)
                    .filter_map(|(screen, size, control)| {
                        let mut face = face(&shared.engine, control, &lit, &mut load);
                        if let Control::StripTap(i) = control {
                            face.level = levels.get(usize::from(i)).copied().flatten();
                        }
                        (shown.get(&control) != Some(&face)).then(|| {
                            shown.insert(control, face.clone());
                            (screen, size, face)
                        })
                    })
                    .collect();
                // Dark while locked, so nothing is on show.
                let brightness = if locked { 0 } else { shared.engine.config().brightness };
                (changed, dirty.then_some(brightness))
            })
        };
        if let Some((screens, brightness)) = redraw {
            if let Some(brightness) = brightness {
                deck.set_brightness(brightness).await?;
            }
            let any = !screens.is_empty();
            for (screen, (width, height), face) in screens {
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

        for input in deck.read(Duration::from_millis(50)).await? {
            // A locked computer takes no input from the deck.
            if locked {
                continue;
            }
            // Soon enough for the action to have run.
            let soon = Instant::now() + Duration::from_millis(100);
            (check, ask) = (check.min(soon), ask.min(soon));
            act(handle, app, actions, |e| e.input(input.control, input.pressed, Instant::now()));
        }
        // Looking for changes copies the visible bindings, so only when due.
        if app.lock().engine.pending() {
            act(handle, app, actions, |e| e.tick(Instant::now()));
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
        Tile::Clock { seconds } => {
            chrono::Local::now().format(if seconds { "%H:%M:%S" } else { "%H:%M" }).to_string()
        }
        Tile::Timer { time, .. } => duration(time),
        Tile::Counter(count) => count.to_string(),
        Tile::Monitor(stat) => match (load.read(), stat) {
            (Some((cpu, _)), Stat::Cpu) => format!("{cpu}%"),
            (Some((_, ram)), Stat::Ram) => format!("{ram}%"),
            (None, _) => "-".into(),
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

/// Readings of processor and memory, shared by all tiles for a second.
#[derive(Default)]
struct Load {
    source: deckflux_platform::Load,
    last: Option<(Instant, Option<(u8, u8)>)>,
}

impl Load {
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
fn follow_front(handle: &AppHandle, app: &App, front: &mut String) {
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
    if shared.engine.focus(&program) {
        shared.dirty = true;
        drop(shared);
        let _ = handle.emit("changed", ());
    }
}

/// Lets the engine react, then saves, redraws and executes whatever that caused.
fn act(
    handle: &AppHandle,
    app: &App,
    actions: &Sender<(Actions, Servers)>,
    react: impl FnOnce(&mut Engine) -> Actions,
) {
    let (batch, servers, changed) = {
        let mut shared = app.lock();
        let profile = shared.engine.config().active_profile.clone();
        let before = shared.engine.visible().cloned();
        let brightness = shared.engine.config().brightness;
        let batch = react(&mut shared.engine);
        let switched = profile != shared.engine.config().active_profile;
        let dimmed = brightness != shared.engine.config().brightness;
        if (switched || dimmed)
            && let Err(e) = shared.engine.config().save(&shared.path)
        {
            eprintln!("{e}");
        }
        let changed = switched || dimmed || before.as_ref() != shared.engine.visible();
        shared.dirty |= changed;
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
