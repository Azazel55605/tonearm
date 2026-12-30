# Phase 22 · Albums and credits

After upgrading, run **Folders & scans → Scan now** on the server and
**Music on this device → Scan again** for device-only music.
The first scan indexes older files once. Then run **Sync** in Downloads to
refresh older song credits. Neither scan writes to the music files.

## Where to find it

| Surface | How to use it | Code |
| --- | --- | --- |
| Album on desktop and phone | Open **Artwork & booklet** on the album or from its menu. Use page controls or swipe to browse. | [AlbumReader](../apps/tonearm-app/src/AlbumReader.tsx) |
| Listening Room | Open the reader over the room while playback continues. | [ListeningRoom](../apps/tonearm-app/src/ListeningRoom.tsx) |
| Android TV | Open **Artwork & booklet** from the album or Room. Left and Right turn pages, OK zooms, arrows pan while zoomed and Back returns. | [TvReader](../apps/tonearm-app/src/tv/TvReader.tsx) |
| Track Info and album credits | Select a name to browse recordings by album, play up to 500 at once and see any confirmed profile. | [AlbumCredits](../apps/tonearm-app/src/AlbumCredits.tsx), [People](../apps/tonearm-app/src/People.tsx) |
| Album and Downloads | Turn on **Keep artwork & booklets offline** per album. Check saved pages, storage use and errors, or retry. Extras are off by default. | [KeepMaterials](../apps/tonearm-app/src/KeepMaterials.tsx) |
| Admin → Folders & scans → People | Search by name or filter by **Needs review**. Only admins see possible matches and confirm profiles for the whole server. | [People](../ui/packages/admin/src/pages/People.tsx) |

This reader runs in the app. It does not change Listening Room video sent to a receiver.
Album material is available for library music. Live stations, generated sounds
and other provider items have no local booklets.

## Reading an album

Use [albumMaterials.ts](../apps/tonearm-app/src/albumMaterials.ts) for server
and device music. Signed album IDs select the correct library.

```ts
const local = await albumMaterials(album.id);
show(local);
if (local.archiveStatus === "pending") {
  const full = await albumMaterials(album.id, true);
  show(full);
}

const blob = await albumMaterial(album.id, item);
```

Open the reader on demand. Keep the first list visible during the second
request and replace it on success. A pending album can have zero local pages.
Keep the selected item by ID. If one item fails, let the user skip it. Reload
the manifest on a missing or changed file. A missing album or route on an
older server should leave normal playback and the front cover usable.

The manifest contains `{albumId, items, releaseId, archiveStatus}`. Each item
has an opaque `id`, a display `label`, `kind`, `mime`, `bytes` (possibly null),
`source` and `sourceUrl` (possibly null). Preserve the order. The server lists
local files and embedded pictures before archive images. Show the source on
each page. Archive images can repeat a local view of the same sleeve.

| Archive status | UI behavior |
| --- | --- |
| `local`, `offline` | Device library or downloaded copies. Render what is present. |
| `pending` | An exact edition and permission are available. Call again with the archive enabled. |
| `disabled`, `unmatched` | Use local items. The admin can enable online cover art or review the album match. |
| `available`, `missing` | Online search complete. A result can contain just one page. No assumptions about missing pages. |
| `stale`, `unavailable` | The archive failed to respond. Keep local or cached pages, allow retry. |

- For `back`, `disc`, `booklet` and `scan`, use an image object URL. Revoke
  it on navigation and unmount. Load one page at a time, especially on TV.
- For `notes`, use `await blob.text()` and render plain text with line breaks.
- For `pdf`, [the bundled PDF.js reader](../apps/tonearm-app/src/pdf.ts)
  draws a page at a time using a local worker and fonts. It limits each
  canvas to 16 million pixels on desktop and phone, 5 million on TV.
  Password-protected documents, scripting and interactive actions are unsupported.
- The archive's `sourceUrl` is for attribution. Load bytes through the bridge
  so account access, offline storage and local device permissions all apply.

### What gets indexed

Tonearm accepts JPEG, PNG and WebP files such as `back.jpg`, `CD 1.png`,
`booklet 02.jpg` and `inlay.webp`. Examples of document names include
`liner notes.txt`, `credits.md`, `booklet.pdf` and a PDF named after the album.
Put arbitrary numbered pages in an immediate subfolder such as `Scans`,
`Artwork`, `Covers` or `Booklet`. For numbered CD, disc or disk folders,
the parent album directory is also checked within the selected root.
A folder containing tracks from multiple albums is skipped for loose material.
Embedded back, media and leaflet pictures belong to their tagged album.
Repeated embedded copies collapse to one page.

The server checks loose material when listing the album. Device files come
from its last scan, including Android's selected document folders. Limits are
256 local items and 256 archive images, 24 MiB and 48 megapixels per image,
48 MiB per PDF and 512 KiB per UTF-8 note. Anyone with library read access can
read the recognized documents. Keep unrelated documents outside the scan folders.

