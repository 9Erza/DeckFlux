# DeckFlux

**A free, open-source macro deck companion for Windows and macOS.**

DeckFlux aims to be an independent, lightweight, and extensible alternative to vendor software for Elgato Stream Deck devices and similar programmable macro decks from other manufacturers.

> [!IMPORTANT]
> **Project status: early development.** An MVP builds and runs on Windows with the AJAZZ AKP05E. The features below are **goals** unless [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/DEVICES.md](docs/DEVICES.md) say otherwise. There are no releases or installers yet.

## Why DeckFlux?

Affordable macro decks can be great pieces of hardware, but their companion apps may be limited, unreliable, or difficult to trust. DeckFlux aims to provide an open, understandable alternative that puts the user in control.

This is a personal, non-commercial project, developed in the open for everyday use, learning, and as part of a software development portfolio.

## Goals

- **Windows and macOS first.** Both are primary target platforms. Windows is the initial development and testing environment; macOS is considered in the design from the start and will be tested on physical hardware later. Linux may follow.
- **Vendor-independent device support.** Communicate with devices from different manufacturers through a modular hardware layer.
- **Local-first and private.** Work offline, with no required account, subscription, cloud service, or telemetry.
- **Lightweight.** Prioritize responsive hardware interaction and low idle resource use.
- **Maintainable and secure.** Prefer clear, well-documented code and straightforward diagnostics.

## What works today

On Windows, with the AJAZZ AKP05E (several decks can be connected, each with its own profile):

- Keys, knobs, the touch strip and swipes, with further actions for holding a key or pressing it twice.
- Hotkeys, text, media keys, programs, websites, mouse and system actions, sequences, A/B toggles and webhooks.
- Sound control: mute, microphone, speakers and per-program volume. Mute and toggle buttons show their state, and the strip shows the volume above each knob.
- Profiles that follow the active program, and the volume of that program.
- Opening a program or switching to it, and pasting long texts without losing the clipboard.
- Live tiles: clock, timer and stopwatch, processor and memory use.
- OBS Studio: scenes, recording, streaming, muting a source, virtual camera and replay.
- A soundboard and Home Assistant.
- Undo in the editor, and decks that go dark when you leave them.
- Experimental [plugins](docs/PLUGINS.md) in any language.
- Pages turned by swiping the touch strip, and a press counter.
- Export and import of profiles, with a list of what an imported file can do, and daily backups.
- Profiles, folders, custom icons, labels and colours, and ready-made buttons.
- An English and Polish interface ([adding a language](docs/TRANSLATING.md) needs no code).

The application is built with a Rust core and a Tauri 2 and Svelte 5 interface. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) to build and run it.

## Planned

- Support for more devices.
- macOS verification on real hardware, then published installers.
- More integrations, and interoperability with Stream Deck-style plugins where technically and legally feasible; existing Elgato plugins are **not supported**.

## Compatibility

Only the AJAZZ AKP05E on Windows 11 has been tested by hand. The FHOU 15-key deck (a Mirabox 293S clone) has a driver that still waits for that test. See [docs/DEVICES.md](docs/DEVICES.md).

The project was initially motivated by an **AJAZZ AKP05E** and an **FHOU-branded 15-key macro deck**. Support for any specific model is not confirmed. Product names alone do not guarantee compatibility, because revisions may use different USB identifiers or protocols. A compatibility matrix will be added when actual test results are available.

## Contributing

Discussions, hardware protocol notes, and feedback are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) before you start, and [SECURITY.md](SECURITY.md) for reporting vulnerabilities. AI coding agents must follow [AGENTS.md](AGENTS.md).

## License

DeckFlux is free software, licensed under the GNU General Public License, version 3 or (at your option) any later version. See [LICENSE](LICENSE) for the full text.

SPDX-License-Identifier: `GPL-3.0-or-later`

## Disclaimer

DeckFlux is an independent project. It is **not affiliated with, endorsed by, or sponsored by** Elgato, Corsair, AJAZZ, FHOU, or any other hardware manufacturer. All product names and trademarks belong to their respective owners.
