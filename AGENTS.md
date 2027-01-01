# AGENTS.md

Instructions for every AI agent working in this repository, regardless of vendor, model, or tool. This is the single source of truth: `CLAUDE.md` and `GEMINI.md` only import it. Change rules here, not there. OpenCode, Codex and Antigravity read this file directly. Keep it short: Codex stops at 32 KiB.

## Project state

DeckFlux is a planned open-source desktop application for Elgato Stream Deck devices and similar macro decks. See [README.md](README.md) for goals and status.

- Released as an alpha for Windows: a Rust core with a Tauri 2 and Svelte 5 interface. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- The optional C++ OBS Bridge for Windows x64 and its isolated test are in [docs/OBS.md](docs/OBS.md).
- Device support and what has been verified is listed in [docs/DEVICES.md](docs/DEVICES.md).
- Hand checks still owed, known limits and next steps are in [docs/STATUS.md](docs/STATUS.md).
- What to build next is in [docs/ROADMAP.md](docs/ROADMAP.md).
- Checks: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. Build the interface first (`npm install && npm run build` in `app`), the app crate embeds it. Interface logic is tested with `npm test` there.
- Windows and macOS are the target platforms; Linux may follow. Development and testing currently happen on Windows only.
- The project is licensed under `GPL-3.0-or-later`. See [LICENSE](LICENSE).

Update this section when any of it changes.

## Before you start

- Read this file, the README, [docs/STATUS.md](docs/STATUS.md), [docs/ROADMAP.md](docs/ROADMAP.md) and any documentation relevant to the task.
- Read `MACHINE.local.md` if it exists. It holds rules for the owner's computer and is not committed.
- Run `git status` and review recent commits and uncommitted changes.
- Never overwrite, revert, or delete changes made by the owner or another agent.

## Scope and decisions

- Do only what the task asks. Report related problems instead of fixing them unasked.
- Do not change the architecture or technology stack without a stated reason and the owner's approval.
- Decide minor details yourself. Ask the owner about choices that are costly to reverse.

## Building, testing, running

```sh
cd app && npm ci && npm run build && npm test && cd ..
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd app && npx tauri build        # release build and installer
```

- `target/release/deckflux.exe --hidden` starts in the tray, `--quit` stops it (needed before a
  release build, which cannot replace a running file), `--panel` shows the on-screen deck.
- The log is `deckflux.log` under `%LOCALAPPDATA%\io.github.9erza.deckflux\logs`. The settings are
  `config.json` under `%APPDATA%\io.github.9erza.deckflux`: they are the user's, so back them up
  before a test changes them and put them back.
- The program on a computer with settings is the user's own. `scripts/smoke.ps1` is for a
  throwaway machine only.
- CI runs on Windows and macOS. Code that exists only on Windows (`cfg(windows)`) needs a
  stand-in for macOS with the same methods, or CI fails where a local build passes.
- `cargo test -p deckflux-platform show_this_computer -- --ignored --nocapture` prints what the
  readings give on this machine.

## Code

- Prefer simple, readable, modular code. Avoid premature abstractions and unnecessary complexity.
- Keep core logic separate from code that depends on the operating system or a specific device.
- Consider both Windows and macOS in every design, including paths, permissions, and input handling.
- Update documentation in the same change that alters behavior or architecture.
- Interface text is never written in code: add it to `app/src/locales` (see [docs/TRANSLATING.md](docs/TRANSLATING.md)).

## Dependencies and third-party material

- Add a dependency only when it is clearly needed. First check its license (GPLv3 compatibility), security, maintenance, and platform support.
- Do not copy code from other projects without checking their license terms and keeping the required notices.
- Do not add proprietary firmware, vendor application files, or confidential documentation.

## Security and honesty

- Never commit secrets, tokens, API keys, private email addresses, or other personal data.
- Never invent test results or claim to have done something you did not do.
- Do not claim support for a platform or device that has not been verified on real hardware.
- Run the relevant tests, formatter, and linter once they exist. Say so if you could not.

## Git

- Follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), with small, coherent commits.
- Standing approval from the owner (2027-01-01): work on a branch, and when a stage is finished and
  its checks pass, push it, merge it into `main`, wait for CI to be green, and delete the merged
  branch locally and on GitHub. No stray branches, stashes or uncommitted files at the end.
- Releases, tags and published downloads only when the owner asks.
- Before every push, check that no private data (names, e-mail addresses, local paths, tokens,
  device serial numbers, other people's names) is in the commits.
- Do not force-push, reset or rewrite history, delete unmerged branches, or run other destructive operations without explicit consent.
- Check that the commit author is the owner's GitHub `noreply` address. Do not change the global Git configuration.

## Language

Write code, comments, documentation, and commit messages in English. Communicate with the owner in Polish.

## Finishing a task

Summarize the changes, the checks you ran and their results, known limitations, and unresolved problems.

Record lasting decisions and unfinished work in the repository documentation. The next agent must be able to continue from the repository alone, without access to earlier conversations.
