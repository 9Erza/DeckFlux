# OBS Studio

DeckFlux OBS Bridge is an optional GPL-3.0-or-later C++ module for local OBS Studio
33.1 on Windows x64. It runs inside OBS. Only install it from a build you trust.
The Windows installer carries the module inside DeckFlux. Installing DeckFlux alone
does not change OBS.

## Connect or roll back

When OBS is on the computer and the bridge is missing or outdated, the DeckFlux window offers it
at the top: close OBS and press **Install Bridge**. The same steps by hand:

1. Close OBS yourself. In DeckFlux open Settings → Integrations → OBS Studio connection.
   Choose Automatic or OBS Bridge only, then Check Bridge and Install Bridge. Start OBS
   normally and check again. No server, port or password is required for the bridge.
2. Add an OBS mute key and a level key. Choose the exact input name, enable the speaking
   ring on mute, and check the input meter in OBS. A level key only displays the signal.
   On AKP05E choose OBS input volume and scene selection as dial modes. The strip shows
   volume and the meter in the first mode, the current scene in the second.
3. Enable Replay Buffer in OBS Output settings first. Add separate replay toggle and save
   keys. An amber ellipsis means waiting. A green check lasts two seconds after a save
   event. Failure, no confirmation within eight seconds and disconnection are distinct
   from success. Check the output file before trying again. OBS does not include a
   request ID in this event, so avoid simultaneous saves from other controls.
4. To update or remove, close OBS, check again, then choose Update Bridge or Remove Bridge
   and reopen OBS. Remove the module before uninstalling DeckFlux if you no longer want it.
   To roll back, remove it and install from the previous trusted build or select WebSocket only.

The standard target is
%ProgramData%\obs-studio\plugins\deckflux-obs\deckflux-obs.dll (all users).
DeckFlux needs write access and NTFS. It refuses to modify the module while obs64.exe
is detected, checks for reparse points, stages a replacement beside the DLL and
checks its SHA-256 receipt in an NTFS stream before a later update or removal.
This guards against accidental replacement, not a malicious local account.
It leaves directories and unrelated files alone. If the folder is protected, have
an administrator install the built DLL in the above location with an empty sibling
directory named data. A manual copy without the receipt must also be managed manually.
Portable OBS uses a different plugin root. Safe mode or a disabled plugin prevents loading.
An ordinary source build without a bundled module can still use an installed bridge.

Existing saved OBS servers keep WebSocket only. Automatic tries a valid native snapshot
first, then obs-websocket 5 on loopback and periodically checks for Bridge again.
WebSocket only uses Tools → WebSocket Server Settings in OBS and the matching DeckFlux
port and password. Switching modes retains those settings. macOS uses WebSocket.
No native macOS transport is implemented. A future Unix socket can use the same
exchange with length framing and local identity checks.

## Implementation and limits

- The Windows plugin accepts one local user-SID-restricted message pipe client, rejects
  remote clients and requests the first instance. Rust checks the pipe owner with anonymous
  impersonation level. Other programs running as this same user can control OBS. Never
  run untrusted profiles. Use one OBS instance per computer.
- DF1 messages are little endian. Requests have the three-byte version, opcode, meter
  flag, float volume and optional UTF-8 name (up to 1024 bytes). Replies have the version,
  acceptance byte, two 32-bit save event counters (before and after command), output flags,
  recording and stream timing records, scene name and tagged S (scene), V (visibility)
  and I (input) records. Strings have 16-bit lengths. Full snapshots over 64 KiB fail
  closed. One exchange is in flight. The Rust action queue holds 16 requests and discards
  stale work. Failed commands are never resent on another transport.
- A pipe thread posts work to a message-only window on the loading thread. No IPC runs
  on the UI or audio thread. The audio callback accumulates peak dB using an atomic.
  A visible meter, speaking ring or active OBS volume dial enables meters for audio inputs.
  When the last consumer leaves, the module detaches them. No client means no snapshots.
- Rust requests complete state after each command and roughly every 200 ms, or 90 ms with
  meters or a pending save. This reconciles changes made in OBS without depending on every
  event. Elapsed time is estimated from output frames and frame rate. A toggle accepted by
  the frontend may still fail or require confirmation in OBS. Only observed state lights
  the key. Source visibility uses a top-level name in the current program scene. Use unique
  names. Scene pictures and OBS process CPU tiles are still open.
- Replay confirmation uses OBS_FRONTEND_EVENT_REPLAY_BUFFER_SAVED or ReplayBufferSaved.
  Only a single pending DeckFlux save is accepted per session. A disconnect loses any
  outstanding confirmation. No recording paths or audio samples cross the pipe.

## Build and test

PowerShell 7, Git, Visual Studio C++ Build Tools, Rust and the normal app prerequisites:

~~~powershell
pwsh -NoProfile -File obs-bridge/build.ps1 -Test
$env:DECKFLUX_OBS_BRIDGE = (Resolve-Path target/obs/deckflux-obs.dll).Path
cd app
npm ci
npm run tauri build
~~~

The script uses the official 33.1.0 headers at a pinned commit and generates import
libraries from the checksum-verified Windows x64 archive under target/obs. No OBS
runtime is redistributed. The SDK and OBS are GPL-2.0-or-later. See the
[release](https://github.com/obsproject/obs-studio/releases/tag/33.1.0),
[module API](https://docs.obsproject.com/reference-modules),
[frontend events](https://docs.obsproject.com/reference-frontend-api),
[plugin template](https://github.com/obsproject/obs-plugintemplate) and
[Windows loader](https://github.com/obsproject/obs-studio/blob/33.1.0/frontend/plugin-manager/PluginModuleLoader_Windows.cpp).

The headless test opens the production DLL with obs_open_module to check ABI and imports.
Only the separate test module is initialized, with the same pipe implementation on a test
endpoint, a frontend stand-in and real libobs synthetic audio. No GUI, physical microphone,
encoder or live OBS settings are involved. Graphics cleanup diagnostics are expected with
no video context. Run one host at a time. Set DECKFLUX_BENCH=1 for three 15-second sampling
windows. See [STATUS](STATUS.md) for what still needs a real check.
