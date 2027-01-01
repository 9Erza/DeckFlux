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

## Live integrations and dials, 2027-01-01

Checked by tests and on this computer, not yet by hand on the decks:

- [OBS Bridge](OBS.md), Windows x64. Production DLL opened by libobs 33.1.0, separate
  test module initialized with a fake frontend. Synthetic audio tested mute, volume,
  peaks, meter removal and reconnection. Replay signals were simulated. WebSocket was
  tested against a stand-in. The installer logic was tested in temporary storage.
  The settings dialog was checked headlessly in English and Polish at 900×600 and
  1180×760 with mocked Tauri commands.
- Still unverified in OBS Studio itself. With OBS closed install Bridge, reopen OBS with
  WebSocket disabled, verify detection, external mute/scene/visibility changes, audio
  levels, speaking ring, recording/pause and elapsed time, studio transition and virtual
  camera. Check replay toggle and save against a playable file. Restart each application
  independently, then check removal and WebSocket fallback. On AKP05E verify the two
  OBS dial modes, fast turns, strip responsiveness and meter removal on page switch.
  No live stream was started. Check stream state passively during a normal session.
- Dial functions checked on this computer with a momentary change that was put back: system volume
  (one step up or down and restored), monitor brightness on the primary monitor through DDC/CI
  (50% -> 55% -> 50%), and seeking paused Spotify (one step forward and back). The microphone gain
  and the other sound/OBS/media functions compile and share those paths but were not tried live.
- The dial strip display, acceleration and timer logic are covered by core tests and generated
  pictures; nobody has turned a physical knob on the AJAZZ yet. Turn slowly and fast, press to
  change modes, check the zone above each knob reads the mode, value and bar.
- OBS meter subscriptions follow visible meters, speaking rings and the active volume dial. The tray
  figures with live keys were measured after this change (see ARCHITECTURE.md).

