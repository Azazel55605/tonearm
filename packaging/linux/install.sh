#!/bin/sh
# Installs a built Tonearm app into a package root: the binary, desktop entry,
# icons and licence. Shared by the Arch PKGBUILDs and the .tar.xz pipeline.
#   packaging/linux/install.sh <repo> <destdir> [<prefix>]
set -eu
repo=$1
dest=$2
prefix=${3:-/usr}
icons="$repo/apps/tonearm-app/src-tauri/icons"

install -Dm755 "$repo/target/release/tonearm-app" "$dest$prefix/bin/tonearm"
install -Dm644 "$repo/packaging/linux/tonearm.desktop" \
  "$dest$prefix/share/applications/tonearm.desktop"
install -Dm644 "$icons/32x32.png" "$dest$prefix/share/icons/hicolor/32x32/apps/tonearm.png"
install -Dm644 "$icons/64x64.png" "$dest$prefix/share/icons/hicolor/64x64/apps/tonearm.png"
install -Dm644 "$icons/128x128.png" "$dest$prefix/share/icons/hicolor/128x128/apps/tonearm.png"
install -Dm644 "$icons/128x128@2x.png" "$dest$prefix/share/icons/hicolor/256x256/apps/tonearm.png"
install -Dm644 "$repo/apps/tonearm-app/assets/icon.svg" \
  "$dest$prefix/share/icons/hicolor/scalable/apps/tonearm.svg"
install -Dm644 "$repo/LICENSE" "$dest$prefix/share/licenses/tonearm/LICENSE"
