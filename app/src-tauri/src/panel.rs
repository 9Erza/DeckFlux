//! The deck on the computer's screen: a small window that behaves as one more
//! deck, so profiles, pages, live tiles and actions work there unchanged. It
//! exists only while its window is open.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use deckflux_core::Control;
use deckflux_devices::{Deck, Descriptor, DeviceError, Input, Screen};
use image::DynamicImage;
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};
use tokio::sync::Notify;

use crate::{log, runtime::data_url};

pub const LABEL: &str = "panel";

/// The sizes to choose from, as keys and columns.
const SIZES: [(u8, u8); 3] = [(6, 3), (15, 5), (32, 8)];

/// A key of the window and the gap beside it, in logical pixels.
const STEP: f64 = 86.0;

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
    /// Where [`Saved`] is kept. Held here so that asking never waits for the
    /// application state, which would let a stuck deck hold up quitting.
    file: PathBuf,
    saved: Mutex<Saved>,
    /// Key pictures by control, as the window shows them.
    images: Mutex<BTreeMap<String, String>>,
    input: Mutex<Vec<Input>>,
    arrived: Notify,
    /// Set when the size changed, so the deck is connected anew.
    resized: AtomicBool,
}

/// What is remembered about the window, in a file beside the configuration.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    place: Option<(i32, i32)>,
    open: bool,
    keys: u8,
}

fn descriptor(keys: u8) -> Descriptor {
    let (keys, key_columns) = SIZES
        .into_iter()
        .find(|s| s.0 == keys)
        .unwrap_or((DESCRIPTOR.keys, DESCRIPTOR.key_columns));
    Descriptor { keys, key_columns, ..DESCRIPTOR }
}

fn window_size(d: &Descriptor) -> LogicalSize<f64> {
    let rows = d.keys / d.key_columns;
    LogicalSize::new(f64::from(d.key_columns) * STEP + 12.0, f64::from(rows) * STEP + 14.0)
}

impl Panel {
    pub fn new(config: &Path) -> Self {
        let file = config.with_file_name("panel.json");
        let saved = Mutex::new(read_saved(&file));
        Self { file, saved, ..Self::default() }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct ScreenDeck {
    handle: AppHandle,
    panel: Arc<Panel>,
    descriptor: Descriptor,
    dirty: BTreeMap<String, String>,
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
        panel.resized.store(false, Ordering::Relaxed);
        let descriptor = descriptor(saved(&handle).keys);
        Ok(Some(Self { handle, panel, descriptor, dirty: BTreeMap::new() }))
    }
}

impl Deck for ScreenDeck {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    async fn set_image(&mut self, screen: Screen, image: DynamicImage) -> Result<(), DeviceError> {
        if let (Screen::Key(key), Some(url)) = (screen, data_url(&image)) {
            let id = Control::Key(key).to_string();
            lock(&self.panel.images).insert(id.clone(), url.clone());
            self.dirty.insert(id, url);
        }
        Ok(())
    }

