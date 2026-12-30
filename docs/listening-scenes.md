# Listening scenes

Use [scenes.ts](../apps/tonearm-app/src/scenes.ts) from desktop, phone and TV.
Rust owns the scene, resolves the destination, applies the patch and remembers
what to restore. The UI can close while the scene is active. The server stores
each account's ordered list. No admin screen or server automation is required.

## App controls

| Surface | Controls | Calls |
| --- | --- | --- |
| Output | Scenes above destinations, active scene name, Run, Restore | `scenes.get()`, `preview`, `run`, `restore` |
| Now Playing | Compact scene picker and active scene with Restore | Reuse the Output actions and existing volume control |
| Settings → Playback → Listening scenes | New, edit, duplicate, reorder, delete, pending changes, conflicts | `save`, `sync` |
| Editor | Destination, levels, Sound, Lights, Ambient, Sleep timer, Playback, preview issues | `outputs`, `preview`, existing catalogues below |
| On this device | Map to a physical destination, schedule, on connect, Android shortcut and widget | `configure` |
| TV → Settings or Now Playing | Choose a scene with the remote, map a missing destination, preview, run and restore | Same bridge and scene store |
| Settings → Diagnostics | Last activation or skip, time and warnings | `lastRun` from `get` |

Create and edit scenes on a phone or desktop. The editor distinguishes leaving a
setting unchanged from switching it off. Starting volume cannot exceed the
scene's ceiling. Lowering the ceiling also lowers any higher starting volume.
Changing the starting volume leaves the ceiling intact.

## Typical edit

```ts
import { scenes, type Scene, type SceneSetup } from "./scenes";

let view = await scenes.get();
const scene: Scene = {
  id: crypto.randomUUID(),
  name: "Evening",
  target: "local",
  volume: 25,
  ceiling: 40,
  ambient: { mode: "overlay", mix: { rain: 35 }, level: 12 },
  timer: { mode: "minutes", minutes: 30 },
};
const setup: SceneSetup = {
  schedule: { kind: "weekly", days: [1, 2, 3, 4, 5], minute: 21 * 60 },
  shortcut: view.shortcuts,
};
const check = await scenes.preview(scene, setup);
// Show issues and warnings. Save and arm only after the user confirms each choice.
view = await scenes.save(view, [...view.scenes, scene]);
view = await scenes.configure(view, scene.id, setup);
```

Saving a definition and authorizing automatic runs are separate actions.
Let the listener save a portable scene even when they cannot map it here.
For an explicit run, preview again with `scenes.preview(scene)` to use the saved
mapping. Show `destination`, `warnings` and every `issues[].message` next to its
`component`. Enable Run when `ready` is true. Call `await scenes.run(view, scene.id)`
once. For Restore call `await scenes.restore(view, view.active.id)` while active.
Both can return warnings. Refresh the view after either operation.

## Native bridge

| Method | Tauri command and arguments | Result |
| --- | --- | --- |
| `get()` | `scenes_get` | `SceneLibrary` from the account cache |
| `outputs()` | `scenes_outputs` | `SceneOutput[]` with name, current port ID, stable key, trigger capability and direct flag |
| `preview(scene, setup?)` | `scenes_preview { scene, setup? }` | `ScenePreview` with issues, warnings, destination, playing and remote flags. No playback changes |
| `save(view, rows)` | `scenes_save { scope, version, scenes }` | Updated library. Replace the whole ordered list, including deletions |
| `configure(view, id, setup)` | `scenes_configure { scope, version, id, setup }` | Updated library. Replace the complete local setup for one scene. An empty object removes all local choices |
| `run(view, id)` | `scenes_run { scope, version, id }` | `SceneRun`. An unsuccessful run rejects and records a reason in `lastRun` |
| `restore(view, id)` | `scenes_restore { scope, id }` | `{ warnings: string[] }` |
| `sync(view, useServer?)` | `scenes_sync { scope, version, useServer? }` | Updated library. Omit the choice to refresh. Resolve a conflict explicitly with true for server or false for this device |

Keep the `scope` and local `version` from the edited view. Use the returned view
between mutations. If the account or definitions changed, reload and let the
listener review the edit. Avoid retrying a stale action automatically.

- Subscribe once with `scenes.onChange(refresh)` for `scenes-changed` and
  `scenes.onError(showNotice)` for `scene-error`. Both return promises of
  unsubscribe functions. Deduplicate notices for a rejected Run. Refresh
  lighting and ambient overlay controls if mounted. Read `lastRun` at startup
  because shortcuts can run before the webview is ready.
- `useCastPlayer` already follows `scene-focus` and resets its queue view.
  The existing sound, volume, sleep and player events update their consumers.
  Sending an extra join, load or volume command can undo the native result.
- `active` is null or `{ id, ceiling }`. Keep Restore accessible even after
  deleting an active definition. The restore point lives for this app session.
  `gain` reports local PCM level and mute. Use the receiver snapshot when casting.
- `lastRun` includes `id`, `reason` (manual, shortcut, schedule or connection),
  `atMs`, `error` and `warnings`. A skipped occurrence is consumed.

## Destinations

The portable `target` selects a kind. Put exact identifiers only in
`setup.endpoint`. A disconnected or ambiguous mapping never falls back to a
similarly named speaker.

