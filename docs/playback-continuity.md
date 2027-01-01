# Playback continuity and diagnostics

Phase 18 covers playback recovery, saved queues and diagnostics in the apps and server admin.
The typed app calls live in [continuity.ts](../apps/tonearm-app/src/continuity.ts).
All durations and positions use milliseconds unless the field says otherwise.

## Queue on desktop, phone and TV

Put **Undo**, **Redo** and **Save queue** in the local Queue actions. Offer
**Saved queues** from the same menu. On phones these actions can share an
overflow sheet. TV can use the existing queue action list. Hide local edit
controls while controlling a receiver, another player or a room follower.

| Call | Tauri command | Result |
|---|---|---|
| `sessions.get()` | `sessions_get` | `{guard, canSave, canUndo, canRedo, sessions}` |
| `sessions.save(guard, name)` | `sessions_save` | New string ID |
| `sessions.open(guard, id)` | `sessions_open` | Restores the saved order and position paused |
| `sessions.remove(id)` | `sessions_delete` | Removes the named snapshot only |
| `sessions.edit(guard, "undo" \| "redo")` | `sessions_edit` | Applies one edit and emits the normal player events |
| `sessions.onChange(refresh)` | `sessions-changed` event | Refetch the directory while the menu is visible |

Use the **guard from the displayed directory**, with its original `sessionId`
and `revision`. Disable actions during a request. On conflict, show the error
and refresh. Let the listener decide whether to apply an edit to the newer queue.
A remote queue change clears local undo history. Refilling radio never adds an
undo step. The engine checks the edit revision again before replacing playback.

Each row has `id`, `name`, `updatedAt` (Unix ms), `trackCount`, `trackId`,
`index` (zero based), `positionMs`, `shuffle`, `repeat`, `state` at save time
and `radio` (boolean). Reserve `last` for the automatic checkpoint. Hide its
delete action. Offer a separate Play button after opening. Undo and redo keep
playing only when the current and restored queues were both playing.

- Save up to 50 named queues per account, 1–80 characters per name and
  10,000 entries per queue. The original playing order, including duplicates
  and manual additions, is preserved even if shuffle was enabled.
- Named and automatic snapshots are stored locally in `sessions.json` and
  `session-last.json`. Device-only use has its own scope. Undo and redo
  remain in memory, up to 30 steps or 100,000 track IDs per stack.
- The player listener calls `sessions_recover` once during startup. The
  TV feed does the same on subscription. Leave this wiring in place. A running
  engine takes precedence over saved data. When no native checkpoint exists,
  the previous webview save can still load paused. Rust saves subsequent
  positions and queue changes. The webview no longer writes a second copy of
  the queue to local storage during playback. An abrupt shutdown may lose the
  last few seconds. Automatically reopened queues never start audio.
- Saved entries refer to library IDs. Restoration resolves them again and
  validates the current decoder before replacing the playing queue. If an
  item cannot be resolved, keep the save and show the error. Try again after
  reconnecting. Offline recovery needs locally available metadata and playable
  audio. A live station can only rejoin live.

## Playback timeline in app Diagnostics

Keep the trace rolling in native code while the view is closed. In Diagnostics
show **Mark glitch**, a scrollable time view and **Preview report**. A small
Mark action in Now Playing can capture the moment without navigating away.
It is hidden until **Show Mark a glitch** is on in Settings → Playback.

| Call | Tauri command | Behavior |
|---|---|---|
| `timeline.get(after?)` | `diagnostics_get` | Fetch samples with sequence numbers greater than `after`. Omit it on open or account change. |
| `timeline.mark()` | `diagnostics_mark` | Append a marker and replace the displayed list with the returned snapshot. |
| `timeline.preview(around?)` | `diagnostics_preview` | Return `{id, text}` for the whole trace or ±30 seconds around one sample's sequence number. |
| `timeline.export(id)` | `diagnostics_export` | Write the exact last preview to Downloads and return its path, or open Android's share sheet and return null. |

Poll once per second while visible. Keep at most 2,048 samples, deduplicate
by `seq` and order by sequence. If a sequence falls out of the ring, refresh
the selected time range. Show the returned text before offering Export.
A later preview supersedes the earlier one. Nothing uploads automatically.

