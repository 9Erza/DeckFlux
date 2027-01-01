#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod art;
mod calendar;
mod cli;
mod feeds;
mod i18n;
mod icons;
mod log;
mod mascot;
mod panel;
mod readings;
mod runtime;
mod secrets;
mod tile;
mod usage;

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use deckflux_core::{Action, ActionRef, Config, Engine, Profile};
use serde::Serialize;
use tauri::{
    AppHandle, Manager, RunEvent, State, WebviewWindowBuilder, Wry,
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
};

#[derive(Clone, Copy, Serialize)]
pub struct DeckInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub keys: u8,
    pub key_columns: u8,
    pub knobs: u8,
    pub strip: bool,
    pub holds: bool,
    pub side: u8,
}

pub struct Shared {
    pub engine: Engine,
    /// The connected decks, by id.
    pub decks: BTreeMap<&'static str, DeckInfo>,
    /// The live screens as pictures, by deck and button, for the window.
    pub values: BTreeMap<&'static str, BTreeMap<String, String>>,
    /// Set on the way out, so the decks are darkened first.
    pub quitting: bool,
    /// Buttons whose action has just failed, until when they say so.
    pub failed: BTreeMap<String, std::time::Instant>,
    /// Raised when the decks have to be redrawn.
    pub revision: u64,
    pub path: PathBuf,
    /// Set when the file on disk could not be read; saving would destroy it.
    load_error: Option<String>,
    /// Decks that are plugged in but cannot be opened, with why.
    pub deck_errors: BTreeMap<&'static str, String>,
    /// There was no configuration yet, so the window offers a starting point.
    first_run: bool,
    /// A change made on a deck, waiting for the input to settle before writing.
    pending_save: Option<(Config, Instant)>,
    /// Whether config.json holds a secret in plain text because the store refused.
    secret_refused: AtomicBool,
}

/// How long after the last deck change the configuration is written.
const SAVE_QUIET: Duration = Duration::from_millis(400);

/// The tray menu entries, kept to change their language.
struct TrayItems {
    open: MenuItem<Wry>,
    screen: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

impl TrayItems {
    fn translate(&self, language: Option<&str>) {
        let system = i18n::system_language();
        let _ = self.open.set_text(i18n::text(language, &system, "tray.open"));
        let _ = self.screen.set_text(i18n::text(language, &system, "tray.panel"));
        let _ = self.quit.set_text(i18n::text(language, &system, "tray.quit"));
    }
}

#[derive(Clone)]
pub struct App(Arc<Mutex<Shared>>);

impl Shared {
    /// Writes `config` to disk (keeping secrets in `vault` and making a daily
    /// backup), refusing to overwrite when loading failed.
    fn save_with(
        &self,
        config: &Config,
        before: &Config,
        vault: &impl secrets::Vault,
    ) -> Result<(), String> {
        if let Some(error) = &self.load_error {
            return Err(error.clone());
        }
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        if let Err(e) = Config::back_up(&self.path, &today, 10) {
            log::line(&format!("cannot back up the configuration: {e}"));
        }
        let staged = secrets::prepare(config, before, vault);
        let refused = staged.refused;
        let res = staged.disk.save(&self.path).map_err(|e| e.to_string());
        let saved = res.is_ok();
        staged.finish(saved, vault);
        if saved {
            let was = self.secret_refused.swap(refused, Ordering::Relaxed);
            if refused && !was {
                log::line("the credential store refused a secret");
            }
        }
        res
    }

    /// Writes the configuration, its secrets going to the system's store.
    /// `before` is what it replaces.
    pub fn save(&self, before: &Config) -> Result<(), String> {
        self.save_with(self.engine.config(), before, &secrets::System)
    }

    /// Validates, backs up, stashes secrets, saves `config` to disk, and only
    /// on success applies it to the engine.
    pub fn save_config(&mut self, config: Config) -> Result<(), String> {
        let before = self.engine.config().clone();
        self.save_with(&config, &before, &secrets::System)?;
        self.engine.set_config(config);
        self.pending_save = None;
        Ok(())
    }

    /// Keeps a deck change in memory and writes it once the input settles.
    pub fn defer_save(&mut self, before: Config) {
        match &mut self.pending_save {
            Some((_, at)) => *at = Instant::now(),
            None => self.pending_save = Some((before, Instant::now())),
        }
    }

    pub fn pending_save_due(&self) -> bool {
        self.pending_save.as_ref().is_some_and(|(_, at)| at.elapsed() >= SAVE_QUIET)
    }

    pub fn discard_pending_save(&mut self) {
        self.pending_save = None;
    }

