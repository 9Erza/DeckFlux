# Status and next steps

Last updated 2027-01-01. The current release is `v0.2.0-alpha.2`, Windows only. `main` is ahead
of it (see the [changelog](../CHANGELOG.md), "Unreleased"). What to build next is in
[ROADMAP.md](ROADMAP.md).

To release: set the version in `Cargo.toml`, `tauri.conf.json` and `app/package.json`, write
`docs/releases/v<version>.md`, then either push the tag `v<version>` or run the release workflow by
hand with that tag. Check and publish the draft it makes.

## Check by hand

Seen working by the owner: both decks draw their screens, and the clock on the FHOU side screen
shows the right time. Nothing below has been confirmed by hand yet.

FHOU deck:

1. Pressing a key runs what that key shows.
2. The three fields beside the keys are upright and uncut, top to bottom.
3. Unplugging and plugging it back draws it again.

AKP05E and the computer:

1. Pressing a key twice runs its second action.
2. Swiping the strip turns pages, and the volume bar follows its knob.
3. Both decks go dark on a locked computer (Win+L) and after the idle time from settings, and
   the first touch after idle only wakes the deck.
4. Sounds, OBS Studio, Home Assistant and the example plugin do what they say.
5. Pressing keys, turning knobs and touching the strip light up in the window.
6. Statistic tiles (CPU, RAM, drive, GPU, GPU temperature, network speed) match Task Manager
   roughly, and their captions are readable on both decks.
7. The reworked editor looks and feels right.

Added 2026-12-31 in the cloud. On 2027-01-01 the readings behind them answered on the owner's
Windows 11 computer (weather, website status, JSON value, command output, now playing, memory,
drive, uptime, graphics card), but nobody has looked at the tiles on a deck. On its AMD card the
driver reports no power, and CPU temperature shows "-" without LibreHardwareMonitor. The first
graphics usage reading takes about 0.4 s.

Still to check:

1. The new statistics (graphics memory, power, fan, uptime, battery on a laptop) match Task
   Manager; the ready-made "Computer monitor" page reads well on both decks, as graph, ring and bar.
2. CPU temperature with LibreHardwareMonitor's web server on, and "-" without it.
3. "Now playing" shows the track of Spotify or a browser, and a press pauses it.
4. Weather, website status, value from JSON and command output tiles.
5. A green dot on a Program key while the program is open.
6. Night brightness, redo, the settings dialog, a Pomodoro timer (countdown with a break).
7. The Sleep system command (a PC with hibernation on may hibernate instead).

New on 2027-01-01, to check:

1. Choosing a program for a key (Browse) puts its icon on the key.
2. Seen by the owner: both decks turn off on quit and on Win+L, and come back after unlocking.
   Still to check: the idle time, and that the first press then only wakes the deck.
3. A profile set to follow a program on one deck leaves the other alone.
4. "Icon sets folder" in the icon picker opens the folder; pictures put there show up after Refresh.
5. Dragging an action from the list onto a key or a knob assigns it (tried only with a simulated
   drag).
6. Picking an installed program for a Program key starts it.
7. "Restore profiles from a backup" in settings opens the backups and adds the chosen profiles.

After alpha.2, to check:

- The tile styles on real keys (seen only as generated pictures), and the folded action list.
- A date tile as a calendar page; weather with a chosen place; timer seconds; a page picked in the
  window showing on the deck; GPU power in watts on the AMD card.

1. A key that opens a missing program gets a red frame for a few seconds.
2. The on-screen deck: a mouse click runs the key, and a shortcut or text lands in the program
   that was in front. It can be dragged, and opens again where it was left. Its sizes are in
   settings. Keys, folders and sizes were tried only through its own commands.
3. A clock with another time zone, and moving and duplicating pages, on a real deck.
4. Quitting and reconnecting after a deck was unplugged mid-use. A deck that stops answering has
   never happened; only the time limit behind it is tested.
5. A countdown with a sound file plays it when the time is up, also from another page.

## Known limits

- Long text is pasted through the clipboard, which comes back as plain text.
- The FHOU deck cannot be held.
- One deck of each model at a time.
- Sound, program following, locking and idle detection are Windows only (see [MACOS.md](MACOS.md)).

## Also check

- Check that an OBS password or Home Assistant token entered before moves to
  Credential Manager (entries named `DeckFlux`), and that OBS and Home Assistant still work.

## Also open

- The editor is checked in a browser with a stand-in deck, not by clicking the program's own window.
- The resource figures were taken before the tile styles; measure again.
- Measure resource use on a slower computer (see [ARCHITECTURE.md](ARCHITECTURE.md#resource-use)).
