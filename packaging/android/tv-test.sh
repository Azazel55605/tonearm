#!/usr/bin/env bash
# Build the existing TV test app without changing the release or its signing key.
set -euo pipefail
unset TONEARM_ANDROID_STORE_PASSWORD TONEARM_ANDROID_KEY_PASSWORD
cd "$(dirname "$0")/../.."
root=$PWD
sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
[[ -d "$sdk/build-tools" ]] || { echo "Set ANDROID_HOME to your Android SDK." >&2; exit 1; }
tools=$(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 -type d -name '[0-9]*' ! -name '*-*' | sort -V | tail -1)
[[ -x "$tools/aapt" && -x "$tools/apksigner" ]] || { echo "Install Android SDK Build Tools." >&2; exit 1; }

# Keep TV Test upgrades ahead of the 1005 AC-3 build.
export TONEARM_ANDROID_VERSION_CODE=${TONEARM_ANDROID_VERSION_CODE:-$(node -p "Math.max(1006, require('./versions.json').androidVersionCode)")}
export TONEARM_TV_TEST=1
cd apps/tonearm-app
pnpm tauri android build --ci --target aarch64 armv7 --apk
apk=src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk
metadata=$("$tools/aapt" dump badging "$apk")
if [[ $metadata != *"package: name='com.tonearm.player.tvtest' versionCode='$TONEARM_ANDROID_VERSION_CODE'"* ||
      $metadata != *"leanback-launchable-activity: name='com.tonearm.player.MainActivity'"* ||
      $metadata != *"application-label:'Tonearm TV Test'"* ]]; then
    echo "Unexpected Android TV test package, version or launcher." >&2
    exit 1
fi
"$tools/apksigner" verify --print-certs "$apk"
mkdir -p "$root/dist/android"
cp "$apk" "$root/dist/android/tonearm-tv-test.apk"
printf 'Built %s/dist/android/tonearm-tv-test.apk\n' "$root"
