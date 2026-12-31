# Status and next steps

Last updated 2026-12-31. Version 0.2.0 is prepared and **not released**: publishing it needs the
owner's yes (push a `v0.2.0` tag, then check and publish the draft release).

## Check by hand

Nothing below has been tried by a person yet. Automated tests and the interface do not cover it.

FHOU deck:

1. Pressing a key runs what that key shows.
2. The narrow screen beside the keys shows its three fields upright and uncut, top to bottom.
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

## Known limits

- Long text is pasted through the clipboard, which comes back as plain text.
- The FHOU deck cannot be held, and keeps its last images after DeckFlux quits.
- One deck of each model at a time.
- Profiles that follow a program switch on every connected deck.
- Sound, program following, locking and idle detection are Windows only (see [MACOS.md](MACOS.md)).

## Before a public release

- The OBS password and the Home Assistant token are stored in `config.json` in plain text; move
  them to Windows Credential Manager and the macOS Keychain.
- The windowed build loses what is printed to stderr; write a log file.

## Ideas for next time

- More live tiles: video memory, fan and power; a 60-second graph or a ring as tile
  styles. CPU temperature needs a kernel driver, so it is left out.
- Let a profile that follows a program name the deck it applies to.
- Clear the FHOU screens on quit.
- Twitch actions (needs an application registered by the owner).
