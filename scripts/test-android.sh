#!/usr/bin/env bash
# Run the app's Android JVM tests on Linux without building or signing an APK.
set -euo pipefail
cd "$(dirname "$0")/.."

: "${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK}"
: "${NDK_HOME:?Set NDK_HOME to the Android NDK}"
toolchain="$NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CC_aarch64_linux_android="$toolchain/aarch64-linux-android24-clang"
export CXX_aarch64_linux_android="$toolchain/aarch64-linux-android24-clang++"
export AR_aarch64_linux_android="$toolchain/llvm-ar"

# A checkout lacks the ignored Kotlin bindings and Gradle includes. Generate
# both using the build scripts of the Tauri and Wry versions in Cargo.lock.
export TAURI_ANDROID_PROJECT_PATH="$PWD/apps/tonearm-app/src-tauri/gen/android"
export WRY_ANDROID_PACKAGE=com.tonearm.player
export WRY_ANDROID_LIBRARY=tonearm_app_lib
export WRY_ANDROID_KOTLIN_FILES_OUT_DIR="$TAURI_ANDROID_PROJECT_PATH/app/src/main/java/${WRY_ANDROID_PACKAGE//.//}/generated"
mkdir -p "$WRY_ANDROID_KOTLIN_FILES_OUT_DIR"
cargo check --locked --target aarch64-linux-android -p tonearm-app --lib

cd "$TAURI_ANDROID_PROJECT_PATH"
./gradlew --no-daemon :app:testArm64DebugUnitTest :app:testX86_64DebugUnitTest

# A successful Gradle invocation can still mean NO-SOURCE.
python3 - <<'PY'
from pathlib import Path
from xml.etree import ElementTree

for variant in ("Arm64", "X86_64"):
    task = f"test{variant}DebugUnitTest"
    reports = Path("app/build/test-results", task).glob("TEST-*.xml")
    executed = sum(
        case.find("skipped") is None
        for report in reports
        for case in ElementTree.parse(report).iter("testcase")
    )
    if not executed:
        raise SystemExit(f"No app tests ran in {task}")
    print(f"{task} passed {executed} tests")
PY
