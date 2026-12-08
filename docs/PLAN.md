# Tonearm — Project Plan

Status: **Phase 1 complete.** This document describes the intended
architecture, the reasoning behind deviations from the initial sketch, and the
phased delivery plan with acceptance criteria. Individual decisions will be
recorded as Architecture Decision Records in [`docs/adr/`](adr/).

## 1. Goals

1. **Server** — a self-hosted, Dockerised service (NAS or any Linux host) for
   library management, streaming and administration through a web UI.
2. **Apps** — desktop (Linux, Windows, macOS) and mobile (Android, iOS), built
   on a shared Rust core with one design language and as much shared code as
   possible.
3. **Playback** — every app can play local files, stream from a Tonearm server,
   and send playback to network renderers.
4. **Audio quality** — broad format support including hi-res PCM (up to
   32-bit / 384 kHz) and DSD. Bit-perfect output is a first-class feature.
5. **Network output** — UPnP/DLNA and Chromecast first; AirPlay and others later.

## 2. Architecture

```
tonearm/
  crates/
    tonearm-core/      # domain models, API types (serde), errors, Signal Path types
    tonearm-library/   # scanner, tag + CUE parsing, artwork, folder watcher
    tonearm-engine/    # decode, resample, DSP, output trait, signal-path reporting
    tonearm-client/    # typed API client for the server
    tonearm-cast/      # UPnP/DLNA + Chromecast discovery and control
    tonearm-server/    # axum server binary
  apps/
    tonearm-app/       # app shell (desktop + mobile) — framework pending spike
  ui/
    packages/design/   # design tokens + shared React components
    packages/admin/    # server web admin UI
  docker/  docs/  .github/workflows/
```

### Server
Rust, axum, tokio, SQLite via sqlx (WAL mode, FTS5 search), `lofty` for tags,
CUE sheet support, artwork extraction and caching, filesystem watcher plus
scheduled scans, mDNS announcement. Original files are streamed with HTTP Range
support; optional transcoding profiles serve limited devices (e.g. Chromecast).
A documented REST + WebSocket API (OpenAPI), later an OpenSubsonic-compatible
layer and optionally a UPnP MediaServer.

### Engine
`symphonia` for decoding, with additional decoders where needed (Opus,
WavPack, APE, DSF/DFF with DSD→PCM and DoP). `rubato` for resampling, used only
when the device cannot accept the native rate. Gapless playback; ReplayGain
and EQ are off by default and fully bypassed when disabled. Output through
`cpal` where sufficient, with platform-specific exclusive paths (WASAPI
exclusive, CoreAudio rate switching / hog mode, ALSA `hw:` and PipeWire,
Android AAudio with USB bit-perfect mode). All platform audio code sits behind
a trait so the engine is testable with a mock output.

### Signal Path (signature feature)
The engine emits a structured, per-stage report —
**Source → Transport → Decoder → Processing → Output** — where each stage has a
status (**BitPerfect / Modified / Problem / Unknown**) and records both the
*configured* value (what the user set) and the *reported* value (what the
OS/device says). The UI renders it live.

### Casting
Both the apps and the server can act as controller. UPnP/DLNA first (SSDP
discovery, AVTransport / RenderingControl), then Chromecast (CASTv2). The
server can host a cast session so playback continues when a phone sleeps.
Later: device handoff, AirPlay, Sonos.

### Docker
Multi-stage, multi-arch (amd64 + arm64), small final image, non-root with
PUID/PGID support, music mounted read-only at `/music`, state at `/config`,
healthcheck endpoint, example `docker-compose.yml`, configuration via file and
environment variables.

## 3. Deviations from the initial sketch

