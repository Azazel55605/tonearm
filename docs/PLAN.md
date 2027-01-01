# Tonearm — Project Plan

The 0.1.5 roadmap runs through Phase 17. [Advanced audio](#phase-11--advanced-audio)
was deferred. Outstanding [device checks](testing/manual-checklist.md) stay open.
Phases 18–28 are in the development build. See the [pre-2.0 test plan](testing/release-2.0.md)
for verification results and remaining device work. See [roadmap decisions and examples](roadmap-options.md) for feature scope
and [architecture decisions](adr/) for established designs.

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
5. **Network output** — support shared and direct playback, including
   UPnP, Chromecast, Sonos, Tonearm Connect and Sendspin.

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
Local Sonos control uses the existing UPnP receivers. AirPlay awaits a test receiver.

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

Deferred from the first cycle. Revisit in three parts. Keep processing optional,
report each active stage in Signal Path and test sample-exact bypass.
[Loudness normalization](loudness.md) shipped separately in Phase 14.

- [ ] **11A · Headphones.** Add per-output headphone correction profiles and
      binaural rendering of multichannel audio. Let listeners choose a head-related
      transfer function (HRTF) and adjust virtual speaker placement and distance.
- [ ] **11B · Room correction.** In server admin, import room impulse responses,
      map filters to speakers, configure distance, delay, trim and bass management,
      and assign a profile to a room or output. Preview, bypass and roll back.
      Apply correction once, where that route can process PCM. Show unsupported
      routes explicitly. Check channel order and timing on a physical 5.1 setup.
- [ ] **11C · Enthusiast tools, last.** Advanced resampling and dither controls,
      channel mapping, polarity, balance, mono checks, test signals, DAC capability
      tests and level-matched blind ABX comparisons.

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

### Next cycle

This cycle follows 0.1.5. Implementation and remaining tests are tracked below. The [design notes](roadmap-options.md)
explain the accepted features, examples and testing priorities.

| Priority | Work |
|---|---|
| First | [18 · Playback and diagnostics](#phase-18--playback-continuity-and-diagnostics), [19 · Library management](#phase-19--server-library-management-and-recovery) |
| Daily listening | [20 · Scenes](#phase-20--listening-scenes), [21 · Discovery and radio](#phase-21--personal-discovery-and-radio), [22 · Albums](#phase-22--albums-and-credits), [23 · Offline](#phase-23--dynamic-downloads) |
| Outputs and home | [11A–B · Headphones and rooms](#phase-11--advanced-audio), [24 · Home Assistant and jukebox](#phase-24--home-assistant-and-music-cards) |
| Library and clients | [25 · Playlists and search](#phase-25--personal-library-tools), [26 · Integrations](#phase-26--additional-integrations), [27 · Browser](#phase-27--browser-player) |
| Experiments and later work | [28 · Soundscapes and visuals](#phase-28--soundscapes-and-visual-experiments), then [11C · Enthusiast tools](#phase-11--advanced-audio) |

### Phase 18 — Playback continuity and diagnostics

The [UI handoff](playback-continuity.md) covers the app commands, event
fields, server endpoints and recovery behavior.

- [x] **18A · Diagnostics timeline.** Keep a bounded, timestamped history of
      buffering, throughput, decoder stalls, underruns, format and route changes,
      reconnects, encoder speed and group drift where measured. Relate app and
      server events to the same playback session. Support marking a glitch,
      inspecting surrounding events and previewing a redacted report before export.
- [x] **18B · Session recovery.** Save and reopen multiple queues with position,
      order, shuffle, repeat and playback state. Restore paused after a restart. Support
      undo and redo for queue edits, including accidental replacement. Protect
      newer changes made by another controller.
- [x] **18C · Handoff.** Extend [Connect](#phase-6--tonearm-connect) to preserve
      the active [station](radio.md), discovery setting, recent selections and
      manual additions on eligible transfers. Only one player refills the queue.
      Keep personal history and station choices within the owner's account.
- [x] **18D · Reconnect.** Recover from temporary receiver or network loss and
      switch to a matching completed download at the current position when possible.
      Respect explicit offline mode. Keep playing when headphones become the active
      route. On mobile, offer opt-in resume for a remembered device after a disconnect
      pause. A deliberate pause, stop, expired timer or active cast cancels auto-resume.
      Wait for the correct output before sending sound.

- [x] **App and admin screens.** Add saved queues and undo/redo, the Android
      per-output resume switch, and playback timelines in app Diagnostics and
      server admin with markers, report preview and export.
- [ ] **Device checks.** Run the [continuity checklist](testing/manual-checklist.md#playback-continuity-and-diagnostics)
      on desktop, phone, TV and receivers.

### Phase 19 — Server library management and recovery

- [x] **Library health API.** Group findings by folder, album and
      severity. Find unreadable files, incomplete or inconsistent tags, missing
      artwork or lyrics, disc and track gaps, duplicate files, possible alternate
      encodings, small covers and clipping indicators. Show evidence, affected paths,
      scan time, filters, dismiss and rescan actions. Label uncertain findings,
      including suspected lossy sources in lossless files. Keep scans read-only.
- [x] **Folder management API.** Provide recent changes,
      per-folder rescans, artwork, descriptions, playback defaults and exclusions
      from discovery. Distinguish an unavailable root from deleted music.
      Preview moves and renames. Relink confirmed matches across playlists, hearts,
      listening history, radio seeds and saved downloads, including CUE offsets.
- [x] **Backups and restore.** Schedule consistent snapshots of the catalog,
      playlists, listening data, server settings and overrides to a folder or
      mounted network share. Show retention, last success and failures. Describe
      what is included, which credentials require re-entry and where the music
      must be mounted. Validate a backup and preview restoration before replacing data.
- [x] **Editions.** Group releases, choose a preferred edition
      and compare track lists, formats, loudness and dynamics. Separate exact
      duplicates from candidate recordings and alternate masters. Preserve files
      and let the owner correct groupings. Use generated fixtures for initial tests.

- [x] **Admin and app screens.** Review [library health, moves and backups](library-management.md)
      in server admin. Compare editions and use folder playback defaults on
      desktop, mobile and TV.
- [ ] **TrueNAS and device checks.** Run the [recovery checklist](testing/manual-checklist.md#library-management-and-recovery)
      with a disposable dataset and a separate test configuration. Confirm physical
      downloads, read-only mounts and recovery from the intended backup share.

### Phase 20 — Listening scenes

- [x] **Native scenes.** Save a destination, starting volume and ceiling, EQ,
      crossfeed, normalization, fades, [lighting](lighting.md), an ambient source
      or overlay and a timer. Preview availability, run manually and restore
      unchanged settings. Keep server-wide sound and lighting in admin.
- [x] **Activation and sync.** Schedule runs while the app is running, publish
      Android shortcuts and a widget, and support optional device triggers.
      Skip automatic runs during playback and keep Phase 18 headphone safeguards.
      Sync private definitions with local mappings and permissions.
- [x] **App screens.** Edit and schedule [listening scenes](listening-scenes.md)
      on desktop and phone. Map destinations, preview changes, run scenes and
      restore settings on desktop, phone and TV.
- [ ] **Hardware checks.** Follow the [listening scenes checklist](testing/manual-checklist.md#listening-scenes)
      with same-name devices, Bluetooth codec changes, USB permissions, reconnects,
      missing receivers, volume caps and manual edits.

### Phase 21 — Personal discovery and radio

Use one **You → Discover** area for mixes, saved stations, scheduled stations
and later the map and music universe. Keep existing [radio](radio.md) controls.

- [x] **[Discovery backend](discovery.md).** Combine listening preferences with whole-track analysis
      of tempo, energy, rhythm, timbre and key. Explain selections, rediscover
      overlooked music and fall back to tags when analysis is unavailable.
      Surface lyric and instrumental tags plus conservative texture hints.
- [x] **[Mix builder backend](discovery.md#discovery-and-mix-builder).** Choose duration, sources, discovery balance, tempo and
      an energy curve. Preview track order and [smart fades](smart-fades.md),
      replace tracks and save the result as a playlist or reusable recipe.
- [x] **[Personal radio backend](discovery.md#scheduled-radio).** Schedule programmes, playlists and mixes on a server
      station with artwork, recent tracks and optional invited listener requests. Persist
      the schedule and playhead so listeners join mid-song at the same point,
      even after an idle period or restart. Start with private stations and
      explicit sharing. Distinguish the programme clock from receiver sync accuracy.
- [x] **App screens.** Use [Discover](discovery.md#app-screens) on desktop,
      phone and TV. Build mixes, edit schedules and opt into device analysis
      on desktop and phone. Play recipes and join live stations on all three.
- [ ] **Listening checks.** Follow the [manual checks](testing/manual-checklist.md#personal-discovery-and-radio)
      with a populated server and two players, including background playback.

### Phase 22 — Albums and credits

- [x] **Album material backend.** Read local back covers, disc art, scans,
      liner notes and PDF booklets. Cache [Cover Art Archive pages for the
      matched release](roadmap-options.md#album-material-and-people) on
      demand. Keep local art first and extra downloads opt-in per album.
- [x] **Credits and people backend.** Index tagged performer, production
      and engineering credits. List a person's recordings, including offline.
      Support sourced MusicBrainz relationships and admin match review.
- [x] **App and admin screens.** Open [artwork and booklets](album-materials.md)
      from albums and Listening Room, explore credits and recordings, choose
      offline extras per album and review shared profiles in admin.
- [ ] **Device and catalogue checks.** Try an album with no local scans and
      incomplete online coverage, a multi-disc release, ambiguous credits
      and offline access on [real devices](testing/manual-checklist.md#albums-and-credits).

### Phase 23 — Dynamic downloads

- [x] **Dynamic download backend.** Rotate recent additions, favourites,
      frequently played music and discovery picks within one byte budget.
      Protect manual downloads and reuse the [existing transfer worker](../README.md#offline-playback).
- [x] **Download policy and preview.** Support charging, Wi-Fi and unmetered
      restrictions, quality per source, storage estimates and a preview of
      additions and replacements. Promote a track to a permanent download.
- [x] **App screens.** Configure [dynamic downloads](dynamic-downloads.md),
      preview replacements and keep individual tracks offline on desktop and phone.
- [ ] **Device checks.** Test [power, network, low storage, interrupted transfers
      and offline startup](testing/manual-checklist.md#dynamic-downloads) on real devices.

### Phase 24 — Home Assistant and music cards

- [x] **Home Assistant backend.** Pair selected players, receivers and groups.
      Expose playback state, permitted controls, optional metadata, scenes and
      approved music cards in the [integration](../integrations/home-assistant/README.md).
      Test with a browser player.
- [x] **Music cards backend.** Create, share, reassign and revoke album,
      playlist, station and scene cards. Render printable sheets with selectable
      sizes and styles. Support Android QR scanning, NFC stickers and a
      [dedicated reader](../integrations/reader/reader.py) per output.
- [x] **App and admin screens.** Implement the [card editor, print preview,
      scan confirmation and pairing controls](music-cards.md).
- [ ] **Device checks.** Verify [real prints, stickers, two readers, offline
      rooms and Home Assistant controls](testing/manual-checklist.md#home-assistant-and-music-cards).
- [ ] Target the built-in Home Assistant Marketplace. Test installation from
      a repository link and upgrades, pass Marketplace validation and Hassfest,
      publish a stable integration release and submit it for catalog review.

### Phase 25 — Personal library tools

- [x] **Playlist history and exchange.** Keep author, timestamp and operation,
      preview and restore as a new revision. Check for concurrent edits and
      retain unavailable entries. Review M3U, M3U8 and XSPF path matches before
      import and export relative paths.
- [x] **Private organization.** Move visible playlists into personal folders.
      Keep contents, permissions and history when removing a folder. Create,
      rename, merge and remove private tags for tracks, albums and playlists.
      Use them in search and smart rules without changing files.
- [x] **Playback tools.** Save named bookmarks, read embedded chapters and
      loop a passage on seekable native tracks. Clear the loop on track change.
- [x] **Search.** Combine filters like `genre:jazz year:1970-1980` with
      lyric fragments. Return matching lines and timestamps when available.
- [x] **Notes and updates.** Save private track and album notes and publish or
      unpublish individual server reviews. Group new library tracks in an
      inbox, filter by source and opt into system notifications per installation.
- [x] **App screens.** Wire [the personal library controls](personal-library.md)
      into Playlists, Now Playing, Search, track and album details, You and
      Settings. Include A and B waveform markers, clear, a shared searchable tag
      sheet and removable filter chips.
- [ ] **Device checks.** Test [small screens with the keyboard open, large
      imports, loops, permissions and bulk additions](testing/manual-checklist.md#personal-library-tools).

### Phase 26 — Additional integrations

- [x] **[Listening and discovery](integrations.md#listenbrainz).** Link a
      personal ListenBrainz account. Share counted plays only by opt-in,
      include device music by installation, respect Pause history and match
      recommendations against the server's recordings.
- [x] **[Podcasts](integrations.md#podcasts).** Subscribe to public and
      private RSS or Atom feeds per account. Refresh in the background,
      replace expired links and relay episodes through the provider queue.
- [x] **[Release information and desktop presence](integrations.md#discogs).**
      Support admin-confirmed Discogs editions and optional Discord Rich
      Presence over local desktop IPC.
- [x] **App and admin screens.** Link ListenBrainz and Discord in Settings,
      get recommendations in Discover, manage podcasts in Streaming and match
      Discogs editions in the [server admin](integrations.md).
- [ ] **Account and device checks.** Verify [real services, offline consent,
      playback and revocation](testing/manual-checklist.md#additional-integrations).
- [ ] Evaluate Last.fm, OpenSubsonic, Jellyfin, Audiobookshelf and access to
      purchased Bandcamp music as test accounts, supported APIs and sample
      libraries become available. Keep TIDAL pending full-track access.

**Waiting for hardware.** Keep AirPlay and direct Hue, WLED, Nanoleaf, OpenRGB
and DMX/Art-Net support on the candidate list. Test each on a compatible target
before claiming support. Existing Govee control remains independent.

### Phase 27 — Browser player

- [x] **[Browser player backend](browser-player.md).** Serve a separate
      signed-in player at `/player` alongside admin and the [paired kiosk](sendspin.md#pair-a-browser).
      Browse and search the server library, edit and share playlists, and
      control authorized Connect players, Sendspin groups and shared receivers.
- [x] **[Browser Connect targets](browser-player.md#this-tab-as-a-connect-target).**
      Control individual tabs from other devices on the same account. Keep
      the source playing until a playing handoff succeeds.
- [x] **Browser audio.** Play and seek through original or converted audio,
      respect CUE boundaries, and report browser capabilities and server
      conversion in Signal Path and Now streaming.
- [x] **[Player screens](browser-player.md#screens).** Sign-in, library,
      search, playlists, queue, Now playing, output selection and Signal Path.
- [ ] **[Browser and receiver checks](testing/manual-checklist.md#browser-player).**
      Verify browser-specific playback, permissions and shared controls.

### Phase 28 — Soundscapes and visual experiments

- [x] **[Soundscape timelines](phase-28.md#soundscape-timeline).** Render up
      to 24 timed changes in layers, positions and rooms. Support saved
      recipes, direct playback, server streams and three editable starters.
- [x] **[Weather](phase-28.md#weather).** Manual search and optional current
      location with revocable session consent, a separate shared-room
      choice and weather-free fallback. Keep coordinates out of recipes.
- [x] **[Discovery data](phase-28.md#discover).** Map documented origins
      with admin review, one-off placement and optional post-scan placement.
      Keep unmapped artists playable.
      Build a music universe from Phase 21 profiles on server and device.
- [x] **[Visualizer primitives](phase-28.md#now-playing--visualizer).**
      Playback-linked vinyl with reduced motion and a lightweight fallback.
      Measure the routed 5.1 or 7.1 PCM levels for the spatial style and
      fall back to the previous style when measurements disappear.
- [x] **[Shader prototype](phase-28.md#aurora-experiment).** One experimental
      WebGL2 effect with initial software frame, power and concurrent video
      measurements. Keep the existing server video renderer.
- [x] **[Screens](phase-28.md).** Timeline editor and weather choices,
      Discover map and universe, artist origin review, vinyl and spatial
      styles, opt-in desktop Aurora.
- [ ] **[Device checks](testing/manual-checklist.md#phase-28-soundscapes-and-visuals).**
      Check location permissions, surround routing, GPU and battery costs
      and receiver streaming before expanding the effects.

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
