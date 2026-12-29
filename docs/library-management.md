# Library management and recovery

The server reads music and sidecars. Its writes
go to the catalog, cache and backup destination. Keep the TrueNAS music mount
read-only. **Run one complete library scan before moving files.** Existing
libraries need a baseline SHA-256 for each audio file. That first pass reads
the audio bytes and can be slow on a NAS. Subsequent incremental scans reuse
the hashes of unchanged files.

## Screen map

| Location | Controls | Data |
| --- | --- | --- |
| Admin → Library → Health | Group, filter, inspect evidence, dismiss, restore finding, rescan folder | `GET /library/health` and `PUT /library/health/dismiss` |
| Admin → Library → Folders | Folder details, cover, playback defaults, exclusions, recent changes | Folder listing, `PUT /library/folders/settings` and `GET /library/folders/activity` |
| Admin → Folders & scans | Root status, pending moves, review and confirm selected pairs | `GET /library/folders/activity`, `GET /library/moves` and `POST /library/moves` |
| Admin → Settings → Backups | Schedule, retention, last result, create now, validate and preview | `/library/backups` |
| Admin → Library → album | Compare releases, correct a grouping, choose a preferred release, separate untagged editions | `/library/editions` |
| Desktop, mobile and TV → server album | Other editions, preferred badge, side-by-side comparison | Read-only editions endpoints |
| Desktop, mobile and TV → server folder | Description, cover, Play and Shuffle defaults | Existing listing with optional `settings` and playback query |

The admin screens use `ui/packages/admin/src/management.ts` through the request
helper in `api.ts` for cookies, errors and empty 204 responses. The existing
`health.ts` covers server availability, which is independent of library findings.

All HTTP paths below are relative to `/api/v1`. Admin is required except for
folder reads, edition listing/comparison and download changes (read scope),
and the existing scan commands (scan scope). Times are Unix seconds unless
the field ends in `Ms`. Use URLSearchParams for path values. Errors use
`{error:{code,message}}`. Refetch on 409. Never preselect ambiguous pairs.

In `apps/tonearm-app/src/bridge.ts`, use `server.get("library/editions?album=12")`
and `server.send("POST", "library/editions/compare", { albumIds: [12, 24] })`.
The bridge permits this read-only comparison. Keep admin edits in server admin.
Hide these features for device libraries, offline playback and older servers
that return 404. Normal folder, album and track IDs continue to work.

## Health

`GET /library/health?groupBy=severity` returns
`{items,total,findings,groupBy,lastScanAt,offset,limit}`. `total` counts groups
or flat rows and `findings` counts underlying findings. A grouped item has
`{filter,count,example}`. Open the group by merging `filter` into the existing
query and switching to `groupBy=none&offset=0`. Folder groups include
`exactFolder=true` to match their counts, including at the library root.
Omit it to include nested folders. `album=0` covers
findings without an album. For a flat list, each item looks like this.

```json
{
  "id": "opaque evidence id",
  "kind": "trackGap",
  "severity": "warning",
  "uncertain": true,
  "rootId": 1,
  "folder": "Example/CD1",
  "path": "/music/Example/CD1/03.flac",
  "relatedPath": null,
  "trackId": 14,
  "albumId": 3,
  "album": "Example",
  "evidence": "Disc 1, missing track 2",
  "scannedAt": 1800000000
}
```

- `groupBy` accepts `none` (default), `severity`, `folder` or `album`.
  Filter with `root`, relative `path`, `album`, `severity`, `kind`, `search`
  (path or evidence) and `dismissed` (false by default). `limit` defaults to
  100 and caps at 500. Use `offset` for paging. Fetch on opening or changing
  filters and after scan completion. The report queries the catalog on demand.
- Errors include `unavailableRoot` and `unreadable`. Warnings include
  `incompleteTags`, `inconsistentTags`, `trackGap`, `discGap`, `duplicateFile`
  and `clipping`. Information includes `missingArtwork`, `smallArtwork` (short
  edge below 500 px), `missingLyrics`, `alternateEncoding` and `possibleLossySource`.
  The lyrics check includes adjacent `.lrc`/`.LRC` files and cached lyrics.
- Display `uncertain` as “Possible” and show the evidence. A measured true peak
  above 0 dBTP or a tagged peak above unity indicates clipping risk. A sharp
  spectral cutoff in lossless audio can also result from mastering. The check
  uses up to 16 windows at 44.1–96 kHz. Existing measurements get a bounded
  background check of up to 12 seconds. No provenance or quality guarantee
  follows from this heuristic. Only a matching complete file digest means an
  exact copy. Shared CUE audio alone never makes two cuts duplicates.
- `PUT /library/health/dismiss` takes `{id,dismissed:true}` and returns 204.
  Pass the opaque ID unchanged. Restore with `false`. Dismissals are shared
  by admins and tied to the evidence. Changed evidence appears again.

