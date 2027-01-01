# Roadmap

What the owner asked for on 2027-01-01, in the order to build it. Each stage ends in `main` with
passing CI. Update this file as stages land; move finished items to [STATUS.md](STATUS.md) or the
[changelog](../CHANGELOG.md).

Landed on 2027-01-01: the live-state foundation and OBS session (stage 0), dials with modes
(stage 1), now playing with album art, chosen program, progress, wrap/scroll and styles
(stage 2), and AI tool tiles with hooks, limits and
mascots (stage 6, [AI tools](AI-TOOLS.md)). Still open in stage 1: strip widgets across
several zones and pages of widgets, and the Spotify and Discord dial functions which wait for
stages 4 and 5. Still open in stage 6: a waiting sound. Done since: moving
mascots.

A stage is done when its acceptance points are checked for real (on the running program, the
real device or the real application), or listed in STATUS.md as not yet checked and why.

## 0. Foundations the integrations need

- A live connection per integration, on its own thread: connects only while some key uses it,
  reconnects with back-off and pushes state to the deck loop. OBS now uses a persistent session.
- One way for an action to declare live state (on/off, value, picture), so keys, side screens,
  strip zones and the window treat every integration alike.
- A smooth redraw path for meters and speaking rings: send only changed screens, cap the rate
  (start at 10 a second per screen), measure CPU before and after
  ([Resource use](ARCHITECTURE.md#resource-use)).

Acceptance: with no integration key configured, memory and CPU stay as in the table; a server that
is off or hangs never delays another key.

## 1. Dials and the touch strip (AKP05E)

Hardware limits ([DEVICES.md](DEVICES.md)): four dials that turn and press (no release event, so
no hold and no press-and-turn), a strip of four zones with tap, and swipe over the whole strip.

- A dial is one unit with a shown mode: its zone says what turning does now, its value and a bar.
  Pressing runs the press action or steps through the dial's list of modes.
- Dial functions: system volume, one program's volume, the program in front, a mixer that picks a
  program; microphone gain; media seek and track skip; OBS source volume and scene choice; Spotify
  volume and seek; Discord input, output and per-person volume; timer minutes; zoom; scroll;
  undo and redo; brightness of the deck and of monitors (DDC/CI, may not work on every monitor);
  any pair of shortcuts for left and right, with a step size and acceleration.
- Strip: one widget across two to four zones (now playing with a progress bar, a level meter,
  statistics), swipe pages of widgets independently of the key pages.

Acceptance: each function works on the device; turning fast loses no steps and does not lag.

## 2. Now playing

Windows' media sessions already give the source program, title, artist, album art, position,
length and play state, with no account.

- Show: which program (name and icon), album art, position and time left (moving between
  updates), a progress bar or ring, playing or paused, long titles scrolling or wrapped.
- Styles and fields the user can choose; a strip-wide layout.
- Choose which program to follow when several play; press and dial actions (pause, next, seek).

Acceptance: correct with Spotify and with a video in a browser; a program that publishes no
timeline shows no invented one.

## 3. OBS Studio

[OBS Bridge](OBS.md) and optional obs-websocket 5 now share live keys and dials.
Check the installed module, physical controls and actual replay files as listed in
[STATUS.md](STATUS.md). Scene thumbnails, CPU and dropped-frame tiles remain open.

## 4. Spotify

- Without an account: everything in stage 2.
- Optional Web API (like, playlist start, shuffle, repeat, device, volume). Since 2026 an app in
  development mode needs its owner to have Premium and serves at most 5 users, so each user
  registers their own client ID and signs in with PKCE. Check the current documentation first.

## 5. Discord

Local RPC over the Discord client's pipe. Discord grants its voice scopes only to approved
partners; an unapproved application works for people on its tester list (up to 50), and whether its
owner counts by default is not documented. **Verify with a small spike before building.** If it
works, every user registers their own application; tokens go in the credential store.

- Mute and deafen with their real state, set from the deck and followed when changed in Discord.
- A speaking ring like Discord's own while the user talks (`SPEAKING_START` and `SPEAKING_STOP`).
- Optional: who is in the voice channel, with avatars and speaking rings, on keys or the strip;
  per-person volume on a dial.
- Fallback without RPC: mute and deafen through Discord's own global shortcuts, with no state.

Never use a user token, a modified client or anything else Discord's terms forbid.

## 6. AI tools

A tile per tool: working, waiting for the user (the key calls for attention), finished, and usage
limits where the tool reports them. A small `deckflux` command or a local endpoint receives events
from the tools' hooks; it must be bound to this computer, authenticated and opt-in.

| Tool | Official interface to check | Expect |
|------|-----------------------------|--------|
| Claude Code (terminal and desktop Code tab) | hooks (`UserPromptSubmit`, `PermissionRequest`, `Notification`, `Stop`); `rate_limits` in the status line input | state; limits only where the status line runs |
| Codex | `notify`, hooks, `codex app-server` (`account/rateLimits/read`, experimental) | state and limits |
| Antigravity | hooks, status line, its CLI's `/usage` | state; limits through the CLI |
| Claude and ChatGPT chat apps | none found for state or limits | launch key and a custom tile only, unless an official interface appears |

No reading of session cookies or tokens, no private endpoints, no scraping of windows. Installing
a hook changes another tool's settings, so the user does it with one button and can undo it.

For mascots draw our own character, and let users load their own picture. Do not ship Anthropic's
or anyone else's artwork.

## 7. Customization everywhere

- Tile styles exist for clock, date, timer, weather and statistics. Add more faces and themes, and
  let every live tile (now playing, status, value, command, integrations) choose them.
- Per tile: fonts, text size and position, colours per state, background picture or gradient,
  which fields show, units, thresholds with their own colour and icon.
- Themes for a whole profile, and sharing a style between keys.
- Our own graphic assets (Blender is welcome as a tool; ship only what we made).

## Icons, third-party plugins and games (later)

- Ready-made icon sets, starting with sim racing and driving games (Euro Truck Simulator 2,
  Assetto Corsa, Forza); only our own drawings.
- Game integrations: telemetry and controls for Forza, Euro Truck Simulator 2 and Assetto Corsa,
  through interfaces the games publish.
- Running plugins made for Elgato, Mirabox and AJAZZ software, unofficially: the user adds the
  files, DeckFlux ships none. Needs research into each format and its licence terms.

## Rarity tiers (idea)

Mascots, and later icon sets, marked with a tier such as common, rare, epic and legendary, shown
in the picker and perhaps on the tile. How a tier is earned or given is not decided.

## Later

Twitch and Philips Hue, macOS support ([MACOS.md](MACOS.md)), a release when the owner asks.
