# AGENTS.md

Instructions for every AI agent working in this repository, regardless of vendor, model, or tool. This is the single source of truth: `CLAUDE.md` and `GEMINI.md` only import it. Change rules here, not there.

## Project state

DeckFlux is a planned open-source desktop application for Elgato Stream Deck devices and similar macro decks. See [README.md](README.md) for goals and status.

- Released as an alpha for Windows: a Rust core with a Tauri 2 and Svelte 5 interface. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
- Device support and what has been verified is listed in [docs/DEVICES.md](docs/DEVICES.md).
- Hand checks still owed, known limits and next steps are in [docs/STATUS.md](docs/STATUS.md).
- Checks: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. Build the interface first (`npm install && npm run build` in `app`), the app crate embeds it. Interface logic is tested with `npm test` there.
- Windows and macOS are the target platforms; Linux may follow. Development and testing currently happen on Windows only.
- The project is licensed under `GPL-3.0-or-later`. See [LICENSE](LICENSE).

Update this section when any of it changes.

## Before you start

- Read this file, the README, and any documentation relevant to the task.
- Run `git status` and review recent commits and uncommitted changes.
- Never overwrite, revert, or delete changes made by the owner or another agent.

## Scope and decisions

- Do only what the task asks. Report related problems instead of fixing them unasked.
- Do not change the architecture or technology stack without a stated reason and the owner's approval.
- Decide minor details yourself. Ask the owner about choices that are costly to reverse.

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
- Do not push without the owner's approval.
- Do not force-push, reset or rewrite history, delete branches, or run other destructive operations without explicit consent.
- Check that the commit author is the owner's GitHub `noreply` address. Do not change the global Git configuration.

## Language

Write code, comments, documentation, and commit messages in English. Communicate with the owner in Polish.

## Finishing a task

Summarize the changes, the checks you ran and their results, known limitations, and unresolved problems.

Record lasting decisions and unfinished work in the repository documentation. The next agent must be able to continue from the repository alone, without access to earlier conversations.
