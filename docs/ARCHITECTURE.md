# Architecture

| Part | Path | Depends on | Role |
|------|------|------------|------|
| core | `crates/core` | serde only | controls, actions, profiles, folders, versioned configuration |
| devices | `crates/devices` | core, mirajazz | `Deck` trait, device drivers, mock deck |
| platform | `crates/platform` | core, enigo, open, ureq, Windows Core Audio | runs actions through the operating system |
| app | `app` | all of the above, Tauri 2, Svelte 5 | tray, device loop, configuration window |

The core imports no Tauri, operating system or HID library.

## Decisions

- **Actions are referenced by id and version.** An unknown action is kept as it is when
  the configuration is saved, so plugins can be added later without migrating profiles.
  Built-in integrations came first; [plugins](PLUGINS.md) are separate programs started per
  press, so they cost nothing while unused and cannot crash DeckFlux.
- **The window renders key images** (icon and label) and stores them in the configuration
  as PNG data URLs. The device loop only rotates and sends them, so it needs no font
  rendering and works while the window is closed.
- **Built-in icons are [Lucide](https://lucide.dev) (ISC)**, bundled from `lucide-static` and
  stored in the configuration as `lucide:<name>`.
- **A key may have a second action for holding it** (500 ms). Such a key acts on release.
  Knobs and the strip report no release, so they have one action.
- **A key may have a third action for pressing it twice** within 300 ms; its single press
  then waits that long.
- **A new installation has one "Buy me a coffee" key**, removable like any other. Its cup
  (`app/src/cup.svg`) is DeckFlux's own drawing, not the service's logo.
- **Sound control is Windows only for now** (Core Audio, in the platform layer). Changing the
  default output uses the undocumented `IPolicyConfig` interface (crate `com-policy-config`, MIT),
  which a Windows update could break. Elsewhere these actions report that they are unsupported.
- **Interface texts live in one JSON file per language** (`app/src/locales`, see
  [TRANSLATING.md](TRANSLATING.md)). The window uses them directly and the build embeds them
  for the tray menu. The default is the system language, then English. Errors from the
  platform layer are codes such as `error.notPlaying|name`, translated by the window.
- **A screen can have a second image for "on"** (muted, or a toggle whose first action ran).
  The window draws both; the device loop picks one and reads the mute state from the system
  every half second, so it also follows changes made elsewhere. Windows only for mute.
- **A profile may name programs** that bring it up while they are in front; leaving them
  returns to the profile used before. Windows only for now.
- **Live tiles** (clock, timer, counter, statistics, weather and others) are ordinary actions.
  The window draws the background; the device loop writes the value, a graph or a ring and the
  warning frame on it (`ab_glyph`, a system font), so it works with the window closed. Only
  screens that changed are sent. While the window is open it shows those very pictures.
- **A live tile's look is in the key's `style`** (`face`, `font`, `accent`, `text_color`), which the
  core does not interpret. Faces are drawn in Rust from rounded strokes (`art.rs`), with system
  fonts and a seven-segment lettering of our own; the window asks for the same drawings as
  previews (`previews` command), so what it offers is what the deck shows.
- **Nothing is read unless a screen shows it.** Statistics are cached for as long as they take
  to change. What may take seconds (a command, a web address, the weather, the playing track)
  is asked on its own thread (`feeds.rs`), and a failure is retried within 30 seconds.
- **Graphics card readings** come from the same Windows counters and D3DKMT calls as Task
  Manager, without administrator rights. The processor temperature needs a kernel driver, which
  DeckFlux does not ship; it reads LibreHardwareMonitor's local web server if the user runs it.
- **Weather** is from [Open-Meteo](https://open-meteo.com) (no key, free for non-commercial
  use). The town name is sent there only while a weather tile is shown.
- **A locked computer turns the deck dark** and ignores its keys; after sleep every screen is
  drawn again. Lock detection is Windows only.
- **A knob that changes a volume shows it** as a bar on the strip zone above, read once a second
  and right after input.
- **Imported profiles are not trusted.** The window lists what their actions can do and adds
  them only on a yes, redrawing every screen. The configuration is copied to `backups` before
  the first change of a day; the ten newest are kept.
- **Sounds are decoded and played with `rodio`** (MIT/Apache) on a thread that ends with the
  sound, so nothing is loaded while idle. **Home Assistant** is called over its REST API; its
  token is never exported and never follows a redirect.
- **Ready-made buttons are data** (`app/src/presets.js`), built from the ordinary actions.
- **The OBS password, the Home Assistant token and the Discord OAuth2 tokens live in the system's
  credential store** (Credential Manager, Keychain; crate `keyring`, MIT/Apache), not in
  `config.json`. A file from an earlier version is moved over at start and its backups are cleaned.
  Where the store refuses, Settings says so and they are written to the file only with the owner's
  consent (`plain_secrets`); config files are private to the user on Unix (`0600`).
- **Discord Desktop** ([DISCORD.md](DISCORD.md)) connects over local IPC (`\\?\pipe\discord-ipc-*`
  on Windows, Unix sockets elsewhere) using OAuth2 Authorization Code + PKCE (`S256`) as a public
  client (no client secret, no backend). Its worker follows the OBS pattern: it runs only while a
  visible key or dial needs it, subscribes to channel state/speaking only when requested, sends
  per-user `mute` and `volume` in separate frames with target locking and coalescing, and keeps
  member names and avatars strictly in RAM (opt-in, never logged or exported).
- **A log file** (`deckflux.log` in Tauri's log directory, at most two of 256 KB) records
  starts, deck errors, failed actions and panics. Settings has a button that opens it.
- **Closing the window destroys the webview.** The device loop keeps running in the tray.
- The configuration is `config.json` in the Tauri application config directory. A file
  that cannot be read, or has a newer version, is never overwritten. Changes made on a deck, such
  as turning brightness, are written once the input settles rather than on every tick.

- **The on-screen deck is one more `Deck`** (`panel.rs`), so the device loop, profiles and live
  tiles treat it like hardware. Its window never takes the keyboard, and exists only while open.

- **Integrations are live while shown** (`crates/platform/src/live.rs`). Each deck reports what its
  visible keys and dials ask for; a worker thread starts only then and stops when nobody needs it.
  Workers keep a small snapshot under a mutex and bump a revision number; the deck loop never waits
  on them. Live screens redraw up to twenty times a second for meters and speaking rings (thirty
  for moving mascots) and only changed screens are sent.
- **OBS holds one local session** while an OBS key or dial needs it. The optional
  [OBS Bridge](OBS.md) uses a C++ OBS frontend module and Windows named pipes. Rust owns
  transport choice, state, actions, dials, replay confirmation and reconnect. WebSocket 5
  remains available on loopback. Editor lists reuse live state when possible. The deck
  loop reads snapshots only. Audio and DDC/CI dial queries run outside the shared app lock.
- **Media sessions** (`media.rs`) are read from Windows' media transport controls by a worker while
  a now-playing key or a seek/track dial is visible. It keeps every session a key could follow,
  downscales album art to 160 px, looks up the program's icon by its running window and caches both.
  The position is extrapolated between polls and a seek is protected for a moment from the old
  position the player may still report. Presses and media dials address the followed session by its
  source id; a dial with an empty source uses the player Windows shows.
- **A now-playing tile** is drawn in `tile.rs` (`MediaOverlay`) rather than as plain overlay text:
  four faces (auto, album art, text, progress ring), optional program name and icon, artist, time
  (left, position, both or none), progress bar, play/pause mark and wrapped or scrolling long
  titles. Album art is fitted to each screen by `runtime.rs` (`fit_picture`). Now-playing screens
  are recomputed at four ticks a second while visible so time and scrolling move. On the touch
  strip, an opt-in setting makes a swipe skip tracks of that tile's source instead of turning the
  page: an action assigned to the swipe wins, then the leftmost visible enabled tile, then pages.
  A tile covered by a knob's dial does not count.
- **A dial is an action on the engine level** (`Action::Dial`): one knob, a list of modes and an
  optional press action. The engine keeps the open mode, acceleration and countdown timers; it
  sends signed turns (`DialTurn`) to the platform, which changes volumes, media, OBS, monitor
  brightness or shortcuts. The strip zone above the knob is drawn from `Engine::dial` and the
  platform's reading. Monitor brightness uses DDC/CI through the primary physical monitor.
- **AI tool states come from hooks** (`app/src-tauri/src/agents.rs`), limits and tokens from each
  tool's own program (`usage.rs`, only while a tile is visible, at most every 5 minutes; see
  [AI tools](AI-TOOLS.md)). An opt-in loopback endpoint
  on `127.0.0.1` accepts small JSON events only with this computer's token; it keeps only a phase
  and numeric limits per tool (never prompts, paths or tokens of the tool). A tile is drawn from
  that state (`Action::Agent`), pulses while waiting and pressing raises the tool's window by its
  process name. Installed hooks and the status line are commands that run
  `deckflux.exe --agent <port> <token> ...` (`cli.rs`, handled before Tauri starts so they never
  open a window or a second instance). Claude Code's `~/.claude/settings.json` is changed only on
  the user's button through a temporary file and rename, preserves everything else, is reversible
  (status line restored from a small backup beside the configuration; a missing or damaged backup
  refuses removal) and is never touched at startup. Hooks cover the current Claude Code lifecycle:
  SessionStart, UserPromptSubmit, PreToolUse, PermissionRequest, PostToolUse, PostToolUseFailure,
  Notification, Stop and SessionEnd. A tool with no data yet shows that instead of Ready; finishing a tool returns
  it to Working and closing the session clears its state and limits.

## Resource use

Measured on 2027-01-01 on Windows 11 with an AMD Ryzen 7 9800X3D (16 threads). Memory is the
private working set of the application and its WebView2 processes; CPU is a share of **one core**,
over 30 seconds after start-up had settled. Handles and threads sum the same processes.

The tray and on-screen deck rows were measured again after the stabilization changes. The static
tray case had the owner's ten ordinary keys. The live case had ten keys (clock with seconds, CPU,
memory, disk and graphics card tiles, now playing for a paused Spotify session, timer, counter,
download and upload tiles) and one volume dial mode. The on-screen deck row had the same live keys
in a 32-key window. The window opened and closed, editor and older static on-screen deck rows were
measured earlier before those changes and were not repeated.

