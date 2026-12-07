# Building and running Tonearm

What you can build and run today, and how to test the UI components on
desktop browsers and phones.

> **The desktop and mobile apps don't exist yet.** The app shell is chosen in
> a spike at the start of Phase 2 ([ADR 0002](adr/0002-app-shell.md)). Until
> then the components run in the **design gallery** and the **admin UI**,
> which use exactly the same component library the apps will use.

## Prerequisites

| Tool | Version | Used for |
|---|---|---|
| Rust | stable (installed via `rustup`; `rust-toolchain.toml` selects it) | server, engine |
| Node.js | 24 or newer | UI packages |
| pnpm | as pinned in `package.json` (`npm install -g pnpm`) | UI workspace |
| Docker | with Buildx | server image |

```sh
git clone https://github.com/Azazel55605/tonearm.git
cd tonearm
pnpm install
```

## Design gallery: test components

The gallery shows every component in desktop, mobile and server-admin
layouts, with working controls (play/pause, seek, volume, Signal Path sheet,
dialogs, expanding the mini player into Now Playing).

```sh
pnpm --filter @tonearm/design dev            # http://localhost:5173
```

Changes to components and styles reload instantly.

### On a phone or tablet

Run the dev server on your network and open the printed **Network** address
on the device (both must be on the same network; allow the port through your
firewall if needed):

```sh
pnpm --filter @tonearm/design dev --host
```

### A static build to share or host

```sh
pnpm --filter @tonearm/design build          # output: ui/packages/design/dist
pnpm --filter @tonearm/design exec vite preview --host
```

`dist/` uses relative paths, so it can be served from any static web server.

### Accessibility and fallbacks

- **Reduced transparency:** turn on the OS setting (macOS/iOS: *Reduce
  transparency*), or in Chromium DevTools open *Rendering* and emulate
  `prefers-reduced-transparency: reduce`. You can also run
  `document.documentElement.dataset.transparency = "reduced"` in the console.
- **Reduced motion:** OS setting, or DevTools *Rendering* →
  `prefers-reduced-motion: reduce`.
- **Keyboard:** everything should work with Tab, Shift+Tab, Enter, Space,
  arrow keys on sliders and Escape on dialogs.

## Server

```sh
cargo run -p tonearm-server                  # http://localhost:8350/healthz
TONEARM_PORT=9000 TONEARM_LOG=debug cargo run -p tonearm-server
```

## Admin UI

The admin UI needs the server running for its health card; the dev server
forwards `/api` and `/healthz` to it.

```sh
cargo run -p tonearm-server                  # terminal 1
pnpm --filter @tonearm/admin dev             # terminal 2, http://localhost:5173
TONEARM_SERVER=http://nas.local:8350 pnpm --filter @tonearm/admin dev   # use another server
```

## Docker image

```sh
docker build -t tonearm .                    # with ffmpeg
docker build -t tonearm:slim --target slim . # without ffmpeg
docker run --rm -p 8350:8350 -e PUID=$(id -u) -e PGID=$(id -g) \
  -v "$PWD/config:/config" -v /path/to/music:/music:ro tonearm
```

For arm64 (e.g. a NAS) from an amd64 machine: `docker buildx build --platform
linux/arm64 -t tonearm:arm64 --load .` (the runtime stage needs QEMU/binfmt;
the Rust build itself is cross-compiled).

See `docker-compose.example.yml` for a Compose setup.

## Checks (same as CI)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
pnpm tokens:check && pnpm lint && pnpm typecheck && pnpm test && pnpm build
```

Things that need real hardware are listed in
[`testing/manual-checklist.md`](testing/manual-checklist.md).