    pub fn flush_pending_save(&mut self) {
        if let Some((before, _)) = self.pending_save.take() {
            let config = self.engine.config().clone();
            if let Err(e) = self.save_with(&config, &before, &secrets::System) {
                log::line(&e);
                if self.load_error.is_none() {
                    self.pending_save = Some((before, Instant::now() + Duration::from_secs(10)));
                }
            }
        }
    }

    pub fn secret_refused(&self) -> bool {
        self.secret_refused.load(Ordering::Relaxed)
    }
}

impl App {
    pub fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Serialize)]
struct Snapshot {
    config: Config,
    /// The deck being edited.
    deck: Option<DeckInfo>,
    decks: Vec<DeckInfo>,
    load_error: Option<String>,
    deck_error: Option<String>,
    first_run: bool,
    secret_refused: bool,
    system_language: String,
    version: &'static str,
}

#[tauri::command]
fn get_state(app: State<'_, App>) -> Snapshot {
    let mut shared = app.lock();
    let shared = &mut *shared;
    // The editor shows a connected deck when there is one.
    let selected = shared.engine.config().deck.as_deref();
    if !selected.is_some_and(|id| shared.decks.contains_key(id))
        && let Some(first) = shared.decks.keys().next()
    {
        shared.engine.select_deck(first);
    }
    let selected = shared.engine.config().deck.as_deref();
    Snapshot {
        config: shared.engine.config().clone(),
        deck: selected.and_then(|id| shared.decks.get(id)).copied(),
        decks: shared.decks.values().copied().collect(),
        load_error: shared.load_error.clone(),
        deck_error: shared.deck_errors.values().next().cloned(),
        first_run: shared.first_run,
        secret_refused: shared.secret_refused(),
        version: env!("CARGO_PKG_VERSION"),
        system_language: i18n::system_language(),
    }
}

#[tauri::command]
fn save_config(
    app: State<'_, App>,
    tray: State<'_, TrayItems>,
    config: Config,
) -> Result<bool, String> {
    let (agents, plain) = {
        let mut shared = app.lock();
        shared.save_config(config)?;
        tray.translate(shared.engine.config().language.as_deref());
        shared.first_run = false;
        shared.revision += 1;
        (shared.engine.config().agents.clone().unwrap_or_default(), shared.secret_refused())
    };
    agents::configure(agents.port, agents.token, agents.enabled);
    Ok(plain)
}

/// The live screens of the deck being edited, by button; the window asks while it is shown.
#[tauri::command]
fn live(app: State<'_, App>) -> BTreeMap<String, String> {
    let shared = app.lock();
    let deck = shared.engine.config().deck.as_deref();
    deck.and_then(|id| shared.values.get(id)).cloned().unwrap_or_default()
}

/// Switches the editor to another deck, with that deck's profile.
#[tauri::command]
fn select_deck(app: State<'_, App>, id: String) -> Result<(), String> {
    let mut shared = app.lock();
    let before = shared.engine.config().clone();
    shared.engine.select_deck(&id);
    if shared.load_error.is_none() {
        if let Err(e) = shared.save(&before) {
            shared.engine.set_config(before);
            return Err(e);
        }
        shared.discard_pending_save();
    }
    Ok(())
}

/// Puts a page or folder on the deck being edited, as the window shows it.
#[tauri::command]
fn show_folder(app: State<'_, App>, folder: String) {
    let mut shared = app.lock();
    shared.engine.show(&folder);
    shared.revision += 1;
}

/// A statistic at 62 percent in one of its gauges, for [`previews`].
fn monitor_sample(gauge: &str) -> tile::Overlay {
    use tile::Chart;
    let text = Some("62%".to_string());
    let chart = match gauge {
        "graph" => Some(Chart::Graph(
            [20, 28, 24, 40, 35, 52, 48, 70, 55, 62].iter().flat_map(|v| [*v; 4]).collect(),
        )),
        "ring" => Some(Chart::Ring(62)),
        "bar" => Some(Chart::Bar(62)),
        "needle" => {
            let art = Some(art::Art::Needle { percent: 62, text: "62%".into() });
            return tile::Overlay { art, ..Default::default() };
        }
        _ => None,
    };
    tile::Overlay { text, chart, ..Default::default() }
}

/// A sample cover for the now-playing previews.
fn cover_sample() -> image::RgbaImage {
    image::RgbaImage::from_fn(96, 96, |x, y| {
        let u = x as f32 / 95.0;
        let v = y as f32 / 95.0;
        image::Rgba([
            (40.0 + 190.0 * u) as u8,
            (70.0 + 110.0 * (1.0 - v)) as u8,
            (150.0 + 80.0 * v) as u8,
            255,
        ])
    })
}

