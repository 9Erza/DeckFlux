# Changelog

## Unreleased

- A short window now shrinks the deck in the editor instead of cutting off the knobs.

## 0.2.0

The first release that is not a pre-release.

- New and duplicated pages get an opening key on the first page, if a key is free.
- During the night hours a brightness knob or key changes the night level, and the knob says so.
- A password or token the system refuses to store is no longer written to `config.json` unless
  Settings allows it. A file that already holds one keeps it until that option is turned off.
- A sequence shows how long its pauses and waits take.

- A Discord status tile alone no longer requests member details or avatars.

- Keep toggles valid after deleting a folder, isolate program volume assignments and reject
  Windows UNC and device paths before reading sound files.

- Keep rapid Discord volume turns across delayed replies and refresh OBS WebSocket scene
  items after creation, removal, reordering and input renames.

- Retry failed deck saves, save after unplug, omit integration credentials from daily backups
  and discard stale USB input when reconnecting.

- Profile import lists invalid and unsupported actions before confirmation and skips them as units.

- Stabilized configuration and integration handling: protected every save path against unreadable
  or newer configuration files, added daily backups and secret rollback on failed saves, isolated
  on-screen deck settings with delta updates and multi-touch support, expanded profile import
  warnings and validation (including timer sounds and dial press actions), fixed editor modals,
  folder references, locales and countdown reset behaviour, tightened Discord privacy/lifecycle/IPC
  peer verification, moved DDC/CI monitor brightness reads off the device thread, bounded slow
  action threads, unified media session selection and hardened AI hooks and OBS polling.
- Follow-up stabilization: deck changes such as brightness are written once input settles; unchanged
  secrets are not rewritten and a refused credential store leaves a warning in Settings (`config.json`
  is private on Unix); Discord reconnect/disconnect resets a stuck worker; favicon fetches stay on the
  page origin; macOS History/Zoom dials use Command; imports with odd shapes are skipped safely and
  errors show inside welcome/tour dialogs.
- Starting sets also fill the knobs, the touch strip and the side screens, and no longer add
  OBS keys that do nothing. A [user guide](docs/GUIDE.md) was added.
- "Save replay" has its own icon, a tape running back on itself, with its name under it.
- OBS scenes and inputs are picked from a list, and a button with none chosen says so.
- When OBS is on the computer, the window offers to add the OBS Bridge in one click.
- Album art sits in a rounded card. A program's volume moves by 1% a notch (2, 5 or 10 to choose),
  and changing the program on a knob changes left, right and press together.
- "Who's talking" shows avatars (now on unless switched off), centred on black, with an icon beside
  anyone muted or deafened. A Discord microphone key shows struck-through headphones while you are
  deafened, and pressing it brings microphone and sound back, as in Discord.
- The speaking ring follows your voice without the delay that moving mascots caused.
- A key that opens a web page takes that site's icon when the address is set, unless it has a
  picture of its own. Only the site itself is asked.
- The side screen of the FHOU deck can also show Discord and OBS, next to AI tools, Now playing and
  the other live tiles.
- The program for a volume knob or key is picked from a list of those playing sound, stays after it
  closes, and can be "whatever Now playing shows".
- The Discord channel member tile is now "Who's talking": the speaker's avatar and name in a green
  ring, and while nobody talks, the people in the channel. Pressing it does nothing; a knob still
  sets a member's volume.
- Discord microphone and headset keys are drawn as Discord's own: blurple while on, red and struck
  through while off, inside a thick green ring while you talk. The speaking mark elsewhere is larger.
  A key given a picture of its own keeps it.
- Opening the window from the tray no longer flashes white: it appears once its first page is drawn.
- The volume bar choice is also offered at the strip zone the bar shows on, and the bar follows the
  knob without a delay. A message such as "set up Discord" no longer draws over a key's icon.
- Installed plugins' actions are listed on their own under "Your plugins".
- The support key now starts at the top left, also on new profiles; remove it like any other.
- A first-start tour: choose keys (now also AI tools and Discord), connect them with help, and
  read four hints. It can be run again from the settings.
- New ready-made pages: AI tools, Discord and Streaming.
- Moving mascots cost far less processor time: translations and pictures are no longer read again
  for every frame, and unchanged frames are not sent.
- A mascot falls asleep after a quiet spell; choose how long at the tile, or never.
- Actions are grouped by what they are for; Discord, smart home and plugins have groups of their own.
- Pages can be dragged into order; rename, move, copy and delete are in view.
- Choose when a knob's volume bar shows: always, only while it changes, or never.
- A swipe that changes tracks now goes the way the finger does (rightwards is the next one), and
  swiping between pages can be turned off.
- Mascots move smoothly; new ones for Claude Code and Codex; your own GIF or PNG mascots from a
  folder. Keys name the tool instead of "No data"; ChatGPT and the Claude app are part of Codex and
  Claude Code.
- OpenCode 2 on the AI tool tile: its state through a small plugin, and the tokens of today.
- 20 animated mascots made with Blender, picked from pictures; limits can show what is used; a
  step-by-step guide for connecting each AI tool.
- AI tool tiles for Claude Code, Codex and Antigravity: our own mascots for each state, bars with
  what is left of the 5-hour and weekly limits, reset times, token counts, and one-button hooks for
  all three. See [docs/AI-TOOLS.md](docs/AI-TOOLS.md).
- A swipe on the touch strip can change the track of a Now playing tile on the strip
  (opt-in, off by default). An action assigned to the swipe wins, then the leftmost visible
  enabled tile (not one covered by a dial), then page turning; left is next and right is previous,
  sent to the tile's chosen source. Seek and Track dials choose their own source like Now playing.