## Folders and scans

`GET /library/folders?root=1&path=Example` includes optional `settings` on
`folder` and children. The displayed `artworkId` already accounts for the
override. Save the complete settings object using `PUT /library/folders/settings`.
It returns the saved object. These are the defaults for an unconfigured folder.

```json
{
  "rootId": 1, "path": "Example", "description": "", "artworkId": null,
  "playOrder": "album", "recursive": true, "shuffle": false,
  "excludedFromDiscovery": false
}
```

- Use an existing library artwork ID or null for automatic artwork. Fetch
  `GET /artwork/{id}` as usual. Description is limited to 2,000 characters.
  An empty relative path means the library root.
- The optional playback argument of `folderTracks` in `bridge.ts` sends
  `playback=true` on `GET /library/folders/tracks?root=1&path=Example` for
  Play or Queue in `ItemMenu.tsx`. This applies `album` or `filename` ordering
  and the recursion switch. The default request still includes descendants,
  which is required by `DownloadsUi.tsx` and offline sync. Page with `offset`
  in blocks of 5,000. Apply the shuffle default once to the complete queue.
  An explicit user action takes precedence. On TV, `tv_open` returns the folder
  settings with the page. `tv_play` with `folder: true` prepares the whole folder
  queue in Rust. Selecting a track still uses its index in the visible listing.
- Excluding a folder from discovery also excludes descendants from server
  random tracks, automatic mixes and radio candidates. Direct browsing,
  search, explicitly defined smart playlists and downloads stay available.
  Existing root scan exclusions hide a subtree from the catalog altogether.
- `GET /library/folders/activity?root=1&path=Example&limit=100` returns
  `{roots:[{rootId,path,checkedAt,issue}],changes:[{id,rootId,path,previous,kind,at}]}`.
  Omit filters for all roots. Pass the last ID as `before` for older changes.
  The log retains up to 20,000 changes after cleanup. Show `added`, `updated`,
  `removed` and `moved`. An unavailable root, an incomplete walk, or an empty
  replacement mount keeps its catalog. Show its issue and offer another scan.
- In admin `api.ts`, `startScan` accepts a folder scope for `POST /scans` with
  `{root:1,path:"Example",full:true}`. A subtree must exist, stay inside the
  root and be outside scan exclusions. Omit the scope to scan all roots.
  `full` rereads unchanged files. New or missing files can require a wider
  directory walk to find cross-folder moves. Only the chosen subtree gets
  reindexed. Reuse the 202 scan job, `/scans/events` and `GET /scans/{id}`.
  Check `errors` and `message` even on completed scans.

## External moves on TrueNAS

1. Scan before organizing the library. Move the files outside Tonearm, keeping
   CUE sheets and sidecars together. Mount both roots and rescan before
   removing any library root from the server.
2. `GET /library/moves` returns `{moves:[{id,fromRoot,fromPath,toRoot,toPath,
   digest,ambiguous,offsets}]}`. Paths here are absolute admin-only paths.
   Offsets are CUE starts in milliseconds. Both affected directories wait for
   review. Playback from a vanished source may fail until the decision.
3. Group rows by source and destination folder. Offer independent choices
   for duplicate candidates. Submit all discs of a folder together. Send
   `POST /library/moves` with `{action:"relink",ids:["…","…"]}`. It rechecks
   source absence, destination bytes, boundaries, exclusions and one-to-one
   ownership. Stale matches return 409. Duplicate choices return 400.
   A rescan closes any open confirmation so the new matches can be reviewed.
   Use `{action:"separate",ids:[…]}` only after explaining that a normal scan
   will treat those files as removals and additions. A decision returns
   `{scanId,reviewed}`. Follow the scan and reload pending pairs.
4. Track IDs and offsets survive confirmation. The server rewrites durable
   playlist, favourites, history and radio references. A complete folder move
   with the same relative structure also follows folder settings, folder
   stations and saved folder downloads. A partial move leaves the parent
   collection where it was. Native sync uses `library/changes?since=…` to
   update track names and folder keys, including cached CUE cuts. No UI call
   is needed. A renamed file with modified tags or audio has a different hash
   and receives no automatic link. A normal deletion and a later reappearance
   at another path in separate scans cannot be inferred as a move.

## Editions

- `GET /library/editions?album=12` returns `{groups,suggestions}`. Omit
  `album` for the admin index. `limit` and `offset` page each list independently.
  Groups have `{id,name,preferredAlbumId,albumIds}`. Suggestions have
  `{albumIds,reason}` with `releaseGroup` or `artistTitle`. The preferred
  edition is a display and selection hint. Keep every edition accessible.
