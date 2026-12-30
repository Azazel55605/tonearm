# Endless mixes and radio playlists

A saved station keeps a name, a music source and a discovery setting. Each play draws a new queue from the current library. Editing a source playlist or adding files to a folder affects future selections. A normal playlist still saves a fixed track list.

## Desktop and phone

| Where | What to do |
| --- | --- |
| Track, artist, album, folder or playlist menu | Choose **Start radio** to replace the queue, or **Save station…** to choose a name and balance without changing playback. |
| **You → Discover → Your stations** | Play, rename, rebalance or delete a saved station. |
| Queue | Choose **Continue with similar music** to keep everything already queued and add music based on the last track. |
| Active station in the queue | Move the slider toward **Familiar** or **Discovery** to change the next selection. Choose **Stop radio** to finish what is queued. The regular Stop action stops playback. |
| **Settings → Playback → At the end of the queue** | Choose **Continue with similar music** and set the balance for new radio sessions. The default action is Stop. |

## App integration

[TonearmApp.tsx](../apps/tonearm-app/src/TonearmApp.tsx) routes `startRadio`, `continueRadio` and `stopRadio` through the selected player. [ItemMenu.tsx](../apps/tonearm-app/src/ItemMenu.tsx) builds the source, [Stations.tsx](../apps/tonearm-app/src/Stations.tsx) manages saved stations, and [Radio.tsx](../ui/packages/design/src/components/Radio.tsx) provides the queue controls.

### Build a station

The [station types and native calls](../apps/tonearm-app/src/radio.ts) are shared. Use the item's library, which can differ from the selected output. Server IDs are positive. Device track, album, artist and folder root IDs are negative. Playlist IDs are strings.

```ts
const station: Station = {
  library: "server",
  seed: { kind: "folder", rootId: 7, path: "Jazz/Live" },
  discovery: prefs.discovery ?? 50,
};
p.startRadio(station);
```

| Source | `seed` |
| --- | --- |
| Track | `{ kind: "track", id: track.id }` |
| Artist | `{ kind: "artist", id: artist.id }` |
| Album | `{ kind: "album", id: album.id }` |
| Folder, including subfolders | `{ kind: "folder", rootId, path }` with a library-relative path and `""` for the root |
| Regular or accessible collaborative playlist | `{ kind: "playlist", id: playlist.id }` |

Use the folder browser's root ID and path. For a device track, `tracks/{id}/folder` supplies these fields. Hide Start radio on external provider items, live streams and generated sounds. For smart playlists, existing mixes or favourite lists, play the list normally and enable continuation on the queue.

### Save, play and edit