| # | Decision | Rationale |
|---|---|---|
| R1 | Add a **`tonearm-library`** crate (scanner, tags, CUE, artwork, watcher) shared by server and app. | The desktop app must also index local folders; one implementation, tested once. |
| R2 | **Audio never passes through a webview.** The UI sends commands and receives state / Signal Path events; decode and output run on a dedicated Rust thread. `tonearm-engine` has no UI-framework dependency. | Webview audio cannot be bit-perfect, and it keeps the app shell replaceable. |
| R3 | **App-shell decision deferred.** Tauri 2 is the provisional choice. A time-boxed spike at the start of Phase 2 must prove: background playback with media session / lock-screen controls driving the Rust engine; Android 14+ bit-perfect USB output; iOS background audio session. If it fails, alternatives (Dioxus, Slint with native shims) are evaluated in an ADR. | Phases 0–1 do not depend on the shell; decide with evidence. |
| R4 | **Signal Path types live in `tonearm-core` from Phase 0**, together with an ADR for the engine `AudioOutput` trait: an output negotiates a format and returns what the OS/device reported; every stage contributes its own report entry. | The engine API is designed around the Signal Path from day one. |
| R5 | **Transcoding uses ffmpeg as a subprocess**, never linked. | Process separation keeps LGPL/GPL obligations simple and isolates crashes. Documented in an ADR. |
| R6 | **OpenAPI generated from handlers** (e.g. `utoipa`); admin UI types generated from the spec. | One source of truth; guarantees everything the admin UI does is available via the API. |
| R7 | **Docker: static musl binary on Alpine** with a small privilege-dropping entrypoint; cross-compiled on the build platform instead of emulated. | Distroless cannot drop privileges for PUID/PGID; cross-compiling is much faster than QEMU. |
| R8 | **CUE tracks:** first-party clients receive the whole file plus start/end offsets; third-party and cast targets get a server-side cut. | A byte range of a compressed image file is not a valid standalone track. |
| R9 | **Watcher is best-effort; scheduled incremental scans are the guarantee.** | inotify is unreliable on network mounts (NFS/SMB) and some container volume setups. |
| R10 | **Test audio is generated** (sine/noise via script), never real recordings. Only small fixtures are committed. | No copyright concerns, small repository. |

## 4. Phases

### Phase 0 — Foundations ✅
Also delivered: the cross-product design language (smoked-acrylic glass,
ADR 0008, `docs/design/design-language.md`) with a component library and
gallery, an admin UI shell, and a container image with a health endpoint.
Since then: album-derived colour and motion (ADR 0009), Now Playing views
with lyrics, queue and details, the server's Now streaming view, and an app
skeleton (`apps/tonearm-app`, Tauri 2) for Linux and Android that runs the
interface on sample data. The skeleton gives the Phase 2 app-shell spike
something to measure on real devices; it has no audio.

**Tasks:** Cargo workspace and crate skeletons; `rust-toolchain.toml`,
`rustfmt.toml`, `deny.toml`; pnpm workspace for `ui/packages/*` (Vite, React,
TypeScript, ESLint); `CLAUDE.md` with conventions and commands; ADRs (monorepo
layout, app shell, engine + Signal Path, database, transcoding/ffmpeg
licensing, Docker image, auth); `tokens.json` with a generator producing CSS
variables, a TypeScript module and Rust constants, plus an automated WCAG AA
contrast check; GitHub Actions (fmt, clippy `-D warnings`, tests, cargo-deny,
UI lint/typecheck/test, Docker build); license; Signal Path types in core.

