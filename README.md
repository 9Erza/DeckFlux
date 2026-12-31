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

## Planned features

- Configurable actions and macros for keys, knobs, and other supported controls.
- Profiles and folders for organizing layouts.
- Custom icons, labels, and key images on devices that support them.
- Integrations and a plugin system. Interoperability with Stream Deck-style plugins may be explored where technically and legally feasible; existing Elgato plugins are **not currently supported**.
- A modern, intuitive configuration interface.

## Technology direction

**Rust** is the strongly preferred language for the application core and hardware communication. The rest of the stack, including the UI framework, has not been chosen. **Tauri** is one candidate to be evaluated.

Platform-specific and device-specific code will be kept separate from the core logic so that Windows and macOS can share the same foundation.

## Roadmap

The following is a tentative direction, not a release schedule:

1. Research existing solutions, protocols, and frameworks; define the architecture and MVP scope.
2. Identify devices by USB VID/PID and document their capabilities and protocols.
3. Build a minimal Windows prototype that discovers a device and responds to input.
4. Add profiles, actions, and supported key/display updates.
5. Implement a usable desktop configuration interface.
6. Establish macOS builds and test on real Apple Silicon hardware.
7. Explore a plugin API and compatible third-party integrations.
8. Consider Linux support once the initial platforms are stable.

## Compatibility

Only the AJAZZ AKP05E on Windows 11 has been tested. See [docs/DEVICES.md](docs/DEVICES.md).

The project is initially motivated by an **AJAZZ AKP05E** and an **FHOU-branded 15-key macro deck**. Support for any specific model is not confirmed. Product names alone do not guarantee compatibility, because revisions may use different USB identifiers or protocols. A compatibility matrix will be added when actual test results are available.

## Contributing

Discussions, hardware protocol notes, and feedback are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) before you start, and [SECURITY.md](SECURITY.md) for reporting vulnerabilities. AI coding agents must follow [AGENTS.md](AGENTS.md).

## License

DeckFlux is free software, licensed under the GNU General Public License, version 3 or (at your option) any later version. See [LICENSE](LICENSE) for the full text.

SPDX-License-Identifier: `GPL-3.0-or-later`

## Disclaimer

DeckFlux is an independent project. It is **not affiliated with, endorsed by, or sponsored by** Elgato, Corsair, AJAZZ, FHOU, or any other hardware manufacturer. All product names and trademarks belong to their respective owners.