### Measurements

Each sample contains `{seq, atMs, session, metric, value}`. `atMs` is Unix
time. Match sessions across journals by the opaque string, then compare the
timestamps. Sequences are local to each journal. Clock skew between devices
can affect the alignment. The trace contains no track titles, paths, URLs,
usernames, output names, station seeds or raw errors.

| Metric | Presentation |
|---|---|
| `positionMs`, `bufferedMs` | Playhead and estimated end of contiguous buffered audio. Subtract the playhead for remaining headroom. |
| `outputMs`, `underruns` | Output queue depth and cumulative underruns reported by the backend |
| `bytesPerSec`, `readStallMs` | Range transfer rate and decoder reads taking at least 250 ms |
| `rateHz`, `bits`, `channels` | Last reported output format |
| `encoderPermille` | Divide by 1,000 to show FFmpeg speed relative to real time |
| `driftMs` | Signed room follower timing error |
| `track`, `playing`, `paused`, `stopped`, `route`, `mark`, `error` | Event markers |
| `retry`, `reopened`, `disconnected`, `reconnected`, `download`, `restored` | Retry, source, connection and session events |

Only display measurements that exist for that route. A missing measurement
is unknown. Decoder read time includes waiting for the network. A single
stall does not establish a decoder fault.

## Server admin

Add **Timeline** to Now streaming and Cast receivers. Both endpoints require
admin scope and use the existing admin client's credentials and CSRF handling.

- `GET /api/v1/diagnostics` returns the server's 2,048 most recent samples
  across sessions. Filter by `streams[].traceId` for app reports or
  `rx-<receiver id>` for a hosted receiver. The app shares its session ID
  through normal playback reports. Device measurements stay in the app.
  The server measures receiver state, encoder speed and room drift where
  available. Older app versions may omit the trace ID.
- `POST /api/v1/diagnostics/mark` accepts `{"session":"rx-12"}` and returns
  the new marker. A 404 means the journal no longer has that session.
- For preview and download, freeze the filtered sample array and show its
  formatted JSON. Use those exact bytes for a browser Blob. Keep account
  and receiver details from the other panels outside the report.

## Connect handoff and recovery

Keep using `connect.move(source, destination)`. A null endpoint means this
player. Native Connect players on the same account advertise `radioHandoff`.
The private `continuation` carries a station and its discovery level plus
`continuing`. Use the ordinary `radio` status to show the current station.
Pass the original saved queue unchanged to `connect.resume(queue)`.

A move starts the concrete queue at the destination, pauses the source if
playing and releases its station before adopting it on the destination.
The previous 60 queue positions inform recent selections and the current
and upcoming tracks are excluded from new picks. A failed pause triggers a
guarded rollback. If the station cannot move after the tracks have moved,
show the returned message. Guests, older players, Sendspin and room followers
receive concrete tracks only. Device-only tracks stay on their original player.

For direct and shared receivers, show the existing snapshot error while
the transport reconnects. Let the host retry. It backs off up to eight
seconds between polls and ends the session after two minutes of continued
failure. A retained stream can resume at its last position. A different or
unconfirmed media URI, explicit pause or stop prevents an automatic reload.
The host cannot recover a receiver that no longer identifies its media.
Local streams can switch to a completed download from the same account at
the equivalent sample time. Explicit offline mode prevents further network
fetches.

## Android output settings

For a named Bluetooth or USB output, call `headphoneResume.get(id)`
(`headphone_resume_get`) after output discovery or permission changes.
Show **Resume when reconnected** when `available` is true. Read `enabled`
and save with `headphoneResume.set(id, enabled)` (`headphone_resume_set`).
Use the selected output ID, never a device address or serial number.

The preference defaults to off. A qualifying disconnect pause can resume for
60 seconds on the same identified output and playback route. Shared and
exclusive USB have separate profiles. Ports without a stable identity, the
system output and phone speaker cannot opt in. Android may need Bluetooth
or USB access before it can identify a device. A manual pause, stop,
timer expiry, output selection or cast cancels the pending resume. The
player waits for routing to settle and checks the active device before
sending audio. Do not send Play from a device-change listener.

See the [hardware checklist](testing/manual-checklist.md#playback-continuity-and-diagnostics).
