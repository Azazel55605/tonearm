# Phase 23 · Dynamic downloads

## Using dynamic downloads

Dynamic downloads start off. Each device remembers its own settings for the
signed-in server account. Only music in the server library is eligible.

1. Open **Settings → Downloads → Set up dynamic downloads…**. The first
   draft splits 2 GB between favourite tracks and recent additions. You can
   also select frequent plays and daily discovery picks. Set the quality for
   each source. The starting quality comes from your manual download setting.
2. Choose when to download. On Android the initial draft requires charging
   and an unmetered network. The app-wide Wi-Fi restriction still applies.
3. Choose **Preview changes** to see what stays, what will download and what
   will leave, with storage estimates. Expand either list to see tracks.
   Saving enables the policy even if a preview is unavailable.
4. In **Manage downloads**, choose **Show tracks** under a source. Choose
   **Keep offline** there or in a track menu to save a permanent copy.
   A completed track keeps its current file and quality.
5. Use **Edit dynamic downloads…** to adjust the selection or **Sync downloads
   now** to refresh it. **Turn off…** works offline and removes only automatic
   copies. Manual downloads stay.

## App integration

The [editor](../apps/tonearm-app/src/DynamicDownloads.tsx) and
[download list](../apps/tonearm-app/src/DownloadsUi.tsx) use the
[typed download store](../apps/tonearm-app/src/downloads.ts). The controls
stay hidden until the native snapshot includes `dynamic`. A policy may be
active even when there are no entries.

| Action | Store call |
| --- | --- |
| Preview changes and save | `store.previewDynamic(draft)` and `store.setDynamic(draft)` |
| Preview removal and turn off | `store.previewDynamic(null)` and `store.setDynamic(null)` |
| Keep offline | `store.pinDynamic(track.id)` |
| Sync downloads now | `store.sync(true)` |
| Offline library and playback, including TV | `store.library()` and `store.playable(entry.key)` |

## Editing the policy

The following values are an example draft. Nothing downloads until the listener
enables the feature. One decimal GB is 1,000,000,000 bytes, as in the existing UI.

```ts
import type { DynamicPolicy } from "./downloads";

const draft: DynamicPolicy = {
  budgetBytes: 2_000_000_000,
  sources: {
    favourites: "original",
    frequent: "320",
    recent: "192",
    discovery: "128",
  },
  discoveryMode: "forYou",
  network: "unmetered",
  chargingOnly: true,
};

const preview = await store.previewDynamic(draft);
// After confirmation, with this same draft
await store.setDynamic(draft);
```

- Omit disabled source keys. At least one source and a positive integer byte
  budget are required. The four qualities are `original`, `320`, `192` and `128`.
  MP3 needs the server's FFmpeg support. The existing manual download quality
  remains independent. `discoveryMode` defaults to `forYou` and also accepts
  `unheard` and `rediscover`.
- `network` accepts `any`, `wifi` or `unmetered`. The app-wide Android Wi-Fi
  restriction still applies. Explain this when the two choices overlap.
  Wi-Fi can be metered, and unmetered connections can include Ethernet.
  Unknown network cost does not pass the unmetered gate.
- The preview checks the proposed network policy, global pause and offline
  mode. An explicit metadata preview can run on battery. No audio is fetched.
  The user can save the policy to take effect when the requirements are met,
  including when preview is unavailable. Turning off sources or reducing a
  limit can release files immediately.
- Preview on demand. Ignore stale results after a draft or account change.
  These promise-returning calls reject with a displayable error. Use the
  existing `errorText` helper. A preview is an estimate. Saving recalculates
  against current library and device state. The app already listens for
  `downloads-changed` and `download-progress`.

## Reading results

`DynamicPreview.add` and `.remove` contain records with `id`, `title`, `artist`,
`source`, `quality` and `bytes`. A quality change can put the same ID in both
lists. `kept` counts unchanged automatic files. `sources` contains
`{ tracks, bytes }` for each nonempty selection. Use zero for omitted sources.

