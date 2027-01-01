# AI tool tiles

A tile (action "AI tool") for Claude Code, Codex, Antigravity or OpenCode: an animated mascot that shows
whether the tool works, waits for you or has finished, and bars for the 5-hour and weekly limits,
counting what is left or what is used. The view "limits, reset times and tokens" has no mascot and
adds the time until each window starts over.

22 mascots (a square pixel buddy for Claude Code and a code cloud for Codex by default, cats, dogs,
capybara, panda, frog, blobs, robots and more), your own, or none. They breathe, look around, type, pause and hop, calmly, at up
to about 30 frames a second on the deck, and a picture is only sent when it changes. On an AJAZZ
AKP05E with three moving mascots and a Now playing tile the whole program took 2.1 to 2.3% of one
core of a fast processor, about 1% of it without any movement. After a quiet spell (5 minutes
unless the tile says otherwise) a mascot falls asleep and costs next to nothing. The movement can be turned
off. Before a tool's first event the key names the tool instead of a state.

Your own mascot: put a folder into `mascots` next to DeckFlux's settings (the editor opens it), with
`idle.gif` or `idle.png`, and optionally `working`, `waiting`, `done` and `nodata`. All are DeckFlux's own models,
built and rendered by `scripts/mascots.py` with Blender (`scripts/shrink_png.py` shrinks them);
none copies a maker's character.

## Where the data comes from

| | State (hooks) | Limits left | Tokens |
|---|---|---|---|
| Claude Code | working, waiting, done | `claude -p /usage`, or the status line | last 24 h, from `~/.claude/projects` (cache reads left out) |
| Codex | working, waiting, done | `codex app-server`, `account/rateLimits/read` | today, `account/usage/read` |
| Antigravity | working, done | `agy usage --json`, Gemini or Claude/GPT models | not available |
| Claude and ChatGPT chat apps | none | none | none |

Programs are asked only while such a tile is visible, at most every 5 minutes, without a window.
No sign-in file or token is read. The chat apps publish nothing to read.

## Setting up

Settings → AI tools walks through these steps for each tool and shows which are done.

1. Settings → AI tools: turn the endpoint on and add the hooks of the tools you use. Only
   DeckFlux's entries are added to or removed from each tool's file: `~/.claude/settings.json`,
   `~/.codex/hooks.json`, `~/.gemini/config/hooks.json`.
2. Codex skips new hooks until you accept them: run `/hooks` in Codex.
3. The command line programs must be installed and signed in (`claude auth login`, `codex login`,
   `agy login`). The Claude desktop app's sign-in is separate from the command line's.

## Limits of this

- The text of `claude -p /usage` is not a documented interface; if it changes, the tile says there
  is no limit data rather than guessing.
- Sessions of one tool share one state: the last event wins. "Working" with no event for an hour
  becomes "Ready".
- Nothing plays a sound.

## Verified

On Windows 11 on 2027-01-01: the Claude Code, Codex and Antigravity limits and the Claude Code and
Codex tokens were read with the installed programs; the hook command ran from `cmd` and Git Bash.
Not checked: hooks firing inside the real tools, and the tiles on a physical deck. Claude Code
limits carry no reset time.

## OpenCode

Written for OpenCode 2. The guide writes `deckflux.js` into `~/.config/opencode/plugins/`; it holds
this computer's loopback token and sends only whether OpenCode works, waits for you or is done. The
tokens of today (input, output, reasoning; no cache reads) come from `opencode stats`. OpenCode has
no usage limits of its own, and those of its providers are not read.