**Acceptance criteria**
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` and `pnpm -r lint typecheck test` pass.
- Token generation is deterministic; CI fails on drift or on an AA contrast failure.
- Each ADR states status, context, decision and consequences.

### Phase 1 — Server MVP ✅
**Tasks:** SQLite schema with migrations (library roots, files, tracks, albums,
artists, artwork, users, API tokens, sessions, scan jobs, settings, FTS5
index); incremental multi-root scanner as a background job with progress over
WebSocket; tag, CUE and artwork parsing with thumbnail cache; REST API (browse,
search, Range streaming, artwork, scan control, user management, health,
OpenAPI document); authentication (argon2 passwords, session tokens, scoped
API tokens stored hashed, admin/user roles); TOML config with environment
overrides; mDNS announcement; Dockerfile and compose example; minimal admin UI
(login, library, scan status, users) embedded in the binary.

**Acceptance criteria**
- Unit tests for tag parsing, CUE edge cases (multi-file, pregap), artwork
  priority, incremental rescans (change, delete, no-op).
- An API integration test against a temporary database and generated fixtures:
  login → scan → browse → search → Range stream with byte-exact verification.
- `docker compose up` yields a healthy container whose `/config` files are
  owned by the configured PUID/PGID.

**Added after Phase 1:** browsing the library by folder (`/library/folders`,
the admin Folders tab); excluded subfolders per library folder; a folder picker
over the server's disk (`/server/folders`) so several library folders can be
added without typing paths. Manual checks are in the checklist.

### Phase 2 — Engine + desktop app
App-shell spike and ADR; engine core (decode, gapless, mock output, golden-file
tests proving samples out == samples in when no processing is enabled); Linux
bit-perfect output (ALSA `hw:`, then PipeWire); Signal Path report and UI;
output-device selection; browsing the server library (albums, artists and
folders); then Windows and macOS outputs.

**Progress:** engine core done: symphonia decoding, a player thread with a
gapless queue, CUE ranges, sample-exact seeks and a Signal Path per track,
with golden tests for WAV, FLAC, ALAC, AIFF and MP3 (`crates/tonearm-engine/tests`).
ALSA output: `hw:` devices listed per card, bit-exact container formats
(S16, S32, S24_3), no plugin resampling, reported rate/format in the Signal
Path; tested against ALSA's `null` device in CI, opening real hardware checked
on one machine (no playback yet). Desktop app wired up: connect to a server,
browse albums, folders and search, stream original files to the engine
(Range requests, bit-perfect end-to-end test), choose the output device, live
Signal Path. Next: PipeWire output, then Windows and macOS outputs.

### Phase 3 — Mobile
Android first (USB DAC path, background playback, media session), then iOS
(CarPlay later).

### Phase 4 — Casting
UPnP/DLNA, then Chromecast, then server-hosted cast sessions.

### Phase 5 — Extras
OpenSubsonic layer, DSD/DoP, EQ, offline downloads, lyrics, handoff, AirPlay.

## 5. Design language
Dark, calm, understated, technical. Warm near-black base (around `#141312`),
soft glow derived from album art, generous spacing, restrained accents. Status
colours (green / orange / red / grey) are reserved for the Signal Path. Plain,
precise copy. `tokens.json` is the single source of truth. Core components:
player bar, now-playing, signal-path panel, album grid, list rows,
sheets/dialogs. Layouts for desktop (sidebar + player bar) and touch-first
mobile. WCAG AA contrast and full keyboard navigation.

## 6. Verification limits
Some behaviour cannot be verified by automated tests or in CI and requires
manual testing on real hardware; each phase ships a manual test checklist for:
- real DAC behaviour (rate switching, exclusive mode, DoP),
- macOS, Windows, iOS and Android device behaviour,
- the container on NAS filesystems (watcher on network mounts, arm64 image).

## 7. Open decisions

1. **License.** ✅ Decided: MIT (`LICENSE`). Compatible with App Store
   distribution; dependencies stay on the `deny.toml` allow-list.
2. **OpenSubsonic authentication.** Legacy Subsonic token auth requires
   recoverable passwords. Proposed: support only the OpenSubsonic API-key
   extension so passwords stay hashed, at the cost of some older clients.
3. **Docker variants.** Proposed: a default image with ffmpeg and a `-slim`
   image without it.
4. **Android minimum version.** The platform bit-perfect USB API requires
   Android 14 (API 34). Older versions fall back to shared output, reported
   honestly as *Modified* in the Signal Path. A userspace USB audio driver is
   out of scope for now.
5. **Default port.** `8350` (used by the Phase 0 server).
