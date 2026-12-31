//! The background loop that owns the deck: it reconnects, draws and reacts to input.

use std::{
    sync::mpsc::{Sender, channel},
    thread,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use deckflux_core::{Actions, Control, Engine};
use deckflux_devices::{Deck, DeviceError, Screen, akp05e::Akp05e};
use image::DynamicImage;
use tauri::{AppHandle, Emitter};

use crate::{App, DeckInfo};

pub fn start(handle: AppHandle, app: App) {
    // Actions run on their own thread, so delays never block the deck.
    let (actions, queue) = channel::<Actions>();
    let window = handle.clone();
    thread::spawn(move || {
        for batch in queue {
            for (delay, action) in batch {
                thread::sleep(Duration::from_millis(delay));
                if let Err(e) = deckflux_platform::execute(&action) {
                    // The window shows it, if it is open.
                    let _ = window.emit("action-failed", e.to_string());
                }
            }
        }
    });
    thread::spawn(move || {
        let tokio = tokio::runtime::Runtime::new().expect("cannot start the device runtime");
        tokio.block_on(async {
            loop {
                match Akp05e::open().await {
                    Ok(Some(deck)) => {
                        if let Err(e) = serve(deck, &handle, &app, &actions).await {
                            eprintln!("deck disconnected: {e}");
                        }
                        app.lock().deck = None;
                        let _ = handle.emit("changed", ());
                    }
                    Ok(None) => {}
                    Err(e) => eprintln!("cannot open the deck: {e}"),
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    });
}

async fn serve(
    mut deck: impl Deck,
    handle: &AppHandle,
    app: &App,
    actions: &Sender<Actions>,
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
    // Screens showing their "on" image. The system can change under us (a mute
    // from elsewhere), so it is read again regularly and after any input.
    let mut lit: Vec<Control> = Vec::new();
    let mut check = Instant::now();
    let mut front = String::new();
    loop {
        if check <= Instant::now() {
            follow_front(handle, app, &mut front);
        }
        let redraw = {
            let mut shared = app.lock();
            if shared.dirty || check <= Instant::now() {
                let now = shared.engine.lit(deckflux_platform::is_on);
                shared.dirty |= now != lit;
                lit = now;
                check = Instant::now() + Duration::from_millis(500);
            }
            std::mem::take(&mut shared.dirty).then(|| {
                let visible = shared.engine.visible();
                let image = |c| {
                    let b = visible.and_then(|v| v.get(&c))?;
                    if lit.contains(&c) { b.on_image.clone() } else { b.image.clone() }
                };
                let keys = (0..d.keys).map(|i| (Screen::Key(i), d.key_image, Control::Key(i)));
                let strip = d.strip_image.into_iter().flat_map(|size| {
                    (0..d.knobs).map(move |i| (Screen::Strip(i), size, Control::StripTap(i)))
                });
                let screens: Vec<_> = keys
                    .chain(strip)
                    .map(|(screen, size, control)| (screen, size, image(control)))
                    .collect();
                (screens, shared.engine.config().brightness)
            })
        };
        if let Some((screens, brightness)) = redraw {
            deck.set_brightness(brightness).await?;
            for (screen, (width, height), url) in screens {
                let picture = url.as_deref().and_then(decode_data_url);
                let picture = picture.unwrap_or_else(|| DynamicImage::new_rgb8(width, height));
                deck.set_image(screen, picture).await?;
            }
            deck.flush().await?;
        }

        for input in deck.read(Duration::from_millis(50)).await? {
            // Soon enough for the action to have run.
            check = check.min(Instant::now() + Duration::from_millis(100));
            act(handle, app, actions, |e| e.input(input.control, input.pressed, Instant::now()));
        }
        act(handle, app, actions, |e| e.tick(Instant::now()));

        if keep_alive.elapsed() >= Duration::from_secs(10) {
            deck.keep_alive().await?;
            keep_alive = Instant::now();
        }
    }
}

/// Switches profiles with the program in front. Our own window does not count,
/// so the profile stays put while it is being edited.
fn follow_front(handle: &AppHandle, app: &App, front: &mut String) {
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
    actions: &Sender<Actions>,
    react: impl FnOnce(&mut Engine) -> Actions,
) {
    let (batch, changed) = {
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
        (batch, changed)
    };
    if changed {
        let _ = handle.emit("changed", ());
    }
    if !batch.is_empty() {
        let _ = actions.send(batch);
    }
}

fn decode_data_url(url: &str) -> Option<DynamicImage> {
    let data = url.strip_prefix("data:image/png;base64,")?;
    image::load_from_memory(&STANDARD.decode(data).ok()?).ok()
}