/// A now-playing tile with sample content, shaped as the chosen style asks.
fn now_playing_sample(shape: &str, style: &serde_json::Value) -> tile::Overlay {
    let part = |name: &str| style[name].as_str().unwrap_or_default();
    let flag = |name: &str, fallback: bool| style[name].as_bool().unwrap_or(fallback);
    let face = tile::MediaFace::named(shape);
    let show_program = flag("show_program", false);
    let show_artist = flag("show_artist", true);
    let time = match part("time") {
        "none" => String::new(),
        "position" => "1:51".into(),
        "both" => "1:51 / 3:36".into(),
        _ => "-1:45".into(),
    };
    let scroll = flag("scroll", false);
    let art = matches!(face, tile::MediaFace::Auto | tile::MediaFace::Art);
    tile::Overlay {
        media: Some(tile::MediaOverlay {
            title: if scroll {
                "A very long track title that keeps going".into()
            } else {
                "Bohemian Rhapsody".into()
            },
            artist: if show_artist { "Queen".into() } else { String::new() },
            program: if show_program { "Spotify".into() } else { String::new() },
            program_icon: None,
            playing: true,
            time,
            progress: Some(62),
            face,
            show_program,
            scroll,
            tick: 0,
            art,
            live: true,
        }),
        ..Default::default()
    }
}

/// Every shape a live tile can take, drawn as the deck would with sample
/// values, so the window can show them to choose from.
#[tauri::command(async)]
fn previews(
    action: String,
    shapes: Vec<String>,
    style: serde_json::Value,
    color: Option<String>,
    language: Option<String>,
) -> Vec<String> {
    let part = |name: &str| style[name].as_str().filter(|v| !v.is_empty());
    let word = |key: &str| i18n::text(language.as_deref(), &i18n::system_language(), key);
    let day = chrono::Local::now().date_naive();
    shapes
        .iter()
        .map(|shape| {
            let mut overlay = match action.as_str() {
                "date" => runtime::date_face(shape, day, true, word),
                "timer" => {
                    runtime::timer_face(shape, Duration::from_secs(192), Duration::from_secs(300))
                }
                "weather" if shape == "text" => tile::Overlay {
                    text: Some(format!("21°C\n{}", word("weather.cloudy"))),
                    ..Default::default()
                },
                "weather" => tile::Overlay {
                    art: Some(art::Art::Weather { code: 2, text: "21°C".into() }),
                    ..Default::default()
                },
                "monitor" => monitor_sample(shape),
                "now_playing" => now_playing_sample(shape, &style),
                _ => runtime::clock_face(shape, "10:08:36", false),
            };
            overlay.typeface = tile::Typeface::named(part("font"));
            overlay.accent = part("accent").map(|a| tile::color(Some(a)));
            let picture = if action == "now_playing" && matches!(shape.as_str(), "" | "art") {
                cover_sample()
            } else {
                let background = tile::color(color.as_deref().or(Some("#000000")));
                let mut plain = image::RgbaImage::new(96, 96);
                plain.pixels_mut().for_each(|p| {
                    *p = image::Rgba([background[0], background[1], background[2], 255]);
                });
                plain
            };
            let picture = tile::draw(picture.into(), &overlay, tile::color(part("text_color")));
            let mut png = std::io::Cursor::new(Vec::new());
            let _ = picture.write_to(&mut png, image::ImageFormat::Png);
            format!("data:image/png;base64,{}", STANDARD.encode(png.into_inner()))
        })
        .collect()
}

/// The towns a name could mean, for a weather tile.
#[tauri::command(async)]
fn find_places(name: String, language: String) -> Result<Vec<deckflux_platform::Place>, String> {
    deckflux_platform::find_places(&name, &language).map_err(|e| e.to_string())
}

/// Sound outputs and programs playing sound, to fill the editor's lists.
#[tauri::command(async)]
fn audio_lists() -> Result<deckflux_platform::AudioLists, String> {
    deckflux_platform::audio_lists().map_err(|e| e.to_string())
}

/// Programs with a window, to tie a profile to one of them.
#[tauri::command(async)]
fn open_programs() -> Vec<String> {
    deckflux_platform::open_programs()
}

/// The icon of the site a key opens.
#[tauri::command(async)]
fn favicon(url: String) -> Option<String> {
    deckflux_platform::favicon(&url).ok()
}

/// A program's own icon as a picture for its key, if the file has one.
#[tauri::command(async)]
fn program_icon(path: String) -> Option<String> {
    let (width, height, pixels) = deckflux_platform::file_icon(&path)?;
    let picture = image::RgbaImage::from_raw(width, height, pixels)?;
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(format!("data:image/png;base64,{}", STANDARD.encode(png.into_inner())))
}

/// Where the daily copies of the configuration are, to restore profiles from.
#[tauri::command]
fn backups_folder(app: State<'_, App>) -> PathBuf {
    app.lock().path.with_file_name("backups")
}

/// The Start menu's programs, to pick one for a key.
#[tauri::command(async)]
fn installed_programs() -> Vec<deckflux_platform::Installed> {
    deckflux_platform::installed_programs()
}