| Target | Picker and local endpoint |
| --- | --- |
| `current` | Keep the current local output or attached receiver, including a direct cast. Omit endpoint |
| `local` | Use the current output of this installation. Omit endpoint |
| `output` | `scenes.outputs()` → `{ kind: "output", key: port.key }`. Require one matching non-null key. Refresh on Android or desktop output changes |
| `receiver` | `cast.saved()` → `{ kind: "receiver", id: row.id, uid: row.device.id }`. Both identifiers are checked |
| `player` | `(await connect.list()).players` → `{ kind: "player", id: peer.id }`. Includes Sendspin. Exclude `here` |
| `room` | `rooms.list()` → `{ kind: "room", id: room.id }`. Choose an existing hosted room. An ended room needs a new mapping |

Changing controllers leaves playback on the previous receiver alone. Leave
a direct cast before switching to another destination. A scene selects a
controller and can operate its queue. Use the existing handoff flow to move music.
A room uses the leader and its supported volume. Play and Pause use the host's
guarded transport so a room pause also holds guest requests. Each follower
retains its own volume. Server audio and light defaults stay in admin.

## Editor values

Use an ID of 1–64 ASCII letters, digits, underscores or hyphens, and a
nonblank name up to 64 characters. Up to 64 scenes per library. Omitted or
null settings keep the existing value. Zero is a valid volume.

| Setting | Accepted values and behavior |
| --- | --- |
| `volume`, `ceiling` | Integer 0–100, start ≤ ceiling. Local gain affects PCM only and preserves mute. Android hardware volume remains independent. Receiver ceilings apply to this controller, including its Android cast volume keys. Other remotes and device controls can still change volume |
| `eq`, `crossfeed` | Preset ID from `sound.get()` or `"off"`. Crossfeed uses off, light, medium, strong. Import missing custom presets on each installation |
| `normalization`, `crossfade` | Same complete objects as `SoundStore`. Target −23 to −10 LUFS, fade 1–15 seconds with optional smart mode |
| `lighting` | `{ mode: "off" \| "ambient" \| "reactive", brightness?: 1…100 }` for lights already assigned to local playback or this output in `lighting.get()` |
| `ambient` | `{ mode: "source", mix }` starts a soundscape. `{ mode: "overlay", mix, level: 0…100 }` mixes under local PCM music and waits while paused. `{ mode: "off" }` clears the overlay. Reuse `ambient.get()` and `ambient.inspect(mix)` |
| `timer` | `{ mode: "off" \| "track" \| "album" }` or `{ mode: "minutes", minutes: 15 | 30 | 45 | 60 }` |
| `transport` | `"play"` or `"pause"` for the existing queue. Starting an ambient source implies Play |

Hide local processing and lights for shared destinations. A remote soundscape
requires the server's Ambient provider, except on an attached direct cast.
Listening rooms synchronize server-library music and cannot carry soundscapes.
An overlay changes bit-perfect playback. Use preview for missing presets, DSD,
unsupported volume, follower mode and missing hardware.

A new scene replaces the active one. Restore preserves subsequent manual edits
and skips destinations or queues that changed. Local source replacement can
restore the previous queue paused. On a shared receiver Restore can pause the
unchanged soundscape but cannot recover the former shared queue. Surface that
warning before running. Restore does not restart music after a transport action.

## Local activation and sync

- `schedule` accepts `{kind: "once", atMs}` in Unix milliseconds or
  `{kind: "weekly", days, minute}` with Monday 1 through Sunday 7 and minute
  0–1439 in local time. Runs while the native app is running, including the
  desktop tray. There is no system wake alarm. A missed one-shot expires after
  one minute. A repeated local hour runs once. For simultaneous schedules the
  first scene in list order wins.
- Set `onConnect` to the exact mapped output key only when `trigger` is true.
  One scene per key. A connection must settle on the selected port. Device
  triggers cannot start a source or send Play. Keep Phase 18 headphone resume
  as a separate opt-in. Grant USB access from Output first.
- You can turn off a trigger, schedule or shortcut while its output is unplugged.
  Reconnect the output before enabling one. After picking a different output,
  opt in to its connection trigger separately.
- Automatic runs skip active playback locally, on the selected controller or
  at the target. Manual runs and Android shortcuts can interrupt playback.
- When `view.shortcuts` is true, `shortcut: true` puts a scene into the
  **Listening scenes** Android widget and the launcher shortcuts, up to three.
  Dynamic shortcuts depend on launcher support. The widget is a separate
  native widget. Revoked or stale shortcut grants cannot run a different scene.
- Editing a definition on any device clears its schedule, device trigger and
  shortcut here. Review and reauthorize them locally. Compatible mappings
  survive. Reordering the same definitions preserves their grants.
- `scope === "device"` is standalone storage. Signed-in libraries sync on edit,
  login, startup and about every 90 seconds. Show `pending`, `syncError` and
  `conflict` separately. On conflict compare both complete lists before choosing.
  An unresolved conflict blocks automatic runs.
- The app owns `GET` and `PUT /api/v1/scenes`. GET requires read access and
  PUT also requires streaming access. The body and response are
  `{ revision, scenes }`. A stale write returns 409. Definitions are private
  per user and included in server snapshots. Physical mappings, schedules,
  trigger permissions, shortcut grants and restore points stay on the device.
