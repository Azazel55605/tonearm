# Testing before 2.0

Start with recovery and playback continuity. A lost playlist, a broken
upgrade, playback on the wrong output or data sent after consent is revoked
has a higher cost than a missing artist pin. Use the
[manual checklist](manual-checklist.md) for individual steps. An unchecked
box means evidence is still needed. Record reproducible issues in
[bugs and improvements](bugs-improvements.md).

## First pass on the development build

| Area | Verified locally | Still to check |
| --- | --- | --- |
| Upgrade | A database populated at the v0.1.5 schema migrated through the intervening versions and reopened twice. Playlist entries with a CUE offset, a favourite, a play and a pre-existing map correction survived. Foreign keys and database integrity passed. | Upgrade a copy of the TrueNAS catalogue with its actual folder mounts. Compare counts, permissions and user settings. |
| Artist placement | Against live services, a name search filled Portishead's Bristol location and the batch placed a tagged Radiohead in Abingdon. Both appeared in the browser player. Temporary service failures occurred during this test. | Run on a representative collection. Check the first 20 automatic matches against known origins, then sample each ambiguous or failed case. |
| Scale | In a local in-memory SQLite exercise with 100,000 synthetic track rows and 10,000 artists, the first pass queued 10,000 and a repeat scan queued zero unchanged review cases. No bulk online requests were made. | Measure server CPU, network calls and playback stability during a large scan and recovery after restarting the container. |
| Admin and player | A breakpoint change used to close a placement draft. The corrected form kept the source and both coordinates through a desktop to phone resize. Admin and player used separate browser sessions. | Check an actual phone keyboard, tablet rotation, TV remote and a second signed-in account. |
| Desktop | Linux media controls published metadata to a private D-Bus session. The audio test wrote to a silent PipeWire sink. | Validate playback and output switching with real devices. |

The retained regression tests are in
[upgrade.rs](../../crates/tonearm-server/tests/upgrade.rs),
[placement.rs](../../crates/tonearm-server/src/enrichment/tests/placement.rs)
and [ArtistOrigins.test.tsx](../../ui/packages/admin/src/pages/ArtistOrigins.test.tsx).
The opt-in live test uses a fixed public artist. Busy providers can fail
independently of the deterministic local tests.

```sh
cargo test --locked -p tonearm-server --test upgrade
cargo test --locked -p tonearm-server --lib tests::placement
pnpm --filter @tonearm/admin test src/pages/ArtistOrigins.test.tsx src/App.test.tsx
cargo test --locked -p tonearm-server --lib public_artist_placement -- --ignored
```

## Next test sessions

| Order | Session | What would warrant a fix |
| --- | --- | --- |
| 1 | [TrueNAS upgrade and recovery](manual-checklist.md#library-management-and-recovery). Use an isolated copy with a read-only music mount. Take a backup, upgrade, interrupt a rescan, restart and restore into a separate test directory. Keep the matching server image for each snapshot. | Missing accounts, changed permissions, lost library links, duplicate playlists, credentials in a snapshot or failure to restore with the matching schema. |
| 2 | [Playback continuity](manual-checklist.md#playback-continuity-and-diagnostics) and [downloads](manual-checklist.md#dynamic-downloads). On Android, lock the screen for 30 minutes, change networks, unplug the DAC, reconnect headphones and restart the app offline. Try a partially downloaded folder that gained a track. | Audio slows or drops, resumes on speakers unexpectedly, restarts unpaused, loses its place or evicts a manual download. |
| 3 | [Shared listening](manual-checklist.md#shared-listening) and [browser playback](manual-checklist.md#browser-player). Hand off between phone, desktop and browser. Change the queue from a second controller, disconnect it and revoke control. Try Sonos, Cast and UPnP. | Two outputs start unintentionally, stale controls still work, a track is counted twice or the session cannot recover after disconnection. |
| 4 | [Living room and surround](manual-checklist.md#soundscapes-and-surround). Compare HDMI channel checks, stereo fallback, album playback and a full timeline. Run reactive video for 30 minutes while automatic placement and a scan run. | Wrong channel order, clipping, regular buffering, a blank receiver or Signal Path reporting a route the receiver did not get. |
| 5 | [Online metadata](manual-checklist.md#online-metadata), [integrations](manual-checklist.md#additional-integrations) and [map and weather](manual-checklist.md#phase-28-soundscapes-and-visuals). Revoke access mid-request and repeat with a second account. | Requests continue after opt-out, private locations reach saved mixes, a shared result overwrites a manual correction or one account sees another's private data. |
| 6 | [Distribution and devices](manual-checklist.md#android-releases). Install over the previous signed app, try Android TV, Auto and the Windows and Linux packages. Repeat on a clean profile. | Signing or migration failures, broken controls, unexpected permission prompts or a first launch that needs a reset. |

For a failure, capture the app and server commits, platform, device, route,
input format, steps, expected result and actual result. Include the
diagnostics timeline around the failure where available. Remove credentials,
precise locations and private subscription links before sharing logs.
Keep deferred features such as [advanced audio](../PLAN.md#phase-11--advanced-audio)
separate from regressions in released behaviour.
