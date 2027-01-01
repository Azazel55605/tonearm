# Building and running Tonearm

What you can build and run today, and how to test the UI components on
desktop browsers and phones.

`apps/tonearm-app` streams a Tonearm server library through the Rust engine
on Linux and Android. The standalone browser preview uses a sample library.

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

## Component versions

Edit [`versions.json`](../versions.json) at the repository root. Change only
the components you intend to release, then run these commands from the root.

```sh
pnpm version:sync
pnpm version:check
```

Commit the manifest and the resulting changes together. The check reports
outdated files without writing to them and also runs in CI. Use semantic
versions such as `1.2.3` or `1.2.3-rc.1` for component releases.

| Field | Where it goes |
|---|---|
| `server` | `tonearm-server`, including the health endpoint, API documentation and discovery |
| `web` | Web admin package and the version displayed beside the server version on Overview |
| `site` | Public website package in `apps/site` |
| `desktop` | Shared app package and Cargo crate, desktop Tauri installers, Linux release archive and Arch packages |
| `mobile` | Android Tauri configuration, Android version name and mobile Diagnostics |
| `androidVersionCode` | Integer for Android builds and Play uploads. Increase it for each new upload, even if the mobile version name stays the same. |
| `design` | Shared design system package |
| `shared` | Default version inherited by the Rust library crates |
| `crates` | Optional version overrides by Cargo name. For example, `"crates": { "tonearm-engine": "0.3.0" }` versions the engine independently. Remove an override to restore inheritance. |

Raise `server`, `desktop` and `mobile` to a new major or minor version
together. The apps tell people when theirs differs from the server's. Patch
versions can move on their own. Tag an app release with the version in
`desktop` and `mobile`: the optional update notice compares the newest GitHub
release with the installed app.

`pnpm build`, the app's `pnpm tauri` commands and `pnpm android:release`
sync before building. Docker reads the manifest inside the build, including
when building directly with Compose. For direct Cargo commands, run
`pnpm version:sync` after editing the manifest. The same sync works with
`node scripts/versions.mjs` without installing frontend dependencies.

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

## Desktop and mobile app

The app in `apps/tonearm-app` connects to a Tonearm server and plays its
library through the Rust engine:

- **Connect** with the server address and an account. For HTTPS servers with
  a self-signed certificate, tick **Accept a self-signed certificate**: the
  connection is still encrypted but the server's identity isn't checked, and
  the sidebar says so.
- The session token is
  kept on the Rust side, saved owner-only as `server.json` in the app's config
  folder (on Linux `~/.config/io.github.azazel55605.tonearm/`); the web UI
  never sees it. Artwork reaches the webview through the `art:` URL scheme.
- **Library** has two views, picked at the top: **Albums**, and **Folders**
  as laid out on disk, as tiles or a list, each with a cover from the music
  inside. Tracks in a folder follow album, disc and track number, or title or
  file name. The view, folder, layout and order are remembered.
- **Search** finds artists, albums and tracks. Playing a track queues the
  album, folder or results from that track on.
- Closing **Now playing** or going **Back** from an album returns to the same
  place, scroll position included.
- Tracks stream as the **original file** with HTTP Range requests and decode
  in the engine, so playback is bit-perfect up to the output.
- **Output → This device** lists ALSA hardware devices (`hw:`, direct and exclusive),
  the system default (shared, through PipeWire or PulseAudio) and a **silent
  output** that plays at normal speed without sound. The choice is saved as
  `output.txt` next to `server.json`. Android offers its system route and
  connected USB DACs. Windows and macOS have only the
  silent output for now.
- The player bar's Signal Path button shows every stage as the engine
  reports it. There is no software volume: bit-perfect output leaves the level
  to the DAC or amplifier.

Layouts: desktop (sidebar, player bar, Now Playing with queue, details and
Signal Path) and, below 760 px wide or on phones, mobile (tab bar, mini
player, full-screen Now Playing).

Outside Tauri (`pnpm --filter @tonearm/app dev` in a browser) the app shows
the earlier sample library with simulated playback, for UI work without Rust.

**Settings → Diagnostics** shows:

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

No Rust needed: the sample library with simulated playback. Diagnostics then
says there is no backend.

