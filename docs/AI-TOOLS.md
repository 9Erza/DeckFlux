# AI tool tiles

A tile (action "AI tool") for Claude Code, Codex or Antigravity: a mascot that shows whether the
tool works, waits for you or has finished, and bars with what is **left** of the 5-hour and weekly
limits. The view "limits, reset times and tokens" has no mascot and adds the time until each window
starts over. The mascot can be the tool's own, another one, none, or your own image on the key.
The fox, robot and jellyfish are DeckFlux's own drawings (`scripts/mascots.mjs`), not the makers'
characters.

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
- A mascot does not move, and nothing plays a sound.

## Verified

On Windows 11 on 2027-01-01: the Claude Code, Codex and Antigravity limits and the Claude Code and
Codex tokens were read with the installed programs; the hook command ran from `cmd` and Git Bash.
Not checked: hooks firing inside the real tools, and the tiles on a physical deck. Claude Code
limits carry no reset time.
