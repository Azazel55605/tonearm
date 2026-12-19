# Shared listening screens and API

Phase 10 adds collaborative playlists, shared listening rooms and a browser
guest page. No additional service or port is required. Update the server and
native apps together for clock cues and follower history suppression.

## Where to find the controls

| Surface | Entry point | Controls |
| --- | --- | --- |
| Playlists | [playlists.ts](../apps/tonearm-app/src/playlists.ts) and [PlaylistsUi.tsx](../apps/tonearm-app/src/PlaylistsUi.tsx) | Share, change permissions and leave a server playlist. |
| Desktop and phone | [Connect.tsx](../apps/tonearm-app/src/Connect.tsx) and [TonearmApp.tsx](../apps/tonearm-app/src/TonearmApp.tsx) | Find **Shared listening** in Tonearm Connect, under Output on phones. Open an existing room or choose Create room. |
| Room | [Rooms.tsx](../apps/tonearm-app/src/Rooms.tsx) and [roomApi.ts](../apps/tonearm-app/src/roomApi.ts) | Control playback, manage requests and guests, and adjust outputs. The host can also request a song from a server track menu. |
| Guest browser | [GuestPage.tsx](../ui/packages/admin/src/guest/GuestPage.tsx) and [guestApi.ts](../ui/packages/admin/src/guest/guestApi.ts) | The public page at `/listen` runs independently of the admin session. |

Use [bridge.ts](../apps/tonearm-app/src/bridge.ts) in the app. Call
`server.get<T>(path)` or `server.send<T>(method, path, body?)` with paths
relative to `/api/v1/`. The latter also accepts GET for these room and membership
paths. Omit the body for GET and DELETE. A 204 resolves to `null`.
Only show live controls when signed in and online. Keep device playlists local.

## Collaborative playlists

Add optional `role: "owner" | "editor" | "viewer"`, `ownerName: string` and
`memberCount: number` to `PlaylistSummary`. Keep them in `summaryOf`, the offline
cache and any optimistic updates. The count excludes the owner. The existing
list and detail calls return owned and shared playlists together. Missing
fields on older servers or device playlists mean the original private behaviour.

- Viewers can open, play and download. Exclude them from Add to playlist and
  disable drag, rename and track removal. Check the recent playlist shortcuts too.
- Editors can also edit the name and description, add and remove tracks and
  reorder. Keep sending `expectedUpdatedAt` with the full order. On conflict,
  reload before another edit. Never silently replay an old order.
- Owners can also delete and manage members. Keep the owner row read-only.

| Action | Request | Result |
| --- | --- | --- |
| Open Share | `GET playlists/{id}/members` | Owner first, then collaborators. Each row has `{userId, username, name, role}`. |
| Invite or change role | `PUT playlists/{id}/members` with `{username, role: "viewer"\|"editor"}` | Complete new member list. Use the account username for the write and `name` for display. |
| Remove | `DELETE playlists/{id}/members/{userId}` | 204 |
| Leave | Same DELETE with your own `id` from `GET auth/me` | 204 |

Refresh list and detail after membership changes. On a missing or revoked
playlist, evict its cached detail and return to the list. The server advances
the playlist download revision for affected accounts. Existing local files
can still be playable offline. A guest room link grants no playlist rights.

## Host API

Use `connect.list().players` from [connectBridge.ts](../apps/tonearm-app/src/connectBridge.ts)
and `cast.saved()` from [castBridge.ts](../apps/tonearm-app/src/castBridge.ts).
Offer opted-in peers, including this device if advertised, and saved server
receivers. A directly discovered receiver must be saved first. The server
resolves grouped Sonos speakers to their saved coordinator. Use the returned
target for all further calls. A room can have one leader and seven followers.
An output can belong to one room at a time.

```ts
type Target = { type: "connect"; player: string } | { type: "cast"; device: number }
type Endpoint = { target: Target; name: string; timed: boolean }
type State = "playing" | "paused" | "stopped"
type Song = { id: number; title: string; artist: string; album: string; durationMs: number }
type Ballot = {
  id: number; track: Song; votes: number; voted: boolean; mine: boolean
  requestedBy: string; queuing: boolean; guestId?: number
}
type GuestView = {
  id: string; name: string; expiresAt: number; serverMs: number
  playback: { state: State; current: Song | null; positionMs: number; observedAt: number }
  queued: Song | null; held: boolean; requests: Ballot[]
}
type HostView = GuestView & {
  leader: Endpoint; guests: { id: number; name: string }[]
  invitesEnabled: boolean; error: string | null
  followers: {
    output: Endpoint; offsetMs: number; driftMs: number | null
    measuredAt: number | null; state: State; error: string | null
  }[]
  invite?: string | null; invitePath?: string | null
}
```

| Request | Result |
| --- | --- |
| `GET rooms` | `{rooms: [{id, name, leader, expiresAt}]}` for this account |
| `POST rooms` with `{name, leader: Target, guests: true}` | 201 with `HostView`. Guests default to off. The native bridge supplies the current Pause history preference. |
| `GET rooms/{id}` | `HostView` |
| `POST rooms/{id}` | Send one action below. Returns the updated `HostView`. |
| `DELETE rooms/{id}` | 204. Revokes invitations, ends voting and stops room-controlled followers. The leader keeps its queue and playback. Send Stop first to silence all outputs. |

Use an idle player or the current server-library queue as the leader. A second
controller signed into the same account can reopen the room. Closing the view
leaves it running. Rooms end on explicit deletion, server restart, expiry of
the creating login, sign-out of that login or after 12 hours. Limit four rooms
per account. Room and guest names are trimmed and accept 1–64 characters.