[Tonearm's listening API](../apps/tonearm-app/src/listening.ts) already chooses between the server and device database. Use the existing `listening` from `useListeningApi(playlistScope, connected)`. It is null for a disconnected server. Keep server station management disabled while offline. The device library works without a server.

```ts
const stations = await listening.radio.list();
const saved = await listening.radio.create("Jazz after dark", station);
const latest = await listening.radio.get(saved.id);
if (latest.available) p.startRadio(latest.station);
await listening.radio.update(saved.id, "Night music", { ...latest.station, discovery: 75 });
await listening.radio.remove(saved.id);
```

Fetch the current definition before playing a saved station. A rescan can move a file to a new ID. Tonearm resolves the same track by path and CUE offset. Show **Source unavailable** and offer edit or delete when `available` is false. Changing or deleting a saved station leaves the playing queue alone. Save the original definition in the editor if the user wants to save an ad hoc station. Shared player status omits private source information.

`listening.radio.preview(station)` returns a separate draw of up to ten tracks. Use it for an optional preview or a fixed playlist. To keep exactly what is playing, use the existing queue's **Save as playlist** action. No webview timer or call to preview is needed for playback.

### Status and errors

The player methods dispatch commands like the other transport buttons. Disable actions until `p.ready`. Initial failures go to `p.error`. Native and receiver events drive the queue and `p.radio`.

| Field | Meaning |
| --- | --- |
| `p.radio === null` | Radio is off. |
| `continuing` | True for continuation of a normal queue. False for an explicit station. |
| `discovery` | Current balance. The default is 50. Lower values favour favourites and familiar tracks. Higher values favour unheard music. |
| `pending` | A refill is in flight. Playback stays usable. |
| `exhausted` | No eligible additions for this position. A later position can make an older track eligible again. |
| `error` | A refill failed. Keep the existing queue. Retry with `p.continueRadio(p.radio.discovery)`. |

Commit balance changes when the slider is released. They affect future selections. To persist a change for next time, update the saved station separately.

## Android TV and playback targets

On Android TV, choose **Start radio** on an album, artist, folder or playlist. In **Queue** or **Now Playing**, choose **Continue with similar music**. While radio is active, the remote offers **Familiar**, **Balanced**, **Discovery** and **Stop radio**. Use desktop or phone to manage saved stations.

[TV playback](../apps/tonearm-app/src/tv/player.ts) includes `radio` in its compact snapshot. [TvRadio.tsx](../apps/tonearm-app/src/tv/TvRadio.tsx) calls `radio.start(station)`, `radio.continue(discovery)` and `radio.stop()` for local playback.

| Selected output | Eligible music | Refill owner |
| --- | --- | --- |
| Local desktop, phone or TV | Indexed server and device music, plus completed downloads offline | Native app |
| Direct receiver | Same as local | App hosting the relay |
| Server receiver | Server library | Server, even after the controller disconnects |
| Tonearm Connect | Server library on a player signed into the same account | Remote player's native engine |

Use the current queue's Continue action for a receiver. The app's end-of-queue preference applies to ordinary loads on that native player. It does not change receiver defaults. Shared receivers expose the queue and balance to controllers. Selections use the initiating listener's account. A Connect guest cannot start a personal station on someone else's player.

[Connect handoff](playback-continuity.md#connect-handoff-and-recovery) between compatible native players on the same account preserves the station, discovery setting and manual additions. The destination uses up to 60 previous queue positions to avoid repeats and takes over refill after the source releases it. Guests, older players, Sendspin and room followers receive the concrete tracks only.

Offline server playback draws from completed downloads using cached metadata and the recent queue. A playlist source needs its playlist download. Personal server history and favourites are considered again when online.

## Transport and storage

All paths below are relative to `/api/v1/`. The same requests work through `local_send` for device music. Reads and preview need read access. Writes need read and stream access. A station belongs to one account or the device catalog.

| Method and path | Request | Result |
| --- | --- | --- |
| `GET radio/stations` | None | `SavedStation[]`, latest edit first |
| `GET radio/stations/{id}` | None | `SavedStation` |
| `POST radio/stations` | `{ name, station }` | 201 with `SavedStation` |
| `PUT radio/stations/{id}` | `{ name, station }` | Updated `SavedStation` |
| `DELETE radio/stations/{id}` | None | 204, returned as null by the app |
| `POST radio/next` | `{ station, exclude?, recent? }` | `{ tracks: Track[] }` |

A saved row has `id`, `name`, `station`, `available`, `createdAt` and `updatedAt`. Times are milliseconds since the epoch. Names may contain 1–200 characters after trimming. Each library owner can save up to 200 stations. `exclude` contains at most 100 current and upcoming IDs. `recent` contains at most 60 played IDs, oldest first.

Local commands are `radio_get`, `radio_start({ station })`, `radio_continue({ discovery })` and `radio_stop`. The `player` event carries `{ type: "radio", radio: RadioStatus | null }`. Cast and Connect use the existing revision-checked transport with `{ type: "radio", station }`, `{ type: "continueRadio", discovery }` and `{ type: "stopRadio" }`. The optional `snapshot.radio` carries the same status.

## Selection and queue behaviour

- Starting a station replaces the queue, turns off shuffle and repeat and opens with the requested track or a pick from the source. Continue keeps the queue and uses its final track as the starting point.
- Up to 512 source tracks describe the station. The selector uses artist, album artist, album, genre, composer and decade, plus personal plays, recent skips and favourites. A fresh random weighting and artist and album spacing vary the sequence. Very small libraries can produce the same order.
- Tracks skipped three times in 90 days without a counted play in that period are left out, except for an explicitly requested starting track.
- At three or fewer tracks remaining after the current one, the player requests another batch. It appends behind manual additions, skips queued IDs and prefers tracks outside the last 60. With no fresh choices it may reuse one oldest eligible track. A single eligible track ends normally.
- The player trims older played entries once the current index exceeds 120, keeping 60 for Previous. Repeat suspends refills. A sleep timer takes priority. Stop, Clear upcoming and loading another queue invalidate pending results. A late response cannot restart playback.

See the [manual checks](testing/manual-checklist.md#endless-mixes-and-radio-playlists) for device and receiver testing.
