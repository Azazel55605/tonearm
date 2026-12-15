# Volume and TIDAL UI handoff

## Which control to show

Use the `route` returned by [useCastPlayer](../apps/tonearm-app/src/useCastPlayer.ts)
in [TonearmApp](../apps/tonearm-app/src/TonearmApp.tsx). All levels are integers
from 0 to 100. Keep the receiver's value separate from the desktop setting.

| Selected output | Value | Action |
|---|---|---|
| Local desktop, including a direct DAC | `volume.get()` returns `{level, muted}` | `volume.set({level})`, `volume.set({muted: true})` |
| Local Android | Android media volume | Keep the hardware controls |
| Shared or direct receiver | `route.volume`, `route.muted` | `route.setVolume(level)`, `route.adjustVolume(delta)`, `route.setMuted(muted)` |
| Tonearm Connect player | Remote gain unavailable | Leave volume to the playing device |

When switching outputs, cancel any pending slider update and wait for the
new value. Disable the controls while `route.busy`. A level of 0 is valid.
If `route.volume === null`, hide the slider. If `route.muted === undefined`,
hide mute. A receiver with fixed or unknown volume must never fall back to
adjusting the local player.

## Placement

- **Desktop player bar** — [PlayerBar](../ui/packages/design/src/components/Player.tsx)
  already renders a slider beside the output and mini player buttons when
  passed `volume` and `onVolume`. Make the speaker icon a mute toggle with an
  accessible label and pressed state. Use the same control in Listening Room
  beside the transport. Keep the output name visible when casting.
- **Android Now playing** — on a receiver, put a speaker button and current
  percentage beside the output name. Open a bottom sheet with the receiver
  name, slider, mute and ±2 buttons. For a narrow landscape player keep the
  button out of the existing row of six actions. In the compact player use
  a separate button beside play/pause, outside the expand button.
- **Sonos** — label the slider “Group volume” when `route.volumeIsGroup`
  is true. Keep room-specific controls in Receivers. The server already
  resolves grouped playback to the coordinator. A session command changes
  the playing group together.
- **Desktop mini player** — if adding the control there, mirror level and
  mute in `MiniState` and relay the actions through `miniAct` in the main
  window. The [mini bridge](../apps/tonearm-app/src/miniBridge.ts) already
  follows this pattern for transport. The mini window should never attach
  a second cast controller.

## Desktop calls

Import `volume` from [bridge.ts](../apps/tonearm-app/src/bridge.ts).
Subscribe once with `volume.listen(callback)`, load `await volume.get()`
and remove the listener on unmount. The native commands are `volume_get`
and `volume_set`. Both return `{level, muted}`. The `volume-changed` event
uses the same object. Only desktop builds register these commands.

```ts
await volume.set({ level: 48 }, false) // preview while dragging
await volume.set({ level: 48 })        // persist on release
await volume.set({ muted: true })      // preserve the level
await volume.set({ muted: false })
```

Send one preview at a time, keeping only the newest pending value. If the
slider only offers `onChange`, save after about 200 ms without a change.
The second argument maps to `save` and defaults to true. To unmute on a
deliberate drag, send `{level, muted: false}` together. The level is shared
across local outputs and persists in `volume.json`. It never moves the OS
mixer. At 100% unmuted the gain stage is bypassed. Below that, PCM gain is
`(level / 100)²`, with a short ramp. Signal Path reports processing. Native
DSD and DoP require hardware volume and unity software gain.

## Receiver calls

Use the route methods in the table for both direct and shared playback.
Show a local preview while dragging and send one absolute level on release
or after a short debounce. Continue displaying the receiver's confirmed
level when another controller changes it. Read `route.muted` separately
from level. The [cast bridge](../apps/tonearm-app/src/castBridge.ts)
uses the active session ID for these commands.

```jsonl
{"type":"volume","level":38}
{"type":"adjustVolume","delta":-2}
{"type":"mute","muted":true}
```

The receiver host applies relative steps against its current reading.
Volume changes leave the queue revision and history owner alone. Android
handles volume keys natively and refreshes the route through `cast-updated`.
Use `cast.onVolumeError(message => …)` for a notice if a hardware command
fails. Avoid a second key listener in the webview. Test background button
delivery on the target phone.

## TIDAL in server admin

The [existing Providers panel](../ui/packages/admin/src/pages/Providers.tsx)
uses [api.ts](../ui/packages/admin/src/api.ts). The approval link, code,
resume and cancel bindings are in place. If adding a QR code or countdown,
put them beside the code in the same panel.

1. Use `api.providers()` and check `configured`, `enabled` and `linked`.
   An unconfigured server needs [one-time TIDAL application setup](providers.md#tidal).
   Never request a listener's password or client secret in the panel.
2. On entry, `api.tidalLogin()` returns `{linked, pending}`. Resume a pending
   login. On **Link TIDAL**, `api.startTidal()` obtains or reuses the active code.
3. Use `verificationUriComplete` for the approval button and optional QR when
   present. Otherwise open `verificationUri` and show `userCode` for manual
   entry. `expiresAt` uses Unix seconds. Keep the URL and code out of logs.
4. The server checks approval even with the page closed. The existing
   `api.pollTidal()` returns `{linked, retryAfter}` in seconds. Wait `interval`
   before the first check. Refresh providers on success. A stale or expired
   code can be replaced by starting again.
5. **Cancel** calls `api.cancelTidal(loginId)`. Only **Unlink account**
   uses `api.disconnectProvider("tidal")`.
