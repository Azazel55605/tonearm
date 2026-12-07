# Tonearm

A bit-perfect music player ecosystem: a self-hosted media server for your NAS
or Linux box, plus native Rust-based desktop and mobile apps that play local
files, stream from the server, and send audio to network renderers.

> **Status:** planning. No code yet — see [`docs/PLAN.md`](docs/PLAN.md) for
> the architecture, phased roadmap and open decisions.

## Highlights (planned)

- **Bit-perfect playback** as a first-class feature, with hi-res PCM up to
  32-bit / 384 kHz and DSD.
- **Signal Path** — a live, per-stage report (Source → Transport → Decoder →
  Processing → Output) showing whether audio reaches the device unmodified.
- **Self-hosted server** in Docker: library scanning, streaming with HTTP Range,
  transcoding profiles, users and API tokens, full web admin UI, documented API.
- **Casting** to UPnP/DLNA and Chromecast, with AirPlay planned.
- **One design system** shared by the desktop app, mobile app and admin UI.

## Repository layout (planned)

```
crates/   Rust workspace: core, library, engine, client, cast, server
apps/     desktop + mobile app shell
ui/       design tokens, shared components, admin UI
docker/   container build
docs/     plan and architecture decision records
```

## License

Not yet chosen — see open decisions in [`docs/PLAN.md`](docs/PLAN.md#7-open-decisions).
Until a license is added, no rights are granted to use or redistribute this code.
