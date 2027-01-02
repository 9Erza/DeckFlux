<div align="center">

<img src="app/src-tauri/icons/128x128@2x.png" alt="DeckFlux logo" width="180" />

# DeckFlux

**Free, open-source software for affordable macro decks, for Windows and macOS.**

Keys, knobs, touch strips and side screens, live tiles, OBS Studio, Discord and AI tool tiles in one
small desktop application. No account, no subscription, no telemetry, and it works offline.

[**English**](README.md) · [Polski](README.pl.md)

![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square)
![macOS](https://img.shields.io/badge/macOS-in%20testing-DBAB09?style=flat-square&logo=apple&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-Tauri%202-B7410E?style=flat-square)
[![CI](https://github.com/9Erza/DeckFlux/actions/workflows/ci.yml/badge.svg)](https://github.com/9Erza/DeckFlux/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-2EA44F?style=flat-square)](LICENSE)
![Release](https://img.shields.io/badge/release-v0.2.0-FF5B36?style=flat-square)

</div>

<div align="center">

### [⬇ Download DeckFlux 0.2.0 for Windows](https://github.com/9Erza/DeckFlux/releases/download/v0.2.0/DeckFlux_0.2.0_x64-setup.exe)

[**Website**](https://erza.studio/deckflux/) · [Release notes](https://github.com/9Erza/DeckFlux/releases/tag/v0.2.0) · [Changelog](CHANGELOG.md) · [User guide](docs/GUIDE.md)

I make DeckFlux at [**Erza Studio**](https://erza.studio/). My other apps are there too.

[![Buy me a coffee](https://img.buymeacoffee.com/button-api/?text=Buy%20me%20a%20coffee&emoji=☕&slug=9Erza&button_colour=BD5CF5&font_colour=ffffff&font_family=Cookie&outline_colour=000000&coffee_colour=FFDD00)](https://buymeacoffee.com/9Erza)

<a href="docs/images/en/ajazz.png"><img src="docs/images/en/ajazz.png" alt="The DeckFlux editor with an AJAZZ AKP05E: keys, AI tool tiles, a touch strip and four knobs" width="100%"></a>

</div>

---

## Why DeckFlux

Cheaper decks such as the AJAZZ AKP05E or the 15-key decks on Mirabox 293S hardware (FHOU) are good
hardware with weak software. DeckFlux is an open-source alternative to Stream Deck software made for
them. You choose what each key, knob and screen does, and it runs from the tray.

## Windows, macOS and Linux

I have been writing DeckFlux for Windows and macOS from the start.

| System | Status |
|--------|--------|
| Windows 10 and 11 (64-bit) | Released. |
| macOS | No release yet. It is in testing: the code builds and passes its tests in CI. |
| Linux | Planned for later, not for now. |

## What it does

- **Keys, knobs, the touch strip and swipes**, with a second action for holding a key and a third
  for pressing it twice. A knob can be a dial with modes (volume, mixer, microphone, media seek, OBS
  volume and scenes, timer, zoom, shortcuts and more).
- **Actions**: shortcuts, text, media keys, programs and websites, mouse and system commands,
  sequences, toggles and webhooks.
- **Sound**: mute the microphone, switch speakers or microphones, change the volume of one program,
  play sound files.
- **Live tiles**: processor, memory, disk, network and graphics card readings, clock, date, timer,
  counter, weather, the track playing now with album art, website status, web values and the output
  of your own command.
- **Integrations**: OBS Studio, Discord Desktop, Home Assistant and AI coding tools.
- **Organisation**: pages, folders, profiles that follow the program in front, ready-made pages,
  your own icons and icon sets, undo and redo, export and import, daily backups.
- **Quiet**: decks go dark on a locked or idle computer and can be dimmed at night. Readings are
  taken only while a tile that shows them is on a deck. In the tray it used about 4 to 16 MB of
  private working set and under 1% of one core
  [on the computer it was measured on](docs/ARCHITECTURE.md#resource-use).
- **No hardware needed to try it**: an on-screen deck of 6, 15 or 32 keys.
- **English and Polish** ([adding a language](docs/TRANSLATING.md) needs no code).

## 15-key decks with side screens

<a href="docs/images/en/mirabox.png"><img src="docs/images/en/mirabox.png" alt="A 15-key Mirabox 293S deck in the editor, with three screens beside the keys" width="100%"></a>

## AI tool tiles

Keys that show whether Claude Code, Codex, Antigravity or OpenCode is working, waiting for you or
done, and how much of your limits is left or used. A guide in the settings takes you through
connecting your own accounts ([details](docs/AI-TOOLS.md)).

<a href="docs/images/en/ai-tiles.png"><img src="docs/images/en/ai-tiles.png" alt="AI tool tiles on a deck and the mascot picker in the editor" width="100%"></a>

There are 22 animated mascots of DeckFlux's own, modelled and rendered in Blender, or you can use your
own GIF:

![The 22 DeckFlux mascots](docs/images/mascots.png)

## Devices and what has been tested

| Device | State |
|--------|-------|
| AJAZZ AKP05E | Screens and input checked on Windows 11. |
| FHOU 15-key deck (Mirabox 293S hardware) | Key images and the screen beside the keys checked. Key presses are not yet confirmed by hand. |

I have only tested these two, because they are the ones I own. Other Stream Deck-style
devices, especially clones and other revisions of these two, could work in theory, but DeckFlux
recognises only the USB ids in [docs/DEVICES.md](docs/DEVICES.md), so a new one has to be added first.
Have another deck? [Open an issue](https://github.com/9Erza/DeckFlux/issues) with its name and USB id
and I can add support. I do not support Elgato devices yet, and I cannot say how much work they need.
Several features have only automated tests behind them; [docs/STATUS.md](docs/STATUS.md) lists what
still needs a check by hand.

## Install

1. Download `DeckFlux_0.2.0_x64-setup.exe` from the
   [releases page](https://github.com/9Erza/DeckFlux/releases/latest) (Windows 10 or 11, 64-bit).
2. The installer is **not code-signed**, so Windows SmartScreen will warn about it. Choose
   *More info* → *Run anyway* if you trust this repository. The release notes give its SHA-256.
3. Quit the deck maker's program: only one application can drive a deck.

DeckFlux keeps its settings in `%APPDATA%\io.github.9erza.deckflux`, its log in
`%LOCALAPPDATA%\io.github.9erza.deckflux\logs`, and the OBS password and Home Assistant token in
Windows Credential Manager. The [user guide](docs/GUIDE.md) covers the first start, knobs and
screens, Discord, OBS and AI tools.

## OBS Studio

The installer includes [DeckFlux OBS Bridge](docs/OBS.md) for OBS 33.1 on Windows x64. Close OBS,
press **Install Bridge**, and start OBS again. No WebSocket setup is needed with it; existing
WebSocket configurations keep working.

## What goes over the network

Nothing, until you set something up that needs it:

- **Check for updates** asks github.com, only when you press it.
- **Discord** contacts `discord.com` only to sign in (OAuth2 PKCE), and `cdn.discordapp.com` for
  member avatars while a tile about people is shown. Voice control uses local IPC.
- A key that **opens a web page** asks that site for its icon when you set the address.
- A **weather** tile sends the town name to [Open-Meteo](https://open-meteo.com).
- **Website status**, **web value**, **webhook** and **Home Assistant** actions contact the addresses
  you enter.
- AI tool events arrive on a loopback-only address with a private token made for your computer. A
  visible AI tool tile also runs that tool's own program every 5 minutes to ask for your limits.

A profile can start programs and send requests, so import only files you trust.
[Plugins](docs/PLUGINS.md) are experimental programs that run with your rights.

## Build from source

You need Rust (stable), Node.js and, on Windows, the WebView2 runtime.

```sh
cd app
npm install
npm run tauri dev      # run
npm run tauri build    # installer
```

The core is written in Rust, the window with Tauri 2 and Svelte 5.
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) describes the parts and the decisions behind them.

## Built with AI assistance

Several AI tools, agents and models helped me build DeckFlux, among other things with code, finding
and fixing bugs, testing and benchmarks:

- Claude Code: Sonnet 5.6, Opus 5.6
- Codex: Astra 6.3
- Antigravity: Helium, Hydrogen, Carbon
- OpenCode: DeepSeek V4.1 Flash 1214

## Contributing

Bug reports, protocol notes and information about devices are welcome; see
[CONTRIBUTING.md](CONTRIBUTING.md) and, for vulnerabilities, [SECURITY.md](SECURITY.md). AI coding
agents must follow [AGENTS.md](AGENTS.md).

## Support

DeckFlux is my personal, non-commercial project. If it is useful to you, you can
[buy me a coffee](https://buymeacoffee.com/9erza).

## License

GNU General Public License, version 3 or (at your option) any later version. See
[LICENSE](LICENSE). SPDX: `GPL-3.0-or-later`.

DeckFlux is an independent project, **not affiliated with, endorsed by or sponsored by** Elgato,
Corsair, AJAZZ, Mirabox, FHOU or any other manufacturer. Product names and trademarks belong to
their owners.