Now playing, checked on 2027-01-01 against the owner's paused Spotify through Windows media
sessions: program name "Spotify" and its 128 px icon, title, artist, position and length (101963 of
216140 ms), 160 px album art, and seeking one dial step forward and back while paused (position
restored). The new formats (album art, text, ring with time, artist and time line, program icon)
were generated as PNG samples at 120x120 and 176x112 and looked at; tests cover the drawn title,
progress and scrolling. Not yet checked by hand or live: play/pause and next/previous presses (the
owner's Spotify was paused and was not started), a browser video with a timeline or without one,
a session without a timeline, two programs playing with a chosen source, the four-tick scrolling
on a physical deck, and the editor screen for the new style options.

AI tool tiles (2027-01-01): see [AI-TOOLS.md](AI-TOOLS.md) for sources and what was verified. Hand
checks owed: add the hooks in Settings -> AI tools and watch the tile while each tool works and
waits; the tiles on the deck.

Spotify Web API (optional) needs each user's own client ID.

## Discord (local RPC), 2027-01-01

- Live IPC/PKCE spike passed on Windows 11 with a user-created Public Client app (no Client Secret,
  no App Testers entry, no `redirect_uri` needed on exchange): `AUTHORIZE`, exchange, refresh with
  rotation, `GET_VOICE_SETTINGS`, channel subscriptions, momentary mute + restore, and confirmed
  `4010` error on self `SET_USER_VOICE_SETTINGS`. See [DISCORD.md](DISCORD.md).
- Core RPC client, `Live` worker, Credential Manager token storage, Settings setup wizard
  (PL & EN), `discord` action (`mute`, `deafen`, `status`, `member`), and dial modes
  (`discord_mic`, `discord_output`, `discord_member_volume`) are implemented.
- Still to check by hand:
  1. `SPEAKING_START` / `SPEAKING_STOP` for own voice (no speech happened during the 12 s spike
     window) and the speaking ring on a physical key.
  2. Two-way mute/deafen sync and channel member tiles/dials with another speaker in a call
     (separate `mute`/`volume` frames, 3 s target lock, 50 ms coalescing).
  3. Reconnect after restarting Discord Desktop, and Disconnect/revoke flow from the wizard.
  4. Push-to-talk on AKP05E keys is not implemented yet.

## Known limits

- Long text is pasted through the clipboard, which comes back as plain text.
- The FHOU deck cannot be held.
- One deck of each model at a time.
- Sound, program following, locking and idle detection are Windows only (see [MACOS.md](MACOS.md)).
- Dial functions for Spotify volume and Discord (input/output volumes) are not built yet. Seek and
  Track dials choose their own media source (or follow the player Windows shows); the new source
  selectors were checked in the browser at 900×600 in Polish and English with mocked commands, not
  yet on a real deck with two players.
- Monitor brightness uses the primary monitor only and works only where DDC/CI does.
- CPU with an actual OBS meter on a physical deck still needs a tray measurement.
  In a separate headless run, a synthetic libobs host and debug Rust client used
  0.1% / 0.0% of one core disconnected, 0.4% / 0.0% connected without meters and
  0.8% / 0.3% with one meter (12 seconds sampled per state, rounded to 0.1%).
  Private working sets were 2.43–2.46 and 1.16–1.25 MiB respectively. Median request
  round trip was 5.025 ms, p95 7.529 ms over 100 reads. Excludes OBS GUI, real outputs,
  DeckFlux rendering and USB. The host generates audio even when disconnected.
- Dials are displayed on the strip zones of the deck that has four knobs; the strip-wide widgets
  (now playing bar, VU meter, status) are not built yet.
- Now playing follows any session Windows publishes; choosing a followed session by its source id
  is supported in the action and editor, and seeking/skipping dials can choose their own source.
- A swipe on the AKP05E strip can change the track of a Now playing tile on the strip when its
  opt-in setting is on: a swipe to the right is next, to the left previous, routed to that tile's source. An action
  assigned to the swipe wins, then the leftmost visible enabled tile (a tile covered by a dial does
  not count), then pages. Unit tests cover the priority; the setting was checked in the browser at
  900×600 in Polish and English with mocked commands. Not yet checked live on the deck with Spotify;
  the gesture codes were confirmed on the AKP05E with the probe (0x39 is left, 0x38 is right).
- Media player artwork and program icons are shown only where the player publishes them or the
  program has a window with an icon.
- AI tool tiles have no sound and one state per tool; see [AI-TOOLS.md](AI-TOOLS.md).

Added on 2027-01-01 and not yet tried by hand:

- The first start with the new starting sets on a clean computer, on both decks.
- Discord: the muted and deafened pictures on the deck, and the talking person's avatar on the
  "Who's talking" tile.
- A knob set to a chosen program or to what is playing; Discord and OBS on the FHOU side screen.
- Opening the window from the tray icon.

## Asked for and not built yet

Checked against the owner's requests on 2027-01-01:

- Strip-wide widgets on the AKP05E (now playing bar, VU meter, status).
- Push-to-talk for Discord on the AKP05E keys.
- Plugins made for Elgato, Mirabox or AJAZZ software, icon sets and game integrations (see
  [ROADMAP.md](ROADMAP.md)).

## Also check

- Check that an OBS password or Home Assistant token entered before moves to
  Credential Manager (entries named `DeckFlux`), and that OBS and Home Assistant still work.

## Also open

- The editor is checked in a browser with a stand-in deck, not by clicking the program's own window.
- Resource use on 2027-01-01 after the stabilization follow-up: tray static 3.6 MB private working
  set / 0.2% of one core / 251 handles; tray live tiles 15.6 MB / 0.7% / 480 handles; on-screen deck
  with live tiles (32-key window) 110 MB / 1.6% / 4271 handles (see
  [ARCHITECTURE.md](ARCHITECTURE.md#resource-use)). The editor window was not opened again because
  it takes focus; the window-opened-closed and editor rows remain from the earlier measurement.
- Measure resource use on a slower computer (see [ARCHITECTURE.md](ARCHITECTURE.md#resource-use)).
- Decided in the 2027-01-01 stabilization follow-up:
  - Discord member list and avatars stay on when a member tile/dial is visible (matching
    `DiscordSettings::default()`, the wizard and the changelog); Settings can switch them off.
  - Favicons and their redirects stay on the page's own origin; cross-host icon links are ignored.
  - When the credential store refuses a secret, it stays in `config.json` and Settings shows a
    warning; on Unix `config.json` is written with mode `0600`.
  - A background thread checks every 400 ms for deck changes idle for at least 400 ms, even
    after unplug. Disk failures retry after about 11 seconds and on exit. Writes still hold the
    shared lock and can delay shutdown. Daily copies omit OBS, Home Assistant and AI credentials.
  - Both USB readers discard queued input on open. The runtime also bounds asynchronous reads
    to five seconds. Check unplug during a turn and reconnect on both models.
  - macOS `Zoom`/`History` dial shortcuts use Command (undo `Command+Z`, redo `Command+Shift+Z`).
  - Discord input and output turns use the last sent target for up to 800 ms while waiting
    for an echo. External changes in that interval may be superseded. OBS WebSocket refreshes
    scene items after add/remove/reorder and rename events. Verify both on live clients.
  - Discord reload/disconnect requests that do not confirm now reset the worker so an old session
    cannot keep publishing or survive Disconnect.
  - Imported payloads with odd shapes are skipped instead of crashing the import, and errors are
    shown inside the welcome/tour dialogs too.
- Open decisions from the stabilization review (2027-01-01):
  - Night brightness vs manual brightness changes on a deck (`#27`): decide whether turning
    brightness while night dimming is active should adjust night brightness, temporarily override it,
    or keep changing daytime brightness with a UI hint.
  - Blank/duplicated page opener keys (`#10`): decide whether `New page` / `Duplicate page` should
    also add an opener key on the home page like ready-made pages do.
  - Sequence/Wait and nested `toggle`/`counter` semantics (`#26`): decide whether `Wait` steps add
    on top of `delay_ms` and whether imported nested toggles/counters need engine support.
  - OpenCode `form.*` event payload schema (`#38`) still needs verification against a real target.
  - Hardware & runtime checks still owed after stabilization fixes: OBS Bridge/WebSocket behavior
    under delays and scene-item changes, real Discord reconnect/disconnect and rapid member-volume
    turns, and physical AKP05E / FHOU checks.
