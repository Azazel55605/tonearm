# Receivers Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move cast receivers out of the output list into their own Receivers screen with status badges and a per-receiver page that becomes the remote control.

**Architecture:** `tonearm-cast` gains a reachability check (`Device::check`). The server caches checks for saved receivers and returns them with the list. The app checks receivers it found itself. The design package gets receiver status tokens and a badge. The app gets a Receivers list, a receiver page and new navigation entries; `CastOutputs.tsx` is replaced.

**Tech Stack:** Rust (tonearm-cast, axum server, Tauri commands), React 19 + TypeScript, design tokens (`tokens.json` → `build-tokens.ts`).

## Global Constraints

- Spec: `docs/superpowers/specs/2026-12-10-receivers-design.md`.
- Statuses: `playing | available | busy | offline | unknown`; UI labels "Playing", "Available", "In use", "Offline", "Unknown" ("Checking…" before the first check).
- Server checks are cached for 15 seconds, one check per receiver at a time.
- Status colours come from `color.receiver.*` tokens and always sit next to a text label.
- Copy: plain, sentence case, verbs that say what happens.
- Rust: clippy pedantic with `-D warnings`; UI: `pnpm lint && pnpm typecheck && pnpm test`.
- Signal Path JSON is unaffected. Receiver JSON (`Saved`) is public API: change the Rust type and the TS type together.

---

### Task 1: Reachability check in tonearm-cast

**Files:**
- Modify: `crates/tonearm-cast/src/lib.rs` (add `Availability`, `Device::check`)
- Modify: `crates/tonearm-cast/src/upnp.rs` (add `Renderer::availability`)
- Modify: `crates/tonearm-cast/src/chromecast.rs` (add `availability(status: &Value)`)
- Modify: `crates/tonearm-cast/src/testing.rs` (let tests set the transport state)
- Test: `crates/tonearm-cast/src/lib.rs` tests module, `chromecast_tests.rs`

**Interfaces:**
- Produces: `pub enum Availability { Available, Busy, Offline }` (serde camelCase, ToSchema) and `pub fn Device::check(&self) -> Availability` (blocking).

- [ ] Step 1: Test: a stopped loopback renderer is `Available`; after `Play` it is `Busy`; an unused port is `Offline`. Chromecast mapping: `{"status":{"applications":[]}}` → Available; an app with `"isIdleScreen":true` → Available; any other app → Busy.
- [ ] Step 2: Run `cargo test -p tonearm-cast --features testing` and see it fail.
- [ ] Step 3: Implement. UPnP: `Renderer::probe(address)` then `GetTransportInfo`; PLAYING/PAUSED_PLAYBACK/TRANSITIONING → Busy, else Available; any error → Offline. Chromecast: `Connection::connect` + `receiver_status()`, then the pure mapping; any error → Offline.
- [ ] Step 4: Run the tests and clippy; they pass.
- [ ] Step 5: Commit `feat(cast): check whether a receiver is reachable and free`.

### Task 2: Server status cache and check endpoint

**Files:**
- Modify: `crates/tonearm-server/src/api/casting.rs`
- Modify: `crates/tonearm-server/src/api/mod.rs` (route)
- Test: `crates/tonearm-server/tests/casting/hosted.rs`

**Interfaces:**
- Consumes: `Device::check`, `Availability`.
- Produces: `Saved { id, device, active, status: ReceiverStatus, checked_at: Option<i64>, last_seen: Option<i64> }` (JSON `status`, `checkedAt`, `lastSeen`, Unix ms). `ReceiverStatus = Playing | Available | Busy | Offline | Unknown`. `POST /cast/devices/{id}/check` → `Saved` (stream scope).

- [ ] Step 1: Test: after saving the test renderer, `POST …/check` returns `available` with `lastSeen` set; once a session plays, the list says `playing`.
- [ ] Step 2: Run it and see it fail.
- [ ] Step 3: Implement. `Casting.status: Mutex<HashMap<i64, Checked>>`, where `Checked { availability, checked_at: Instant, checked_ms: i64, last_seen: Option<i64>, running: bool }`. The list endpoint computes `playing` from active hosts and otherwise uses the cache, spawning `spawn_blocking(check)` for entries that are missing or older than 15 s and not running. The check endpoint awaits a fresh check.
- [ ] Step 4: `cargo test -p tonearm-server`, clippy and the OpenAPI snapshot (if any) pass.
- [ ] Step 5: Commit `feat(server): saved receivers report whether they are free`.