/// Media sessions a now-playing key can follow, for the editor's list.
#[tauri::command(async)]
fn media_sources() -> Vec<deckflux_platform::MediaSource> {
    deckflux_platform::media_sources()
}

/// The command line of the hook or status line helper for a tool.
fn agent_command(app: &App, kind: &str, tool: &str) -> Result<String, String> {
    let settings = {
        let shared = app.lock();
        shared.engine.config().agents.clone().unwrap_or_default()
    };
    if !settings.enabled || settings.token.is_empty() {
        return Err("error.agentsOff".into());
    }
    let exe = std::env::current_exe().map_err(|e| format!("error.claudeSettings|{e}"))?;
    let exe = shell_word(&exe.display().to_string());
    Ok(format!("{exe} --agent {} {} {kind} {tool}", settings.port, settings.token))
}

/// A path as the hooks' shells take it. Without quotes where possible: PowerShell,
/// which Claude Code uses without Git Bash, does not run a quoted program.
fn shell_word(path: &str) -> String {
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() };
    if path.chars().all(|c| c.is_alphanumeric() || "_-./:".contains(c)) {
        path
    } else {
        format!("\"{path}\"")
    }
}

#[derive(serde::Serialize)]
struct AiTool {
    id: &'static str,
    installed: bool,
    /// Why there are no limits; `None` once they were read.
    problem: Option<&'static str>,
    checking: bool,
}

/// What the setup guide needs to know about each tool.
#[tauri::command(async)]
fn ai_status(refresh: bool) -> Vec<AiTool> {
    if refresh {
        usage::refresh();
    }
    ["claude", "codex", "antigravity", "opencode"]
        .into_iter()
        .map(|id| {
            let (usage, checking) = usage::status(id);
            AiTool { id, installed: usage::installed(id), problem: usage.problem, checking }
        })
        .collect()
}

/// The mascots with a picture of each, for the editor.
#[tauri::command(async)]
fn mascots() -> Vec<(String, String)> {
    mascot::previews()
        .into_iter()
        .map(|(name, png)| (name, format!("data:image/png;base64,{}", STANDARD.encode(png))))
        .collect()
}

/// Opens the folder where the user puts mascots of their own.
#[tauri::command]
fn open_mascots(app: State<'_, App>) -> Result<(), String> {
    let folder = app.lock().path.with_file_name("mascots");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let target = folder.display().to_string();
    let action = deckflux_core::Action::Open { target };
    deckflux_platform::execute(&action).map_err(|e| e.to_string())
}

/// Adds or removes DeckFlux's hooks in one tool's own settings.
#[tauri::command]
fn ai_hooks(app: State<'_, App>, tool: &str, install: bool) -> Result<(), String> {
    if tool == "opencode" {
        let path = agents::opencode_plugin_path().ok_or("error.claudeSettings|no home folder")?;
        if !install {
            return agents::remove_opencode_plugin(&path);
        }
        let settings = app.lock().engine.config().agents.clone().unwrap_or_default();
        if !settings.enabled || settings.token.is_empty() {
            return Err("error.agentsOff".into());
        }
        return agents::install_opencode_plugin(&path, settings.port, &settings.token);
    }
    let path = match tool {
        "claude" => agents::claude_settings_path(),
        "codex" => agents::codex_hooks_path(),
        "antigravity" => agents::antigravity_hooks_path(),
        _ => return Err("error.claudeSettings|unknown tool".into()),
    }
    .ok_or("error.claudeSettings|no home folder")?;
    if !install {
        return match tool {
            "antigravity" => agents::remove_antigravity_hooks(&path),
            _ => agents::remove_hooks(&path, tool),
        };
    }
    let command = agent_command(app.inner(), "hook", tool)?;
    match tool {
        "claude" => agents::install_claude_hooks(&path, &command),
        "codex" => agents::install_codex_hooks(&path, &command),
        _ => agents::install_antigravity_hooks(&path, &command),
    }
}

#[tauri::command]
fn install_claude_statusline(app: State<'_, App>) -> Result<(), String> {
    let path = agents::claude_settings_path().ok_or("error.claudeSettings|no home folder")?;
    let backup = app.lock().path.with_file_name("claude-statusline.json");
    let command = agent_command(app.inner(), "statusline", "claude")?;
    agents::install_claude_statusline(&path, &backup, &command)
}

#[tauri::command]
fn remove_claude_statusline(app: State<'_, App>) -> Result<(), String> {
    let path = agents::claude_settings_path().ok_or("error.claudeSettings|no home folder")?;
    let backup = app.lock().path.with_file_name("claude-statusline.json");
    agents::remove_claude_statusline(&path, &backup)
}

