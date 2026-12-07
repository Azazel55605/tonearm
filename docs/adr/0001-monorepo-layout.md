# 0001. Monorepo layout

- **Status:** Accepted
- **Date:** 2026-12-07

## Context

Tonearm consists of a server, a desktop app, a mobile app and a web admin UI.
They share domain types, API types, the Signal Path model, an audio engine
(apps only) and one visual design language. Keeping them in sync across
repositories would be costly and error-prone.

## Decision

One repository with two workspaces:

- **Cargo workspace** (`crates/*`):
  - `tonearm-core` – domain and API types, Signal Path types, design-token
    constants. No I/O, no platform dependencies.
  - `tonearm-library` – folder scanning, tags, CUE sheets, artwork, change
    watching. Shared by the server *and* the desktop app, which also indexes
    local folders. (Added to the original sketch for this reason.)
  - `tonearm-engine` – decoding, processing, output, Signal Path reporting.
  - `tonearm-client` – typed client for the server API.
  - `tonearm-cast` – UPnP/DLNA, Chromecast and later other renderers.
  - `tonearm-server` – the server binary.
- **pnpm workspace** (`ui/packages/*`):
  - `@tonearm/design` – tokens, styles and React components.
  - `@tonearm/admin` – server admin UI.
  - The app UI will live in `apps/tonearm-app` once the app shell is chosen (ADR 0002).
- `fixtures/` holds data shared by Rust and TypeScript tests (e.g. the Signal
  Path example), so both sides are tested against the same JSON.

Lints are strict by default: `clippy::pedantic` with `-D warnings`,
`unsafe_code = "deny"` at workspace level (crates that need FFI opt out
explicitly and document why), TypeScript `strict` with
`noUncheckedIndexedAccess` and `exactOptionalPropertyTypes`.

## Consequences

- One CI run validates every part; cross-cutting changes land atomically.
- Rust and Node toolchains are both required for full builds.
- Crates that need `unsafe` (platform audio, FFI decoders) must override the
  workspace lint locally, which makes such code easy to find and review.
