# DeckFlux

**An open-source macro deck companion for Windows and macOS.**

DeckFlux is an early-stage, community-friendly project exploring an independent, lightweight application for programmable macro decks and similar USB control surfaces. The aim is to make these devices useful without relying on vendor-specific desktop software.

> [!IMPORTANT]
> **Project status: Planning / early development.** DeckFlux is not usable yet. Hardware support, platform compatibility, and the features below are **goals**, not implemented or verified capabilities. There are no releases or installers at this time.

## Why DeckFlux?

Affordable macro decks can be great pieces of hardware, but their companion apps may be limited, unreliable, or difficult to trust. DeckFlux aims to provide an open, understandable alternative that puts the user in control.

This is primarily a personal and learning project, developed in the open. It is not intended as a commercial product.

## Project goals

- **Windows and macOS first.** Both are first-class target platforms; Windows will be the initial development and testing environment. Linux may follow later.
- **Vendor-independent device support.** Investigate support for AJAZZ AKP05E, FHOU-branded macro decks, and additional devices as their USB protocols are understood. Support for any specific model is **not confirmed**.
- **Configurable actions and profiles.** Map keys, knobs, and other supported controls to useful desktop actions.
- **Visual customization.** Explore key images, labels, and layouts on devices that support them.
- **Extensibility.** Plan a plugin system, with possible interoperability with Stream Deck-style plugins where technically and legally feasible. Existing Elgato plugins are **not currently supported**.
- **Local-first and privacy-conscious.** No required account, cloud service, or telemetry.
- **Lightweight by design.** Prioritize responsive hardware interaction, low idle resource use, and straightforward diagnostics.

## Technology direction

The proposed stack is **Rust** for hardware integration and core functionality, with a cross-platform desktop interface to be evaluated (potentially **Tauri**). These are architectural intentions, not a finalized implementation.

Platform-specific integrations will be kept separate where practical so Windows and macOS can share the same core.

## Roadmap

The following is a tentative direction, not a release schedule:

1. Identify devices by USB VID/PID and document their capabilities and protocols.
2. Build a minimal Windows prototype that discovers a device and responds to input.
3. Add profiles, actions, and supported key/display updates.
4. Implement a usable desktop configuration interface.
5. Establish macOS builds and test on real Apple Silicon hardware.
6. Explore a plugin API and compatible third-party integrations.
7. Consider Linux support once the initial platforms are stable.

## Compatibility

**No hardware or operating system has been validated yet.**

The project is initially motivated by an **AJAZZ AKP05E** and an **FHOU-branded 15-key macro deck**. Product names alone are not sufficient to guarantee compatibility: revisions may use different USB identifiers or protocols. A compatibility matrix will be added when actual tests are available.

## Contributing

DeckFlux is at the beginning of development. Discussions, hardware protocol notes, reproducible tests, and respectful feedback are welcome. Contribution instructions will be added as the codebase takes shape.

Please avoid submitting proprietary firmware, confidential protocol documentation, or files copied from vendor applications without permission.

## License

**GPL-3.0 is the intended license.** A LICENSE file containing the full license text will be added before the first code release. Until then, the repository does **not** grant an open-source license merely by stating this intention.

Third-party dependencies and any future plugin-compatibility layers will need their licenses checked individually.

## Disclaimer

DeckFlux is an independent project. It is **not affiliated with, endorsed by, or sponsored by** Elgato, Corsair, AJAZZ, FHOU, or other hardware manufacturers. All product names and trademarks belong to their respective owners.
