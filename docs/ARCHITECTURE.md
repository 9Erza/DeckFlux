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
- **Nothing is read unless a screen shows it.** Statistics are cached for as long as they take
  to change. What may take seconds (a command, a web address, the weather, the playing track)
  is asked on its own thread (`feeds.rs`), and a failure is retried within 30 seconds.
- **Graphics card readings** come from the same Windows counters and D3DKMT calls as Task
  Manager, without administrator rights. The processor temperature needs a kernel driver, which
  DeckFlux does not ship; it reads LibreHardwareMonitor's local web server if the user runs it.
- **Weather** is from [Open-Meteo](https://open-meteo.com) (no key, free for non-commercial
  use). The town name is sent there only while a weather tile is shown.
- **OBS control is built in** (obs-websocket 5, in the platform layer): one short connection per
  press, to this computer only. Tested against a stand-in server, not yet against OBS itself.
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
- **The OBS password and the Home Assistant token live in the system's credential store**
  (Credential Manager, Keychain; crate `keyring`, MIT/Apache), not in `config.json`. A file
  from an earlier version is moved over at start and its backups are cleaned. Where the store
  refuses, they stay in the file.
- **A log file** (`deckflux.log` in Tauri's log directory, at most two of 256 KB) records
  starts, deck errors, failed actions and panics. Settings has a button that opens it.
- **Closing the window destroys the webview.** The device loop keeps running in the tray.
- The configuration is `config.json` in the Tauri application config directory. A file
  that cannot be read, or has a newer version, is never overwritten.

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
