//! The background loop that owns the deck: it reconnects, draws and reacts to input.

use crate::agents::Phase;
use std::{
    collections::BTreeMap,
    collections::HashMap,
    future::Future,
    path::{Path, PathBuf},
    sync::LazyLock,
    sync::mpsc::{Sender, channel},
    thread,
    time::{Duration, Instant, SystemTime},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{Datelike, Timelike};
use deckflux_core::{
    Action, Actions, Config, Control, DialFunction, DialView, DiscordCmd, Engine,
    HomeAssistantServer, Obs, ObsServer, PLAYING_PROGRAM, Stat, Tile,
};
use deckflux_devices::{Deck, DeviceError, Screen, akp05e::Akp05e, hsv293s::Hsv293s};
use deckflux_platform::{Tone, Wanted};
use image::{DynamicImage, ImageFormat};
use tauri::{AppHandle, Emitter, Manager};

use crate::{
    App, DeckInfo,
    art::Art,
    calendar,
    feeds::Feeds,
    i18n,
    panel::{self, ScreenDeck},
    readings::{Load, face_of_feed},
    tile::{self, Chart, Overlay, Typeface, Voice},
};

pub fn start(handle: AppHandle, app: App) {
    let feeds = Feeds::default();
    // Saving must survive unplugging the last deck or closing the panel.
    let saver = app.clone();
    thread::spawn(move || {
        loop {
            thread::sleep(crate::SAVE_QUIET);
            let mut shared = saver.lock();
            if shared.quitting {
                break;
            }
            if shared.pending_save_due() {
                shared.flush_pending_save();
            }
        }
    });
    // Actions run on their own thread, so delays never block the deck.
    let (actions, queue) = channel::<(Actions, Servers)>();
    // Bounded pool for slow/blocking batches so fast knob turns never spawn unbounded threads.
    let (slow_tx, slow_rx) = std::sync::mpsc::sync_channel::<(Actions, Servers)>(32);
    let slow_rx = std::sync::Arc::new(std::sync::Mutex::new(slow_rx));
    for _ in 0..8 {
        let rx = slow_rx.clone();
        let window = handle.clone();
        thread::spawn(move || {
            while let Ok((batch, servers)) = {
                let guard = rx.lock().unwrap_or_else(|e| e.into_inner());
                guard.recv()
            } {
                run(batch, &servers, &window);
            }
        });
    }
    let window = handle.clone();
    thread::spawn(move || {
        for (batch, servers) in queue {
            // A batch that waits, or talks to something that may not answer,
            // goes to the slow pool so it holds up no other key. The rest run here, in order.
            let slow = |(delay, action): &(u64, Action)| {
                use Action::{Discord, HomeAssistant, NowPlaying, Obs, Plugin, SkipTrack, Webhook};
                *delay > 0
                    || matches!(
                        action,
                        Plugin { .. }
                            | Obs { .. }
                            | Discord { .. }
                            | HomeAssistant { .. }
                            | Webhook { .. }
                            | NowPlaying { .. }
                            | SkipTrack { .. }
                    )
                    || matches!(action, Action::DialTurn { mode, .. } if matches!(
                        mode.function,
                        DialFunction::ObsVolume { .. }
                            | DialFunction::ObsScene
                            | DialFunction::DiscordMic
                            | DialFunction::DiscordOutput
                            | DialFunction::DiscordMemberVolume { .. }
                            | DialFunction::Seek { .. }
                            | DialFunction::Track { .. }
                            | DialFunction::MonitorBrightness
                    ))
            };
            if batch.iter().any(slow) {
                if slow_tx.try_send((batch, servers)).is_err() {
                    crate::log::line("slow action queue full, dropping batch");
                }
            } else {
                run(batch, &servers, &window);
            }
        }
    });
    // Each model of deck has its own thread, so none waits for another.
    let usb = Duration::from_secs(2);
    watch(Akp05e::open, handle.clone(), app.clone(), actions.clone(), feeds.clone(), usb);
    watch(Hsv293s::open, handle.clone(), app.clone(), actions.clone(), feeds.clone(), usb);
    let screen = handle.clone();
    // Looking for a window costs next to nothing, and it should fill at once.
    let soon = Duration::from_millis(200);
    watch(move || ScreenDeck::open(screen.clone()), handle, app, actions, feeds, soon);
}

/// Serves a kind of deck whenever one is plugged in.
/// How long a key shows that its action failed.
const FLASH: Duration = Duration::from_secs(3);

/// A deck that takes longer than this over a write is not going to finish it.
const PATIENCE: Duration = Duration::from_secs(5);

/// Gives up on a deck that stops answering, so it is dropped and opened again.
async fn within<T>(work: impl Future<Output = Result<T, DeviceError>>) -> Result<T, DeviceError> {
    tokio::time::timeout(PATIENCE, work).await.map_err(|_| "the deck stopped answering")?
}

fn watch<D: Deck, F: Future<Output = Result<Option<D>, DeviceError>>>(
    open: impl Fn() -> F + Send + 'static,
    handle: AppHandle,
    app: App,
    actions: Sender<(Actions, Servers)>,
    feeds: Feeds,
    // How long to wait before looking for the deck again.
    pause: Duration,
) {
    thread::spawn(move || {
        // The image conversion needs a runtime with worker threads.
        let tokio = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("cannot start the device runtime");
        tokio.block_on(async {
            while !app.lock().quitting {
                match within(open()).await {
                    Ok(Some(deck)) => {
                        let id = deck.descriptor().id;
                        report::<D>(&app, &handle, None);
                        if let Err(e) = serve(deck, &handle, &app, &actions, &feeds).await {
                            crate::log::line(&format!("deck disconnected: {e}"));
                        }
                        deckflux_platform::live().want(id, Wanted::default());
                        app.lock().decks.remove(id);
                        let _ = handle.emit("changed", ());
                    }
                    Ok(None) => report::<D>(&app, &handle, None),
                    // Most often another program, such as the maker's, has the deck.
                    Err(e) => report::<D>(&app, &handle, Some(e.to_string())),
                }
                tokio::time::sleep(pause).await;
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
    /// The button that was used, to mark it if its action fails.
    button: Option<String>,
}

impl Servers {
    /// Plugins live beside the configuration file.
    fn of(config: &Config, path: &Path) -> Self {
        Self {
            button: None,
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
            Action::Obs { command, name, .. } => {
                deckflux_platform::obs(&servers.obs, *command, name)
            }
            Action::Discord { command, slot, .. } => {
                deckflux_platform::live().discord_action(*command, *slot).map_err(|e| e.into())
            }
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
            if let Some(button) = &servers.button {
                let app = window.state::<App>();
                let mut shared = app.lock();
                shared.failed.insert(button.clone(), Instant::now() + FLASH);
                shared.revision += 1;
            }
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
    feeds: &Feeds,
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
    let mut levels: Vec<KnobLevel> = Vec::new();
    let mut dial_values = BTreeMap::new();
    let mut ask = Instant::now();
    let mut locked = false;
    // Dark after a while without input, from the deck or the computer.
    let mut asleep = false;
    let mut touched = Instant::now();
    let mut awake = SystemTime::now();
    let mut front = String::new();
    let mut load = Load::new(feeds.clone());
    // Whether the window is there to show what the live screens read.
    let mut watched = false;
    // The brightness the deck was last told.
    let mut lamp = None;
    // Whether its screens were turned off.
    let mut sleeping = false;
    // The revision last drawn; none yet.
    let mut seen = 0;
    // The live state revision and time of the last redraw, to cap the redraw rate.
    let mut last_live = 0;
    let mut last_redraw = Instant::now();
    // The same for redraws of everything; a moving picture must not hold these back.
    let mut last_whole = Instant::now();
    // Whether a speaking ring or a level meter is on show, which asks for quicker looks.
    let mut listening = false;
    // Whether a tile that moves by itself (now playing, a waiting agent) is visible.
    let mut media_visible = false;
    // How often the moving pictures on show want to be drawn.
    let mut motion: Option<Duration> = None;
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
            // The deck on the screen has nothing to switch off.
            let now = minutes > 0 && idle >= limit && d.id != panel::DESCRIPTOR.id;
            if now != asleep {
                asleep = now;
                // Sends the brightness again.
                seen = 0;
            }
            follow_front(handle, app, d.id, &mut front);
            let open = handle.get_webview_window("main").is_some();
            if open != watched {
                watched = open;
                // A new window needs every live picture.
                shown.clear();
                seen = 0;
                app.lock().values.remove(d.id);
            }
        }
        // Dark while locked, so nothing is on show, and when nobody is there.
        let dark = locked || asleep;
        if dark != sleeping {
            sleeping = dark;
            if dark {
                deckflux_platform::live().want(d.id, Wanted::default());
                within(deck.sleep()).await?;
            } else {
                within(deck.wake()).await?;
                // The deck may have lost what it showed.
                shown.clear();
                seen = 0;
                lamp = None;
            }
        }
        // Nothing is written to a sleeping deck, as that could light it again.
        let live = deckflux_platform::live();
        let live_rev = live.revision();
        // The fast path for meters and speaking rings, capped at twenty redraws a second.
        let live_due = live_rev != last_live && last_whole.elapsed() >= Duration::from_millis(50);
        let media_due = media_visible && last_whole.elapsed() >= Duration::from_millis(250);
        let motion_due = motion.is_some_and(|step| last_redraw.elapsed() >= step);
        let moving_only;
        // A knob's bar follows the turn at once, not at the next half-second.
        let mut level_moved = false;
        // Snapshot the targets, then do audio and DDC/CI reads outside the app lock.
        if !dark && (ask <= Instant::now() || app.lock().revision != seen) {
            let (mut checks, knobs) = app.lock().engine.on_deck(d.id, |engine| {
                let mut checks = Vec::new();
                engine.lit(|action| {
                    checks.push(action.clone());
                    false
                });
                let knobs = (0..d.knobs)
                    .map(|i| {
                        let dial = engine.dial(i, Instant::now());
                        let actions =
                            [Control::KnobRight(i), Control::KnobLeft(i), Control::KnobPress(i)]
                                .map(|c| engine.visible()?.get(&c)?.action.as_ref()?.resolve());
                        (i, dial, actions)
                    })
                    .collect::<Vec<_>>();
                (checks, knobs)
            });
            checks.retain(deckflux_platform::is_on);
            let before = std::mem::take(&mut levels);
            dial_values.clear();
            for (i, dial, actions) in knobs {
                let value = actions.iter().flatten().find_map(deckflux_platform::level);
                let old = before.get(usize::from(i));
                let changed = match old {
                    Some(old) if old.value == value => old.changed,
                    // Opening a page is not a change.
                    Some(_) => Some(Instant::now()),
                    None => None,
                };
                let when = app.lock().engine.on_deck(d.id, |engine| knob_bar(engine, i));
                level_moved |= old.is_some_and(|old| old.value != value || old.when != when);
                levels.push(KnobLevel { value, changed, when });
                if let Some(dial) = dial
                    && !matches!(
                        dial.mode.function,
                        DialFunction::ObsVolume { .. }
                            | DialFunction::ObsScene
                            | DialFunction::DiscordMic
                            | DialFunction::DiscordOutput
                            | DialFunction::DiscordMemberVolume { .. }
                            | DialFunction::Timer
                            | DialFunction::Brightness
                    )
                {
                    let reading = deckflux_platform::dial_view(&dial.key, &dial.mode);
                    dial_values.insert(i, (dial, reading));
                }
            }
            lit = app
                .lock()
                .engine
                .on_deck(d.id, |engine| engine.lit(|action| checks.contains(action)));
            ask = Instant::now() + Duration::from_secs(2);
        }
        let redraw = {
            let mut shared = app.lock();
            let dirty = shared.revision != std::mem::replace(&mut seen, shared.revision);
            shared.failed.retain(|_, until| *until > Instant::now());
            let failed = shared.failed.clone();
            let slow = due || dirty || live_due || media_due || level_moved;
            moving_only = !slow;
            (!dark && (slow || motion_due)).then(|| {
                let now = Instant::now();
                let (obs_server, discord_settings, ask_wanted, language, brightness, slots) =
                    shared.engine.on_deck(d.id, |engine| {
                        let visible = engine.visible();
                        let keys =
                            (0..d.keys).map(|i| (Screen::Key(i), d.key_image, Control::Key(i)));
                        let strip = d.strip_image.into_iter().flat_map(|size| {
                            (0..d.knobs)
                                .map(move |i| (Screen::Strip(i), size, Control::StripTap(i)))
                        });
                        let side =
                            (0..d.side).map(|i| (Screen::Side(i), d.key_image, Control::Side(i)));
                        let slots: Vec<ScreenSlot> = keys
                            .chain(strip)
                            .chain(side)
                            .map(|(screen, size, control)| ScreenSlot {
                                control,
                                screen,
                                size,
                                button: engine.button(control),
                                binding: visible.and_then(|v| v.get(&control)).cloned(),
                                tile: engine.tile(control, now),
                                dial: match control {
                                    Control::StripTap(i) => engine.dial(i, now),
                                    _ => None,
                                },
                            })
                            .collect();
                        let hour = chrono::Local::now().hour() as u8;
                        (
                            engine.config().obs.clone().unwrap_or_default(),
                            engine.config().discord.clone().unwrap_or_default(),
                            wanted(engine, &d),
                            engine.config().language.clone(),
                            engine.config().brightness_at(hour),
                            slots,
                        )
                    });
                (
                    obs_server,
                    discord_settings,
                    ask_wanted,
                    language,
                    brightness,
                    slots,
                    failed,
                    dirty,
                )
            })
        };
        let redrew = redraw.is_some();
        let started = Instant::now();
        if let Some((
            obs_server,
            discord_settings,
            ask_wanted,
            language,
            brightness,
            slots,
            failed,
            dirty,
        )) = redraw
        {
            // Keep slow readings (GPU, open programs, feeds) and worker updates outside the app lock.
            live.set_obs(obs_server);
            live.set_discord(discord_settings);
            // Agent tiles need no more than the half-second check and their own movement.
            media_visible = ask_wanted.media;
            listening = ask_wanted.discord_speaking || ask_wanted.obs_meters;
            live.want(d.id, ask_wanted);
            motion = slots.iter().filter_map(moves).min();
            // Between the regular redraws only what moves is drawn again.
            let slots = slots.into_iter().filter(|s| !moving_only || moves(s).is_some()).collect();
            let screens = render_screens(
                slots,
                language.as_deref(),
                brightness,
                &lit,
                &levels,
                &dial_values,
                &failed,
                &mut load,
                &mut shown,
            );
            if dirty || lamp != Some(brightness) {
                within(deck.set_brightness(brightness)).await?;
                lamp = Some(brightness);
            }
            let any = !screens.is_empty();
            let mut changed_here = false;
            for (control, screen, (width, height), face) in screens {
                let from_picture = face.picture.as_ref().map(|p| fitted(p, width, height));
                let mut picture = from_picture
                    .or_else(|| face.image.as_deref().and_then(decode_data_url))
                    .unwrap_or_else(|| DynamicImage::new_rgb8(width, height));
                if face.overlay.media.as_ref().is_some_and(|m| m.art) {
                    picture = tile::card(picture);
                }
                if let Some((percent, muted)) = face.level {
                    picture = tile::bar(picture, percent, muted);
                }
                let overlay = !face.overlay.is_empty();
                if overlay {
                    picture = tile::draw(picture, &face.overlay, face.color);
                }
                // The window asks twice a second, so it need not follow the movement.
                if watched && !moving_only {
                    let url =
                        (overlay || face.level.is_some() || face.on || face.picture.is_some())
                            .then(|| data_url(&picture))
                            .flatten();
                    let mut shared = app.lock();
                    let values = shared.values.entry(d.id).or_default();
                    // Pictures of a folder no longer on the deck would go stale.
                    let folder = face.button.strip_suffix(&control.to_string()).unwrap_or_default();
                    values.retain(|button, _| button.starts_with(folder));
                    match url {
                        Some(url) => values.insert(face.button, url),
                        None => values.remove(&face.button),
                    };
                    changed_here = true;
                }
                within(deck.set_image(screen, picture)).await?;
            }
            if any {
                within(deck.flush()).await?;
            }
            // Tells the window at once rather than at its next look.
            if changed_here {
                let _ = handle.emit("live", d.id);
            }
        }
        if redrew {
            // From when it began, so that drawing does not slow the pace.
            last_redraw = started;
            if !moving_only {
                last_live = live_rev;
                last_whole = started;
            }
        }

        let quitting = app.lock().quitting;
        if quitting {
            app.lock().flush_pending_save();
            return within(deck.off()).await;
        }

        // Input ends the wait at once; the timeout only paces redraws and holds.
        let pending = app.lock().engine.on_deck(d.id, |e| e.pending());
        let live_pending = deckflux_platform::live().revision() != last_live;
        let idle = if listening { 40 } else { 100 };
        let mut wait = Duration::from_millis(if pending || live_pending { 25 } else { idle });
        if let Some(step) = motion.filter(|_| !sleeping) {
            wait =
                wait.min(step.saturating_sub(last_redraw.elapsed()).max(Duration::from_millis(1)));
        }
        let inputs = within(deck.read(wait)).await?;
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
            let button = if matches!(input.control, Control::SwipeLeft | Control::SwipeRight) {
                app.lock().engine.on_deck(d.id, |e| e.swipe_track_control(input.control))
            } else {
                None
            };
            act(handle, app, actions, d.id, button.or(Some(input.control)), |e| {
                e.input(input.control, input.pressed, Instant::now())
            });
        }
        // Looking for changes copies the visible bindings, so only when due.
        if app.lock().engine.on_deck(d.id, |e| e.pending()) {
            // shortcut: a held key's failure is logged but not marked on the key, name
            // the control in the engine's tick to do that.
            act(handle, app, actions, d.id, None, |e| e.tick(Instant::now()));
        }
        if keep_alive.elapsed() >= Duration::from_secs(10) {
            within(deck.keep_alive()).await?;
            keep_alive = Instant::now();
        }
    }
}

fn collect_wanted(action: &Action, primary: bool, visible: bool, wanted: &mut Wanted) {
    match action {
        Action::Obs { command, speak, .. } => {
            wanted.obs = true;
            wanted.obs_meters |=
                primary && visible && (*command == Obs::Level || (*command == Obs::Mute && *speak));
        }
        Action::Discord { command, speak, .. } => {
            wanted.discord = true;
            if primary && visible {
                wanted.discord_speaking |=
                    *command == DiscordCmd::Member || (*speak && *command == DiscordCmd::Mute);
                wanted.discord_members |= *command == DiscordCmd::Member;
            }
        }
        Action::NowPlaying { .. } => wanted.media = true,
        Action::AppVolume { program, .. } if program == PLAYING_PROGRAM => wanted.media = true,
        Action::Agent { .. } => wanted.agents = true,
        Action::Sequence { steps, .. } => {
            for step in steps {
                if let Some(inner) = step.resolve() {
                    collect_wanted(&inner, false, visible, wanted);
                }
            }
        }
        Action::Toggle { first, second } => {
            for branch in [first, second] {
                if let Some(inner) = branch.resolve() {
                    collect_wanted(&inner, false, visible, wanted);
                }
            }
        }
        Action::Dial { press: Some(press), .. } => {
            if let Some(inner) = press.resolve() {
                collect_wanted(&inner, false, visible, wanted);
            }
        }
        _ => {}
    }
}

/// What the visible controls ask live integrations for.
fn wanted(engine: &Engine, d: &deckflux_devices::Descriptor) -> Wanted {
    let mut wanted = Wanted::default();
    let Some(controls) = engine.visible() else { return wanted };
    for (control, binding) in controls {
        let on_deck = match control {
            Control::Key(i) => *i < d.keys,
            Control::Side(i) => *i < d.side,
            Control::StripTap(i) => d.strip_image.is_some() && *i < d.knobs,
            Control::KnobLeft(i) | Control::KnobRight(i) | Control::KnobPress(i) => *i < d.knobs,
            Control::SwipeLeft | Control::SwipeRight => d.strip_image.is_some(),
        };
        if !on_deck {
            continue;
        }
        let visible = match control {
            Control::Key(_) | Control::Side(_) => true,
            Control::StripTap(i) => engine.dial(*i, Instant::now()).is_none(),
            _ => false,
        };
        for (primary, action) in [
            (true, &binding.action),
            (false, &binding.long_action),
            (false, &binding.double_action),
        ] {
            if let Some(resolved) = action.as_ref().and_then(|a| a.resolve()) {
                collect_wanted(&resolved, primary, visible, &mut wanted);
            }
        }
    }
    for i in 0..d.knobs {
        let Some(dial) = engine.dial(i, Instant::now()) else { continue };
        match dial.mode.function {
            DialFunction::ObsVolume { .. } => {
                wanted.obs = true;
                wanted.obs_meters = true;
            }
            DialFunction::ObsScene => wanted.obs = true,
            DialFunction::DiscordMic | DialFunction::DiscordOutput => wanted.discord = true,
            DialFunction::DiscordMemberVolume { .. } => {
                wanted.discord = true;
                wanted.discord_members = true;
            }
            DialFunction::Seek { .. } | DialFunction::Track { .. } => wanted.media = true,
            DialFunction::AppVolume { program } if program == PLAYING_PROGRAM => {
                wanted.media = true
            }
            _ => {}
        }
    }
    wanted
}

/// Everything a screen shows.
#[derive(Clone, PartialEq)]
struct Face {
    /// The button it belongs to, across profiles and folders.
    button: String,
    image: Option<String>,
    overlay: Overlay,
    color: [u8; 3],
    level: Option<(u8, bool)>,
    /// A picture from a live integration (album art).
    picture: Option<std::sync::Arc<deckflux_platform::Picture>>,
    /// Whether the screen shows its on image.
    on: bool,
}

/// Read-only snapshot of one screen taken under the app lock so rendering runs outside it.
struct ScreenSlot {
    control: Control,
    screen: Screen,
    size: (u32, u32),
    button: String,
    binding: Option<deckflux_core::Binding>,
    tile: Option<Tile>,
    dial: Option<DialView>,
}

/// How long a bar shown only on a change stays.
const LEVEL_SHOWN: Duration = Duration::from_secs(2);

/// The volume a knob turns and when its bar shows.
struct KnobLevel {
    value: Option<(u8, bool)>,
    changed: Option<Instant>,
    when: LevelBar,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum LevelBar {
    Always,
    OnChange,
    Never,
}

impl KnobLevel {
    fn shown(&self) -> Option<(u8, bool)> {
        let recent = self.changed.is_some_and(|at| at.elapsed() < LEVEL_SHOWN);
        match self.when {
            LevelBar::Always => self.value,
            LevelBar::OnChange if recent => self.value,
            _ => None,
        }
    }
}

/// The user's choice, kept in the style of any of the knob's bindings.
fn knob_bar(engine: &Engine, knob: u8) -> LevelBar {
    let chosen = [Control::KnobLeft(knob), Control::KnobRight(knob), Control::KnobPress(knob)]
        .into_iter()
        .find_map(|c| engine.visible()?.get(&c)?.style.as_ref()?["level"].as_str());
    match chosen {
        Some("change") => LevelBar::OnChange,
        Some("never") => LevelBar::Never,
        _ => LevelBar::Always,
    }
}

/// How often this screen's picture moves, if it does.
fn moves(slot: &ScreenSlot) -> Option<Duration> {
    let action = slot.binding.as_ref()?.action.as_ref()?.resolve()?;
    let Action::Agent { tool, mascot, view, still, sleep, .. } = action else { return None };
    if still || view == "usage" || mascot == "none" || slot.dial.is_some() {
        return None;
    }
    let tool = match tool.as_str() {
        "claude_app" => "claude",
        "chatgpt" => "codex",
        other => other,
    };
    let state = crate::agents::state(tool);
    if asleep(&state, sleep) {
        return Some(crate::mascot::SLEEPING);
    }
    Some(crate::mascot::step(state.phase))
}

/// Nothing has happened for `minutes`, and nobody is waited for; 0 is never.
fn asleep(state: &crate::agents::AgentState, minutes: u32) -> bool {
    matches!(state.phase, Phase::Idle | Phase::Done)
        && minutes > 0
        && state.updated.is_some_and(|at| at.elapsed().as_secs() >= u64::from(minutes) * 60)
}

#[allow(clippy::too_many_arguments)]
fn render_screens(
    slots: Vec<ScreenSlot>,
    language: Option<&str>,
    brightness: u8,
    lit: &[Control],
    levels: &[KnobLevel],
    dial_values: &BTreeMap<u8, (DialView, deckflux_platform::DialReading)>,
    failed: &BTreeMap<String, Instant>,
    load: &mut Load,
    shown: &mut BTreeMap<Control, Face>,
) -> Vec<(Control, Screen, (u32, u32), Face)> {
    slots
        .into_iter()
        .filter_map(|slot| {
            let mut face = if let Control::StripTap(i) = slot.control
                && let Some(dial) = slot.dial.as_ref()
            {
                let reading = dial_values
                    .get(&i)
                    .filter(|(old, _)| old == dial)
                    .map(|(_, value)| value.clone());
                dial_face(&slot.button, language, brightness, dial, reading)
            } else {
                face(&slot, language, lit, load)
            };
            if let Control::StripTap(i) = slot.control
                && face.level.is_none()
            {
                face.level = levels.get(usize::from(i)).and_then(KnobLevel::shown);
            }
            if failed.contains_key(&face.button) {
                face.overlay.alert = Some(tile::ALARM);
            }
            (shown.get(&slot.control) != Some(&face)).then(|| {
                shown.insert(slot.control, face.clone());
                (slot.control, slot.screen, slot.size, face)
            })
        })
        .collect()
}

/// The strip zone of a knob taken by a dial: its mode, its value and a bar.
fn dial_face(
    button: &str,
    language: Option<&str>,
    brightness: u8,
    dial: &DialView,
    reading: Option<deckflux_platform::DialReading>,
) -> Face {
    let word = |key: &str| i18n::text(language, &i18n::system_language(), key);
    let night = dial.night && dial.mode.function == DialFunction::Brightness;
    let key = if night { "brightnessNight" } else { dial.mode.function.key() };
    let title = word(&format!("dial.{key}"));
    let header =
        if dial.count > 1 { format!("{title} {}/{}", dial.index + 1, dial.count) } else { title };
    let mut overlay = Overlay { header: Some(header), ..Overlay::default() };
    let mut bar = None;
    let mut muted = false;
    match &dial.mode.function {
        DialFunction::Timer => {
            if let Some(timer) = dial.timer {
                overlay.text = Some(duration(timer.left));
                let total = timer.total.as_millis();
                if let Some(percent) = timer
                    .left
                    .as_millis()
                    .checked_mul(100)
                    .and_then(|value| value.checked_div(total))
                {
                    bar = Some((percent as u8).min(100));
                }
                if timer.done {
                    overlay.alert = Some(tile::GOOD);
                }
            }
        }
        DialFunction::Brightness => {
            overlay.text = Some(format!("{brightness}%"));
            bar = Some(brightness);
        }
        _ => {
            let reading = if matches!(
                dial.mode.function,
                DialFunction::ObsVolume { .. }
                    | DialFunction::ObsScene
                    | DialFunction::DiscordMic
                    | DialFunction::DiscordOutput
                    | DialFunction::DiscordMemberVolume { .. }
            ) {
                deckflux_platform::dial_view(&dial.key, &dial.mode)
            } else {
                reading.unwrap_or_default()
            };
            overlay.text = Some(reading.value);
            overlay.icon = reading.picture;
            bar = reading.bar;
            muted = reading.muted;
        }
    }
    overlay.typeface = Typeface::Plain;
    Face {
        button: button.to_string(),
        image: None,
        overlay,
        color: [255; 3],
        level: bar.map(|b| (b, muted)),
        picture: None,
        on: false,
    }
}

/// `fit_picture`, remembered for the last few covers: a now-playing screen is
/// drawn again every second and scaling costs more than the rest of it.
fn fitted(
    picture: &std::sync::Arc<deckflux_platform::Picture>,
    width: u32,
    height: u32,
) -> DynamicImage {
    type Fitted = Vec<(std::sync::Arc<deckflux_platform::Picture>, u32, u32, DynamicImage)>;
    static CACHE: std::sync::Mutex<Fitted> = std::sync::Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let same = |(p, w, h, _): &&(_, u32, u32, _)| {
        std::sync::Arc::ptr_eq(p, picture) && (*w, *h) == (width, height)
    };
    if let Some((_, _, _, image)) = cache.iter().find(same) {
        return image.clone();
    }
    if cache.len() >= 4 {
        cache.remove(0);
    }
    let image = fit_picture(picture, width, height);
    cache.push((picture.clone(), width, height, image.clone()));
    image
}

/// Cuts and scales a picture to cover a screen.
fn fit_picture(picture: &deckflux_platform::Picture, width: u32, height: u32) -> DynamicImage {
    let Some(source) =
        image::RgbaImage::from_raw(picture.width, picture.height, picture.rgba.clone())
    else {
        return DynamicImage::new_rgb8(width, height);
    };
    if width == 0 || height == 0 {
        return DynamicImage::new_rgb8(width, height);
    }
    let scale = (width as f32 / source.width().max(1) as f32)
        .max(height as f32 / source.height().max(1) as f32);
    let resized_w = ((source.width() as f32 * scale).ceil() as u32).max(width);
    let resized_h = ((source.height() as f32 * scale).ceil() as u32).max(height);
    let resized = image::imageops::resize(
        &source,
        resized_w,
        resized_h,
        image::imageops::FilterType::Triangle,
    );
    let x = (resized_w - width) / 2;
    let y = (resized_h - height) / 2;
    DynamicImage::ImageRgba8(image::imageops::crop_imm(&resized, x, y, width, height).to_image())
}

/// A now-playing screen: album art when chosen, title, artist, time and progress.
fn now_playing_face(
    button: &str,
    language: Option<&str>,
    binding: Option<&deckflux_core::Binding>,
    source: &str,
) -> Face {
    let word = |key: &str| i18n::text(language, &i18n::system_language(), key);
    let media = deckflux_platform::media_state();
    let chosen = media.pick(source);
    let style = binding.and_then(|b| b.style.as_ref());
    let part = |name: &str| style.and_then(|s| s[name].as_str()).unwrap_or_default();
    let flag =
        |name: &str, fallback: bool| style.and_then(|s| s[name].as_bool()).unwrap_or(fallback);
    let face = tile::MediaFace::named(part("face"));
    let show_program = flag("show_program", false);
    let show_artist = flag("show_artist", true);
    let show_time = part("time") != "none";
    let scroll = flag("scroll", false);
    let (live, title, artist, program, icon, playing, art, time, progress) = match chosen {
        Some(session) if session.has_session() => {
            let position = session.position_now();
            let has_timeline = session.has_timeline();
            let time = if show_time && has_timeline {
                match part("time") {
                    "position" => clock_ms(position),
                    "both" => format!("{} / {}", clock_ms(position), clock_ms(session.duration_ms)),
                    _ => format!("-{}", clock_ms(session.duration_ms.saturating_sub(position))),
                }
            } else {
                String::new()
            };
            let progress = has_timeline
                .then(|| ((position * 100) / session.duration_ms.max(1)).min(100) as u8);
            (
                true,
                session.display_title(),
                if show_artist { session.artist.clone() } else { String::new() },
                if show_program { session.program_name.clone() } else { String::new() },
                if show_program { session.icon.clone() } else { None },
                session.playing,
                session.art.clone(),
                time,
                progress,
            )
        }
        _ => (
            false,
            word("tile.nowPlayingNone"),
            String::new(),
            if show_program && !source.is_empty() {
                deckflux_platform::media_source_name(source)
            } else {
                String::new()
            },
            None,
            false,
            None,
            String::new(),
            None,
        ),
    };
    let use_art = matches!(face, tile::MediaFace::Auto | tile::MediaFace::Art) && art.is_some();
    let tick = if scroll {
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64 / 250)
            .unwrap_or(0)
    } else {
        0
    };
    let media_overlay = tile::MediaOverlay {
        title,
        artist,
        program,
        program_icon: icon,
        playing,
        time,
        progress,
        face,
        show_program,
        scroll,
        tick,
        art: use_art,
        live,
    };
    let overlay = Overlay {
        media: Some(media_overlay),
        typeface: Typeface::named(Some(part("font"))),
        accent: Some(part("accent")).filter(|a| !a.is_empty()).map(|a| tile::color(Some(a))),
        ..Overlay::default()
    };
    Face {
        button: button.to_string(),
        image: binding.and_then(|b| b.image.clone()),
        overlay,
        color: tile::color(Some(part("text_color")).filter(|c| !c.is_empty())),
        level: None,
        picture: if use_art { art } else { None },
        on: false,
    }
}

fn clock_ms(ms: u64) -> String {
    duration(Duration::from_millis(ms))
}

/// A tile of an AI tool: its phase, usage limits and a pulse while it waits.
struct AgentLook<'a> {
    mascot: &'a str,
    view: &'a str,
    pool: &'a str,
    used: bool,
    still: bool,
    sleep: u32,
}

fn agent_face(
    button: &str,
    language: Option<&str>,
    binding: Option<&deckflux_core::Binding>,
    tool: &str,
    AgentLook { mascot, view, pool, used, still, sleep }: AgentLook,
) -> Face {
    let word = |key: &str| i18n::text(language, &i18n::system_language(), key);
    // The desktop apps share their tool's account and events.
    let tool = match tool {
        "claude_app" => "claude",
        "chatgpt" => "codex",
        other => other,
    };
    let state = crate::agents::state(tool);
    let usage = crate::usage::get(tool, pool);
    let phase_key = match state.phase {
        // Nothing to say before the first event: the tool's name is more use.
        Phase::NoData | Phase::Idle => "",
        Phase::Working => "agent.working",
        Phase::Waiting => "agent.waiting",
        Phase::Done => "agent.done",
    };
    let millis = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let pulse = (millis / 500).is_multiple_of(2);
    // Asleep is the same drawing as before the first event, without a frame around it.
    let sleeping = asleep(&state, sleep);
    let looks = if sleeping { Phase::NoData } else { state.phase };
    let alert = match looks {
        Phase::NoData | Phase::Idle => None,
        Phase::Working => Some(tile::ACCENT),
        Phase::Waiting => pulse.then_some(tile::WARN),
        Phase::Done => Some(tile::GOOD),
    };
    let style = binding.and_then(|b| b.style.as_ref());
    let part = |name: &str| style.and_then(|s| s[name].as_str()).unwrap_or_default();
    let image = binding.and_then(|b| b.image.clone());
    let detailed = view == "usage";
    let name = word(&format!("agent.tool.{tool}"));
    // Without a picture to tell the tools apart, the name stands with the state.
    let shown = match mascot {
        _ if detailed || image.is_some() => None,
        "none" => None,
        "" => match tool {
            "claude" => Some("pixel_buddy"),
            "codex" => Some("code_cloud"),
            "antigravity" => Some("jelly"),
            "opencode" => Some("cat_hacker"),
            _ => None,
        },
        name => Some(name),
    };
    let status = match (phase_key, shown) {
        ("", _) => name,
        (key, Some(_)) => word(key),
        (key, None) => format!("{name} · {}", word(key)),
    };
    let now =
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // Claude Code's status line is fresher than what was last asked.
    let limits = if state.limits.is_empty() { &usage.limits } else { &state.limits };
    let bars = limits
        .iter()
        .map(|limit| {
            let left = 100u32.saturating_sub(limit.percent) as u8;
            let shown = if used { 100 - left } else { left };
            let mut text = format!("{} {shown}%", limit.label);
            if let Some(at) = limit.resets_at.filter(|at| *at > now && (detailed || left == 0)) {
                text = format!("{text} · {}", span(at - now));
            }
            (text, shown, left)
        })
        .collect::<Vec<_>>();
    let note = match usage.tokens {
        // Without limits the tokens are what there is to show.
        Some(tokens) if detailed || (bars.is_empty() && usage.problem.is_none()) => {
            Some(word("agent.tokens").replace("{n}", &short_count(tokens)))
        }
        _ if bars.is_empty() => usage.problem.map(word),
        _ => None,
    };
    let overlay = Overlay {
        agent: Some(tile::AgentOverlay {
            status,
            status_color: alert.unwrap_or([235; 3]),
            mascot: shown.and_then(|name| crate::mascot::picture(name, looks, millis, still)),
            bars,
            note,
        }),
        alert,
        typeface: Typeface::named(Some(part("font"))),
        ..Overlay::default()
    };
    Face {
        button: button.to_string(),
        image,
        overlay,
        color: tile::color(Some(part("text_color")).filter(|c| !c.is_empty())),
        level: None,
        picture: None,
        on: false,
    }
}

/// `2d 4h`, `1h 21m` or `7m`.
fn span(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60);
    match (minutes / 1440, minutes / 60, minutes % 60) {
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {}h", h % 24),
    }
}

fn short_count(count: u64) -> String {
    match count {
        1_000_000.. => format!("{:.1}M", count as f64 / 1e6),
        1_000.. => format!("{}k", count / 1000),
        _ => count.to_string(),
    }
}

fn face(slot: &ScreenSlot, language: Option<&str>, lit: &[Control], load: &mut Load) -> Face {
    let binding = slot.binding.as_ref();
    let action = binding.and_then(|b| b.action.as_ref()).and_then(|a| a.resolve());
    if let Some(Action::NowPlaying { source, .. }) = &action {
        return now_playing_face(&slot.button, language, binding, source);
    }
    if let Some(Action::Agent { tool, mascot, view, pool, count, still, sleep }) = &action {
        let used = count == "used";
        let look = AgentLook { mascot, view, pool, used, still: *still, sleep: *sleep };
        return agent_face(&slot.button, language, binding, tool, look);
    }
    let tile = slot.tile.clone();
    let live = action.as_ref().and_then(|a| deckflux_platform::live().state(a));
    let on = lit.contains(&slot.control)
        || matches!(tile, Some(Tile::Timer { done: true, .. }))
        || live.as_ref().is_some_and(|l| l.on == Some(true));
    let image = binding.and_then(|b| {
        if on && b.on_image.is_some() { b.on_image.clone() } else { b.image.clone() }
    });
    let style = binding.and_then(|b| b.style.as_ref());
    let part = |name| style.and_then(|s| s[name].as_str()).unwrap_or_default();
    let shape = part("face");
    let word = |key: &str| i18n::text(language, &i18n::system_language(), key);
    let mut overlay = match tile {
        None => Overlay::default(),
        Some(Tile::Clock { date: true, zone, no_occasions, .. }) => {
            match date_in(&zone, chrono::Utc::now()) {
                Some(day) => date_face(shape, day, !no_occasions, word),
                None => text("?".into()),
            }
        }
        Some(Tile::Clock { seconds, zone, .. }) => {
            let now = time_in(&zone, chrono::Utc::now(), "%H:%M:%S");
            clock_face(shape, &now, seconds)
        }
        Some(Tile::Timer { time, length, rest, .. }) => {
            let mut overlay = timer_face(shape, time, length);
            overlay.alert = rest.then_some(tile::GOOD);
            overlay
        }
        Some(Tile::Counter(count)) => text(count.to_string()),
        Some(Tile::Monitor { source, gauge, warn, alarm }) => {
            let mut overlay = load.monitor(source, gauge, warn, alarm);
            // A bare dash would not say that something is missing on this computer.
            if source == Stat::CpuTemp && overlay.text.as_deref() == Some("-") {
                overlay.text = Some(word("tile.noCpuTemp"));
            }
            overlay
        }
        Some(Tile::Feed(action)) => {
            face_of_feed(&load.feeds, action, language, &i18n::system_language(), shape)
        }
    };
    if let Some(Action::Run { program, .. }) = &action {
        overlay.dot = load.is_open(program);
    }
    let mut bar = None;
    if let Some(live) = &live {
        if let Some(text) = &live.text {
            overlay.text = Some(text.clone());
        }
        if let Some(note) = live.note {
            overlay.text = Some(word(note));
        }
        if let Some(tone) = live.tone {
            overlay.alert = Some(match tone {
                Tone::Good => tile::GOOD,
                Tone::Warn => tile::WARN,
                Tone::Alarm => tile::ALARM,
                Tone::Live => tile::ACCENT,
            });
        }
        if let Some(speaking) = live.speaking {
            overlay.speaking = Some(speaking);
        }
        bar = live.bar;
    }
    overlay.typeface = Typeface::named(Some(part("font")));
    overlay.accent = Some(part("accent")).filter(|a| !a.is_empty()).map(|a| tile::color(Some(a)));
    // A weather tile is captioned with its town even without a label.
    overlay.caption = binding.is_some_and(|b| {
        !b.label.is_empty() || b.action.as_ref().is_some_and(|a| a.id == "weather")
    });
    let color = tile::color(Some(part("text_color")).filter(|c| !c.is_empty()));
    let picture = live.as_ref().and_then(|l| l.picture.clone());
    // A Discord switch is drawn as Discord's own, unless the key was given a picture of its own.
    if let (Some(Action::Discord { command, .. }), Some(live), Some(off)) =
        (&action, &live, live.as_ref().and_then(|l| l.on))
    {
        let icon = binding.and_then(|b| b.icon.as_deref()).unwrap_or_default();
        let stock = icon.is_empty() || icon.starts_with("lucide:");
        if matches!(command, DiscordCmd::Mute | DiscordCmd::Deafen) && stock {
            let headset = *command == DiscordCmd::Deafen || live.deaf;
            let speaking = live.speaking.filter(|_| !live.deaf);
            overlay.voice = Some(Voice { headset, off, speaking });
            overlay.speaking = None;
        }
    }
    overlay.people = live.as_ref().and_then(|l| l.people.clone());
    let image = image.filter(|_| overlay.voice.is_none() && overlay.people.is_none());
    // A message such as "set up Discord" is unreadable across the key's own icon and label.
    let image = image.filter(|_| live.as_ref().is_none_or(|l| l.note.is_none()));
    Face {
        button: slot.button.clone(),
        image,
        overlay,
        color,
        level: bar.map(|b| (b, false)),
        picture,
        on,
    }
}

fn text(text: String) -> Overlay {
    Overlay { text: Some(text), ..Overlay::default() }
}

fn art(art: Art) -> Overlay {
    Overlay { art: Some(art), ..Overlay::default() }
}

/// A clock showing `now`, as `%H:%M:%S`, in the chosen shape.
pub fn clock_face(shape: &str, now: &str, seconds: bool) -> Overlay {
    let mut parts = now.split(':').filter_map(|p| p.parse::<u32>().ok());
    let (Some(hour), Some(minute), Some(second)) = (parts.next(), parts.next(), parts.next())
    else {
        return text(now.into());
    };
    let short = format!("{hour:02}:{minute:02}");
    match shape {
        "analog" => art(Art::Analog { hour, minute, second: seconds.then_some(second) }),
        "stack" => art(Art::Stack { hour, minute }),
        "flip" => art(Art::Flip { hour, minute }),
        // The ring fills with the seconds of the minute.
        "ring" => art(Art::Dial { part: (second * 100 / 59).min(100) as u8, text: short }),
        _ => text(if seconds { now.into() } else { short }),
    }
}

pub fn date_face(
    shape: &str,
    day: chrono::NaiveDate,
    occasions: bool,
    word: impl Fn(&str) -> String,
) -> Overlay {
    match shape {
        "plain" => text(day.format("%d.%m").to_string()),
        "big" => art(Art::Big(page(day, occasions, word))),
        _ => art(Art::Page(page(day, occasions, word))),
    }
}

/// A countdown with `time` left of `length`, or a stopwatch when that is zero.
pub fn timer_face(shape: &str, time: Duration, length: Duration) -> Overlay {
    // A stopwatch's ring goes round once a minute.
    let part = if length.is_zero() {
        time.as_secs() % 60 * 100 / 59
    } else {
        time.as_millis() as u64 * 100 / length.as_millis().max(1) as u64
    };
    let part = part.min(100) as u8;
    match shape {
        "ring" => art(Art::Dial { part, text: duration(time) }),
        "bar" => Overlay { chart: Some(Chart::Bar(part)), ..text(duration(time)) },
        _ => text(duration(time)),
    }
}

/// The time in `zone`, the computer's own when none is named. A name nobody
/// knows shows a question mark rather than a wrong time.
fn time_in(zone: &str, now: chrono::DateTime<chrono::Utc>, format: &str) -> String {
    if zone.is_empty() {
        return now.with_timezone(&chrono::Local).format(format).to_string();
    }
    match zone.parse::<chrono_tz::Tz>() {
        Ok(zone) => now.with_timezone(&zone).format(format).to_string(),
        Err(_) => "?".into(),
    }
}

/// Today in `zone`, as [`time_in`] reads it.
fn date_in(zone: &str, now: chrono::DateTime<chrono::Utc>) -> Option<chrono::NaiveDate> {
    time_in(zone, now, "%Y-%m-%d").parse().ok()
}

fn page(day: chrono::NaiveDate, occasions: bool, word: impl Fn(&str) -> String) -> tile::Page {
    let weekday = day.weekday().number_from_monday();
    let polish = word("calendar.language") == "pl";
    let found = occasions.then(|| calendar::occasion(day, polish)).flatten();
    let free = weekday == 7 || found.is_some_and(|o| o.free);
    let band = match weekday {
        _ if free => [220, 38, 38],
        6 => [234, 88, 12],
        _ => [37, 99, 235],
    };
    tile::Page {
        month: word(&format!("calendar.month.{}", day.month())),
        weekday: word(&format!("calendar.weekday.{weekday}")),
        day: day.day(),
        occasion: found.map(|o| word(&format!("calendar.{}", o.key))),
        band,
        free,
    }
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
    control: Option<Control>,
    react: impl FnOnce(&mut Engine) -> Actions,
) {
    let (batch, servers, changed) = {
        let mut shared = app.lock();
        if shared.quitting {
            return;
        }
        let before = shared.engine.config().clone();
        shared.engine.set_hour(chrono::Timelike::hour(&chrono::Local::now()) as u8);
        let (batch, changed, save, button) = shared.engine.on_deck(deck, |engine| {
            // Named before the action, which may leave the folder it is in.
            let button = control.map(|c| engine.button(c));
            let profile = engine.config().active_profile.clone();
            let before = engine.visible().cloned();
            let levels = |c: &Config| (c.brightness, c.night);
            let brightness = levels(engine.config());
            let batch = react(engine);
            let switched = profile != engine.config().active_profile;
            let dimmed = brightness != levels(engine.config());
            let changed = switched || dimmed || before.as_ref() != engine.visible();
            (batch, changed, switched || dimmed, button)
        });
        if save {
            // Especially brightness turns: write once the knob rests, not every tick.
            shared.defer_save(before);
        }
        shared.revision += u64::from(changed);
        let servers = Servers { button, ..Servers::of(shared.engine.config(), &shared.path) };
        (batch, servers, changed)
    };
    if changed {
        let _ = handle.emit("changed", ());
    }
    if !batch.is_empty() {
        let _ = actions.send((batch, servers));
    }
}

pub(crate) fn data_url(picture: &DynamicImage) -> Option<String> {
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(format!("data:image/png;base64,{}", STANDARD.encode(png.into_inner())))
}

/// A screen's own picture. Kept decoded, as a moving tile needs it for every frame.
fn decode_data_url(url: &str) -> Option<DynamicImage> {
    static CACHE: LazyLock<std::sync::Mutex<HashMap<String, DynamicImage>>> =
        LazyLock::new(Default::default);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(image) = cache.get(url) {
        return Some(image.clone());
    }
    let data = url.strip_prefix("data:image/png;base64,")?;
    let image = image::load_from_memory(&STANDARD.decode(data).ok()?).ok()?;
    // shortcut: forgotten all at once; a real LRU if people keep more pictures than this.
    if cache.len() >= 64 {
        cache.clear();
    }
    cache.insert(url.to_string(), image.clone());
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What makes a silent deck be dropped, so that it is opened again.
    #[tokio::test(start_paused = true)]
    async fn gives_up_on_a_deck_that_never_answers() {
        assert!(within(std::future::pending::<Result<(), DeviceError>>()).await.is_err());
        assert!(within(async { Ok(()) }).await.is_ok());
    }

    #[test]
    fn only_the_active_obs_volume_mode_needs_meters() {
        let mut config = Config::default();
        let action = deckflux_core::ActionRef {
            id: "dial".into(),
            version: 1,
            params: serde_json::json!({"modes":[{"function":"obs_scene"},{"function":"obs_volume","input":"Test"}]}),
        };
        let profile = config.profiles.get_mut("default").unwrap();
        profile.folders.entry("root".into()).or_default().insert(
            Control::KnobLeft(0),
            deckflux_core::Binding { action: Some(action), ..Default::default() },
        );
        let desc = deckflux_devices::Descriptor {
            id: "test",
            name: "Test",
            keys: 10,
            key_columns: 5,
            knobs: 1,
            key_image: (120, 120),
            strip_image: Some((176, 112)),
            side: 0,
            holds: true,
        };
        let mut engine = Engine::new(config);
        assert!(wanted(&engine, &desc).obs);
        assert!(!wanted(&engine, &desc).obs_meters);
        engine.input(Control::KnobPress(0), true, Instant::now());
        assert!(wanted(&engine, &desc).obs_meters);
        let no_knobs = deckflux_devices::Descriptor { knobs: 0, ..desc };
        assert!(!wanted(&engine, &no_knobs).obs_meters);
    }

    #[test]
    fn a_bar_shows_when_the_user_says() {
        let level = |when, changed| KnobLevel { value: Some((40, false)), changed, when };
        let now = Some(Instant::now());
        assert!(level(LevelBar::Always, None).shown().is_some());
        assert!(level(LevelBar::Never, now).shown().is_none());
        assert!(level(LevelBar::OnChange, None).shown().is_none());
        assert!(level(LevelBar::OnChange, now).shown().is_some());
    }

    #[test]
    fn a_mascot_sleeps_after_a_long_quiet_spell() {
        let quiet = |phase, minutes: u64| crate::agents::AgentState {
            phase,
            updated: Instant::now().checked_sub(Duration::from_secs(minutes * 60)),
            ..Default::default()
        };
        assert!(asleep(&quiet(Phase::Done, 6), 5));
        assert!(!asleep(&quiet(Phase::Done, 4), 5));
        assert!(!asleep(&quiet(Phase::Waiting, 60), 5));
        assert!(!asleep(&quiet(Phase::Idle, 60), 0));
    }

    #[test]
    fn tells_the_time_of_a_named_zone() {
        let noon = "2027-01-01T12:00:00Z".parse().unwrap();
        assert_eq!(time_in("Asia/Tokyo", noon, "%H:%M"), "21:00");
        assert_eq!(time_in("America/New_York", noon, "%H:%M"), "07:00");
        assert_eq!(time_in("Nowhere/At_all", noon, "%H:%M"), "?");
    }

    #[test]
    fn render_screens_tracks_changes_without_engine_lock() {
        let mut load = Load::new(Feeds::default());
        let mut shown = BTreeMap::new();
        let failed = BTreeMap::new();
        let dials = BTreeMap::new();
        let slot = || ScreenSlot {
            control: Control::Key(0),
            screen: Screen::Key(0),
            size: (120, 120),
            button: "default/root/key0".into(),
            binding: Some(deckflux_core::Binding {
                action: Some(deckflux_core::ActionRef {
                    id: "counter".into(),
                    version: 1,
                    params: serde_json::json!({}),
                }),
                ..Default::default()
            }),
            tile: Some(Tile::Counter(7)),
            dial: None,
        };
        let first = render_screens(
            vec![slot()],
            Some("en"),
            60,
            &[],
            &[],
            &dials,
            &failed,
            &mut load,
            &mut shown,
        );
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].3.overlay.text.as_deref(), Some("7"));
        let second = render_screens(
            vec![slot()],
            Some("en"),
            60,
            &[],
            &[],
            &dials,
            &failed,
            &mut load,
            &mut shown,
        );
        assert!(second.is_empty());
    }

    #[test]
    fn wanted_tracks_discord_speaking_and_members() {
        let mut config = Config::default();
        let profile = config.profiles.get_mut("default").unwrap();
        profile.folders.entry("root".into()).or_default().insert(
            Control::Key(0),
            deckflux_core::Binding {
                action: Some(deckflux_core::ActionRef {
                    id: "discord".into(),
                    version: 1,
                    params: serde_json::json!({ "command": "mute", "speak": true }),
                }),
                ..Default::default()
            },
        );
        let desc = deckflux_devices::Descriptor {
            id: "test",
            name: "Test",
            keys: 10,
            key_columns: 5,
            knobs: 0,
            key_image: (120, 120),
            strip_image: None,
            side: 0,
            holds: true,
        };
        let mut status = profile.folders["root"][&Control::Key(0)].clone();
        status.action.as_mut().unwrap().params = serde_json::json!({ "command": "status" });
        profile.folders.get_mut("root").unwrap().insert(Control::Key(1), status);
        let engine = Engine::new(config);
        let w = wanted(&engine, &desc);
        assert!(w.discord);
        assert!(w.discord_speaking);
        assert!(!w.discord_members);
    }

    #[test]
    fn wanted_walks_nested_actions_and_skips_controls_off_deck() {
        let mut config = Config::default();
        let profile = config.profiles.get_mut("default").unwrap();
        let root = profile.folders.entry("root".into()).or_default();
        root.insert(
            Control::Key(0),
            deckflux_core::Binding {
                action: Some(deckflux_core::ActionRef {
                    id: "toggle".into(),
                    version: 1,
                    params: serde_json::json!({
                        "first": { "id": "obs", "version": 1, "params": { "command": "record" } },
                        "second": { "id": "media", "version": 1, "params": { "command": "mute" } }
                    }),
                }),
                ..Default::default()
            },
        );
        root.insert(
            Control::KnobPress(0),
            deckflux_core::Binding {
                action: Some(deckflux_core::ActionRef {
                    id: "dial".into(),
                    version: 1,
                    params: serde_json::json!({
                        "modes": [{ "function": "volume" }],
                        "press": { "id": "discord", "version": 1, "params": { "command": "mute" } }
                    }),
                }),
                ..Default::default()
            },
        );
        // Key 12 does not exist on a 10-key deck.
        root.insert(
            Control::Key(12),
            deckflux_core::Binding {
                action: Some(deckflux_core::ActionRef {
                    id: "now_playing".into(),
                    version: 1,
                    params: serde_json::json!({}),
                }),
                ..Default::default()
            },
        );
        let desc = deckflux_devices::Descriptor {
            id: "akp05e",
            name: "Test",
            keys: 10,
            key_columns: 5,
            knobs: 1,
            key_image: (120, 120),
            strip_image: Some((176, 112)),
            side: 0,
            holds: true,
        };
        let engine = Engine::new(config);
        let w = wanted(&engine, &desc);
        assert!(w.obs);
        assert!(w.discord);
        assert!(!w.media);
    }
}