| State | Memory | CPU | Handles | Threads |
|-------|--------|-----|---------|---------|
| In the tray, static keys | 3.6 MB | 0.2% | 251 | 21 |
| In the tray, live tiles (ten keys, a dial) | 15.6 MB | 0.7% | 480 | 27 |
| On-screen deck, live tiles (32-key window) | 110 MB | 1.6% | 4271 | 209 |
| Window opened and closed again, live tiles (earlier) | 15 MB | 0.5% | — | — |
| On-screen deck, static keys (earlier) | 84 MB | 0.7% | — | — |
| Editor open, static keys (earlier) | 120 MB | 0.3 to 1.9% | — | — |
| Editor open, live tiles (earlier) | 140 MB | 2.0 to 2.9% | — | — |

Almost all memory, handles and threads with a window open belong to WebView2, which is why closing
a window destroys it. The numbers have not been taken on a slower computer, where the same work
costs a larger share. Live handling adds threads only while a key asks for it (OBS, media) and draws
live meters and speaking rings at most twenty times a second (thirty for moving mascots), and deck
changes such as brightness are saved once the input settles. An OBS session with a high-rate meter
shown and a scrolling title on several keys has not been measured on a slow machine.

## Where things are

| To change | Look in |
|-----------|---------|
| a new action | `crates/core/src/action.rs`, `crates/platform`, `app/src/actions.js`, `ActionFields.svelte`, `locales/*.json` |
| what a live tile shows | `app/src-tauri/src/runtime.rs` (`face`), `readings.rs`, `feeds.rs` |
| how it is drawn | `app/src-tauri/src/tile.rs`, `art.rs`; static icon and label in `app/src/render.js` |
| the editor | `app/src/App.svelte`, `Inspector.svelte`, `ActionFields.svelte`, `Deck.svelte` |
| device support | `crates/devices`, `tools/probe` |

## Running it

Requirements: Rust (stable), Node.js and, on Windows, the WebView2 runtime.

```sh
cd app
npm install
npm run tauri dev      # development
npm run tauri build    # installer
```

Only one program can drive a deck: close the vendor software first.

`cargo run -p deckflux-probe -- 60` draws a numbered image on every screen of an AKP05E
and prints raw input codes.
