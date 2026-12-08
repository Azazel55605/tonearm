#!/bin/sh
# Builds the release app binary with the web UI embedded:
#   packaging/linux/build.sh <repo>
# Needs Rust (stable), Node 24+ and pnpm. Output: <repo>/target/release/tonearm-app
set -eu
cd "$1"
export CARGO_TERM_COLOR=never
pnpm install --frozen-lockfile
cd apps/tonearm-app
# `tauri build` embeds the built UI (the custom-protocol feature); without
# bundling it only produces the binary, which the packages install.
pnpm tauri build --no-bundle --ci
