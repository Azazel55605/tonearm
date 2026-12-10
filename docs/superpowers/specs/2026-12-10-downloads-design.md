# Downloads

Downloads are offline copies of original files kept in the app's own storage
and played without the server. This round builds the interface on a simulated
store; storing files and playing them offline come later and replace the
store without changing the interface.

## What is downloaded

- A track, album, artist or folder, chosen with Download in the item menu.
  Each choice is one entry; an artist is one entry for all their albums.
- Tracks are stored once. An entry's tracks that another entry already has
  aren't downloaded again, and removing an entry keeps the tracks another
  entry still needs.
- Entries download one at a time, oldest first.

## States

| State | Shown as | Actions |
|---|---|---|
| Waiting | "Waiting" | Cancel |
| Downloading | progress bar, "38 MB of 120 MB" | Pause, Cancel |
| Paused | "Paused · 38 MB of 120 MB" | Resume, Cancel |
| Failed | "Couldn't download 2 tracks" and the reason | Retry, Remove |
| Done | track count and size | Remove |

Cancel removes the entry and whatever it alone had stored.

## Where it shows

- Library header (desktop and phone): a Downloads button with a progress ring
  while anything is downloading and a dot when something failed. It opens the
  activity panel.
- Activity panel (a sheet): entries that are waiting, downloading, paused or
  failed, with their actions; Pause all or Resume all; Manage downloads. When
  nothing is running it says so and still offers Manage downloads.
- Manage downloads page, also reached from Settings → Downloads:
  - Storage: space used by downloads, and a bar against the limit if one is
    set. Free space on the device is added once files are really stored.
  - Entries sortable by recent, name or size. Show tracks lists an entry's
    tracks and which are on the device.
  - Remove all downloads, after a confirmation.
  - While simulated: "Preview: files aren't saved to this device yet."
- Settings → Downloads: Manage downloads, Download over Wi-Fi only (phone, on
  by default; recorded, enforced once downloads are real), Storage limit
  (none, 5, 10, 25 or 50 GB).
- Item menu: Download; "Downloading… 40 %", "Waiting to download", "Download
  paused" or "Download failed" open the activity panel; Remove download when
  done. A track stored as part of another entry shows "Downloaded" (disabled)
  with "Part of another download".
- Marks: album, artist and folder cards whose entry is done, and stored
  tracks, show a small download icon with "Downloaded" for screen readers. No
  status colour.

## Limit

Adding an entry that would go over the storage limit (counting what's stored
and what's waiting) is refused: "Not enough room under your 10 GB limit: this
needs 1.2 GB and 300 MB is left."

## Later

- Real downloads and offline playback in the app's Rust side.
- Offline mode: with no server, the library shows only downloaded content.