Poll the open room about once per second while visible, with one request in
flight. Refresh on return. Ignore stale replies using `serverMs`. Timestamps
are Unix milliseconds. While playing, project from `positionMs` using
`serverMs - observedAt` and local elapsed time since receipt. The server
handles voting deadlines and sync even with all controller views closed.

### Room actions

Each row gives the JSON body for `POST rooms/{id}`. Substitute the actual
numeric IDs or target object. Show the top-level `error` beside the leader
and any follower `error` on that output alone.

| Control | Body |
| --- | --- |
| Play, pause, stop, next | `{"type":"play"}`, `{"type":"pause"}`, `{"type":"stop"}`, `{"type":"next"}` |
| Seek | `{"type":"seek","positionMs":23500}` |
| Request a track | `{"type":"request","trackId":15}` |
| Vote or undo | `{"type":"vote","requestId":3,"up":true}` or `up: false` |
| Dismiss a request | `{"type":"dismiss","requestId":3}` |
| Enable or replace link | `{"type":"invite","enabled":true}` |
| Disable guests | `{"type":"invite","enabled":false}` |
| Remove guest | `{"type":"kick","guestId":2}` |
| Add output | `{"type":"attach","target":{"type":"cast","device":4},"offsetMs":0}` |
| Adjust delay | `{"type":"offset","target":{"type":"connect","player":"…"},"offsetMs":150}` |
| Resync or remove output | `{"type":"resync","target":…}` or `{"type":"detach","target":…}` |

**Requests.** Use indexed server tracks. Exclude device files, provider tracks
and live radio. Show the server's sort order. The requester gets one vote.
Requesting the same pending track adds the caller's vote. Ties go to the
earliest request. Votes count once per guest session, plus one host vote across
controllers. Only host views include `guestId`, where 0 means the host.

On an idle leader the server allows four seconds for voting. During playback
it selects the winner in the final third of the track, capped at 20 seconds
with a one-second minimum window. The winner goes next, ahead of the remaining
queue. Disable edits while `queuing` is true. Show `queued` separately once the
winner is committed. There is no approval step. Room Next can pick a winner
early. Pause and Stop hold playback until Play. Turn off Repeat one for
requests. The existing controls for output volume and repeat still apply.

**Outputs.** Confirm before replacing a follower's current queue. Show
“Timed” when both endpoints have `timed: true`, otherwise “Best effort”.
Native Connect players prepare the track and follow a server clock cue.
Chromecast and UPnP use transport and seek commands. Timing depends on
buffering, seek support and the receiver's position reports. Offer an offset
from −5000 to +5000 ms, default 0. Positive offsets delay the follower.
Positive `driftMs` means ahead of its adjusted target. A null measurement
means no reading yet. Show the age via `measuredAt`. After an interruption,
offer Resync. If a player restarted, the queue was replaced or a Sonos group
changed, detach and add it again. A changed leader requires a new room.

## Invite and guest page

Only room creation and invite actions include `invitePath` and `invite`.
Both are null with guests off. Keep the link in memory separately from polled
snapshots. The server stores only a hash. Replacing or disabling the link
revokes guest sessions and clears their pending requests and votes. Warn
before doing either. Removing one guest revokes that session, but anyone
with a working link can join again. These are informal votes per session.

Build the link with the guest-reachable Tonearm server URL from
`server.status()`, including any proxy prefix. Use HTTPS when available.
A loopback host will point back to the guest's own phone. Encode exactly the
same URL locally in the QR code. Keep the account login, cookies and guest
bearer out of the URL and all logs.

```ts
const base = new URL(info.url)
base.pathname = base.pathname.replace(/\/?$/, "/")
base.search = base.hash = base.username = base.password = ""
const link = new URL(view.invitePath!, base).href // only when invitePath is present
// https://music.example/listen#room=room_…&invite=tai_…
```

1. On `/listen`, read `room` and `invite` from `new URLSearchParams(location.hash.slice(1))`.
   Capture once before mounting React. Remove the fragment with
   `history.replaceState(null, "", location.pathname)`. Ask for a display name.
2. Use same-origin `fetch` with `credentials: "omit"` for all guest requests.
   Resolve `api/v1/` relative to the page. POST JSON with `Content-Type: application/json`.
   `POST rooms/{id}/join` with `{invite, name}` returns `{token, guestId, room: GuestView}`.
   Keep the room ID and token in memory or per-tab session storage. Never use
   the admin client or a Tonearm account token.
3. Send `Authorization: Bearer <token>` on `GET rooms/{id}/guest` for the
   current `GuestView`. Use the same polling rules as the host.
4. `POST rooms/{id}/guest` with `{"type":"search","query":"song"}` returns
   `{tracks: Song[]}`. Debounce searches of 2–100 characters. Show up to 25
   title, artist or album matches. The guest has no media or artwork access.
5. Send the same request and vote bodies as the host to `POST rooms/{id}/guest`.
   Both return a fresh `GuestView`. Render the current song, winner, requests
   and votes. Guests have no transport, queue editing or management controls.

Allow three pending requests per guest, 100 per room, 64 guest sessions and
40 guest actions per minute per session. On 429 back off. On a rejected
vote, refresh the list. On a 401 or missing room, clear the session and offer
to open a fresh invitation. A missing track or request only needs a refresh.
Use the JSON error message when available. Preserve the standard offline
handling for native bridge errors.

See the [hardware and UI checks](testing/manual-checklist.md#shared-listening).
