# Tonearm 2.0 audit

The first pass against `e1d7fcc` used disposable libraries, generated audio, a local Linux server, Chromium and isolated native tests. All seven P1 cases and eleven P2 cases have since passed local regression checks. The performance section records local results for PERF-01 through PERF-06. The original reproduction steps remain below. All five P3 cases and the three follow-up reviews passed local checks. Installed builds and external services still need testing.

[7 P1 fixes](#p1--playback-and-data-integrity) · [11 P2 fixes](#p2--browsing-downloads-and-integrations) · [Performance](#performance--measured-locally) · [5 P3 fixes](#p3--compatibility-and-release-cleanup) · [3 review fixes](#code-review--local-results) · [Original checks](#what-passed-in-the-original-audit) · [Next tests](#next-test-sessions-before-20)

**Next step** — Repeat the [playback checks](manual-checklist.md#playback-continuity-and-diagnostics) on installed builds and a copy of the TrueNAS catalogue. Verify folder permissions on Android TV with a real remote. A check mark here means the local reproduction passed.

- **P1** — Suggested release blockers. Each case below has a reproduction and a condition for closing it.
- **P2** — Reproduced functional gaps that affect particular workflows, library sizes or file layouts.
- **P3** — Compatibility and cleanup. Performance measurements, code review findings and outstanding device tests have separate sections.
- Evidence labels distinguish server API tests, native Rust tests, real web pages in Chromium and app screens with a simulated native bridge. Source links refer to the audited revision. Use the [release test plan](release-2.0.md) and [manual checklist](manual-checklist.md) for subsequent runs.

## P1 · Playback and data integrity

### Fixes and regression evidence

- **ID-01 to ID-03** — The [allocator](../../crates/tonearm-server/migrations/20270109000000_track_identity.sql) keeps existing IDs and advances only on a new insertion. New additions on upgraded catalogues start above the legacy range. The [native regression](../../apps/tonearm-app/src-tauri/src/offline_tests.rs#L109) verifies an unavailable saved ID, correct audio, a separate manual pin and two preserved history titles. The [upgrade test](../../crates/tonearm-server/tests/upgrade.rs) checks existing links. A separate test against the previous schema exercised browser playback and a server restart after deleting the last track. A historical misattribution already saved under another title cannot be reconstructed reliably.
- **ID-04** — The [browser regression](../../ui/packages/admin/src/player/ui/PlayerApp.test.tsx#L200) checks list refresh and queue preservation. In Chromium the new row appeared on return after 31.5 seconds and requested the new ID.
- **CTL-01 and CTL-02** — [Admin controls](../../crates/tonearm-server/tests/api.rs#L1369) now use an opaque handle for each stream. Login and app instance separate identical display names. Reports, commands and list reads all expire stale sessions. A live test waited 48 seconds without polling. A new report with the same login and trace received no old Stop and the old handle returned 404.
- **DL-01** — [Download tests](../../apps/tonearm-app/src-tauri/src/offline_tests.rs#L192) cover failed replacement, offline restart, an exact-fit storage limit, older originals, individual pins and automatic MP3 conversion. A confirmed rescan changes the source digest even with fixed file size and timestamp. The worker keeps the old verified file during transfer. An upgraded client can verify legacy originals locally. Legacy converted downloads may need one refresh. See SCAN-03 for same-second file changes and DL-02 for lyrics-only edits.

### Reused track IDs

**Shared reproduction for ID-01 through ID-04.** In a disposable server library, scan at least two files. Find the track with the highest ID and prepare the state described in each test. Move that file completely out of the library, finish a scan, then add a different recording under a different name and run a second scan. Check the titles, paths and IDs. The new recording inherited the deleted row's ID. This is a different case from restoring a file at its old path.

The server [track table](../../crates/tonearm-server/migrations/20261207000000_initial.sql#L101) uses an SQLite integer primary key that can be reused. Several clients treat that number as a permanent identity. Retest each path with existing saved data as well as a fresh installation.

- [x] **ID-01 · Connect can resume an unrelated track.** _Server API._ Save a one-track queue at 10.6 seconds with `POST /connect/resume`. After the two scans, the saved queue still contained ID 2 and the old position. Resolving it through `/cast/queue/tracks?ids=2` returned the replacement. The [native session restore path](../../apps/tonearm-app/src-tauri/src/connect/sessions.rs#L536) also resolves IDs, so include saved sessions and undo in the retest. **Pass when** a missing item is skipped or shown as unavailable and the replacement never inherits its playback position.
- [x] **ID-02 · A manual download plays under another song's title even online.** _Native Rust with a real server._ Download the highest-ID song individually, perform the two scans, force download sync and open the new track. Its title was “new”, but the [native reader](../../apps/tonearm-app/src-tauri/src/server.rs#L679) opened the saved `one.flac` and returned the old audio bytes. **Pass when** the new recording plays its own audio and the original manual copy remains separately identifiable.
- [x] **ID-03 · Offline listens get credited to the replacement.** _Server API._ Record one listen before removal. Hold a second listen with the original title, artist and album until after replacement, then submit it to `POST /plays`. The first correctly became unavailable with the old title. The delayed one was recorded against “Unrelated”. [History ingestion](../../crates/tonearm-listening/src/plays.rs#L36) prefers the current row. **Pass when** both listens retain the original attribution, including in statistics and exports.
- [x] **ID-04 · The browser keeps an obsolete track list and requests different audio.** _Chromium, /player._ Open Tracks, switch to Artists, perform the scans, wait more than 30 seconds and return. The list still showed “Track 3”. Selecting it kept that title on screen while requesting `player/tracks/3/audio` for “Replacement”. A page reload showed the new list. [Paged data](../../ui/packages/admin/src/player/ui/data.ts#L97) reads its own cached rows again even when stale. **Pass when** revisiting a changed library refreshes stale rows without losing the queue. Check Artists and Albums through the same hook, including additions without ID reuse.

### Stream control

These cases concern **Now streaming** in server admin. They use the [playback report and command API](../../crates/tonearm-server/src/api/playback.rs#L250), separate from Connect target selection.

- [x] **CTL-01 · Two devices with the same name share one control slot.** _Server API, two logins._ Report different tracks and trace IDs for the same account and device name `Desk`. Only the second appeared in `GET /streams`. Pause it, then have the first client report first. The first client received Pause and the second got nothing. A stopped report from the first also removed the second's row. **Pass when** both sessions remain independently visible and controllable even with identical display names.
- [x] **CTL-02 · A pending Stop can reach a later session.** _Server API._ Report a playing stream, post Stop, disconnect before the next report and leave the streams list closed. Wait 48 seconds, then report a different track and trace ID under the same device name. The new session received Stop. The 45-second playing timeout is checked when [listing streams](../../crates/tonearm-server/src/api/playback.rs#L111), while the report path takes the pending command immediately. **Pass when** a command expires with its intended session even if no admin page polls the list.

### Saved audio

- [x] **DL-01 · A corrected file can stay stale online and offline.** _Native Rust with a real server._ Download a folder, replace a three-second stereo WAV with a different tone of the same size and path, run a full scan and force sync. The app returned the old bytes online and again after an offline restart. This case keeps the same track ID throughout. Check the [download comparison](../../apps/tonearm-app/src-tauri/src/downloads.rs#L175) and [sync worker](../../apps/tonearm-app/src-tauri/src/downloads/sync.rs#L484). **Pass when** a confirmed replacement reaches the saved copy even at equal size and the old copy stays playable until the replacement succeeds.

## P2 · Browsing, downloads and integrations

### P2 fixes and regression evidence

- **LIB-01 and LIB-02** — Chromium reached all 750 artists in admin. The desktop and phone layouts each showed 750 unique names from both library sources with a simulated native bridge. The [device database test](../../apps/tonearm-app/src-tauri/src/device/tests.rs) covered seven pages of negative IDs. The native client opened `Wait.../one.flac` and accepted ellipses in searches while still rejecting parent paths.
- **DL-02** — The [download worker](../../apps/tonearm-app/src-tauri/src/downloads/sync.rs) tracks lyrics changes separately from audio. The [offline tests](../../apps/tonearm-app/src-tauri/src/offline_tests.rs) verified updated text after a sidecar-only edit and offline restart, unchanged audio modification time and removal after deleting the LRC.
- **HIST-01** — A mixed upload recorded the valid listen and returned the future ID in `deferredIds`. Replaying the batch recorded zero duplicates. The [outbox](../../apps/tonearm-app/src-tauri/src/history.rs) keeps deferred rows for retry. The tests advanced the clock and verified that the deferred listen counted once.
- **SCAN-01 to SCAN-03** — The [scanner tests](../../crates/tonearm-server/tests/api.rs) cover corrected and removed tags, two albums sharing one image and a same-size edit 600 ms later. A disposable upgrade through the [new migration](../../crates/tonearm-server/migrations/20270109000002_scanner.sql) kept existing analysis and reported zero audio updates on the first scan. That scan establishes fractional timestamps. Run a full scan if you suspect earlier edits hidden by whole-second timestamps or a tool that preserves file times.
- **WEB-01 to WEB-03** — In Chromium, playback at 9,999 and 10,000 tracks produced successful Connect reports. At 10,001 the [browser player](../../ui/packages/admin/src/player/queue.ts) showed the limit before opening a stream. No invalid reports followed. With recursion off, Play shuffled six direct tracks, Play in order restored their original order and Add to playlist included all seven.
- **TV-01** — With a simulated native bridge and directional keys, the built TV app offered [folder setup](../../apps/tonearm-app/src/tv/TvDeviceFolders.tsx) from Home and Settings, showed scan progress and reopened the device library after a restart. Rescan and confirmed removal worked. The Android system picker and persistent access after a reboot still need a physical TV.

### Desktop, mobile and admin

- [x] **LIB-01 · The Artists list ends after 500 names.** _Admin in Chromium, desktop and phone layouts with a simulated bridge._ Seed 750 artists across 7,500 tracks and scroll to the end. [Admin](../../ui/packages/admin/src/pages/Artists.tsx#L19) stopped at 500. Both [app layouts](../../apps/tonearm-app/src/screens.tsx#L1056) requested only `artists?offset=0&limit=500`. The server still had the other 250. **Pass when** every artist is reachable by browsing in each layout, without requiring the user to know the missing name. Include the device library in the retest.
- [x] **LIB-02 · Ordinary folder names containing consecutive dots are rejected.** _Native Rust._ Scan `Wait.../one.flac`. The direct folder API returned one track. Sending the same request through [Server::get](../../apps/tonearm-app/src-tauri/src/server.rs#L330) returned “That path isn't allowed.” The check examines the whole request including its query. **Pass when** legitimate names and search terms containing ellipses work while path validation stays intact.
- [x] **DL-02 · Old downloaded lyrics hide updated server lyrics.** _Native Rust._ In DL-01, also change the matching LRC from “Original test” to “Revised test”. After full scan and forced sync the raw server returned the revision. The online app still returned the old text because [saved lyrics take precedence](../../apps/tonearm-app/src-tauri/src/server.rs#L334). **Pass when** edits and deletions propagate to the downloaded copy. Repeat with just the sidecar changed.
- [x] **HIST-01 · One future-dated listen holds up the whole pending batch.** _Server API and native code review._ Send a valid listen and one an hour ahead. The server returned 422 and recorded neither. [Validation](../../crates/tonearm-listening/src/plays.rs#L23) allows five minutes of skew. The [native outbox](../../apps/tonearm-app/src-tauri/src/history.rs#L297) keeps sending all pending plays for that account together. **Pass when** valid plays sync once despite a bad clock, with a clear outcome for the invalid row. Check reconnect after correcting the phone clock.

### Server scanner and metadata

- [x] **SCAN-01 · Album year and genre survive tag corrections.** _Server API and SQLite._ Use a one-track album tagged 1999 and Folk. Retag to 2025 and Rock, run a full scan, then retag to 2026 and Jazz and scan again. The track reflected both changes. The album API still returned 1999 and Folk. The [album update](../../crates/tonearm-server/src/scanner.rs#L785) only fills empty values. **Pass when** the album follows the corrected tags and deliberate overrides remain intact.
- [x] **SCAN-02 · Removing the only local cover leaves a stale album image.** _Server and SQLite._ Scan a folder with `cover.jpg`, no embedded images and no online artwork. Remove the JPEG, then run incremental and full scans. The album still referenced the old artwork ID. [Artwork linking](../../crates/tonearm-server/src/scanner.rs#L558) skips an empty choice. **Pass when** the old file stops being the active cover, with any valid fallback or manual selection preserved.
- [x] **SCAN-03 · Fast same-size edits are invisible to incremental scans.** _Server API and SQLite._ Rewrite a 705,766-byte WAV with new tags and audio. Set modification times 600 ms apart in the same whole second. The incremental scan reported zero updates and the library revision stayed unchanged. A full scan read the edits. See [file change detection](../../crates/tonearm-library/src/scan.rs#L51). **Pass when** an incremental scan detects this edit on a filesystem that provides subsecond times. This happens before the download comparison in DL-01.

### Browser player

- [x] **WEB-01 · Playing a large folder breaks Connect reporting.** _Chromium, /player._ Seed 10,010 tracks under a root with a playable first file. Choose **Play folder**. The tab fetched offsets 0, 5,000 and 10,000. Audio started, then the tab submitted the entire queue three times in about nine seconds. Each report returned HTTP 400 “Invalid player state.” [Connect caps queues at 10,000](../../crates/tonearm-cast/src/connect.rs#L7) and the [browser retries](../../ui/packages/admin/src/player/connect.ts#L208) as though the server were unreachable. **Pass when** playback and remote controls agree on the queue or show a clear limit before playback. Test 9,999, 10,000 and 10,001 entries and check that invalid reports stop.
- [x] **WEB-02 · Play folder ignores the shuffle default.** _Chromium._ Put six tracks in a folder and one in a child folder. Turn shuffle on and recursion off. **Play folder** produced a Connect snapshot with the six direct IDs in order and `shuffle=false`. **Pass when** the [saved playback defaults](../library-management.md#folders-and-scans) apply once to the complete queue and an explicit choice takes priority.
- [x] **WEB-03 · Add to playlist silently omits subfolders.** _Chromium._ With the same settings, the folder showed seven tracks. **Add to playlist** offered six. The [menu](../../ui/packages/admin/src/player/ui/Menu.tsx#L23) uses the [playback-only query](../../ui/packages/admin/src/player/client.ts#L228) for all actions. The ordinary endpoint returned all seven. **Pass when** adding the folder includes all seven, as specified by the [app contract](../../apps/tonearm-app/src/bridge.ts#L346), while Play still respects recursion.

### Android TV

- [x] **TV-01 · A clean TV profile can enter an empty device library with no way to populate it.** _Built TV UI with a simulated native bridge and directional keys._ Choose **Use music on this device** on the [connection page](../../apps/tonearm-app/src/tv/TvConnect.tsx#L98). Home says “No music yet”. In [Settings](../../apps/tonearm-app/src/tv/TvSettings.tsx#L652) the library section offers a server connection, with no folder picker or scan. **Pass when** the local-only route has a usable setup path on supported TVs or clearly explains the prerequisite before entry. Verify folder permissions and persistence with a real remote.

## Performance · Measured locally

### Optimization results

The comparison uses local debug servers on loopback and the same catalogue shape as the original audit. Each time is the median of three requests. The browser pages were compared across an upgrade of the same P2 database. The upgrade retained all 100,000 tracks, passed SQLite `quick_check` and returned no foreign key errors.

| Case | Operation | P2 (`1fff6d3`) | After |
| --- | --- | ---: | ---: |
| PERF-01 | Health grouped by severity, 200,000 findings | 3,953 ms | 1,096 ms |
| PERF-01 | First 100 missing covers | 2,778 ms | 950 ms |
| PERF-02 | Root folder, 738 kB | 474 ms | 196 ms |
| PERF-02 | First 5,000 playback tracks, 4.95 MB | 944 ms | 272 ms |
| PERF-03 | Search for `Test` across all titles, limit 20 | 490 ms | 330 ms |
| PERF-04 | Mixes | 745 ms | 251 ms |
| PERF-04 | Music map | 424 ms | 177 ms |
| PERF-04 | Universe without analysed tracks | 270 ms | 92 ms |
| PERF-05 | Browser tracks, first 100 | 526 ms | 11 ms |
| PERF-05 | Browser tracks, 100 at offset 3,000 | 562 ms | 11 ms |
| PERF-05 | Browser tracks, last 100 | 1,157 ms | 72 ms |
| Reference | Artists, albums, library stats | 10 / 84 / 57 ms | 11 / 89 / 63 ms |

Run the [disposable timing test](../../crates/tonearm-server/tests/management/scale.rs) to repeat the server operations directly against the HTTP handlers. It creates its own synthetic catalogue, checks response codes and finding counts, and prints medians and byte counts. It is opt-in because it builds a large database.

```sh
cargo test --locked -p tonearm-server --test api large_library_timings -- --ignored --nocapture
```

- **PERF-01 and PERF-02** — The health overview counts before resolving examples when filters and dismissals permit. Directory ranges use a root and directory index. The scanner groups removals once per root. A scoped scan that previously exceeded 60 seconds with 99,999 missing paths elsewhere added 120 files with zero removals and errors. A simultaneous cover filter and scrolling caused no further waiting events after FLAC playback started in Chromium. A 10,001-track recursive folder was rejected before fetching the queue or opening audio. With recursion off, Play used six direct tracks and Add to playlist included all seven.
- **PERF-03** — Full-text search ranks matches once and loads metadata in batches. The broad prefix and a rare match (`99999`, 2 ms over loopback) returned the same results. Tests cover per-kind limits and identified titles.
- **PERF-04** — A second catalogue included 15,000 counted plays, favourites, 5,000 artist locations, 100,000 synthetic profiles and one excluded folder. Map pages, mixes, seeded and focused universes, and health counts matched P2 after normalizing paths and omitting scan times and arbitrary group examples. Two runs of mixes fell from 4.18–4.33 s to 646–669 ms. The focused universe fell from 1.61 s to 624–634 ms.
- **PERF-05** — At 3,000 loaded tracks in a 5,000-track catalogue, Chromium rendered 35 track rows. Desktop DOM elements fell from 105,117 to 1,344 and long tasks over 50 ms fell from 84 to zero. At 390 px wide the page had 759 elements and no long tasks. Tab and Shift+Tab crossed window boundaries, and a scrollbar jump retained the focused track. A player test started at row 2,002 and kept 998 tracks after it.
- **PERF-06** — A 10,000-track queue in the built phone UI with simulated Android events serialized about 9.9 million characters and exceeded the storage quota at startup and on every five-second update. The same startup and six position updates on the optimized build caused zero full-queue serializations and zero storage writes for resume. Rust owns checkpoints. The webview can still import a legacy save paused. The regression tests cover a fresh installation, an existing native session, a failed recovery and account isolation.

**Still to measure on hardware** — Upgrade a copy of the real TrueNAS catalogue. Check health with dismissed findings, time to first audio on phone Wi-Fi and search while typing. The 5,000-track response still transfers 4.95 MB. Check scrolling and screen readers on a low-memory phone, then restart Android offline with a large queue and verify paused recovery and position.

### Original measurements

**Use these as baselines for a repeat test.** The server was a debug build on loopback. SQLite had 100,000 synthetic tracks in 10,000 folders with 10,000 albums and artists, one credit per track, and no artwork, lyrics or analysis. Each time is the median of three sequential requests. Missing data deliberately makes library health a heavy workload. Production NAS latency, actual audio underruns and memory limits remain unmeasured.

| ID | Operation | Observed | What to check next |
| --- | --- | --- | --- |
| PERF-01 | Library health grouped by severity, then filtered to 100 missing covers | 4,190 ms and 2,883 ms | The [health query](../../crates/tonearm-server/src/api/maintenance/health.sql#L3) builds a full library snapshot. Time a filter change while a scan and playback run together. |
| PERF-02 | Open root, then request the first 5,000 playback tracks | 517 ms for 738 kB, then 975 ms for 4.95 MB | Count pages and time to first audio on phone Wi-Fi. The browser builds the complete folder queue before starting. Include WEB-01. |
| PERF-03 | Broad search matching every title, limited to 20 results | 515 ms | Compare a rare match with a short common term. Measure typing latency and concurrent requests on a slow connection. |
| PERF-04 | Mixes, music map and universe | 774 ms, 433 ms and 284 ms | Compare cold and warm runs with real listens, artist locations and audio analysis. |
| Baseline | First 100 artists, first 100 albums, library stats | 10 ms, 95 ms and 63 ms | Rerun alongside the slower operations to distinguish general server load from individual queries. |

- [x] **PERF-05 · Browser track rows accumulate during scrolling.** _Built /player in Chromium._ With 5,000 tracks, repeatedly scroll to the end of the current list. At 100 loaded rows there were 3,617 DOM elements. At 3,000 rows there were 105,117. The browser recorded 90 main-thread long tasks in about 16 seconds, the longest 326 ms. See [row rendering](../../ui/packages/admin/src/player/ui/parts.tsx#L126) and [pagination](../../ui/packages/admin/src/player/ui/data.ts#L111). **Retest** with steady scrolling, keyboard navigation, queue changes and playback on a low-memory phone. DOM growth alone does not establish a memory leak.

## P3 · Compatibility and release cleanup

### P3 fixes and regression evidence

- **SCAN-04** — The scanner, live endpoint and device library share the [extension order](../../crates/tonearm-library/src/lyrics.rs). All eight capitalizations passed incremental tests. A running Linux server also passed full rescans with `01.song.flac`, duplicate sidecars and removal. With several matching files, lowercase takes priority over uppercase, followed by mixed case.
- **DOC-01** — Checked the built [privacy page](../../apps/site/src/pages/Privacy.tsx) for ListenBrainz, Discord, Discogs, AcoustID and private podcasts. Live account revocation still needs testing.
- **DOC-02** — The [TV guide](../android-tv-ui.md) describes the current shell. Checked internal links and the published container manifests. At verification, `0.1.5-nvidia` and `latest-nvidia` both resolved to `sha256:43f024bb465ab89fadf783c270f8774f672eb2d691bad000fb9b48e24efb3014` for amd64. This is a registry check. GPU playback still needs hardware.
- **PKG-01** — The [Arch generator](../../packaging/arch/release.sh) matched the v0.1.5 source archive to commit `10d0438`. Arch's `makepkg --verifysource` accepted the pinned archive and rejected a corrupted copy. The static download page linked the verified recipe alongside five installers. Future tags publish their own recipe. Check the first release upload and a clean installation.
- **CI-01** — The [Android script](../../scripts/test-android.sh) ran 35 app tests per variant on a checkout without generated files. The USB clock executable, four reader tests and one Home Assistant integration test passed locally. The edited workflows passed actionlint. Both new jobs passed in [GitHub Actions on `b4b4b54`](https://github.com/Azazel55605/tonearm/actions/runs/53144599488).

Workspace regression checks passed with 717 Rust tests (11 ignored by default), 929 UI tests and four version script tests. Formatting, Clippy, lint, token checks, type checking and frontend builds passed.

### Original P3 findings

- [x] **SCAN-04 · Mixed-case lyric extensions are inconsistent.** _Server API on Linux._ Rename a matching sidecar from `.lrc` to `.Lrc` and then `.LRC`. The lyrics endpoint returned 200, 404 and 200 respectively. Full rescan also missed `.Lrc`. Compare the [server scanner](../../crates/tonearm-server/src/scanner/changes.rs#L67) with [device matching](../../apps/tonearm-app/src-tauri/src/device/storage.rs#L27). Decide which case variants both libraries should accept.
- [x] **DOC-01 · The public privacy page omits several optional integrations.** The [site](../../apps/site/src/pages/Privacy.tsx#L42) says play history stays on the server. [ListenBrainz sharing](../integrations.md#listenbrainz) can send server plays and opted-in device listens. Reconcile this wording and the list of destinations with Discord presence, Discogs, AcoustID fingerprints and private podcast subscriptions. This is a documentation discrepancy. Consent and revocation tests with real accounts remain open.
- [x] **DOC-02 · Setup instructions contain obsolete references.** The [TV handoff](../android-tv-ui.md) describes a temporary re-export although the TV shell exists. The [manual checklist](manual-checklist.md#app-skeleton-on-devices) links to a removed heading in [development](../development.md#desktop-and-mobile-app). The [NVIDIA setup example](../../README.md#nvidia-acceleration-in-docker) still uses a 0.1.0 pin. Verify the intended example against the published image before a release.
- [x] **PKG-01 · The tagged Arch recipe skips the archive checksum.** The [release PKGBUILD](../../packaging/arch/tonearm/PKGBUILD#L16) still has `sha256sums=('SKIP')` and mentions a manual `updpkgsums` step. Check the actual release tarball and ensure the distributed recipe contains its matching checksum.
- [x] **CI-01 · Some working tests sit outside the main CI run.** [CI at the time](../../.github/workflows/ci.yml) covered Rust, Windows checks, dependency checks, UI and Docker. It did not exercise the app's two Android unit-test variants, the USB clock test, the [reader](../../integrations/reader/test_reader.py) or [Home Assistant](../../integrations/home-assistant/tests/test_integration.py). The generic Gradle `testDebugUnitTest` run here only exercised dependencies. Use the actual variant task names below when verifying coverage.

## Code review · Local results

- **TV-02** — [TV Settings](../../apps/tonearm-app/src/tv/TvSettings.tsx) now has an Offline mode switch. Library shows Downloads for a saved account, and the offline Home page links directly to them. A [native test](../../apps/tonearm-app/src-tauri/src/offline_tests.rs) opened a completed file after an offline restart, rejected another account and reconnected without losing the file. In Chromium, simulated remote keys opened Downloads, started a track and returned from Streaming to Settings to reconnect. The bridge was simulated. Repeat with a [TV remote](manual-checklist.md#android-tv-interface).
- **CTL-03** — Reproduced the stale stream against a running server. [Desktop](../../apps/tonearm-app/src/usePlayer.ts) and [Android](../../apps/tonearm-app/src-tauri/src/android/media.rs) now close the last reported server stream when switching to device music. The [native reporter](../../apps/tonearm-app/src-tauri/src/server.rs) uses the previous server ID and keeps device track details private. Playing and paused entries disappeared on the next admin read. A delayed Stop left local playback alone. A server that cannot be reached still clears stale entries by timeout.
- **CLEAN-01** — Removed the unused `mini_toggle` command. The tray and `--mini` still use the internal toggle. The library suite passed with and without the `testing` feature after moving `tempfile` to test dependencies only. The [booklet reader](../../apps/tonearm-app/src/reader.tsx) loads the PDF.js runtime and adapter separately and starts reading the file in parallel. The 500 kB build limit is unchanged. Chromium requested no PDF assets at app or TV startup. Opening a two-page test PDF on TV fetched the reader and worker once, rendered both pages, zoomed and closed. The change improves caching and keeps the initial download deferred. The full reader is about the same size.

The full UI run also caught a race in [music cards](../../apps/tonearm-app/src/CardsUi.tsx). Opening Change card before its preview arrived treated the music as missing. [Regression tests](../../apps/tonearm-app/src/musicCardsUi.test.tsx) now hold the preview open, then verify editing an existing label and replacing unavailable music.

The follow-up run passed 719 Rust tests (11 ignored by default), 936 UI tests, four version script tests and 35 JVM tests per Android variant. The ARM64 Android Rust check, workspace formatting, Clippy, lint, type checks, tokens and production frontend builds passed. The browser checks used a simulated TV bridge and a local server. The remaining [installed-device checks](manual-checklist.md) are open.

### Original review findings

- [x] **TV-02 · Offline mode points to a missing control.** [TV Streaming](../../apps/tonearm-app/src/tv/TvStreaming.tsx#L242) directs the listener to disable offline mode in Settings. The TV screen has no corresponding switch, and [the shell](../../apps/tonearm-app/src/tv/TvApp.tsx#L118) selects the device library in that state. Start with a retained offline profile, verify access to existing downloads and check whether the remote can get the TV online without signing out.
- [x] **CTL-03 · Switching from server music to device music may leave an old admin stream.** [Native reporting](../../apps/tonearm-app/src/usePlayer.ts#L322) returns early for a missing track or a negative ID. Test switching while playing and paused, then watch Now streaming until the normal 45-second or 15-minute timeout. A completed switch should retire the original stream immediately.
- [x] **CLEAN-01 · Check unused bridge surface and build warnings.** [mini_toggle](../../apps/tonearm-app/src-tauri/src/desktop/mod.rs#L263) is registered with no in-tree UI caller found. The [mini-player bridge](../../apps/tonearm-app/src/miniBridge.ts#L56) uses `mini_show`. Cargo also warned twice about `tempfile` in [tonearm-library](../../crates/tonearm-library/Cargo.toml#L24), which has both fixture and test uses. Vite flagged a 500.08 kB PDF chunk. Check feature combinations and first booklet load before classifying these as dead code or startup costs.

## What passed in the original audit

| Area | Evidence and limits |
| --- | --- |
| Rust | Formatting and workspace Clippy passed. `cargo test --workspace --locked` passed 699 tests with 10 ignored by default. Four of those passed separately using a private D-Bus session, a silent PipeWire sink, the public Berlin weather example and a public artist placement example. |
| Web and app code | Token checks covered 15,294 contrast pairs. Version checks, lint, type checks and production web builds passed. The suites passed 240 design, 517 app, 112 admin and 42 site tests, plus four version-script tests. |
| Android and USB | 35 JVM tests passed on each of `:app:testArm64DebugUnitTest` and `:app:testX86_64DebugUnitTest`. Both variants exercise the same suite. The host USB clock test passed. No APK was installed in this run. |
| Recovery | A backup preview and restore to a fresh directory preserved playlist entries. Database integrity and foreign keys passed. A server killed partway through a separate 1,251-track scan marked the interrupted job failed, recovered all 1,251 on restart and kept the playlist. A replacement empty mount preserved the library and raised a warning that cleared on reattachment. |
| Library and permissions | Confirmed folder move review and relinking, playlist unavailability and relinking at the original path, a stale playlist edit returning 409, and isolation of a private playlist from another account. Valid prefix and suffix ranges returned 206 and invalid ranges returned 416. |
| Browser and kiosk | Played generated audio in muted Chromium. A paired kiosk accepted load, pause, seek, play, next, volume and stop. It rejoined after disconnect and returned to pairing after revocation. These checks cover state and requests. Audible sync remains a hardware check. |
| Native app | Three extra Rust probes in a disposable copy exercised the actual download worker, source reader and request bridge against a temporary server. They reproduced issues above. Their code was kept outside the project. Desktop, phone and TV screen checks used the built UI with simulated native commands. |
| Integrations | Four reader tests and one Home Assistant integration test passed locally. The latter used a local fixture and emitted six dependency warnings. No live home automation or personal service accounts were used. |

## Next test sessions before 2.0

These are coverage gaps. Keep them separate from the issue count. Record the server and app commits, device, route, media format, expected and actual behaviour and a redacted diagnostics timeline for each new failure.

1. **Real library and recovery.** Upgrade a disposable copy of the TrueNAS database and read-only mounts from the last published version. Compare accounts, folder rules, artwork, CUE offsets, manual map pins, saved queues and playlist versions. Restore with the matching image. Repeat the ID and download cases after a folder move, a remount and a rollback.
2. **Phone and desktop continuity.** Lock Android for 30 minutes during high-rate playback and downloads. Change networks, interrupt a folder refresh, restart offline and reconnect. Verify manual pins, the shared dynamic budget, charging limits, offline booklets, lyrics, bookmarks and queued plays. Test LDAC, direct USB, DAC removal, headphone resume, scenes, timers, alarms, widget, lock screen, tray and mini player.
3. **Shared playback and audio quality.** Run two accounts and identically named players. Test handoff, revoke control during playback, votes, multi-room drift, queue edits, crossfade, normalization and Signal Path. Check Sonos, Cast, UPnP and Sendspin. On the TV, add a folder with the system picker, reboot, rescan and remove it using the remote. Verify actual HDMI channel order, stereo fallback and AC-3. Run 1080p60 and 4K60 reactive video with Govee, scans and map placement for 30 minutes. Both NVENC tests remain open.
4. **Personal data and services.** Test revoking ListenBrainz, Discord, online metadata and weather during an active request. Verify account separation, private podcast links, history pause, manual origin corrections, card ownership, QR/NFC routing and reader revocation. The four remaining opt-in service tests cover public radio/archive sources, ORF/ARD replays, combined metadata services and an authorized YouTube Music sample.
5. **Discovery and daily use.** Exercise endless mixes, smart rules, provider queues, playlist collaboration, lyric search, chapters, A–B loops, credits, PDF booklets, map placement, long soundscape timelines and visualizers on a real library. Compare mobile, desktop, browser and TV where supported. Record cold launch, battery, memory and recovery after an overnight run.
6. **Distribution and accessibility.** Update a signed Android install without clearing data. Repeat on TV with the remote and Android Auto with the DHU. Test Windows and Linux packages, keyboard-only navigation, screen readers, large text, reduced motion, narrow screens and rotation. Verify clean installation and upgrade of the Home Assistant integration.

### Known scope boundaries

- [Browser playback](../browser-player.md#outputs) currently omits local tab listening history. Its [documented exclusions](../browser-player.md#server-contract) also cover external provider playback, offline downloads and native DSP. Decide whether browser listening should contribute to stats before advertising parity.
- [TIDAL](../providers.md#tidal) still depends on application credentials and device access. Account-only full-track playback remains unresolved.
- [Home Assistant Marketplace validation](../PLAN.md#phase-24--home-assistant-and-music-cards), [advanced audio](../PLAN.md#phase-11--advanced-audio) and [candidate hardware integrations](../PLAN.md#phase-26--additional-integrations) remain separate roadmap work.
