# Building and running Tonearm

What you can build and run today, and how to test the UI components on
desktop browsers and phones.

> **The apps are skeletons.** `apps/tonearm-app` is a Tauri 2 app for Linux
> and Android (Windows, macOS and iOS later) that runs the real interface on
> a simulated sample library. It has **no audio yet**: it is for testing the
> design, the webviews and the bridge to the Rust crates on real devices.
> Tauri is provisional until the app-shell spike ([ADR 0002](adr/0002-app-shell.md)).

## Prerequisites

| Tool | Version | Used for |
|---|---|---|
| Rust | stable (installed via `rustup`; `rust-toolchain.toml` selects it) | server, engine |
| Node.js | 24 or newer | UI packages |
| pnpm | as pinned in `package.json` (`npm install -g pnpm`) | UI workspace |
| Docker | with Buildx | server image |
| WebKitGTK 4.1 and friends | see [Linux app](#linux-app) | Linux app |
| Android SDK, NDK, JDK 17 or 21 | see [Android app](#android-app) | Android app |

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

## Desktop and mobile app (skeleton)

The app in `apps/tonearm-app` has a desktop layout (sidebar, album grid,
player bar, Now Playing with lyrics, queue, details and Signal Path) and,
below 760 px wide or on phones, the mobile layout (tab bar, mini player,
full-screen Now Playing). Playback is simulated with the sample data from
`@tonearm/design/demo`.

**Diagnostics** (in the sidebar or tab bar) shows:

- the app version, OS and architecture, reported by Rust;
- the webview's user agent and which features the design uses it supports
  (backdrop blur, `color-mix()`, registered custom properties, view
  transitions, container queries);
- reduce motion / reduce transparency, with a switch to try reduced
  transparency;
- a frame-rate measurement, to see how glass blur performs on the device;
- an **engine self-test**: Rust pushes a test signal through the engine's
  in-memory output and returns the Signal Path, which the UI renders.

Please note results per device in
[the manual checklist](testing/manual-checklist.md).

### Preview in a browser

No Rust needed; Diagnostics then says there is no backend.

```sh
pnpm --filter @tonearm/app dev          # http://localhost:1420
```

### Linux app

Install the system libraries Tauri needs (from
[Tauri's prerequisites](https://v2.tauri.app/start/prerequisites/#linux)):

```sh
# Debian/Ubuntu
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev \
  libssl-dev libayatana-appindicator3-dev librsvg2-dev
# Arch
sudo pacman -S --needed webkit2gtk-4.1 base-devel curl wget file openssl \
  appmenu-gtk-module libappindicator-gtk3 librsvg xdotool
# Fedora
sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file \
  libappindicator-gtk3-devel librsvg2-devel libxdo-devel
sudo dnf group install "c-development"
```

Then:

```sh
cd apps/tonearm-app
pnpm tauri dev                          # live-reloading app window
pnpm tauri build --bundles deb          # or appimage; output in target/release/bundle/
```

The release binary is `target/release/tonearm-app`; the `.deb` installs it as
**Tonearm** in the Music category.

### Android app

You need:

- Android SDK with platform tools, a recent platform and build tools
  (Android Studio's SDK Manager, or `sdkmanager`);
- the NDK (any recent version; use the folder name below);
- JDK 17 or 21;
- the Rust Android targets:

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi \
  i686-linux-android x86_64-linux-android
```

Point the tools at them, for example in your shell profile:

```sh
export ANDROID_HOME="$HOME/Android/Sdk"
export NDK_HOME="$ANDROID_HOME/ndk/<version>"
export JAVA_HOME=/usr/lib/jvm/java-21-openjdk   # wherever your JDK lives
```

The Android project in `src-tauri/gen/android` is generated and committed.
If you change the app identifier, delete it and run
`pnpm tauri android init` again.

**On a phone** (USB debugging on, `adb devices` lists it):

```sh
cd apps/tonearm-app
pnpm tauri android dev                  # installs and live-reloads; pick the device
```

The phone loads the UI from your computer's dev server, so both must be on
the same network; `tauri android dev --host` uses the computer's network
address.

**Build an APK to install:**

```sh
pnpm tauri android build --debug --target aarch64 --apk   # most phones
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

Use `--target x86_64` for the emulator. Debug APKs are large (about 130 MB)
because they keep debug symbols. If an emulator runs out of space, build
without them: prefix the build with
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=symbols` (about 20 MB); release builds are much smaller but need a
signing key ([Tauri: Android signing](https://v2.tauri.app/distribute/sign/android/)).

**Emulator:** create a device in Android Studio's Device Manager (an x86_64
image with Google APIs), start it, then `pnpm tauri android dev` or install
the x86_64 APK with `adb install`.

Logs from the app: `adb logcat | grep -iE "tonearm|chromium|RustStdout"`.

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
