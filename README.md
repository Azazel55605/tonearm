# Tonearm

A bit-perfect music player ecosystem: a self-hosted media server for your NAS
or Linux box, plus native Rust-based desktop and mobile apps that play local
files, stream from the server, and send audio to network renderers.

> **Status:** Phase 1 (server) complete: the server scans a library (tags,
> CUE sheets, artwork), serves a documented REST API with search and
> byte-exact streaming, and has a web admin for folders, scans and users.
> The Linux and Android players browse the server library and stream original
> tracks through the Rust engine. Android also supports background playback
> and media controls on the lock screen. Both apps can cast server-library tracks
> through a shared server receiver or directly from the app's network.
> See [`docs/PLAN.md`](docs/PLAN.md) for the roadmap.

![Desktop app concept: glass sidebar, album grid and player bar](docs/design/images/desktop.png)

## Highlights (planned)

- **Bit-perfect playback** as a first-class feature, with hi-res PCM up to
  32-bit / 384 kHz and DSD.
- **Signal Path** — a live, per-stage report (Source → Transport → Decoder →
  Processing → Output) showing whether audio reaches the device unmodified.
- **Self-hosted server** in Docker: library scanning, streaming with HTTP Range,
  transcoding profiles, users and API tokens, full web admin UI, documented API.
- **Casting** to UPnP/DLNA and Chromecast, with AirPlay planned.
- **One design system** shared by the desktop app, mobile app and admin UI.

## Casting

In the server admin, open **Cast receivers**. Scan the server network and add a
receiver, or enter its UPnP device description URL or Chromecast host and port
(default 8009). In either app, open **Output device → Server receivers**. Anyone
with streaming access can select a receiver to join its queue and control
playback. Selecting a local output leaves the hosted session playing.

For a receiver on the phone or computer's network, choose **Output device →
Cast from this app → Scan this network**. The app relays the audio from the signed-in
server and needs to stay connected. The receiver only gets a URL for the active
track. Stopping or replacing the track revokes that URL.

On Linux Docker hosts, multicast discovery works with host networking. With
port mapping or a reverse proxy, set `TONEARM_CAST_BASE_URL` to an HTTP(S) base
URL the receiver can reach. The full server image includes ffmpeg for standalone
CUE tracks and Chromecast compatibility conversion. Saved receivers survive
server restarts. Active queues belong to the running server or app.

## Design

Smoked-acrylic glass over a warm near-black base, lit only by the album that
is playing. One component library serves the server admin UI, the desktop app
and the mobile app. See the [design language](docs/design/design-language.md).

## Development

Requirements: Rust (stable), Node 24+, pnpm, Docker. Full build and test
instructions, including building the Linux app and Android APK and testing
components on a phone, are in
[`docs/development.md`](docs/development.md).

```sh
cargo test --workspace
pnpm install && pnpm test
pnpm --filter @tonearm/design dev   # design gallery
cd apps/tonearm-app && pnpm tauri dev   # Linux player; see docs for Android
docker build -t tonearm . && docker run -p 8350:8350 -v "$PWD/config:/config" \
  -v /path/to/music:/music:ro tonearm   # then open http://localhost:8350
```

## Repository layout

```
crates/   Rust workspace: core, library, engine, client, cast, server
apps/     desktop + mobile player (Tauri 2, native audio, shared React UI)
ui/       design tokens, shared components, admin UI
docker/   container build
docs/     plan, architecture decision records, design guide, test checklists
fixtures/ data shared by Rust and TypeScript tests
```

## License

[MIT](LICENSE). Third-party dependencies keep their own licenses; `cargo deny check`
keeps Rust dependencies to an allow-list of permissive and weak-copyleft licenses.
ffmpeg, in the default container image, runs as a separate program and is not linked
(see [ADR 0005](docs/adr/0005-transcoding-and-ffmpeg.md)).
