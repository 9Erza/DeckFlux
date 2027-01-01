# Discord (local RPC)

DeckFlux integrates with Discord Desktop over the official local RPC IPC transport
(`\\?\pipe\discord-ipc-{0..9}` on Windows, Unix domain sockets on macOS/Linux) using
OAuth2 Authorization Code + PKCE (`S256`) as a **Public Client** — no backend, no
`Client Secret`, and no user tokens or client modifications.

## Setup (one-time, ~2 minutes)

1. Open Settings → Integrations → **Discord (local RPC)**.
2. Open the [Discord Developer Portal](https://discord.com/developers/applications),
   click **New Application**, and use a neutral name such as `DeckFlux Local`
   (avoid the word “Discord” in the app name to prevent `ERR 8`).
3. Under **OAuth2**:
   - enable **Public Client**,
   - add `http://localhost` under **Redirects**,
   - click **Save Changes**,
   - copy the public **Client ID** (17–22 digits; no Client Secret is needed).
4. Paste the Client ID into DeckFlux and click **Connect Discord**, then approve the
   consent dialog inside Discord Desktop.
   - If Discord denies access, add your account under **App Testers** (50 testing spots).
   - Only one RPC controller (e.g. DeckFlux or Elgato's Discord plugin) can modify
     voice settings at a time.

When Discord later approves a shared public application, DeckFlux can ship that
default Client ID and tuck this wizard under Advanced.

### Stateless alternative

The existing `discordMute` (`Ctrl+Shift+M`) and `discordDeafen` (`Ctrl+Shift+D`)
hotkey presets in `app/src/presets.js` remain available with zero setup. They only
work while Discord has focus and do not show confirmed mute/deafen state or speaking rings.

## Live spike results (2027-01-01)

Verified on Windows 11 against live Discord Desktop using `crates/platform/examples/discord_poc.rs`
with a newly created Public Client app (no Client Secret, no App Testers entry):

| Test | Result |
|---|---|
| IPC connect (`discord-ipc-0`) | Passed (0.0 ms) |
| `HANDSHAKE` → `READY` (`user.id`, `cdn_host=cdn.discordapp.com`) | Passed |
| `AUTHORIZE` with PKCE `S256` (`identify`, `rpc`, `rpc.voice.read`, `rpc.voice.write`) | Passed without App Testers entry |
| `POST /oauth2/token` (no `client_secret`, no `redirect_uri`) | HTTP 200, `expires_in=604800`, all 4 scopes granted |
| `POST /oauth2/token` refresh (no `client_secret`, Public Client ON) | HTTP 200, rotated `refresh_token` returned |
| `AUTHENTICATE` + `GET_VOICE_SETTINGS` | Passed (`mute`, `deaf`, `mode`, `input.volume`, `output.volume`) |
| `SUBSCRIBE` (`VOICE_SETTINGS_UPDATE`, `VOICE_CHANNEL_SELECT`, `VOICE_CONNECTION_STATUS`) | Passed; `VOICE_CONNECTION_STATUS` fired (`VOICE_CONNECTED`) |
| `GET_SELECTED_VOICE_CHANNEL` + channel subscriptions (`VOICE_STATE_*`, `SPEAKING_*`) | Passed (3 members detected, anonymized) |
| `SPEAKING_START` / `SPEAKING_STOP` for self | Subscribed OK; no speech occurred in the 12 s window — still check by hand |
| `SET_VOICE_SETTINGS` momentary mute + restore (started unmuted) | Passed (`mute: true` then `mute: false` confirmed) |
| `SET_USER_VOICE_SETTINGS` on own `user_id` | Confirmed error `4010` (guarded in worker) |
| `GET_SOUNDBOARD_SOUNDS` (read-only) | Passed (`count=0`) |

No user IDs, tokens, nicknames, avatars, or channel names were kept.

## Security and privacy

- Requested scopes are minimal: `identify`, `rpc`, `rpc.voice.read`, `rpc.voice.write`.
  `messages.read`, `relationships.read`, and `rpc.notifications.read` are never requested.
- Access and refresh tokens are stored exclusively in the system credential store
  (`DeckFlux` / `discord-tokens` in Windows Credential Manager or macOS Keychain),
  never in `config.json`, backups, exports, logs, or command lines.
- **Disconnect** stops the active worker session, calls `POST /oauth2/token/revoke` and removes the
  credential store entry. Reconnect asks the worker to reload credentials and resets the worker if
  it cannot confirm within 500 ms.
- Profile exports strip `config.discord` completely.
- Channel member lists and avatars are active while a member tile or dial is visible
  and can be switched off in Settings (names/avatars are hidden when `hide_names` is
  enabled). Avatars are fetched only from Discord's CDN (`cdn.discordapp.com` /
  `media.discordapp.net`), capped at 1 MiB, scaled to 128×128 in RAM (max 64 entries),
  and cleared on disconnect or when no visible key needs them.
- **Network traffic:** `discord.com` only for OAuth2 exchange, refresh, and revoke;
  `cdn.discordapp.com` only while member avatars are enabled; all voice control stays
  on local IPC.

## Controls and AKP05E support

- **Discord action** (`Action::Discord`):
  - `mute` — toggles confirmed self mute; optional speaking ring (hollow grey while silent, green while speaking).
  - `deafen` — toggles confirmed self deafen.
  - `status` — shows connection/in-channel state and ping (never the channel name). It does not request member details or avatars.
  - `member` — “Who's talking” tile for slot `1..16`; shows the speaker's avatar and name in a green ring, or the channel's people when nobody talks. Pressing does nothing; a knob still sets a member's volume. Names and avatars follow the privacy switches above.
- **Discord dial modes**:
  - `discord_mic` — Discord input volume (0–100%).
  - `discord_output` — Discord output volume (0–200%).
  - `discord_member_volume` — local volume (0–200%) for a member slot, with 50 ms coalescing and 3 s target locking by `user_id`.
- Per-user mute and volume are always sent in **separate** `SET_USER_VOICE_SETTINGS` frames (`mute` first, verified after 400 ms up to 3 retries).
- Speaking state is cleared on disconnect, channel leave, `VOICE_STATE_DELETE`, mute, deafen, and suppression.
- Distinct key states: `Setup` (not configured), `Authorize` (needs auth), `Approve` (waiting in Discord), `Offline`, `Wait…` (connecting), `Standby` (authorized, no Discord key/dial visible), `Ready`, `No data`, `No call`, `Empty`.
- Push-to-talk on keys is not implemented yet.