#[tauri::command]
fn claude_integration(app: State<'_, App>) -> agents::ClaudeState {
    let settings = app.lock().engine.config().agents.clone().unwrap_or_default();
    match agents::claude_settings_path() {
        Some(path) => {
            let mut state = agents::claude_state_for(&path, settings.port, &settings.token);
            agents::other_state_for(&mut state, settings.port, &settings.token);
            state
        }
        None => agents::ClaudeState {
            error: Some("error.claudeSettings|no home folder".into()),
            ..Default::default()
        },
    }
}

#[tauri::command(async)]
fn obs_bridge(task: String) -> Result<serde_json::Value, &'static str> {
    deckflux_platform::obs_bridge(&task, include_bytes!(concat!(env!("OUT_DIR"), "/bridge.bin")))
}

#[tauri::command]
fn discord_status() -> deckflux_platform::discord::DiscordStatusView {
    deckflux_platform::live().discord_status()
}

#[tauri::command(async)]
fn discord_connect(app: State<'_, App>, client_id: String) -> Result<(), String> {
    let client_id = client_id.trim().to_string();
    if !deckflux_platform::discord::is_valid_client_id(&client_id) {
        return Err("error.discordInvalidClient".into());
    }
    let settings = {
        let mut shared = app.lock();
        let mut cfg = shared.engine.config().clone();
        let mut discord = cfg.discord.unwrap_or_default();
        discord.client_id = client_id.clone();
        cfg.discord = Some(discord.clone());
        shared.save_config(cfg)?;
        shared.revision += 1;
        discord
    };
    deckflux_platform::live().set_discord(settings);
    deckflux_platform::live().discord_authorize(&client_id).map_err(String::from)
}

#[tauri::command(async)]
fn discord_disconnect(app: State<'_, App>) -> Result<(), String> {
    deckflux_platform::live().discord_disconnect();
    let mut shared = app.lock();
    shared.revision += 1;
    Ok(())
}

/// OBS scene and audio source names, to fill the editor's lists.
#[tauri::command(async)]
fn obs_lists(app: State<'_, App>) -> Result<(Vec<String>, Vec<String>), String> {
    let server = app.lock().engine.config().obs.clone().unwrap_or_default();
    deckflux_platform::obs_lists(&server).map_err(|e| e.to_string())
}

/// Writes the profiles to a file the user picked, to move or share them.
#[tauri::command]
fn export_config(app: State<'_, App>, path: PathBuf) -> Result<(), String> {
    let mut config = app.lock().engine.config().clone();
    // Passwords and preferences of this computer stay here.
    config.obs = None;
    config.home_assistant = None;
    config.agents = None;
    config.discord = None;
    config.language = None;
    config.deck = None;
    config.deck_names.clear();
    config.decks.clear();
    config.save(&path).map_err(|e| e.to_string())
}

/// Reads such a file. Nothing changes until the window saves what the user accepts.
#[derive(Debug, Serialize)]
struct Imported {
    profiles: BTreeMap<String, Profile>,
    skipped: Vec<String>,
}

// Skip a whole compound action rather than silently changing its behaviour.
fn importable(action: &ActionRef) -> bool {
    match action.resolve() {
        None | Some(Action::DialTurn { .. } | Action::DialMixerNext { .. }) => false,
        Some(Action::Sequence { steps, .. }) => steps.iter().all(importable),
        Some(Action::Toggle { first, second }) => importable(&first) && importable(&second),
        Some(Action::Dial { press, .. }) => press.as_ref().is_none_or(importable),
        _ => true,
    }
}

#[tauri::command]
fn read_export(path: PathBuf) -> Result<Imported, String> {
    const MAX_EXPORT_BYTES: u64 = 16 * 1024 * 1024;
    let meta = std::fs::metadata(&path).map_err(|_| "error.noFile".to_string())?;
    if !meta.is_file() {
        return Err("error.noFile".into());
    }
    if meta.len() > MAX_EXPORT_BYTES {
        return Err("error.fileTooLarge".into());
    }
    let mut profiles = Config::load(&path).map_err(|e| e.to_string())?.profiles;
    let mut skipped = Vec::new();
    for profile in profiles.values_mut() {
        for (folder, controls) in &mut profile.folders {
            for (control, binding) in controls {
                for (slot, entry) in [
                    ("action", &mut binding.action),
                    ("long_action", &mut binding.long_action),
                    ("double_action", &mut binding.double_action),
                ] {
                    if let Some(action) = entry
                        && !importable(action)
                    {
                        skipped.push(format!(
                            "{} / {folder} / {control} / {slot} ({})",
                            profile.name, action.id
                        ));
                        *entry = None;
                    }
                }
            }
        }
    }
    Ok(Imported { profiles, skipped })
}