```sh
pnpm --filter @tonearm/app dev          # http://localhost:1420
```

### Linux app

Install the system libraries Tauri needs (from
[Tauri's prerequisites](https://v2.tauri.app/start/prerequisites/#linux)):

```sh
# Debian/Ubuntu
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev \
  libssl-dev libayatana-appindicator3-dev librsvg2-dev libasound2-dev \
  libpipewire-0.3-dev clang
# Arch
sudo pacman -S --needed webkit2gtk-4.1 base-devel curl wget file openssl \
  appmenu-gtk-module libayatana-appindicator librsvg xdotool alsa-lib libpipewire clang
# Fedora
sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file \
  libappindicator-gtk3-devel librsvg2-devel libxdo-devel alsa-lib-devel \
  pipewire-devel clang
sudo dnf group install "c-development"
```

Then:

```sh
cd apps/tonearm-app
pnpm tauri dev                          # live-reloading app window
pnpm tauri build --bundles deb          # or appimage; output in target/release/bundle/
```

The release binary is `target/release/tonearm`. Run `tonearm --mini` to toggle
the mini player. The desktop entry appears as **Tonearm** in the Music category.
Linux corner placement uses the optional GTK3 system library `libgtk-layer-shell.so.0`.

### Android app

You need:

- Android SDK with platform tools, a recent platform and build tools
  (Android Studio's SDK Manager, or `sdkmanager`);
- the NDK and Android SDK CMake 4.1.2 for the native AAudio output;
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

The Android project in `src-tauri/gen/android` is committed. It contains the
native audio output, media session and foreground service.

Android phones and TVs use `com.tonearm.player`. The Android-specific Tauri
configuration keeps the desktop identifier and data folders unchanged. On
devices with an earlier `io.github.azazel55605.tonearm` build, the new APK
installs alongside it. Sign in again and select your local folders or download
music again before removing the old app.

If you built the previous Android package in this checkout, move the old
`src-tauri/gen/android/app/src/main/java/io/github/azazel55605/tonearm/generated`
directory out of the source tree if it still exists. The next Tauri Android
build will regenerate the Kotlin and native bindings together.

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
without them by prefixing the build with
`CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=symbols` (about 20 MB).
For signed packages see [Android releases](#android-releases).

**Emulator:** create a device in Android Studio's Device Manager (an x86_64
image with Google APIs), start it, then `pnpm tauri android dev` or install
the x86_64 APK with `adb install`.

In the installed app, enter the server's LAN address and your Tonearm account.
An emulator can reach a server on the development computer at `10.0.2.2:8350`.
On Android 17 or later, grant the nearby devices permission to reach a LAN server.
**Diagnostics** shows the connected account and lets you disconnect.

Play an album and open **Output** to choose the phone's system route or a
connected USB DAC. On Android 14 or later the app requests a bit-perfect USB
mixer when a matching format is available. The Output stage shows what Android
reported for the route. Shared playback is marked **Modified**. The media
notification and lock screen control the same queue when the app is in the
background. See the [manual checklist](testing/manual-checklist.md#phase-3)
and [Android USB mixer documentation](https://developer.android.com/media/platform/improve-audio-playback).

### Android TV test builds

From the repository root, build **Tonearm TV Test** with both ARM ABIs.
This keeps the launcher entry and the app's data separate from Tonearm.

```sh
pnpm android:tv-test
adb install -r dist/android/tonearm-tv-test.apk
```

The test package is `com.tonearm.player.tvtest`. It uses optimized native
code and the local Android debug signing key. Keep using the same debug
keystore to update an existing TV Test installation. The version code
follows `versions.json` with a minimum of 1006 so it can update the earlier
TV Test builds. The release package and its version are unchanged.

If ADB reports `INSTALL_FAILED_UPDATE_INCOMPATIBLE`, check the package and
signing certificate before uninstalling anything. An ordinary debug build
uses the main package ID and cannot replace a differently signed release.

### Android releases

Run these commands from the **repository root** with the Android environment
above, Bash, `unzip`, `cmp` and stable SDK Build Tools 35 or newer. Use one
Android build at a time per checkout. Tauri shares generated files and native
library links between its debug and release builds.

1. If this is a new app and you don't already have a key, run
   `pnpm android:key` once. Enter a strong password at the hidden prompts.
   The command creates a password-protected PKCS#12 keystore at
   `${XDG_CONFIG_HOME:-$HOME/.config}/tonearm/android/upload.p12`, with alias
   `tonearm-upload`. It refuses to overwrite an existing file. Back up the key
   securely and save its password separately. Keep both out of Git.
2. Set `mobile` and `androidVersionCode` in [`versions.json`](../versions.json),
   then run `pnpm android:release` and enter the password locally. For a one-off
   build, `--version-code 1001` overrides the code without editing the manifest.
3. Use the verified files in `dist/android/`. The copies in Gradle's build
   directory are unsigned intermediates.

| Output for code 1001 | Use |
|---|---|
| `tonearm-1001.apk` | Install directly on ARM64 or 32-bit ARM phones and TVs with `adb install -r dist/android/tonearm-1001.apk`. |
| `tonearm-1001.aab` | Upload to the Google Play internal testing track for `com.tonearm.player`. |
| `upload-certificate.pem` | Public certificate for the selected key, if Play requests it. Keep the private keystore local. |

Use `--apk` or `--aab` to build just one format. To reuse an existing
keystore, set `TONEARM_ANDROID_KEYSTORE` to its absolute path and
`TONEARM_ANDROID_KEY_ALIAS` to the alias. For automation, supply
`TONEARM_ANDROID_STORE_PASSWORD` through a secret manager and optionally
`TONEARM_ANDROID_KEY_PASSWORD` if an existing key has a different password.
The wrapper removes these variables before starting the build. It checks the
packaged Rust libraries against Cargo's release binaries, then uses
[Android's signing tools](https://developer.android.com/build/building-cmdline)
to align and sign the APK and sign the bundle. Signature verification runs
before the files are copied to the output directory.

**Decide how updates should work before the first Play release.**
With [Play App Signing](https://developer.android.com/studio/publish/app-signing)
Google can generate the app signing key and use your local key for uploads.
In that setup, a local APK and a Play install have different signing identities.
Android also treats debug builds differently. Switching between differently
signed installs of the same package typically requires uninstalling first,
which removes app data and downloads. To test Play updates, install from the
internal testing track. If sideloads and Play installs must update each other,
plan a shared app signing key before enrolling and use a separate upload key.

The APK includes the [Android TV launcher entry and banner](https://developer.android.com/training/tv/get-started/create).
Test remote navigation on the TV before opting into TV distribution.
See the [release checklist](testing/manual-checklist.md#android-releases).

Logs from the app: `adb logcat | grep -iE "tonearm|chromium|RustStdout"`.

## Server

```sh
cargo run -p tonearm-server                  # http://localhost:8350
TONEARM_MUSIC_DIR=~/Music cargo run -p tonearm-server
TONEARM_PORT=9000 TONEARM_LOG=debug cargo run -p tonearm-server
```

On first start, open the address in a browser and create the admin account,
or set `TONEARM_ADMIN_USER` and `TONEARM_ADMIN_PASSWORD` before starting (used
only while no account exists). Then add a library folder and scan it.

The API lives under `/api/v1`; its OpenAPI document is at
`/api/v1/openapi.json`. Clients authenticate with `Authorization: Bearer
<token>`, using the token from `POST /api/v1/auth/login` or a personal API
token from `POST /api/v1/auth/tokens`.

### Configuration

Settings are read from `tonearm.toml` in the config folder (written with
commented defaults on first start). Environment variables override the file:

| Variable | Default | Meaning |
| --- | --- | --- |
| `TONEARM_CONFIG_DIR` | `config` (`/config` in Docker) | Database, settings, cache |
| `TONEARM_CACHE_DIR` | `<config>/cache` | Artwork and thumbnails |
| `TONEARM_BIND` | `0.0.0.0` | Address to listen on |
| `TONEARM_PORT` | `8350` | Port |
| `TONEARM_MUSIC_DIR` | `/music` in Docker | Added as a library folder if it exists |
| `TONEARM_LIBRARY` | – | More library folders, separated like `PATH` (`:`) |
| `TONEARM_SCAN_ON_STARTUP` | `true` | Scan for changes when the server starts |
| `TONEARM_SESSION_DAYS` | `30` | How long an unused sign-in lasts |
| `TONEARM_MDNS` | `true` | Announce `_tonearm._tcp` and `_sendspin-server._tcp`, and discover [Sendspin players](sendspin.md) |
| `TONEARM_MDNS_NAME` | `Tonearm` | Name apps show for this server |
| `TONEARM_ADMIN_USER`, `TONEARM_ADMIN_PASSWORD` | – | First admin, if no account exists |
| `TONEARM_LOG` | `info` | Log filter, e.g. `debug` or `info,tonearm_server=debug` |

### Database and SQL

Migrations in `crates/tonearm-server/migrations` run at start. Queries written
with `sqlx::query!` are checked at compile time against `.sqlx/`. After adding
or changing one, regenerate it (needs `cargo install sqlx-cli
--no-default-features --features sqlite`):

```sh
cd crates/tonearm-server
export DATABASE_URL=sqlite://$PWD/dev.db
sqlx database create && sqlx migrate run
cd ../.. && cargo sqlx prepare --workspace -- --all-targets
```

### Tests

`cargo test -p tonearm-server` runs an end-to-end test against a temporary
database and a generated library (FLAC, WAV, a CUE sheet, covers): setup,
login, scan, browse, search, byte-exact Range streaming, incremental rescans
and permissions. Fixtures come from `tonearm_library::testing`.

## Admin UI

The web build includes admin at `/`, the paired kiosk at `/kiosk` and the
separate [browser player entry point](browser-player.md) at `/player`.
The release binary embeds both HTML entries from `ui/packages/admin/dist`, so run
`pnpm build` before `cargo build --release`. Debug builds read the folder from
disk, so a rebuilt UI shows up on reload. For UI work, run the Vite dev server;
it forwards `/api` (including the scan WebSocket) and `/healthz` to the server.

```sh
cargo run -p tonearm-server                  # terminal 1
pnpm --filter @tonearm/admin dev             # terminal 2, http://localhost:5173
TONEARM_SERVER=http://nas.local:8350 pnpm --filter @tonearm/admin dev   # use another server
```

## Docker image

Pushing a stable tag such as `v0.1.5` publishes these tags under
`ghcr.io/azazel55605/tonearm`. CI builds the images without publishing them.

| Runtime | Platforms | Example tags |
|---|---|---|
| Full | amd64, arm64 | `0.1.5`, `0.1`, `latest` |
| Slim | amd64, arm64 | `0.1.5-slim`, `0.1-slim`, `latest-slim` |
| NVIDIA | amd64 | `0.1.5-nvidia`, `0.1-nvidia`, `latest-nvidia` |

The NVIDIA build checks that FFmpeg includes H.264 and HEVC NVENC encoders.
Testing the host driver and GPU requires running the image on NVIDIA hardware.

```sh
docker build -t tonearm .                    # with ffmpeg
docker build -t tonearm:slim --target slim . # without ffmpeg
docker build -t tonearm:nvidia --target nvidia . # Debian with NVENC-enabled ffmpeg
docker run --rm --network host -e PUID=$(id -u) -e PGID=$(id -g) \
  -v "$PWD/config:/config" -v /path/to/music:/music:ro tonearm
```

For arm64 (e.g. a NAS) from an amd64 machine: `docker buildx build --platform
linux/arm64 -t tonearm:arm64 --load .` (the runtime stage needs QEMU/binfmt;
the Rust build itself is cross-compiled).

See `docker-compose.example.yml` for a Compose setup. The image builds the
admin UI itself and compiles SQL from `.sqlx/`, so it needs neither Node nor a
database on the build machine. The Linux example uses host networking for
SSDP and mDNS. See [Casting](../README.md#casting) for bridge networking,
receiver registration from a phone or desktop, and the media return address.

For [NVIDIA Compose setup](../README.md#nvidia-acceleration-in-docker), use
the override from this checkout. To verify the driver and hardware encoder
without a TV, run this check after building the NVIDIA image. It uses
the same unprivileged user as the server and encodes 192 frames of 4K60.

```sh
docker compose -f docker-compose.yml -f docker-compose.nvidia.yml run --rm --no-deps tonearm \
  ffmpeg -hide_banner -nostdin -f lavfi -i testsrc2=size=3840x2160:rate=60 \
  -frames:v 192 -c:v hevc_nvenc -preset p3 -profile:v main -level:v 5.1 -tier:v main \
  -spatial-aq 1 -b:v 24000k -maxrate 24000k -bufsize 40000k -g 96 -bf 0 -f null -
```

On an NVIDIA development host with NVENC-enabled FFmpeg and ffprobe,
`cargo test -p tonearm-server --lib nvenc_encodes_4k60_on_the_host -- --ignored`
checks both TV scenes and a seek. It fails if the encoder falls back.

## Checks (same as CI)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny --all-features --locked check
pnpm audit --audit-level low
pnpm version:check && pnpm tokens:check && pnpm lint && pnpm typecheck && pnpm test && pnpm build
c++ -std=c++17 -Wall -Wextra -Werror apps/tonearm-app/src-tauri/gen/android/app/src/test/cpp/usb_clock_test.cpp -o /tmp/tonearm-usb-clock
/tmp/tonearm-usb-clock
python3 -m unittest discover -s integrations/reader -v
```

Run the [Home Assistant tests](../integrations/home-assistant/README.md#development)
in a Python 3.14 virtual environment. For the Android JVM tests on x86_64 Linux,
set `ANDROID_HOME` and `JAVA_HOME` as in [Android app](#android-app) with JDK 21.

```sh
"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "platforms;android-37.0" \
  "build-tools;37.0.0" "ndk;30.0.16248370" "cmake;4.1.2"
export NDK_HOME="$ANDROID_HOME/ndk/30.0.16248370"
rustup target add aarch64-linux-android
./scripts/test-android.sh
```

The script generates the native bindings with Cargo, runs
`:app:testArm64DebugUnitTest` and `:app:testX86_64DebugUnitTest` and checks
that each app test report contains executed tests. It needs no device,
APK or signing key.

The [Dependency security workflow](../.github/workflows/security.yml) runs
both dependency checks independently on pull requests, pushes to `main` and
daily at 05:17 UTC. You can also start it from the Actions tab. Cargo-deny
checks the workspace against RustSec and enforces [deny.toml](../deny.toml).
The pnpm audit checks the shared lockfile, including development and optional
dependencies, and fails on low or higher severity advisories. Neither check
applies automatic fixes.

Things that need real hardware are listed in
[`testing/manual-checklist.md`](testing/manual-checklist.md).

## Packaging the desktop app

### Installers from CI

The **Release app** workflow builds `.deb`, `.rpm` and `.tar.xz` (Linux) and
`.exe`/`.msi` (Windows). Linux packages are built on Ubuntu 24.04 and need a
distribution of that age or newer. Run it by hand from the Actions tab to get them as
artifacts, or push a `v<version>` tag to attach them to a release.

### Arch Linux

For a release, download the **PKGBUILD** asset from GitHub Releases into an
empty directory. For v0.1.5 use the [checked-in recipe](../packaging/arch/tonearm/PKGBUILD)
on `main`. That tag predates the release asset and its original recipe skips
checksum verification. Review the recipe, then run these commands in its directory.

```sh
makepkg --verifysource
makepkg -si
```

The [release workflow](../.github/workflows/release-app.yml) generates the
recipe after tagging. It checks the archive's embedded commit against the
local tag and pins its SHA-256. The desktop version comes from the tagged
`versions.json`. To reproduce the recipe from a checkout containing the tag,
run these commands at the repository root.

```sh
mkdir -p dist/arch
packaging/arch/release.sh v0.1.5 > dist/arch/PKGBUILD
```

`pnpm version:sync` keeps the checked-in release recipe pinned to its
published source. To build the latest commit on `main`, use
`packaging/arch/tonearm-git` and run `makepkg -si` there. That recipe follows
Git and has no fixed archive checksum. Both packages run engine and client
tests and use `packaging/linux/build.sh` and `packaging/linux/install.sh`.
