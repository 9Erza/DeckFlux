# Changelog

## Unreleased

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