| Preview field | Meaning |
| --- | --- |
| `plannedBytes` | Estimated final automatic audio size, including files kept |
| `downloadBytes`, `reclaimBytes` | Estimated new transfers and actual saved bytes to retire |
| `pinnedBytes` | Reserved manual audio, including pending files, plus saved optional album material |
| `budgetBytes` | Effective allowance after the overall limit, pins and free-space checks |
| `freeBytes`, `reserveBytes` | Available storage and the 64 MiB free-space reserve |
| `spaceLimited`, `blockedBy` | Storage constrained the plan. If blocked by `lowSpace`, the worker needs space for a replacement before it can rotate. |

In `snapshot.dynamic`, `policy.budgetBytes` is the user's choice. The outer
`budgetBytes` is the allowance under the overall download limit. `storedBytes`
includes older playable files awaiting replacement. It is already part of
`usedBytes(snapshot)`. Never add it again. `plannedBytes` is the current selection.
`updatedAt` is the last plan update in Unix milliseconds, or null before the first
plan. `refreshing` covers selection. Track transfers use the ordinary entry state.
`error` describes a failed selection. Individual transfer failures still use
`entry.failure`. `spaceLimited` reports a free-space constraint on the last plan.

When work is pending, map `blockedBy` to an explanation. The possible values
are `paused`, `offline`, `wifi`, `unmetered`, `charging`, `background` or null.
For `background`, ask the listener to reopen the app. A gate can be closed
when the selection is already complete.

Automatic entries use `kind: "mix"` for existing list and playback support.
Identify them by `dynamicSource`, never by the localized title or by kind alone.
Keys are `dynamic:recent`, `dynamic:favourites`, `dynamic:frequent` and
`dynamic:discovery`. The transient `dynamic:previous` row holds playable
copies until replacements finish. Show it as **Previous downloads**, omit
source controls and allow **Keep offline** on its tracks. The ordinary
`entryDone` helper handles quality replacements. Removing the last automatic
source disables rotation. The existing **Remove all** action removes both
manual and automatic downloads and turns rotation off.

## Native and server behavior

- The [planner](../apps/tonearm-app/src-tauri/src/downloads/dynamic/planner.rs)
  reserves manual entries first, including paused and unfinished ones. Each
  source gets an equal byte allowance. Leftover space goes to other sources,
  smallest total first. A track has one owner. Favourites, frequent plays,
  discovery and recent additions break ties in that order. Large files can be
  skipped. CUE cuts use the full file for estimates.
- `GET /api/v1/library/download-candidates?source=recent|favourites|frequent`
  requires read and stream access. It returns up to 5,000 compact candidates
  per source from eligible local files. Recent additions use track creation
  time, favourite tracks use most recently added first, and frequent tracks
  use counted plays in the last 90 days. Discovery uses the existing daily
  `POST /api/v1/discovery/picks` ranking of up to 30 tracks. Excluded folders
  stay out. Only selected IDs need full metadata from the queue endpoint.
- The [native worker](../apps/tonearm-app/src-tauri/src/downloads.rs) checks
  account, revision and policy before applying the selection. Failed or stale
  requests leave the last valid plan in place. Complete audio is published
  only after verification. A change of quality keeps the old file usable
  until the replacement succeeds. Manual work takes priority.
- The existing app lifecycle checks revisions while visible, on reconnect and
  when returning to the app. A pending transfer can continue without the
  webview. Android uses the existing download service. Waiting for power or
  network releases the service. When the OS terminates the process, reopening
  Tonearm resumes the queue. There is no scheduled wakeup of a terminated app.
- Network and power checks use Android's default network and battery events,
  Linux NetworkManager and power supplies, and Windows connectivity and power
  APIs. Other platforms can use unrestricted operation. Restricted operation
  waits if the platform cannot confirm the requested conditions.
- The bridge adds `downloads_preview_dynamic({account, policy})` and the
  `downloads_action` variants `{kind: "setDynamic", policy}`,
  `{kind: "clearDynamic"}` and `{kind: "pinDynamic", id}`. Use the typed
  store for app screens.

See the [device checklist](testing/manual-checklist.md#dynamic-downloads).
