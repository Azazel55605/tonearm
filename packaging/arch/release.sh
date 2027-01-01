#!/usr/bin/env bash
# The hash of a tag archive cannot be embedded in that same tag. Build the
# standalone PKGBUILD from the published bytes and the checked-out recipe.
set -euo pipefail
cd "$(dirname "$0")/../.."
tag=${1:?Pass the release tag, e.g. v0.1.5}
semver='^[0-9]+\.[0-9]+\.[0-9]+([-+][a-zA-Z0-9.-]+)*$'
if [[ "$tag" != v* || ! "${tag#v}" =~ $semver ]]; then
    echo "Expected a release tag, got $tag" >&2
    exit 1
fi
expected=$(git rev-parse --verify "refs/tags/$tag^{commit}")
# A server release may use a different version from its desktop app.
version=$(git show "$expected:versions.json" | node -p "JSON.parse(require('node:fs').readFileSync(0,'utf8')).desktop")
if [[ ! "$version" =~ $semver ]]; then
    echo "Missing or invalid desktop version in $tag" >&2
    exit 1
fi
archive=$(mktemp)
trap 'rm -f -- "$archive"' EXIT
curl --fail --silent --show-error --location --retry 3 \
    "https://github.com/Azazel55605/tonearm/archive/refs/tags/$tag.tar.gz" -o "$archive"
# GitHub embeds the source commit in the archive's first two tar blocks.
actual=$(gzip -cd "$archive" | { git get-tar-commit-id; cat > /dev/null; })
if [[ "$expected" != "$actual" ]]; then
    echo "The archive does not match the local $tag commit." >&2
    exit 1
fi
digest=$(sha256sum "$archive" | cut -d' ' -f1)
sed -e "s/^_version=.*/_version=$version/" \
    -e "s/^_source_version=.*/_source_version=${tag#v}/" \
    -e "s/^sha256sums=.*/sha256sums=('$digest')/" packaging/arch/tonearm/PKGBUILD
