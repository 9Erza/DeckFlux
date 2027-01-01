//! The deck on the computer's screen: a small window that behaves as one more
//! deck, so profiles, pages, live tiles and actions work there unchanged. It
//! exists only while its window is open.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use deckflux_core::Control;
use deckflux_devices::{Deck, Descriptor, DeviceError, Input, Screen};
use image::DynamicImage;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};
use tokio::sync::Notify;

use crate::{App, log, runtime::data_url};

pub const LABEL: &str = "panel";

pub const DESCRIPTOR: Descriptor = Descriptor {
    id: "screen",
    name: "On-screen deck",
    keys: 15,
    key_columns: 5,
    knobs: 0,
    key_image: (120, 120),
    strip_image: None,
    side: 0,
    holds: true,
};

/// What the window and the device loop hand to each other.
#[derive(Default)]
pub struct Panel {
    /// Key pictures by control, as the window shows them.
    images: Mutex<BTreeMap<String, String>>,
    input: Mutex<Vec<Input>>,
    arrived: Notify,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct ScreenDeck {
    handle: AppHandle,
    panel: Arc<Panel>,
}

impl ScreenDeck {
    /// `None` while the window is closed.
    pub async fn open(handle: AppHandle) -> Result<Option<Self>, DeviceError> {
        if handle.get_webview_window(LABEL).is_none() {
            return Ok(None);
        }
        let panel = handle.state::<Arc<Panel>>().inner().clone();
        lock(&panel.images).clear();
        lock(&panel.input).clear();
        Ok(Some(Self { handle, panel }))
    }
}

impl Deck for ScreenDeck {
    fn descriptor(&self) -> &Descriptor {
        &DESCRIPTOR
    }

    async fn set_image(&mut self, screen: Screen, image: DynamicImage) -> Result<(), DeviceError> {
        if let (Screen::Key(key), Some(url)) = (screen, data_url(&image)) {
            lock(&self.panel.images).insert(Control::Key(key).to_string(), url);
        }
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), DeviceError> {
        let _ = self.handle.emit_to(LABEL, "panel-changed", ());
        Ok(())
    }

    // A window has no backlight of its own, and stays as it is.
    async fn set_brightness(&mut self, _: u8) -> Result<(), DeviceError> {
        Ok(())
    }

    async fn sleep(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }

    async fn wake(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }

    async fn off(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }

    async fn read(&mut self, timeout: Duration) -> Result<Vec<Input>, DeviceError> {
        if self.handle.get_webview_window(LABEL).is_none() {
            return Err("the on-screen deck was closed".into());
        }
        if lock(&self.panel.input).is_empty() {
            let _ = tokio::time::timeout(timeout, self.panel.arrived.notified()).await;
        }
        Ok(std::mem::take(&mut *lock(&self.panel.input)))
    }

    async fn keep_alive(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }
}

#[tauri::command]
pub fn panel_images(panel: State<'_, Arc<Panel>>) -> BTreeMap<String, String> {
    lock(&panel.images).clone()
}

#[tauri::command]
pub fn panel_press(panel: State<'_, Arc<Panel>>, key: u8, pressed: bool) {
    if key < DESCRIPTOR.keys {
        lock(&panel.input).push(Input { control: Control::Key(key), pressed });
        panel.arrived.notify_one();
    }
}

// Building a window from a command that blocks the main thread deadlocks on Windows.
#[tauri::command(async)]
pub fn open_panel(app: AppHandle) {
    show(&app);
}

/// Where the window was left, kept beside the configuration.
fn place_file(app: &AppHandle) -> Option<PathBuf> {
    let state = app.try_state::<App>()?;
    let path = state.lock().path.with_file_name("panel.json");
    Some(path)
}

fn saved_place(file: &Path) -> Option<(i32, i32)> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Whether a window whose corner is at `place` can still be reached on a monitor
/// that starts at `origin` and is `size` large.
fn on_monitor(place: (i32, i32), origin: (i32, i32), size: (u32, u32)) -> bool {
    let inside = |at: i32, from: i32, long: u32| at >= from && at < from + long as i32 - 100;
    inside(place.0, origin.0, size.0) && inside(place.1, origin.1, size.1)
}

pub fn remember_place(app: &AppHandle) {
    let place = app.get_webview_window(LABEL).and_then(|w| w.outer_position().ok());
    if let (Some(place), Some(file)) = (place, place_file(app))
        && let Ok(text) = serde_json::to_vec(&(place.x, place.y))
        && let Err(e) = std::fs::write(file, text)
    {
        log::line(&format!("cannot remember where the on-screen deck was: {e}"));
    }
}

/// Opens the window, without taking the keyboard from the program in use: a
/// shortcut or text sent from it has to land there.
pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("DeckFlux")
        .inner_size(440.0, 272.0)
        .min_inner_size(260.0, 165.0)
        .maximizable(false)
        .always_on_top(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build();
    let window = match built {
        Ok(window) => window,
        Err(e) => return log::line(&format!("cannot open the on-screen deck: {e}")),
    };
    let monitors = window.available_monitors().unwrap_or_default();
    let reachable = |place: &(i32, i32)| {
        monitors.iter().any(|m| {
            let (origin, size) = (m.position(), m.size());
            on_monitor(*place, (origin.x, origin.y), (size.width, size.height))
        })
    };
    let place = place_file(app).and_then(|f| saved_place(&f)).filter(reachable).or_else(|| {
        // Near the lower right corner, above the task bar.
        let monitor = window.primary_monitor().ok()??;
        let (area, size) = (monitor.work_area(), window.outer_size().ok()?);
        Some((
            area.position.x + area.size.width as i32 - size.width as i32 - 24,
            area.position.y + area.size.height as i32 - size.height as i32 - 24,
        ))
    });
    if let Some((x, y)) = place {
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    let _ = window.show();
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { .. } = event {
            remember_place(&handle);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_off_every_monitor_is_not_used() {
        assert!(on_monitor((2600, 200), (2560, 174), (1920, 1080)));
        assert!(!on_monitor((2600, 200), (0, 0), (2048, 1152)));
        assert!(!on_monitor((-32000, -32000), (0, 0), (2048, 1152)));
    }
}