/// Asks GitHub for a newer release. Only ever on the user's request.
#[tauri::command(async)]
fn check_update() -> Result<Option<String>, String> {
    deckflux_platform::newer_release(env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_releases() -> Result<(), String> {
    let action = deckflux_core::Action::Open { target: deckflux_platform::RELEASES.into() };
    deckflux_platform::execute(&action).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_discord_portal() -> Result<(), String> {
    let action = deckflux_core::Action::Open {
        target: "https://discord.com/developers/applications".into(),
    };
    deckflux_platform::execute(&action).map_err(|e| e.to_string())
}

/// Outputs a sound can be played on.
#[tauri::command(async)]
fn sound_devices() -> Vec<String> {
    deckflux_platform::sound_devices()
}

/// The plugins installed beside the configuration.
#[tauri::command(async)]
fn list_plugins(app: State<'_, App>) -> Vec<deckflux_platform::Plugin> {
    let folder = app.lock().path.with_file_name("plugins");
    deckflux_platform::plugins(&folder)
}

/// Shows the folder with the log file.
#[tauri::command]
fn open_logs(app: AppHandle) -> Result<(), String> {
    let folder = app.path().app_log_dir().map_err(|e| e.to_string())?;
    let action = deckflux_core::Action::Open { target: folder.display().to_string() };
    deckflux_platform::execute(&action).map_err(|e| e.to_string())
}

/// Creates the plugins folder if needed and shows it.
#[tauri::command]
fn open_plugins(app: State<'_, App>) -> Result<(), String> {
    let folder = app.lock().path.with_file_name("plugins");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let target = folder.display().to_string();
    let action = deckflux_core::Action::Open { target };
    deckflux_platform::execute(&action).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn list_icons(app: State<'_, App>) -> std::collections::BTreeMap<String, Vec<String>> {
    let folder = app.lock().path.with_file_name("icons");
    icons::list(&folder)
}

#[tauri::command(async)]
fn read_icon_file(app: State<'_, App>, file: String) -> Option<String> {
    let folder = app.lock().path.with_file_name("icons");
    icons::read(&folder, &file)
}

/// Creates the icons folder if needed and shows it.
#[tauri::command]
fn open_icons(app: State<'_, App>) -> Result<(), String> {
    let folder = app.lock().path.with_file_name("icons");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let target = folder.display().to_string();
    let action = deckflux_core::Action::Open { target };
    deckflux_platform::execute(&action).map_err(|e| e.to_string())
}

fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }
    let Some(config) = app.config().app.windows.first() else {
        return;
    };
    match WebviewWindowBuilder::from_config(app, config).and_then(|w| w.build()) {
        // It starts hidden and shows itself once drawn; this is for a page that never does.
        Ok(window) => {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(3));
                let _ = window.show();
            });
        }
        Err(e) => log::line(&format!("cannot open the window: {e}")),
    }
}

/// The window has drawn its first page, so it can be shown without an empty frame.
#[tauri::command]
fn ready(window: tauri::WebviewWindow) {
    let _ = window.show();
    let _ = window.set_focus();
}