With Cover Art Archive enabled, Tonearm queries the
[release manifest](https://musicbrainz.org/doc/Cover_Art_Archive/API)
only for an exact tagged or matched release. The server caches successful
and empty manifests for seven days and saves requested images in its cache.
Only front covers use the older release-group fallback. A missing edition
never supplies pages from a different release.

## Credits and people

Use `track.credits ?? []`. The app's [Track](../apps/tonearm-app/src/bridge.ts)
uses [TrackCredit](../ui/packages/design/src/types/credits.ts). The existing
display-only `Credit` groups names into strings and loses the IDs. Pass the
structured data through to clickable controls. One person can have several
roles or instruments on the same recording.

```ts
const source = track.id < 0 ? "device" : "server";
const page = await personRecordings(source, credit.personId, 0, 100);
const roles = page.items[0]?.credits?.filter(c => c.personId === page.id);
```

- A credit has `personId`, `name`, `role`, nullable `detail` (such as an
  instrument) and nullable `musicBrainzId`. Use the original name. Role keys
  include `artist`, `performer`, `composer`, `writer`, `lyricist`, `conductor`,
  `arranger`, `producer`, `executiveProducer`, `coProducer`, `engineer`,
  `recordingEngineer`, `mixEngineer`, `masteringEngineer`, `assistantEngineer`,
  `remixer`, `dj` and `director`. Allow a fallback for other roles.
- A page contains `id, name, musicBrainzId, status, profile, items, total,
  limit, offset`. Server results also include `updatedAt` in Unix seconds
  or null. Each recording appears once, including when a person has multiple
  credits. Page in batches of 1–500. An offline server page has `offline: true`
  and only includes saved songs. Device and offline views use local credits.
- IDs are opaque and unsigned. Identical tagged MusicBrainz artist IDs group
  together. Untagged names group by normalized spacing and case. This can
  group namesakes. Explicit IDs remain separate from name-only credits.
  An admin decision attaches a profile to that group for all listeners.
  If a group mixes people, leave it unresolved and correct the tags first.
- Show a profile only when `page.profile` exists. Its `sourceUrl` links to
  [MusicBrainz](https://musicbrainz.org/doc/MusicBrainz_API#Relationships).
  Relationships include the other artist, type, direction, dates and
  attributes. Listeners can copy a profile's source and other HTTPS links.
  A related MusicBrainz artist ID is distinct from a local
  person ID. Tonearm does not fetch biographies or visit profile links.

## Admin decisions

```ts
const page = await api.people({ q, review: false, offset: 0, limit: 100 });
const detail = await api.personMatch(id);
const result = await api.setPersonMatch(id, { action: "lookup" });
await api.setPersonMatch(id, { action: "select", artistId: candidate.id });
```

The list includes `trackCount`, tagged ID and `status`. Review filters to
`review` rows only. General browsing never sends a person's name online.
The detail includes `enabled`, `profile`, `candidates` and `updatedAt`.
Use the existing MusicBrainz switch to enable lookup and selection. Display
the candidate's name, disambiguation, country or area, type, dates and
source. Offer **Use this person** and optionally accept a pasted artist UUID.

| Action | Result |
| --- | --- |
| `lookup` | Fetches the exact tagged artist (`tagged`) or searches by name. Even a single name result waits for admin confirmation (`review`). No results gives `missing`. A fresh name search replaces any prior decision. |
| `select` with `artistId` | Fetches that artist and shares the verified response as `selected`. |
| `ignore` | Clears candidates and the profile, retaining the `ignored` decision. |
| `reset` | Removes the decision and returns to `local`. |

Use the returned detail to update the pane and refresh the list. Ignore and
reset work with MusicBrainz disabled. The database preserves decisions across
rescans. A new search or reset never changes file tags.

## Download behavior

After at least one track from a server album has been queued, call
`await store.setAlbumMaterials(album.id, true)` on the existing
`useDownloadStore()`. The normal front cover and credits come with music.
The optional pack includes all recognized extra artwork, notes and PDFs for
that album. Device music already has access to its local material.

Read `useDownloads().materials?.[album.id]`. An absent entry means off.
An entry contains `{waiting, count, bytes, error}`. The worker prioritizes
audio and waits for at least one stored song. Pause, offline mode, Wi-Fi
settings and the download budget apply. `usedBytes(snapshot)` includes these
files. A failed page leaves music and successful pages playable. Retry by
setting true again or manually sync downloads. Set false to remove only
the extras. Removing the last queued or saved song from that album also
removes its pack, even if it originally came from a folder or playlist.

## Native and HTTP contracts

Server paths below are relative to `/api/v1`. App wrappers use `api_get` or
`local_get` for JSON and `album_material({albumId, id})` for binary data.

| Method and path | Access | Result |
| --- | --- | --- |
| `GET albums/{id}/materials` with optional `?archive=true` | Read, or device | Manifest |
| `GET albums/{id}/materials/{item}` | Read | Validated bytes and media type |
| `GET people/{id}?offset=0&limit=100` | Read, or device | Profile and local recordings |
| `GET library/people?q=&review=false&offset=0&limit=100` | Admin | Paged credit index |
| `GET people/{id}/match` | Admin | Shared decision and private candidates |
| `PUT people/{id}/match` | Admin | Updated decision |

The download action is `downloads_action({account, action: {kind:
"setAlbumMaterials", albumId, value}})`. Updates use the existing
`downloads-changed` event. See the [manual checklist](testing/manual-checklist.md#albums-and-credits).
