# DeckFlux: free software for affordable macro decks

**An open-source alternative to Stream Deck software, made for the cheaper decks** such as the
AJAZZ AKP05E or a 15-key deck on Mirabox 293S hardware (FHOU). You choose what each key, knob
and screen does, and it runs from the tray. No account, no subscription, no telemetry, and it
works offline.

Got a budget deck and unhappy with its bundled program?
[Download DeckFlux](https://github.com/9Erza/DeckFlux/releases) (Windows) and check the
[tested devices](#devices-and-what-has-been-tested). *Po polsku: darmowy program do tańszych
stream decków (np. AJAZZ i klonów Mirabox), z interfejsem po polsku.*

> [!IMPORTANT]
> **Alpha.** DeckFlux is young and changes quickly. It runs on Windows, and only a few things have
> been checked by hand on real hardware (see [what has been tested](#devices-and-what-has-been-tested)).

![The DeckFlux editor showing an AJAZZ AKP05E with keys, a touch strip and four knobs](docs/images/editor-keys-and-knobs.png)

## What it does

- **Keys, knobs, the touch strip and swipes**, with a second action for holding a key and a third
  for pressing it twice. A knob can be a dial with modes (volume, mixer, microphone gain, media
  seek, OBS input volume and scenes, timer, zoom, shortcuts and more), its strip zone showing the
  mode, value and bar.
- **Actions**: shortcuts, typing text, media keys, programs and websites, mouse and system
  commands, sequences, A/B toggles and webhooks.
- **Sound**: mute the microphone, switch speakers or microphones, change the volume of one program
  or of the program in front, play sound files.
- **Live tiles**: processor, memory, disk, network and graphics card readings as a number, graph,
  ring or bar with warning colours; clock (also for other time zones), timer and Pomodoro, counter, weather, the track playing
  now (album art, title, artist, time and progress, from a chosen player, wrapping or scrolling long
  titles), website status, a value from a web API and the output of your own command.
- **Integrations**: OBS Studio (live state, microphone mute, level meter and speaking ring, replay
  buffer and scenes), Discord Desktop ([local RPC](docs/DISCORD.md): mute, deafen, speaking ring,
  voice status and optional channel members), Home Assistant, and tiles for Claude Code, Codex and
  Antigravity and OpenCode with mascots, their state and what is left of their limits
  ([AI tools](docs/AI-TOOLS.md)).
- **Organisation**: profiles that follow the program in front, folders, pages, ready-made pages and
  buttons, your own icons, icon sets and colours, undo and redo, export and import, daily backups.
- **Quiet**: decks go dark on a locked or idle computer and can be dimmed at night. Readings are
  taken only while a tile that shows them is on a deck. In the tray it used about 4 to 16 MB of
  private working set and under 1% of one core [on the computer it was measured on](docs/ARCHITECTURE.md#resource-use).
- **No hardware needed to try it**: an on-screen deck of 6, 15 or 32 keys.
- **English and Polish** ([adding a language](docs/TRANSLATING.md) needs no code).

## AI tool tiles

Keys that show whether Claude Code, Codex, Antigravity or OpenCode is working, waiting for you or done, and
how much of your limits is left or used, with 22 animated mascots, or your own GIF, to choose from. A guide in the
settings takes you through connecting your own accounts ([details](docs/AI-TOOLS.md)). In the
current source; not in a published release yet.

![DeckFlux's own mascots](docs/images/mascots.png)

![Choosing a mascot in the editor](docs/images/ai-tile-editor.png)

## Devices and what has been tested

| Device | State |
|--------|-------|
| AJAZZ AKP05E | Screens and input checked on Windows 11. |
| FHOU 15-key deck (Mirabox 293S hardware) | Key images and the screen beside the keys checked. Key presses are not yet confirmed by hand. |

Other devices, including Elgato's, are not supported yet. A product name does not guarantee
compatibility, because revisions can differ; [docs/DEVICES.md](docs/DEVICES.md) has the USB ids.

Several of the newest features have only automated tests behind them;
[docs/STATUS.md](docs/STATUS.md) lists what still needs a check by hand. macOS builds in CI but has
never been run, so no macOS installer is published. Linux is not supported.

## How to use it

The [user guide](docs/GUIDE.md) covers the first start, knobs and screens, Discord, OBS and AI
tools.

## Install

1. Download `DeckFlux_…_x64-setup.exe` from the
   [releases page](https://github.com/9Erza/DeckFlux/releases) (Windows 10 or 11, 64-bit).
2. The installer is **not code-signed**, so Windows SmartScreen will warn about it. Choose
   *More info* → *Run anyway* if you trust this repository. To check the file first, compare
   `Get-FileHash .\DeckFlux_…-setup.exe` with `SHA256SUMS.txt` from the same release.
3. Quit the deck maker's program: only one application can drive a deck.

DeckFlux keeps its settings in `%APPDATA%\io.github.9erza.deckflux`, its log in
`%LOCALAPPDATA%\io.github.9erza.deckflux\logs`, and the OBS password and Home Assistant token in
Windows Credential Manager.

## OBS Studio

In builds that include [DeckFlux OBS Bridge](docs/OBS.md), close OBS, choose Automatic
or OBS Bridge only under Settings → Integrations and install Bridge. Reopen OBS.
The plugin targets OBS 33.1 on Windows x64. No WebSocket setup is needed with Bridge.
Existing WebSocket configurations keep their transport.

## What goes over the network

Nothing, until you set something up that needs it:

- **Check for updates** asks github.com, only when you press it.
- **Discord** contacts `discord.com` only for OAuth2 PKCE token exchange, refresh and revoke;
  `cdn.discordapp.com` is contacted for member avatars while a tile or knob about people is on
  show (kept in RAM only; Settings can switch the list and the avatars off).
  All voice control uses local IPC.
- Setting the address of a key that **opens a web page** asks that site for its icon (only that
  site's origin is contacted, including redirects).
- A **weather** tile sends the town name to [Open-Meteo](https://open-meteo.com).
- **Website status**, **web value**, **webhook** and **Home Assistant** actions contact the
  addresses you enter.
- AI tool events, when you turn them on, arrive on a loopback-only address (`127.0.0.1`) with a
  private token made for this computer; nothing leaves it. A visible AI tool tile also runs that
  tool's own program every 5 minutes to ask for your limits, which contacts its maker as usual.

## Imported profiles and plugins

A profile can start programs and send requests. DeckFlux lists what an imported file would be able
to do before adding it; import only files you trust. [Plugins](docs/PLUGINS.md) are experimental
programs that run with your rights.

## Build from source

You need Rust (stable), Node.js and, on Windows, the WebView2 runtime.

```sh
cd app
npm install
npm run tauri dev      # run
npm run tauri build    # installer
```

The core is written in Rust, the window with Tauri 2 and Svelte 5.
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) describes the parts and the decisions behind them.

## Contributing

Bug reports, protocol notes and information about devices are welcome; see
[CONTRIBUTING.md](CONTRIBUTING.md) and, for vulnerabilities, [SECURITY.md](SECURITY.md). AI coding
agents must follow [AGENTS.md](AGENTS.md).

## Support

DeckFlux is a personal, non-commercial project. If it is useful to you, you can
[buy the author a coffee](https://buymeacoffee.com/9erza).

## License

GNU General Public License, version 3 or (at your option) any later version. See
[LICENSE](LICENSE). SPDX: `GPL-3.0-or-later`.

DeckFlux is an independent project, **not affiliated with, endorsed by or sponsored by** Elgato,
Corsair, AJAZZ, Mirabox, FHOU or any other manufacturer. Product names and trademarks belong to
their owners.
