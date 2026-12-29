# Sendspin and browser players

A group is a single **Tonearm Connect** destination. The server decodes a
track once and sends the same timestamped audio to its players. A browser,
a desktop and an Android device can play together. Each player remembers
its own volume, mute and timing correction. Groups belong to one account.

## Pair a browser

1. Run the updated server with the bundled web UI and FFmpeg. Use the full
   or NVIDIA image. Update the controlling app too.
2. In **Tonearm Connect → Speakers and browsers**, choose **Pair browser**.
   On phones, open Tonearm Connect under **Output**. You can also use
   **Server admin → Cast receivers → Sendspin and browsers → Pair browser**
   if you signed in with the same account. Each code works once and expires
   in five minutes. Requesting a new code replaces the previous one.
3. Open the displayed address (`http://<server>:8350/kiosk` by default)
   in a separate browser profile or on another device. Use HTTPS if available.
   Keep the admin session off the kiosk. Enter a player name and the code,
   choose **Pair browser**, then **Start audio**.
4. In Tonearm Connect, select the player, choose **Connect**, and play a
   server library track. The player comes online after you start audio.
5. For a second browser, request a fresh code and use a different profile
   or device. Two tabs with the same credential replace one another.
   Open **Manage players**, choose **Adjust** on the second player, then
   **Move to group** and select the first player's group.

The kiosk offers Listening Room, Cover, Lyrics, Visualizer and Audio only.
It remembers the view and pairing. A reload requires **Start audio** again.
**Leave player** releases audio and keeps the pairing. **Forget this browser**
clears local storage. Use **Forget** on the controller to revoke a player
at the server, including when you no longer have the browser.

The normal path uses Web Audio with clock correction and output latency
compensation. **Use basic playback** selects an HTML audio element for
compatible files. This is also the fallback when Web Audio cannot open.
Basic playback follows the group position approximately and has no spectrum.
Fullscreen and screen wake lock depend on browser support. Audio only releases
the wake lock. Suspended tabs may need **Resume audio**.

## App controls

To use an app as a player, enable **Receive synchronized audio** under
**Synchronized audio**. On desktop open **Output device**, on phones open
**Output → This device**, and on Android TV open **Settings**. Pick a
48 kHz stereo output. Desktop and phone let you set the name before
pairing. To rename a paired player, use **Tonearm Connect → Manage players**.

Receiver mode is off initially. Enabling it stops local playback. The app
saves its identity and setting for the current server and username. It can
rejoin after restarting. Starting local playback, signing out or changing
the server disables it. While receiving, the app suppresses its ordinary
Connect player to avoid duplicate targets. It can still control its own
group. Changing the selected local output reconnects the receiver.

Choose a group in Tonearm Connect to control playback, adjust group
volume or move a server queue. A handoff carries the tracks and position.
Choose **Adjust** on a member to set delay, rename it, change groups or
forget it. **Separate from group** gives the player its own idle group.
Signal Path distinguishes synchronized PCM from basic browser playback.

## Server admin

Open **Cast receivers → Sendspin and browsers** to pair browsers, edit
groups and adjust player or group volume. For third-party players under
**Waiting for approval**, compare the advertised name and client ID with
the device before approving. The player joins the approving account.

## Integration reference

The [app bridge](../apps/tonearm-app/src/sendspinBridge.ts) and
[admin client](../ui/packages/admin/src/api.ts) share the same
[directory types](../ui/packages/design/src/types/sendspin.ts).
Use `sendspin.list()`, `sendspin.code()` and `sendspin.change(action)` in
the app. Admin exposes the same methods on `api.sendspin`. Management
requires a signed-in session with read and stream access. Only admins see
pending third-party players and can approve them.

- `sendspin.receiver()` reads `sendspin_get`. The `sendspin` event carries
  the same `ReceiverStatus` through `sendspin.onChange(callback)`.
  `sendspin.configure(enabled, name)` invokes `sendspin_configure` with
  a 1–48 character name when enabling a native receiver.
- `connect.list().players` includes online groups. Use `isSendspinGroup(id)`
  to identify them and `sendspin.target(groupId, groupName)` for a Connect
  target. These groups expose a master volume and an empty native output
  list. They accept finite server queues.
- `api.sendspin.group(groupId)` reads the current session, revision,
  volume and mute. Use `api.sendspin.control(groupId, sessionId, command)`
  for master volume or mute. Refresh after conflicts or disconnects.

### Directory and actions

