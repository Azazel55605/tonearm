#!/usr/bin/env bash
# Keep private signing inputs away from Gradle, Cargo and the UI build.
set +x
set -euo pipefail

fail() { printf 'Android release: %s\n' "$*" >&2; exit 1; }

command_name=${1:-}
shift || true
apk=true
aab=true
code=${TONEARM_ANDROID_VERSION_CODE:-}
while (($#)); do
    case "$1" in
        --version-code) code=${2:?Missing version code}; shift ;;
        --apk) aab=false ;;
        --aab) apk=false ;;
        -h|--help)
            echo 'pnpm android:key'
            echo 'pnpm android:release [--version-code N] [--apk | --aab]'
            exit 0 ;;
        *) fail "Unknown option: $1" ;;
    esac
    shift
done
if [[ -n $code ]]; then
    [[ $code =~ ^[1-9][0-9]{0,9}$ && $code -le 2100000000 ]] || fail "Version code must be between 1 and 2100000000."
fi
[[ $apk == true || $aab == true ]] || fail "Omit both format flags to build both."

root=$(cd "$(dirname "$0")/../.." && pwd -P)
keystore=${TONEARM_ANDROID_KEYSTORE:-${XDG_CONFIG_HOME:-$HOME/.config}/tonearm/android/upload.p12}
alias_name=${TONEARM_ANDROID_KEY_ALIAS:-tonearm-upload}
[[ $keystore == /* ]] || fail "Use an absolute keystore path."
if [[ -n ${JAVA_HOME:-} ]]; then export PATH="$JAVA_HOME/bin:$PATH"; fi
command -v keytool >/dev/null || fail "Point JAVA_HOME at JDK 17 or 21."
case "$command_name" in
    key)
        [[ ! -e $keystore && ! -L $keystore ]] || fail "Refusing to overwrite $keystore."
        [[ $keystore != "$root/"* ]] || fail "Create your upload key outside this checkout." ;;
    build)
        [[ -f $keystore ]] || fail "No keystore at $keystore. Run pnpm android:key or set TONEARM_ANDROID_KEYSTORE."
        [[ $alias_name != androiddebugkey ]] || fail "Use a release key."
        sdk=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
        [[ -d "$sdk/build-tools" ]] || fail "Set ANDROID_HOME to your Android SDK."
        # Only use stable tools, even when preview SDKs are also installed.
        tools=$(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 -type d -name '[0-9]*' ! -name '*-*' | sort -V | tail -1)
        [[ -x "$tools/apksigner" && -x "$tools/zipalign" && -x "$tools/aapt" ]] || fail "Install Android SDK Build Tools 35 or newer."
        command -v jarsigner >/dev/null || fail "Install the full JDK."
        command -v unzip >/dev/null || fail "Install unzip for native library verification." ;;
    *) fail "Use pnpm android:key or pnpm android:release." ;;
esac

store_password=${TONEARM_ANDROID_STORE_PASSWORD:-}
key_password=${TONEARM_ANDROID_KEY_PASSWORD:-}
unset TONEARM_ANDROID_STORE_PASSWORD TONEARM_ANDROID_KEY_PASSWORD TONEARM_TV_TEST
if [[ -z $store_password ]]; then
    [[ -t 0 ]] || fail "Use an interactive terminal or supply TONEARM_ANDROID_STORE_PASSWORD as a secret."
    IFS= read -rs -p "Keystore password: " store_password
    printf '\n'
    if [[ $command_name == key ]]; then
        IFS= read -rs -p "Repeat password: " repeat
        printf '\n'
        [[ $repeat == "$store_password" ]] || fail "Passwords differ."
        unset repeat
    fi
fi
[[ -n $store_password ]] || fail "An empty password isn't allowed."
key_password=${key_password:-$store_password}

# Only the signing tools receive passwords. Their argument lists contain names.
with_passwords() {
    TONEARM_STORE="$store_password" TONEARM_KEY="$key_password" "$@"
}
store_args=(-keystore "$keystore" -storepass:env TONEARM_STORE)
if [[ $command_name == key ]]; then
    umask 077
    mkdir -p "$(dirname "$keystore")"
    with_passwords keytool -genkeypair "${store_args[@]}" -storetype PKCS12 \
        -alias "$alias_name" -dname "CN=Tonearm Upload" -keyalg RSA -keysize 3072 -validity 10000
    printf 'Created %s. Back up the keystore and its password separately.\n' "$keystore"
    exit 0
fi

# Check the credentials before starting an expensive native build.
out=${TONEARM_ANDROID_OUTPUT_DIR:-"$root/dist/android"}
mkdir -p "$out"
stage=$(mktemp -d "$out/.signing.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
with_passwords keytool -exportcert "${store_args[@]}" -alias "$alias_name" -rfc \
    -file "$stage/upload-certificate.pem"
app="$root/apps/tonearm-app"
gradle="$app/src-tauri/gen/android/app"
outputs="$gradle/build/outputs"
mobile_version=$(cd "$root" && node -p "require('./versions.json').mobile")
code=${code:-$(cd "$root" && node -p "require('./versions.json').androidVersionCode")}
formats=()
if $apk; then formats+=(--apk); fi
if $aab; then formats+=(--aab); fi
(
    cd "$app"
    export TONEARM_ANDROID_VERSION_CODE="$code"
    pnpm tauri android build --ci --target aarch64 armv7 "${formats[@]}"
)
prefix="tonearm-$code"
files=(upload-certificate.pem)

# Tauri switches shared jniLibs links when building debug and release. Check
# the contents of the actual archives, even after a successful Gradle build.
check_libraries() {
    local archive=$1 path=$2 target=${CARGO_TARGET_DIR:-"$root/target"}
    if [[ $target != /* ]]; then target="$app/$target"; fi
    unzip -p "$archive" "${path}lib/arm64-v8a/libtonearm_app_lib.so" |
        cmp -s - "$target/aarch64-linux-android/release/libtonearm_app_lib.so" ||
        fail "ARM64 release library mismatch. Finish any other Android builds and retry."
    unzip -p "$archive" "${path}lib/armeabi-v7a/libtonearm_app_lib.so" |
        cmp -s - "$target/armv7-linux-androideabi/release/libtonearm_app_lib.so" ||
        fail "ARMv7 release library mismatch. Finish any other Android builds and retry."
}
unsigned_apk="$outputs/apk/universal/release/app-universal-release-unsigned.apk"
unsigned_aab="$outputs/bundle/universalRelease/app-universal-release.aab"
if $apk; then check_libraries "$unsigned_apk" ""; fi
if $aab; then check_libraries "$unsigned_aab" "base/"; fi
if $apk; then
    metadata=$("$tools/aapt" dump badging "$unsigned_apk")
    [[ $metadata == *"package: name='com.tonearm.player' versionCode='$code' versionName='$mobile_version'"* &&
       $metadata != *"application-debuggable"* ]] || fail "Unexpected APK package, version or build type."
    "$tools/zipalign" -P 16 4 "$unsigned_apk" "$stage/aligned.apk"
    with_passwords "$tools/apksigner" sign --ks "$keystore" --ks-key-alias "$alias_name" \
        --ks-pass env:TONEARM_STORE --key-pass env:TONEARM_KEY \
        --out "$stage/$prefix.apk" "$stage/aligned.apk"
    "$tools/zipalign" -c -P 16 4 "$stage/$prefix.apk"
    "$tools/apksigner" verify --verbose --print-certs "$stage/$prefix.apk"
    files+=("$prefix.apk")
fi
if $aab; then
    with_passwords jarsigner "${store_args[@]}" -keypass:env TONEARM_KEY \
        -signedjar "$stage/$prefix.aab" "$unsigned_aab" "$alias_name"
    with_passwords jarsigner -verify -strict "${store_args[@]}" "$stage/$prefix.aab" "$alias_name"
    files+=("$prefix.aab")
fi

# Never publish a partial pair if one signature fails verification.
for file in "${files[@]}"; do
    mv -f "$stage/$file" "$out/$file"
    printf 'Verified %s\n' "$out/$file"
done
