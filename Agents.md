# Tonearm — working notes for contributors and coding agents

Bit-perfect music player ecosystem: Rust server (Docker), Rust audio engine,
desktop + mobile apps, shared React design system. Plan: `docs/PLAN.md`.
Decisions: `docs/adr/`. Design guide: `docs/design/design-language.md`.

## Commands

```sh
# Rust
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check                         # licenses, advisories, sources
cargo run -p tonearm-server              # http://localhost:8350/healthz

# UI (pnpm workspace in ui/packages/*)
pnpm install
pnpm tokens                              # regenerate tokens after editing tokens.json
pnpm tokens:check                        # CI: stale outputs or failed AA contrast
pnpm lint && pnpm typecheck && pnpm test && pnpm build
pnpm --filter @tonearm/design dev        # design-language gallery
pnpm --filter @tonearm/admin dev         # admin UI, proxies /api and /healthz to :8350
pnpm --filter @tonearm/site dev          # website; build pre-renders to apps/site/dist

# Docker
docker build -t tonearm .                # full image (with ffmpeg)
docker build -t tonearm:slim --target slim .
```

## Layout

- `crates/tonearm-core` – shared types, Signal Path model, generated design tokens (`tokens.rs`, do not edit).
- `crates/tonearm-library` – scanning, tags, CUE, artwork (server and desktop app).
- `crates/tonearm-engine` – decode → process → output; platform outputs behind `AudioOutput`.
- `crates/tonearm-client`, `crates/tonearm-cast`, `crates/tonearm-server`.
- `ui/packages/design` – `tokens.json` (source of truth), styles, components, gallery.
- `ui/packages/admin` – server admin UI.
- `apps/site` – the public website (pre-rendered React, deployed as static assets).
- `fixtures/` – data shared by Rust and TypeScript tests.

## Conventions

- Conventional commits, small and logical. Never commit secrets or personal data.
- Rust: edition 2024, `clippy::pedantic` with `-D warnings`, `unsafe_code` denied at workspace
  level. A crate that needs FFI/unsafe opts out locally and documents why in its crate docs.
- Before adding a dependency, check it exists and is maintained (`cargo search`, `npm view`);
  pin through the workspace `[workspace.dependencies]` table.
- TypeScript is pinned to 6.0.x because typescript-eslint does not support TS 7 yet.
- Platform audio code lives behind traits so the engine is testable with `MemoryOutput`.
- Engine changes need tests; bit-perfect paths need golden tests (samples out == samples in).
- Signal Path JSON is public API: change Rust types, the fixture and the TS types together.
- Never claim hardware behaviour works without a device test; add it to
  `docs/testing/manual-checklist.md` instead.

## UI rules

- All colours, sizes and motion come from tokens (`var(--ta-…)`); no raw hex in components.
- Status colours are only for the Signal Path; receiver availability uses the separate `receiver`
  colours. The accent is for focus, selection and the one primary action.
- Text on glass must pass the token contrast check; don't introduce new text/surface pairs
  without adding them to `contrast` in `tokens.json`.
- Component CSS lives in cascade layers with `ta-` prefixed classes; app styles go outside layers.
- Every icon-only button needs a `label`; status always has a text label.
- Copy: plain, sentence case, verbs that say what happens. See the design guide.
