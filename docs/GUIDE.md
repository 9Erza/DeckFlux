# User guide

DeckFlux runs on Windows. Polish and English are built in; the language is picked in Settings.

## First start

1. Quit the program that came with your deck. Only one program can drive it.
2. Start DeckFlux and tick what you want: music, everyday work, calls, OBS, AI tools, Discord.
   The first key (top left) links to the author's support page; change or delete it like any other.
3. The chosen sets fill free keys. Knobs, the touch strip (AJAZZ AKP05E) and the side screens
   (15-key Mirabox 293S decks) get a clock, readings and what is playing.

"Run the tour" in Settings opens this again. It only adds to free places.

## Keys, knobs and screens

- Click a key to choose its action and look, or drag an action from the list onto it.
- "Press", "Hold" and "Press twice" are separate tabs. A 15-key Mirabox 293S deck cannot be held,
  so use "Press twice" there.
- A knob has left, press and right. The "Dial" action gives it several modes, shown on the strip
  above it.
- The screens beside the keys of a 15-key deck only show things; they cannot be pressed.
- Swiping the strip turns pages. A "Now playing" tile can take the swipe to change tracks instead;
  then put page turning on a key or a knob.

## Pages, folders and profiles

Before importing, review the effects and the list of skipped actions. DeckFlux skips an entire
press, hold or double press if any step is invalid or unsupported. Other slots remain available.
Only import files you trust. On Windows choose local sound files. UNC and device paths are
rejected for sounds and timers. Deleting a folder leaves a toggle branch pointing to it empty,
so its other branch still works.

"Add a page" makes another screenful; drag page tabs to reorder them. A folder opens from a key.
Profiles can follow the program in front. Settings are backed up daily and can be exported.

## Volume

"Volume of a program" lists programs that play sound. "What is playing now" follows your player.
A knob shows the volume on the screen above it; choose always, only while changing, or never.

## Discord

Settings → Integrations → Discord walks you through creating your own free Discord application.
Then add "Discord" keys: microphone, headphones, status and "Who's talking". Pressing the
microphone key while deafened brings both back, as in Discord.

## OBS Studio

When OBS is installed, the window offers to add the DeckFlux bridge: close OBS, press **Install
Bridge**, start OBS. Choose a scene or input in each OBS key. For replays also turn on the Replay
Buffer in OBS (Settings → Output), then add "Replay buffer" and "Save replay". Details:
[OBS.md](OBS.md).

## AI tools

Settings → AI tools explains what to add for Claude Code, Codex, Antigravity and OpenCode, and
undoes it again. See [AI-TOOLS.md](AI-TOOLS.md).

## If something does not work

- "No deck": quit the maker's program, then unplug the deck and plug it back.
- A tile shows "-": that reading is not available on this computer. Processor temperature needs
  LibreHardwareMonitor's web server.
- The log is `deckflux.log` under `%LOCALAPPDATA%\io.github.9erza.deckflux\logs`.
- Report problems at <https://github.com/9Erza/DeckFlux/issues>.