- AI tool tiles show "No data" before any event, return to working after tool use, and clear on
  session end. Claude Code settings are written atomically and a missing or damaged status-line
  backup stops removal. Claude Code hooks now cover SessionStart, PreToolUse, PostToolUse,
  PostToolUseFailure and SessionEnd.
- Optional DeckFlux OBS Bridge for OBS 33.1 on Windows x64. Install, update or remove
  from Settings. Local named pipes work without a WebSocket server or password.
  Automatic and WebSocket-only modes are also available. Replay saves wait for an OBS
  event on either transport. Hidden dial modes no longer keep meters active.

- OBS Studio is followed live while an OBS key is shown: one connection per session with events,
  so keys show mute, scene, recording, streaming, replay buffer and virtual camera states changed in
  OBS itself. A replay can be started, stopped and saved, with a confirmation on the key. A level
  meter and a speaking ring subscribe to high-rate level events only while they are shown.
- Keys can show live state from integrations (on/off, value, picture), in the editor and on every
  screen, and live screens redraw at most ten times a second, only when changed.
- Knobs can be a Dial: one unit with modes, whose strip zone shows the current mode, value and bar.
  Pressing runs an action or steps to the next mode. Modes include system, program and front
  program volume, a mixer that steps through programs playing sound, microphone gain, media seek
  and track skip, OBS input volume and scene choice, a countdown timer, zoom, scroll, undo/redo,
  deck and monitor brightness, and any pair of shortcuts. Faster turning accelerates.
- A media worker reads what Windows is playing (source, title, artist, position, length, state,
  album art and the program's icon) only while a dial or key needs it, and seeks without lagging.
- Now playing shows the chosen program, album art, title, artist, position or time left, a progress
  bar or ring, and playing or paused. Several programs playing can be chosen; long titles wrap or
  scroll; the look is chosen from four shapes and folded options (program, artist, time, scrolling).
  A program that publishes no timeline shows none.
- AI tool tiles (`agent`): a key shows whether Claude Code, Codex, Antigravity, Claude or ChatGPT is
  ready, working, waiting for you or done, and the usage limits a tool reports. A waiting key pulses
  amber; pressing brings the tool's own window forward. Tiles read state from an opt-in loopback
  endpoint protected by a private token; Claude Code hooks and its usage status line can be added
  and removed with one button in Settings → AI tools, changing only DeckFlux's own entries in
  Claude Code's settings.
- Live tiles have styles: five clocks (also analog and flip), three dates, three countdowns, a drawn
  weather sky and a needle gauge for statistics, each previewed before it is chosen, with a choice
  of lettering and accent colour.
- The editor is calmer: the list of actions is folded into sections, a chosen action shows what it
  does and its settings in its place, and the tools of a page sit behind one button.
- The date tile is a calendar page with weekends, holidays and occasions (Polish ones in Polish).
- A countdown can have seconds.
- A page or folder picked in the window is shown on the deck too. A ready-made page starts with a
  Back key and gets a key that opens it on the first page, if one is free.
- AMD graphics cards show their power draw, in watts.
- Fixed: a town written in its local language could be matched to another place. The weather
  tile's settings show which place is used and let you choose.
- A countdown can play a sound file when its time, or its rest, is up.
- Fixed: quitting could hang if a deck had stopped answering while the application state was held.
- A backup cut short no longer counts as the copy of that day.
- Tidier editor: the tools of the open page or folder have their own row, and the welcome screen
  is clearer.
- An on-screen deck: a small window of 6, 15 or 32 keys that stays on top, needs no hardware and does not
  take the keyboard from the program in use. It comes back after a restart if it was open. Open it from the tray, the editor or `deckflux --panel`.
- A clock can show the time of another time zone; give the key a label to name the place.
- Pages can be moved and duplicated.
- A key whose action fails gets a red frame for a moment.
- A deck that stops answering is dropped and opened again instead of staying frozen.

## 0.2.0-alpha.2

- Profiles can be brought back from the daily backups in settings.
- Fixed: the decks only dimmed, instead of going dark, on quit, on a locked computer and when idle.
- Fixed: the application froze when its window was open and a Program key was on a deck.
- A program can be picked from the list of installed ones.
- Actions and ready-made buttons can be dragged from the list onto a key or a knob.
- Your own icon sets: pictures in the `icons` folder, one folder per set.
- A program key takes the program's own icon.
- A profile can follow programs on one deck only.
- The decks go dark when DeckFlux quits; `deckflux --quit` quits the running one.

## 0.2.0-alpha.1

First version meant for other people.

- Keys, knobs, the touch strip and swipes of the AJAZZ AKP05E on Windows.
- A driver for Mirabox 293S style 15-key decks, such as FHOU, not yet tried by hand.
- Several decks at once, each with its own profile.
- Actions for the keyboard, programs, websites, sound, the system, OBS Studio and webhooks.
- A second and third action for holding a key or pressing it twice.
- A soundboard, Home Assistant and experimental plugins.
- Undo in the editor, and decks that go dark after a while.
- The narrow screen beside the FHOU keys, and names for your decks.
- A reworked look of the editor, which shows live values and what you press on the deck.
- Live tiles for how full the system drive is, and for graphics card load and temperature
  and network speed.
- Live tiles, pages, folders, profiles that follow the active program, export and import.
- English and Polish interface.

macOS builds compile in CI but have not been tried on a Mac. The installers are not signed.