### Task 3: App check command

**Files:**
- Modify: `apps/tonearm-app/src-tauri/src/casting.rs` (add `cast_check`), `lib.rs` (register)
- Modify: `apps/tonearm-app/src/castBridge.ts` (`cast.check`, `cast.checkSaved`)

**Interfaces:**
- Produces: `cast.check(device: Receiver): Promise<"available" | "busy" | "offline">` and `cast.checkSaved(id: number): Promise<SavedReceiver>`.

- [ ] Step 1: Add the command (`spawn_blocking(move || device.check())`) and the bridge functions.
- [ ] Step 2: `cargo clippy -p tonearm-app` and typecheck pass.
- [ ] Step 3: Commit together with Task 5 (the bridge has no UI of its own).

### Task 4: Receiver status tokens and badge

**Files:**
- Modify: `ui/packages/design/tokens.json` (`color.receiver`, light theme values, contrast groups)
- Regenerate: `pnpm tokens`
- Modify: `ui/packages/design/src/components/ReceiverAddress.tsx` (types: `ReceiverStatus`, `SavedReceiver` fields)
- Create: `ui/packages/design/src/components/ReceiverStatus.tsx` (`ReceiverStatusBadge`, `receiverStatusLabel`, `receiverOrder`)
- Modify: `ui/packages/design/src/styles/components.css` (`[data-receiver-status]` colours)
- Modify: `ui/packages/design/src/index.ts` (exports)
- Modify: `docs/design/design-language.md` (colour rule)
- Test: `ui/packages/design/src/components/receivers.test.tsx`

**Interfaces:**
- Produces: `type ReceiverStatus = "playing" | "available" | "busy" | "offline" | "unknown"`; `ReceiverStatusBadge({ status, checked })`; `receiverStatusLabel(status, checked): string`; `receiverRank(status): number` (0 playing … 4 offline).

- [ ] Step 1: Test the labels ("In use" for busy, "Checking…" for unknown before the first check) and that the badge has a dot and text.
- [ ] Step 2: Implement, regenerate tokens, and run `pnpm tokens:check` (contrast must pass in both themes).
- [ ] Step 3: Commit `feat(design): receiver status colours and badge`.

### Task 5: Receivers screen, receiver page and navigation

**Files:**
- Create: `apps/tonearm-app/src/Receivers.tsx` (`ReceiversScreen`, `ReceiverPage`, `useReceivers`)
- Delete: `apps/tonearm-app/src/CastOutputs.tsx`
- Modify: `apps/tonearm-app/src/screens.tsx` (`OutputList` loses cast sections, gains `onReceivers` row; new `OutputHub` for mobile)
- Modify: `apps/tonearm-app/src/TonearmApp.tsx` (screens `receivers`, `receiver`, `outputs`; sidebar item; mobile Output tab → hub; player bar output label)
- Modify: `apps/tonearm-app/src/app.css`
- Test: `apps/tonearm-app/src/receivers.test.tsx`

**Interfaces:**
- Consumes: `cast.saved`, `cast.check`, `cast.checkSaved`, `CastRoute` (`target`, `busy`, `choose`, `leave`, `stop`, `setVolume`, `volume`), `ReceiverStatusBadge`, `receiverRank`.
- Produces: `type ReceiverEntry = { target: Target; status: ReceiverStatus; checked: boolean; lastSeen: number | null; source: "server" | "app" }`; `ReceiversScreen({ route, onOpen })`; `ReceiverPage({ entry, route, queue, track, onCheck })`.

- [ ] Step 1: Tests: rows sort in use → playing → available → busy → unknown → offline; the page shows Play here / Join / Take over / Stop playback by state; Take over asks for confirmation first.
- [ ] Step 2: Implement the screens and navigation, and remove `CastOutputs`.
- [ ] Step 3: `pnpm lint && pnpm typecheck && pnpm test` pass.
- [ ] Step 4: Commit `feat(ui): receivers get their own screen and page`.

### Task 6: Docs and manual checks

- [ ] Add a "Receivers" section to `docs/testing/manual-checklist.md`. This is a file with uncommitted user edits, so stage only the new hunk.
- [ ] Commit `docs: manual checks for receivers`.