`GET /api/v1/sendspin` returns `{ serverId, players, pending }`.
Each player has `{ id, name, kind, groupId, groupName, online, fallback,
volume, muted, delayMs, crossfade }`. The kind is `browser` or `sendspin`. A pending
player has `{ clientId, name }`. Use the saved player `id` for member
edits, its `groupId` for playback and the pending public `clientId` only
for approval.

`POST /api/v1/sendspin` accepts the following JSON bodies. Use `.change()`
for all edits. Edits return `{}`. Names are 1–64 characters.

| Body | Effect |
| --- | --- |
| `{ "type": "code" }` | Use `.code()` to get `{ code, expiresIn }`. |
| `{ "type": "approve", "clientId": "…", "name": "Office" }` | Approve a waiting Sendspin key. |
| `{ "type": "rename", "id": "…", "name": "Desk" }` | Rename a member. A solo group with the same name follows. |
| `{ "type": "crossfade", "groupId": "…", "crossfade": { "enabled": true, "smart": true, "seconds": 6 } }` | Set [smart fades](smart-fades.md#sendspin-groups-and-browser-players) for the group. |
| `{ "type": "renameGroup", "groupId": "…", "name": "Downstairs" }` | Change the Connect label. |
| `{ "type": "join", "id": "…", "groupId": "…" }` | Move a player to an existing group. It joins playback in progress. |
| `{ "type": "separate", "id": "…" }` | Create an idle solo group for that player. |
| `{ "type": "level", "id": "…", "volume": 80, "muted": false, "delayMs": 0 }` | Always send all three settings. Level is 0–100. Delay is −500 to +500 ms. |
| `{ "type": "forget", "id": "…" }` | Remove membership and revoke access. Confirm with the user first. |

Master volume starts at 100% and member levels at 80%. A 50% master
with an 80% member yields 40%. Either mute silences that member. Positive
delay plays later. If one speaker sounds early, add delay to that speaker.
Saved membership, names, member levels and delays survive restarts. The
live queue and master controls are in memory. An empty group retains the
session for about 30 seconds so a brief disconnect can rejoin it.

For direct API use, each active group supports the usual
`GET /api/v1/connect/players/{groupId}` and `POST` to the same URL with
`{ sessionId, revision, action: { type: "transport", control: { command } } }`.
Commands include load, play, pause, stop, jump, seek, previous, next, insert,
remove, move, clearUpcoming, shuffle, repeat, volume, adjustVolume and mute.
Use the Connect bridge for transfers.

### Deployment and compatibility

- The server sends 20 ms blocks of 48 kHz, stereo, 16-bit PCM with a
  nominal 1.5 s lead. FFmpeg decodes server library files, including CUE
  ranges. This path converts audio. Do not label it bit-perfect. Device
  files, external providers and ambient generators are outside this path.
- The [Sendspin v1 protocol](https://www.sendspin-audio.com/spec/1.0.0-rc2/)
  endpoint is `/sendspin` on the existing server port. It supports the
  Noise transport, players offering this PCM format and unpaired access,
  metadata and JPEG album artwork. Tonearm checks the static client key
  against saved approvals before sending playback. Devices requiring a
  separate Sendspin pairing PSK are unsupported.
- Native receiver mode currently needs the signed-in server's local
  `http://` address. The player uses `ws://` with Noise and checks the
  server identity. Use a trusted LAN for HTTP sign-in. Native enrolment
  (`type: "native"`) is internal to the Rust bridge.
- `TONEARM_MDNS=true` advertises `_sendspin-server._tcp` and browses
  `_sendspin._tcp`. Use host networking on TrueNAS for multicast discovery.
  The kiosk and Tonearm app use the configured server directly.
- The kiosk can use HTTPS and WSS. Serve the app at the origin root.
  Forward WebSocket upgrades for `/api/v1/sendspin/browser` and `/sendspin`.
  Allow `/kiosk`, the bundled assets, and `/kiosk-media/*`. Exclude media
  URLs from proxy access logs and caches. Prefer HTTPS for browser pairing
  and wake lock support.
- The browser redeems `{ code, name }` at `POST /api/v1/sendspin/pair`
  without login cookies. Its saved token is scoped to receiving audio.
  The browser socket uses that token in its first message and shares the
  server's clock and PCM blocks. It has its own authentication protocol.
  Cover, lyrics and basic audio URLs are scoped to that socket and current
  track. A player credential grants no controller or library access.

See [manual checks](testing/manual-checklist.md#sendspin-and-browser-players)
for the remaining physical tests.