    async fn flush(&mut self) -> Result<(), DeviceError> {
        let images = std::mem::take(&mut self.dirty);
        if !images.is_empty() {
            let view = View {
                keys: self.descriptor.keys,
                columns: self.descriptor.key_columns,
                images,
            };
            let _ = self.handle.emit_to(LABEL, "panel-changed", view);
        }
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
        if self.panel.resized.load(Ordering::Relaxed) {
            return Err("the on-screen deck changed its size".into());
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

#[derive(Clone, Serialize)]
pub struct View {
    keys: u8,
    columns: u8,
    images: BTreeMap<String, String>,
}

#[tauri::command]
pub fn panel_view(app: AppHandle, panel: State<'_, Arc<Panel>>) -> View {
    let d = descriptor(saved(&app).keys);
    View { keys: d.keys, columns: d.key_columns, images: lock(&panel.images).clone() }
}

#[tauri::command]
pub fn panel_press(panel: State<'_, Arc<Panel>>, key: u8, pressed: bool) {
    if key < SIZES[SIZES.len() - 1].0 {
        lock(&panel.input).push(Input { control: Control::Key(key), pressed });
        panel.arrived.notify_one();
    }
}

#[tauri::command(async)]
pub fn set_panel_size(app: AppHandle, panel: State<'_, Arc<Panel>>, keys: u8) {
    let d = descriptor(keys);
    remember(&app, |saved| saved.keys = d.keys);
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.set_size(window_size(&d));
        if let (Ok(pos), Ok(size), Ok(Some(monitor))) =
            (window.outer_position(), window.outer_size(), window.current_monitor())
        {
            let area = monitor.work_area();
            let clamped = clamp_to_area(
                (pos.x, pos.y),
                (size.width, size.height),
                (area.position.x, area.position.y),
                (area.size.width, area.size.height),
            );
            if clamped != (pos.x, pos.y) {
                let _ = window.set_position(PhysicalPosition::new(clamped.0, clamped.1));
                remember(&app, |saved| saved.place = Some(clamped));
            }
        }
    }
    panel.resized.store(true, Ordering::Relaxed);
    panel.arrived.notify_one();
}

// Building a window from a command that blocks the main thread deadlocks on Windows.
#[tauri::command(async)]
pub fn open_panel(app: AppHandle) {
    show(&app);
}

fn read_saved(file: &Path) -> Saved {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn saved(app: &AppHandle) -> Saved {
    app.try_state::<Arc<Panel>>().map(|p| *lock(&p.saved)).unwrap_or_default()
}

fn write_saved(file: &Path, saved: &Saved) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_vec(saved).map_err(std::io::Error::other)?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    if let Err(e) = std::fs::rename(&tmp, file) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

fn remember(app: &AppHandle, change: impl FnOnce(&mut Saved)) {
    let Some(panel) = app.try_state::<Arc<Panel>>() else { return };
    let mut saved = lock(&panel.saved);
    change(&mut saved);
    if let Err(e) = write_saved(&panel.file, &saved) {
        log::line(&format!("cannot remember the on-screen deck: {e}"));
    }
}

fn clamp_to_area(
    place: (i32, i32),
    win: (u32, u32),
    origin: (i32, i32),
    area: (u32, u32),
) -> (i32, i32) {
    let max_x = origin.0 + area.0 as i32 - win.0 as i32;
    let max_y = origin.1 + area.1 as i32 - win.1 as i32;
    (place.0.min(max_x).max(origin.0), place.1.min(max_y).max(origin.1))
}

/// Whether a window whose corner is at `place` can still be reached on a monitor
/// that starts at `origin` and is `size` large.
fn on_monitor(place: (i32, i32), origin: (i32, i32), size: (u32, u32)) -> bool {
    let inside = |at: i32, from: i32, long: u32| at >= from && at < from + long as i32 - 100;
    inside(place.0, origin.0, size.0) && inside(place.1, origin.1, size.1)
}

pub fn remember_place(app: &AppHandle) {
    if let Some(place) = app.get_webview_window(LABEL).and_then(|w| w.outer_position().ok()) {
        remember(app, |saved| saved.place = Some((place.x, place.y)));
    }
}

/// Opens the window again if it was open when the application last ended.
pub fn reopen(app: &AppHandle) {
    if saved(app).open {
        show(app);
    }
}

/// Opens the window, without taking the keyboard from the program in use: a
/// shortcut or text sent from it has to land there.
pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        return;
    }
    let size = window_size(&descriptor(saved(app).keys));
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("DeckFlux")
        .inner_size(size.width, size.height)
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
    let place = saved(app).place.filter(reachable).or_else(|| {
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
    remember(app, |saved| saved.open = true);
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { .. } = event {
            remember_place(&handle);
            remember(&handle, |saved| saved.open = false);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_size_is_the_usual_one() {
        assert_eq!(descriptor(32).key_columns, 8);
        assert_eq!(descriptor(0).keys, 15);
        assert_eq!(descriptor(7).keys, 15);
    }

    #[test]
    fn a_place_off_every_monitor_is_not_used() {
        assert!(on_monitor((2600, 200), (2560, 174), (1920, 1080)));
        assert!(!on_monitor((2600, 200), (0, 0), (2048, 1152)));
        assert!(!on_monitor((-32000, -32000), (0, 0), (2048, 1152)));
    }

    #[test]
    fn clamps_resized_panel_inside_monitor_and_writes_atomically() {
        assert_eq!(clamp_to_area((1800, 900), (700, 400), (0, 0), (1920, 1040)), (1220, 640));
        assert_eq!(clamp_to_area((100, 100), (300, 200), (0, 0), (1920, 1040)), (100, 100));

        let dir = std::env::temp_dir().join(format!("deckflux-panel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("panel.json");
        let saved = Saved { place: Some((10, 20)), open: true, keys: 32 };
        write_saved(&file, &saved).unwrap();
        assert!(!file.with_extension("json.tmp").exists());
        let read = read_saved(&file);
        assert_eq!((read.place, read.open, read.keys), (Some((10, 20)), true, 32));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