- `POST /library/editions/compare` takes `{albumIds:[12,24]}` with 2–12
  distinct IDs. `albums` follows request order. Each has `id,title,artist,year,
  manual,artworkId,loudnessLufs,truePeakDb,tracks`. Tracks include `id,disc,
  number,title,durationMs,codec,lossless,sampleRate,bitDepth,channels,bitrateKbps,
  loudnessLufs,truePeakDb,dynamicRangeDb,loudnessRangeLu,matches`. Render
  missing measurements as pending or unavailable. Each match has `trackId`
  and `kind`. Only `exactFile` means matching bytes and CUE boundaries.
  `candidateRecording`, `possibleAlternateEncoding` and `possibleAlternateMaster`
  are suggestions. A difference of 1.5 LU or 2 dB in peak-to-loudness ratio
  can indicate a different master.
- `PUT /library/editions` takes `{name,albumIds,preferredAlbumId}` and returns
  `{id}`. Supply `id` to replace a group. Choose 2–100 unique albums.
  `DELETE /library/editions/{id}` removes a group and returns 204.
- For two editions scanned as one album without a release ID, select a subset
  of tracks and use `POST /library/editions/split` with `{albumId,trackIds}`.
  The returned `albumId` identifies the new release. Splits follow existing
  track IDs through rescans and confirmed moves. `DELETE /library/editions/split/{id}`
  undoes the split if the original remains and the split release has no
  independent group, favourite or saved station. Grouping and splitting only
  change the server catalog.

## Backup controls and recovery

Use a private, writable backup dataset. Snapshots contain password hashes,
listening history and file paths. They are **unencrypted**. Only restore
snapshots from a trusted source. The checksum catches corruption and cannot
authenticate an untrusted source.

- `GET /library/backups` returns `directory`, `directoryError`, `running`,
  `schedule`, `nextAt`, `snapshots`, `includes`, `excludes` and `reentry`.
  Schedule fields are `enabled,intervalHours,retain,lastAttempt,lastSuccess,
  lastError`. Show the previous success separately from a later failure.
  `nextAt=0` means due on the next minute tick. Snapshot rows have
  `{id,createdAt,bytes}`. Use the complete filename as the ID.
- `PUT /library/backups` takes `{enabled:true,intervalHours:24,retain:7}` and
  returns 204. Scheduling defaults off. Hours range from 1 to 8,760, retention
  from 1 to 365. A failed scheduled backup retries after an hour. Only verified
  publication triggers retention, scoped to this server's snapshot filenames.
- `POST /library/backups` with no body starts a manual backup (202). Poll
  the list while running. A competing scan or backup can produce 409.
  The live SQLite database is copied into private local staging. The server
  removes credentials, adds configuration and original covers, compacts and
  checks the database, then verifies the destination bytes before publication.
  Allow local scratch space for two copies of the database plus artwork.
- `GET /library/backups/{id}/preview` validates the checksum, migrations,
  integrity, references and snapshot contents. Invalid backups return 422.
  Display `counts`, `mounts`, `replaces`, `includes`, `excludes`, `reentry`,
  `sha256` and `createdAt`. `available` checks for a directory at that path.
  Confirm the actual music dataset is mounted. Show a copyable offline command.
  No HTTP handler replaces the live catalog.

### TrueNAS and Docker

The default destination is `<config>/backups`. For a separate backup dataset
or mounted network share, mount it read-write at `/backups` and set
`TONEARM_BACKUP_DIR=/backups` in the TrueNAS custom app. The directory must
already exist and be writable by the server's PUID and PGID. Keep backups
outside the music tree. The Compose example includes both optional lines.
Keep the database itself on local storage.

Stop the server before running either CLI command. Use the same image and
database schema, configuration volume and backup mount. On TrueNAS, use a
one-off container with these arguments in place of its usual command.
A clean configuration directory also works. First preview and read the digest.

```sh
tonearm-server backup-preview "$SNAPSHOT_ID"
tonearm-server restore "$SNAPSHOT_ID" "$REVIEWED_SHA256"
```

Restore requires the reviewed digest and an exclusive config-directory lock.
It stages and checks the snapshot again, restores content-addressed artwork,
then replaces `tonearm.db`, `tonearm.toml` and `lighting.json`. A
`before-restore-*` directory holds the previous local files for rollback.
Protect it like the original server. A new database restore requires space
for the staged snapshot, unpacked database and previous catalog. Check the
reported mounts and remount music at the **same container paths** before
starting the server. Environment overrides still come from the deployment.

Existing accounts keep their passwords. Sign in again, recreate API tokens,
reconnect provider accounts and AcoustID, and pair Sendspin and kiosk clients
again. Verify settings and explicitly re-enable the schedule. Music, lyrics
sidecars, external credentials, device downloads and transient media caches
need their own storage and backup arrangements.
