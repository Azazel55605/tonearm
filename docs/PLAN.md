# Tonearm — Project Plan

Phases 0–9 cover implemented work and remaining verification, including
[Tonearm Connect](#phase-6--tonearm-connect). Architecture decisions
are recorded in [`docs/adr/`](adr/).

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
Local Sonos control uses the existing UPnP receivers. AirPlay is planned.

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
App shell decided (ADR 0002, Tauri 2 accepted); engine core (decode, gapless,
mock output, golden-file tests proving samples out == samples in when no
processing is enabled); Linux bit-perfect output (ALSA `hw:`, then PipeWire);
Signal Path report and UI; output-device selection; browsing the server
library; Windows client. macOS output is deferred (no test hardware).

**Done so far**
- ✅ Engine core: symphonia decoding, player thread with a gapless queue, CUE
  ranges, sample-exact seeks, a Signal Path per track; golden tests for WAV,
  FLAC, ALAC, AIFF and MP3.
- ✅ ALSA output: `hw:` devices per card, bit-exact container formats, no
  plugin resampling, reported rate/format in the Signal Path (CI: `null`
  device; opening real hardware checked, playback not yet heard).
- ✅ Desktop app: connect (optionally accepting self-signed HTTPS), Library
  with Albums and Folders views (tiles/list, covers, track order), Search,
  streaming of original files, output-device choice, live Signal Path.

**To do, in order**
1. ✅ Stream buffering: read-ahead in a background thread and the next track
   opened before the current one ends.
2. ✅ Packaging: Arch `PKGBUILD` and `PKGBUILD` for the git version (built and
   checked with `makepkg`). Later: CI pipelines for `.deb`, `.rpm`, `.tar.xz`,
   Windows `.exe` and `.msi`.
3. ✅ Rate fallback: when a device can't take the source format, convert to
   the closest one it supports (resampling, float to integer, bit depth),
   reported as `Modified` in a Processing stage.
4. ✅ Server: **Now streaming** shows real streams with Pause/Stop; the admin
   library has Albums / Artists / Folders views; user profiles (display
   name, rename, last active, sign-out everywhere).
5. ✅ Desktop basics: media keys and MPRIS (Linux), queue editing (play next,
   reorder, remove), shuffle and repeat (and shuffling the whole library),
   resume after restart, Artists view, lyrics from the server.
6. ✅ Animations and performance: screen and tab entrances, sliding tab
   indicator, only the cover in view transitions, GPU compositing in
   WebKitGTK; themed select and checkbox. More to come as screens grow.
7. ✅ Native PipeWire output: asks the graph for each track's rate without
   taking the device, reports the rate it really runs at (checked live
   against PipeWire 1.6 with a null sink).
   ✅ Installer pipeline (.deb, .rpm, .tar.xz, .exe, .msi); Linux packages
   checked locally, Windows untested.
8. Windows client: WASAPI exclusive output, installers (`.exe`, `.msi`).
   ✅ Output and installers build in CI; untested on Windows hardware.

**Acceptance criteria (proposed, open)**
- Golden tests pass (samples out == samples in) for every supported format.
- A 24/96 album plays bit-perfect through `hw:` to a USB DAC, gapless, with
  the DAC switching rate between albums (manual, on real hardware).
- PipeWire output plays without exclusive access and reports what PipeWire
  does to the audio.
- Media keys and the desktop media controls work on Linux and Windows.
- The Windows client plays through WASAPI exclusive mode to a USB DAC.
- Arch packages build and install; installers exist for Debian/Fedora and
  Windows.

### Phase 3 — Mobile
Android uses the shared library, search, queue, lyrics and Now Playing views.
The Rust engine streams to Android system audio or a selected USB DAC.
A foreground service provides media-session controls during background playback.
Android 14+ USB bit-perfect output still needs acceptance on a physical DAC.
See the [Android checklist](testing/manual-checklist.md#phase-3). iOS follows
when test hardware is available (CarPlay later).

### Phase 4 — Casting
Server-hosted and app-hosted casting support server-library tracks on UPnP/DLNA
and Chromecast receivers. Server receivers are registered in the admin UI. Each
has one shared queue that keeps playing when its controllers disconnect. Direct
casting uses the desktop or Android app's own LAN and HTTP relay, including
device music and compatible downloads. [UPnP receivers](../README.md#upnp-receivers)
report supported formats and volume, with automatic conversion, optional
next-track preloading and local Sonos room controls. Saved
[Chromecast](../README.md#listening-room-on-chromecast) and
[UPnP TVs](../README.md#listening-room-on-upnp) can play server-rendered
Listening Room or Visualizer video. See the [receiver checks](testing/manual-checklist.md#receivers)
and [UPnP and Sonos checks](testing/manual-checklist.md#upnp-and-sonos).

### Phase 5 — Extras
Offline downloads are available on desktop and Android for tracks, albums,
artists, folders and the entire library. Saved originals play without the server.
Now Playing includes a spectrum, meters, a scope and an optional cover glow that follows the music.
Desktop and Android support per-output EQ and Bauer crossfeed, plus equal-power crossfade between eligible tracks. All three are off by default. See the [sound design](superpowers/specs/2026-12-12-eq-crossfeed-crossfade-design.md) and [listening checks](testing/manual-checklist.md#eq-crossfeed-and-crossfade).
The You tab on phones and the desktop sidebar now include favourites, history, stats, daily mixes and smart playlists.
Each server account has its own listening data. Device music keeps a separate history and favourites in the local catalog.
Downloaded plays sync on reconnect, and shared receivers record for the account that loaded the queue.
See the [listening design](superpowers/specs/2026-12-12-favourites-history-mixes-design.md) and [manual checks](testing/manual-checklist.md#favourites-history-and-mixes).
The sleep timer follows playback on this device and on direct or shared receivers. It can stop after 15, 30, 45 or 60 minutes, at the end of a track or at the end of an album. Timed PCM playback fades out over ten seconds on this device.
Android adds a play/pause Quick Settings tile, favourite and shuffle actions in media controls, and the Signal Path line in the notification.
See the [sleep timer and Android controls design](superpowers/specs/2026-12-13-sleep-timer-tile-lock-screen-design.md) and [manual checks](testing/manual-checklist.md#sleep-timer-quick-settings-tile-and-lock-screen).

Longer-term options include OpenSubsonic, DSD/DoP and AirPlay. macOS and iOS
clients depend on access to test hardware.

### Phase 6 — Tonearm Connect

Implemented on the server, desktop and Android. See the [setup guide](../README.md#tonearm-connect)
and [device checks](testing/manual-checklist.md#tonearm-connect).

- An opted-in app accepts controls from the same account. Each player can
  also share live controls with other accounts on its server. The player
  streams server tracks itself and keeps playing when a controller closes.
- The player screen shows the remote output, EQ presets and crossfeed. The normal
  queue, transport and Signal Path follow the selected player.
- Moving playback carries over queue order, position, shuffle and repeat. The
  destination confirms playback before the source pauses.
- Server history stays with the playing account. A separate account-wide
  checkpoint makes short listens resumable after a player goes offline.
- The server schedules a song or queue once or every 24 hours on a specific
  player and output. Missed starts appear under Tonearm Connect → Alarms.
- Each player can stop, start the queue again or shuffle server music after
  the final track. A sleep timer takes priority.

### Phase 7 — Track details and immersive playback

Implemented on the server, desktop and Android. See the [listening guide](../README.md#track-analysis-and-immersive-playback)
and [device checks](testing/manual-checklist.md#track-details-and-immersive-playback).

- Analyse audio in the background on the server. Add a seekable waveform and
  show tempo, key, loudness, true peak and dynamic range in track details.
  Keep playback available while analysis is pending.
- Add a fullscreen listening room view, a detached desktop visualizer and
  a spectrogram. Support configurable desktop keyboard shortcuts.
- Offer an optional automatic light/dark theme based on album artwork. Build
  on the [existing cover palette](adr/0009-album-colours-and-motion.md) and
  preserve text contrast and the listener's chosen fallback theme.
- Generate a private **annual listening recap** entirely on the user's server
  from that account's recorded plays. Respect paused and cleared history.

### Phase 8 — Streaming and offline playback

Implemented on desktop and Android. [Streaming and offline settings](../README.md#offline-playback)
cover a bounded cache separate from downloads, queue prefetch, connection-specific
quality, optional server MP3 conversion shown in Signal Path and persistent
offline mode. Saved collections follow server changes, including recursive
folders, favourite tracks and mixes. Android uses a dedicated download service.
[Device checks](testing/manual-checklist.md#streaming-and-offline-playback) remain open.

### Phase 9 — Selected integrations

| Integration | First useful outcome |
|---|---|
| [Music providers](providers.md) | Server API and admin for TuneIn, TIDAL and experimental YouTube Music. Premium playback confirmed in admin. Desktop and Android support YouTube Music and TuneIn queues, favourites, history, covers, available lyrics and casting. The Streaming tab is in place. Hardware checks remain. TIDAL needs an approved client. |
| MusicBrainz | Implemented in [Online metadata](../README.md#online-metadata). Existing IDs take priority and ambiguous editions go to admin review. |
| LRCLIB | Implemented. The server checks embedded lyrics and sidecars before caching a matched timed or plain result. See the [device checks](testing/manual-checklist.md#online-metadata). |
| Android Auto | Implemented. Browse server, downloaded, device and streaming music with the phone's media session. The initial Desktop Head Unit test passed. See the [remaining Android Auto checks](testing/manual-checklist.md#android-auto). |
| Native Sonos | Implemented through [local room and group controls](../README.md#sonos-and-ikea-symfonisk) on existing UPnP receivers. Hardware checks remain open. |
| Android TV | The [TV interface](android-tv-ui.md) is in place. Remote sign-in and performance confirmed on the Google TV Streamer. See the [device checklist](testing/manual-checklist.md#android-tv-interface). |

### Phase 10 — Shared listening

The [shared listening screens and API](shared-listening-ui.md) support collaborative
server playlists, guest invitations and automatic playback of the highest-voted
requests. A room can pair a leader with up to seven outputs. Tonearm Connect
supports timed playback. Chromecast and UPnP use best-effort synchronization.
The [device checks](testing/manual-checklist.md#shared-listening) remain open.

### Phase 11 — Advanced audio

Evaluate advanced resampling, convolution, channel controls, DAC
capability tests and blind ABX comparisons. Keep processing optional. Verify
sample-exact bypass in automated tests and check each output on real hardware.
Phase 14 covers ReplayGain and measured loudness.

### Phase 12 — Expanded providers

The [provider integration](phase-12-providers.md) and the desktop, phone
and admin screens are in place. [Device tests](testing/manual-checklist.md#expanded-providers)
remain open. Phase 11 is deferred.

- [x] **Shared live radio**. Resolve M3U and PLS playlists, try alternate
      streams, separate ICY metadata from audio, and support favourites,
      queueing and casting. Live radio stays distinct from recordings.
- [x] **SUNSHINE LIVE**. The [station directory](https://stream.sunshine-live.de/)
      provides 68 channels with MP3 and AAC quality choices.
- [x] **ORF Sound**. Live Ö1, Ö3, FM4 and the nine regional stations.
- [x] **ARD Sounds**. A curated live catalogue with broadcaster categories
      and [regional availability](https://hilfe.ard.de/ard-sounds/radio-und-livestreams-as/radio-livestreams-auf-drittplattformen/)
      messages based on the server's location.
- [x] **Internet Archive**. Public audio and concerts, alternate FLAC and MP3
      files grouped by [item metadata](https://archive.org/developers/md-read.html),
      access checks, source attribution and usage terms.
- [x] **Ambient sound**. Offline desktop and Android generation, six layers,
      saved presets, the existing sleep timer, direct LAN playback and
      server-hosted audio. Chromecast and compatible UPnP screens use the
      existing Listening Room video, Visualizer and audio-reactive glow.
- [x] **Expanded ambient synthesis**. Adjustable waves, rain, wind and noise,
      three presets per layer, reproducible variations, live local preview,
      stereo PCM up to 384 kHz / 32-bit and receiver format negotiation.
- [x] **Expanded sound library**. The app and server generate 10 additional
      nature sounds, 10 everyday environments and 8 synthetic sounds with
      84 single-layer presets. The original six layers remain compatible.
- [x] Connect the [34-sound mixer UI](ambient-mixer-ui-plan.md) to local
      and server-hosted playback, with a searchable picker and blended covers.
- [ ] Check preview, artwork and power warnings on phones and receivers.
- [x] **[Soundscapes](ambient-soundscapes.md)**. Sixteen combined presets,
      evolving levels, moving sources, acoustic spaces, local backgrounds over
      music and surround rendering for individual sounds.
- [x] Automatic 7.1, 5.1 and stereo selection for PCM music and ambient
      playback, with per-output limits. Android TV can encode 5.1 as AC-3
      in real time for compatible HDMI outputs.
- [ ] [Check physical 5.1 and 7.1 routing](testing/manual-checklist.md#soundscapes-and-surround)
      on Google TV over HDMI, a multichannel interface and a headphone
      virtualizer. Investigate Atmos passthrough with a compatible source.
- [x] **[ORF and ARD on demand](phase-12-providers.md#broadcaster-recordings)**.
      Find ORF broadcasts by station and day. Browse ORF podcasts and
      ARD shows and episodes. Search, queue, seek and cast recordings
      subject to availability windows and regional restrictions.

### Phase 13 — Cover artwork and recording identification

- [x] **Cover Art Archive**. Implemented alongside MusicBrainz in Phase 9.
      [Online metadata](../README.md#online-metadata) preserves local artwork,
      checks the release before its group, caches covers and colours and
      supports correcting a match in the admin UI.
- [x] **[AcoustID lookup](../README.md#acoustid-recording-identification)**.
      Read tagged IDs and fingerprints first. Opt-in server lookup generates
      Chromaprint locally when needed and supports application and user
      keys, rate limits, retries and review of uncertain MusicBrainz matches.
      Automatic lookup targets incomplete tags and preserves original files.

### Phase 14 — Loudness and continuous mixes

- [x] **[Loudness analysis and normalization backend](loudness.md)**.
      Track and album readings, ReplayGain fallback, automatic selection,
      a configurable target and peak protection. The app and direct casts
      share settings. Hosted receivers store individual profiles. Off by
      default, with Signal Path reporting and sample-exact bypass tests.
- [x] **[Loudness controls](loudness.md#where-to-find-the-controls)**.
      Desktop, mobile and TV playback settings, per-receiver controls in
      server admin, and measured levels and ReplayGain status in track details.
- [ ] **[Loudness hardware checks](loudness.md#manual-checks)**.
      Verify local, offline and receiver playback on physical devices.
- [x] **[Endless mixes and radio playlists backend](radio.md)**. Start or save
      stations from tracks, artists, albums, folders or playlists. Continue an
      existing queue with similar music. Native players and receivers refill
      using favourites, skips, listening history and a discovery setting.
      Manual additions, sleep timers and explicit stops take priority.
- [x] **[Station and queue controls](radio.md#desktop-and-phone)**. Desktop
      and phone support saved stations and a default queue action. All three
      interfaces, including TV, support starting radio, continuing the queue
      and adjusting discovery.
- [ ] **[Radio playback checks](testing/manual-checklist.md#endless-mixes-and-radio-playlists)**.
      Verify background, offline, direct and shared playback on real devices.

### Phase 15 — Sendspin and browser players

- [x] **[Sendspin server and Connect groups](sendspin.md)**. Discover LAN
      players, approve identities, stream timestamped PCM with metadata and
      artwork, and adjust group volume, member volume and output delay.
- [x] **[Desktop and Android receiver backend](sendspin.md#app-controls)**.
      Opt in on a signed-in device, play through the selected output and
      reconnect to the same server.
- [x] **[Browser kiosk](sendspin.md#pair-a-browser)**. Pair with a
      one-use code and switch between Listening Room, cover, lyrics,
      visualizer and audio only. Support fullscreen, wake lock, reconnects
      and basic browser playback.
- [x] **[App and admin controls](sendspin.md#app-controls)**. Pair browsers,
      approve speakers and adjust groups and individual players. Enable
      receiver mode on desktop, phone and Android TV.
- [ ] **[Playback checks](testing/manual-checklist.md#sendspin-and-browser-players)**.
      Measure drift and buffering, reconnect and calibrate different output
      latencies on real players.

### Phase 16 — Smart fades

- [x] **[Track analysis](smart-fades.md#playback-behavior)**. Measure beats,
      downbeats, energy, key, boundaries and confidence at both ends of a
      track. Backfill the server library and cache device and download results.
- [x] **[Native playback](smart-fades.md)**. Choose equal-power transitions
      at the original playback speed. Use a fixed fade for uncertain timing
      and keep album, repeat, format, length and DSD protections.
- [x] **[Receiver playback](smart-fades.md#delivery-and-limits)**. Mix
      audio-only runs for shared and direct receivers and timed Sendspin
      groups. Keep video playback on its existing track changes.
- [x] **[App and admin controls](smart-fades.md#where-to-find-the-controls)**.
      Choose fixed or smart fades on desktop, phone and TV, and configure
      each shared receiver or Sendspin group separately.
- [ ] **[Playback checks](testing/manual-checklist.md#smart-fades)**. Verify
      timing, sound, metadata, seeks and skips on real outputs.

### Phase 17 — Govee lighting

- [x] Discover compatible lights using the [Govee LAN API](https://app-h5.govee.com/user-manual/wlan-guide)
      and support manual IP entry. Assign lights to playback devices or rooms.
- [x] Reuse artwork palettes, bass, loudness and bass attacks for ambient and
      reactive lighting. Bound updates, offer per-light brightness, smoothing
      and delay, and restore the previous state on stop. Apps follow local
      playback and direct casts. The server follows shared receivers and
      Sonos rooms. See [Govee lighting](lighting.md).
- [x] Use confident beat and downbeat timestamps in measured passages,
      with live tracking elsewhere.
- [ ] Check physical timing on each output in the [manual checklist](testing/manual-checklist.md#govee-lighting).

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