/// Asks the device threads to turn their screens off and gives them a moment.
fn darken(handle: &AppHandle) {
    let Some(app) = handle.try_state::<App>() else { return };
    // Never waits for the lock: quitting has to finish even if a device thread hangs.
    let end = std::time::Instant::now() + std::time::Duration::from_millis(800);
    let mut asked = false;
    while std::time::Instant::now() < end {
        if let Ok(mut shared) = app.0.try_lock() {
            shared.quitting = true;
            shared.flush_pending_save();
            asked = true;
            if shared.decks.is_empty() {
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if !asked {
        log::line("quitting without darkening the decks: the state stayed locked");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|arg| arg == "--agent") {
        std::process::exit(cli::run(&args[2..]));
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            // `deckflux --quit` ends the running one, for installers and scripts.
            if args.iter().any(|a| a == "--quit") {
                app.exit(0);
            } else if args.iter().any(|a| a == "--panel") {
                panel::show(app);
            } else {
                show_window(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .invoke_handler(tauri::generate_handler![
            ready,
            get_state,
            select_deck,
            live,
            save_config,
            audio_lists,
            open_programs,
            program_icon,
            favicon,
            installed_programs,
            backups_folder,
            list_icons,
            read_icon_file,
            open_icons,
            show_folder,
            find_places,
            previews,
            media_sources,
            ai_hooks,
            ai_status,
            mascots,
            open_mascots,
            install_claude_statusline,
            remove_claude_statusline,
            claude_integration,
            obs_lists,
            obs_bridge,
            discord_status,
            discord_connect,
            discord_disconnect,
            open_discord_portal,
            export_config,
            read_export,
            check_update,
            open_releases,
            sound_devices,
            list_plugins,
            open_plugins,
            open_logs,
            panel::open_panel,
            panel::panel_view,
            panel::set_panel_size,
            panel::panel_press
        ])
        .setup(|app| {
            // Nothing was running to be told to quit.
            if std::env::args().any(|a| a == "--quit") {
                std::process::exit(0);
            }
            let path = app.path().app_config_dir()?.join("config.json");
            mascot::set_folder(path.with_file_name("mascots"));
            log::start(&app.path().app_log_dir()?);
            log::line(&format!("DeckFlux {} started", env!("CARGO_PKG_VERSION")));
            let mut secret_refused = false;
            let (config, load_error) = match Config::load(&path) {
                Ok(mut config) => {
                    // A file from an earlier version still holds its secrets.
                    if secrets::restore(&mut config, &secrets::System) {
                        let staged = secrets::prepare(&config, &config, &secrets::System);
                        // A file that already holds them keeps them: nothing is
                        // dropped unless the owner turns this off.
                        if staged.refused {
                            secret_refused = true;
                            config.plain_secrets = true;
                            secrets::scrub(&path.with_file_name("backups"));
                        }
                        let disk = staged.disk.clone();
                        staged.finish(true, &secrets::System);
                        if !secret_refused && disk != config {
                            match disk.save(&path) {
                                Ok(()) => secrets::scrub(&path.with_file_name("backups")),
                                Err(e) => log::line(&format!("cannot save: {e}")),
                            }
                        }
                    }
                    (config, None)
                }
                Err(e) => {
                    let error = format!("{}: {e}", path.display());
                    log::line(&error);
                    (Config::default(), Some(error))
                }
            };
            let language = config.language.clone();
            let agents_config = config.agents.clone().unwrap_or_default();
            let first_run = !path.exists();
            let engine = Engine::new(config);
            let shared = Shared {
                engine,
                values: BTreeMap::new(),
                decks: BTreeMap::new(),
                quitting: false,
                failed: BTreeMap::new(),
                revision: 1,
                path,
                load_error,
                deck_errors: BTreeMap::new(),
                first_run,
                pending_save: None,
                secret_refused: AtomicBool::new(secret_refused),
            };
            app.manage(Arc::new(panel::Panel::new(&shared.path)));
            let state = App(Arc::new(Mutex::new(shared)));
            app.manage(state.clone());
            deckflux_platform::live().set_discord_store(Arc::new(secrets::DiscordVault));
            runtime::start(app.handle().clone(), state);
            agents::configure(agents_config.port, agents_config.token, agents_config.enabled);

            let open = MenuItem::with_id(app, "open", "", true, None::<&str>)?;
            let screen = MenuItem::with_id(app, "panel", "", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "", true, None::<&str>)?;
            let items =
                TrayItems { open: open.clone(), screen: screen.clone(), quit: quit.clone() };
            items.translate(language.as_deref());
            app.manage(items);
            let mut tray = TrayIconBuilder::new()
                .tooltip("DeckFlux")
                .menu(&Menu::with_items(app, &[&open, &screen, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_window(app),
                    "panel" => panel::show(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, .. } = event {
                        show_window(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            if !std::env::args().any(|a| a == "--hidden") {
                show_window(app.handle());
            }
            if std::env::args().any(|a| a == "--panel") {
                panel::show(app.handle());
            } else {
                panel::reopen(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to start DeckFlux");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            panel::remember_place(handle);
            darken(handle);
        }
        // Closing the window frees the webview; the deck keeps working from the tray.
        if let RunEvent::ExitRequested { api, code: None, .. } = event {
            api.prevent_exit();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::Vault;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    struct MockVault(RefCell<HashMap<String, String>>);
    impl secrets::Vault for MockVault {
        fn read(&self, name: &str) -> Option<String> {
            self.0.borrow().get(name).cloned()
        }
        fn write(&self, name: &str, value: &str) -> bool {
            self.0.borrow_mut().insert(name.into(), value.into());
            true
        }
        fn delete(&self, name: &str) {
            self.0.borrow_mut().remove(name);
        }
    }

    fn temp_path(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "deckflux-main-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        (dir, path)
    }

    #[test]
    fn quotes_a_hook_path_only_when_it_must() {
        assert_eq!(super::shell_word("C:/Apps/deckflux.exe"), "C:/Apps/deckflux.exe");
        assert_eq!(super::shell_word("C:/My Apps/d.exe"), "\"C:/My Apps/d.exe\"");
    }

    #[test]
    fn refuses_save_when_load_error_is_set_and_preserves_file_and_vault() {
        let (dir, path) = temp_path("load-err");
        std::fs::write(&path, r#"{"version":99}"#).unwrap();
        let vault = MockVault::default();
        vault.write("obs-password", "keep");
        let shared = Shared {
            engine: Engine::new(Config::default()),
            decks: BTreeMap::new(),
            values: BTreeMap::new(),
            quitting: false,
            failed: BTreeMap::new(),
            revision: 1,
            path: path.clone(),
            load_error: Some("newer version".into()),
            deck_errors: BTreeMap::new(),
            first_run: false,
            pending_save: None,
            secret_refused: AtomicBool::new(false),
        };
        let next = Config { brightness: 90, ..Default::default() };
        assert!(shared.save_with(&next, shared.engine.config(), &vault).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"version":99}"#);
        assert_eq!(vault.read("obs-password").as_deref(), Some("keep"));
        assert!(!dir.join("backups").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn shared_save_creates_daily_backup_and_keeps_engine_unchanged_on_disk_error() {
        let (dir, path) = temp_path("backup");
        Config::default().save(&path).unwrap();
        let vault = MockVault::default();
        let shared = Shared {
            engine: Engine::new(Config::default()),
            decks: BTreeMap::new(),
            values: BTreeMap::new(),
            quitting: false,
            failed: BTreeMap::new(),
            revision: 1,
            path: path.clone(),
            load_error: None,
            deck_errors: BTreeMap::new(),
            first_run: false,
            pending_save: None,
            secret_refused: AtomicBool::new(false),
        };
        let next = Config { brightness: 42, ..Default::default() };
        shared.save_with(&next, shared.engine.config(), &vault).unwrap();
        let backups: Vec<_> = std::fs::read_dir(dir.join("backups")).unwrap().collect();
        assert_eq!(backups.len(), 1);

        // Saving to a directory fails and leaves engine & vault consistent.
        let blocked = Shared { path: dir.clone(), ..shared };
        let with_obs = Config {
            obs: Some(deckflux_core::ObsServer {
                mode: deckflux_core::ObsMode::Websocket,
                port: 4455,
                password: "secret".into(),
            }),
            ..Default::default()
        };
        assert!(blocked.save_with(&with_obs, blocked.engine.config(), &vault).is_err());
        assert_eq!(vault.read("obs-password"), None);
        assert_eq!(blocked.engine.config().brightness, 60);
        let _ = std::fs::remove_file(dir.with_extension("json.tmp"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn deck_changes_are_batched_until_the_input_settles() {
        let (dir, path) = temp_path("deferred");
        let mut shared = Shared {
            engine: Engine::new(Config::default()),
            decks: BTreeMap::new(),
            values: BTreeMap::new(),
            quitting: false,
            failed: BTreeMap::new(),
            revision: 1,
            path: path.clone(),
            load_error: None,
            deck_errors: BTreeMap::new(),
            first_run: false,
            pending_save: None,
            secret_refused: AtomicBool::new(false),
        };
        let first = shared.engine.config().clone();
        shared.engine.set_config(Config { brightness: 55, ..shared.engine.config().clone() });
        shared.defer_save(first);
        shared.engine.set_config(Config { brightness: 70, ..shared.engine.config().clone() });
        shared.defer_save(Config { brightness: 55, ..shared.engine.config().clone() });
        assert!(!path.exists());
        assert!(!shared.pending_save_due());
        shared.path = dir.join("blocked/config.json");
        std::fs::write(dir.join("blocked"), b"").unwrap();
        shared.flush_pending_save();
        assert!(shared.pending_save.is_some());
        assert!(!shared.pending_save_due());
        shared.path = path.clone();
        shared.quitting = true;
        shared.flush_pending_save();
        assert!(shared.pending_save.is_none());
        assert_eq!(Config::load(&path).unwrap().brightness, 70);
        assert!(!shared.pending_save_due());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn import_skips_invalid_nested_actions_and_keeps_other_slots() {
        let (dir, path) = temp_path("import");
        let mut config = Config::default();
        let profile = config.profiles.values_mut().next().unwrap();
        profile.folders.entry("root".into()).or_default().insert(
            "key:0".parse().unwrap(),
            serde_json::from_value(serde_json::json!({
                "action":{"id":"dial","version":1,"params":{"modes":[],"press":{
                    "id":"sequence","version":1,"params":{"steps":[{"id":"run","version":1,"params":{}}]}
                }}},
                "long_action":{"id":"back","version":1}
            })).unwrap());
        config.save(&path).unwrap();
        let result = read_export(path).unwrap();
        assert_eq!(result.skipped.len(), 1);
        let b =
            &result.profiles.values().next().unwrap().folders["root"][&"key:0".parse().unwrap()];
        assert!(b.action.is_none() && b.long_action.is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_oversized_export_files() {
        let (dir, path) = temp_path("oversized");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(16 * 1024 * 1024 + 1).unwrap();
        assert_eq!(read_export(path).unwrap_err(), "error.fileTooLarge");
        let _ = std::fs::remove_dir_all(dir);
    }
}
