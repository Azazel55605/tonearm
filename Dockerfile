# syntax=docker/dockerfile:1
#
# Tonearm server image.
#
#   docker build -t tonearm .                 # default: includes ffmpeg for transcoding
#   docker build -t tonearm:slim --target slim .
#   docker build -t tonearm:nvidia --target nvidia .
#
# The admin UI is built first and embedded in the binary. The Rust binary is
# cross-compiled on the build machine's native platform (no QEMU) using
# tonistiigi/xx, then copied into the selected runtime.

ARG ALPINE_VERSION=3.25

# Only pure Python wheels cross architectures. No package installer, network
# service or provider credentials are needed in the running container.
FROM --platform=$BUILDPLATFORM python:3.13-slim AS youtube
COPY crates/tonearm-server/src/api/providers/ytmusic/requirements.txt /tmp/requirements.txt
RUN python -m pip install --no-cache-dir --no-compile --disable-pip-version-check \
      --only-binary=:all: --platform any --require-hashes --target /opt/tonearm-ytmusic \
      -r /tmp/requirements.txt
FROM node:24-bookworm-slim AS youtube-node

FROM --platform=$BUILDPLATFORM node:24-alpine AS ui
RUN npm install -g pnpm@12.26.0
WORKDIR /src
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml tsconfig.base.json ./
COPY versions.json ./
COPY ui ./ui
COPY fixtures ./fixtures
# The remaining workspace members only need manifests for the frozen install.
COPY apps/site/package.json apps/site/
COPY apps/tonearm-app/package.json apps/tonearm-app/
RUN --mount=type=cache,target=/root/.local/share/pnpm/store,sharing=locked \
    pnpm install --frozen-lockfile --filter "@tonearm/admin..." \
 && pnpm --filter @tonearm/admin build

# Apply the same versions when building directly from a checkout on the NAS.
# Keep Rust source changes out of the web build's cache key.
FROM --platform=$BUILDPLATFORM node:24-alpine AS manifests
WORKDIR /src
COPY versions.json Cargo.toml Cargo.lock ./
COPY scripts/versions.mjs ./scripts/
COPY crates ./crates
COPY apps/tonearm-app/src-tauri/Cargo.toml apps/tonearm-app/src-tauri/
RUN node scripts/versions.mjs --rust-only

FROM --platform=$BUILDPLATFORM tonistiigi/xx:1.10.0 AS xx

FROM --platform=$BUILDPLATFORM rust:1-alpine AS builder
COPY --from=xx / /
RUN apk add --no-cache clang lld
ARG TARGETPLATFORM
RUN xx-apk add --no-cache musl-dev gcc
WORKDIR /src
COPY rust-toolchain.toml ./
COPY --from=manifests /src/Cargo.toml /src/Cargo.lock ./
COPY --from=manifests /src/crates ./crates
# Workspace member; only its manifest and sources are needed for Cargo to load the workspace.
COPY --from=manifests /src/apps/tonearm-app/src-tauri/Cargo.toml apps/tonearm-app/src-tauri/
COPY apps/tonearm-app/src-tauri/build.rs apps/tonearm-app/src-tauri/
COPY apps/tonearm-app/src-tauri/src apps/tonearm-app/src-tauri/src
COPY fixtures ./fixtures
# Checked SQL queries, so the build needs no database (see `cargo sqlx prepare`).
COPY .sqlx ./.sqlx
ENV SQLX_OFFLINE=true
COPY --from=ui /src/ui/packages/admin/dist ./ui/packages/admin/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/build,id=tonearm-build-$TARGETPLATFORM \
    xx-cargo build --release --locked -p tonearm-server --target-dir ./build \
 && cp ./build/$(xx-cargo --print-target-triple)/release/tonearm-server /tonearm-server \
 && xx-verify --static /tonearm-server

FROM alpine:${ALPINE_VERSION} AS slim
RUN apk add --no-cache su-exec ca-certificates
COPY --from=builder /tonearm-server /usr/local/bin/tonearm-server
COPY docker/entrypoint.sh /usr/local/bin/entrypoint.sh
ENV TONEARM_PORT=8350 \
    TONEARM_CONFIG_DIR=/config \
    TONEARM_MUSIC_DIR=/music \
    PUID=1000 \
    PGID=1000
VOLUME ["/config"]
EXPOSE 8350
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD wget -qO- "http://127.0.0.1:${TONEARM_PORT}/healthz" >/dev/null || exit 1
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["tonearm-server"]
LABEL org.opencontainers.image.title="Tonearm server" \
      org.opencontainers.image.description="Self-hosted, bit-perfect music server" \
      org.opencontainers.image.source="https://github.com/Azazel55605/tonearm" \
      org.opencontainers.image.licenses="MIT"

# NVENC needs a glibc runtime for the host's NVIDIA libraries. Debian's FFmpeg
# includes H.264 and HEVC NVENC. Docker supplies the driver at runtime via the toolkit.
FROM debian:trixie-slim AS nvidia
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      ca-certificates ffmpeg libchromaprint-tools fonts-dejavu-core gosu wget python3 \
 && fpcalc -version \
 && ffmpeg -hide_banner -encoders 2>/dev/null | grep -qw h264_nvenc \
 && rm -rf /var/lib/apt/lists/*
RUN ffmpeg -hide_banner -encoders 2>/dev/null | grep -qw hevc_nvenc
COPY --from=youtube-node /usr/local/bin/node /usr/local/bin/node
COPY --from=youtube /opt/tonearm-ytmusic /opt/tonearm-ytmusic
ENV TONEARM_YTMUSIC_PYTHON=/usr/bin/python3
RUN node --version && python3 -I -c 'import sys; sys.path.insert(0,"/opt/tonearm-ytmusic"); import yt_dlp, yt_dlp_ejs, ytmusicapi'
COPY --from=builder /tonearm-server /usr/local/bin/tonearm-server
COPY docker/entrypoint.sh /usr/local/bin/entrypoint.sh
ENV TONEARM_PORT=8350 \
    TONEARM_CONFIG_DIR=/config \
    TONEARM_MUSIC_DIR=/music \
    PUID=1000 \
    PGID=1000
VOLUME ["/config"]
EXPOSE 8350
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD wget -qO- "http://127.0.0.1:${TONEARM_PORT}/healthz" >/dev/null || exit 1
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["tonearm-server"]
LABEL org.opencontainers.image.title="Tonearm server (NVIDIA)" \
      org.opencontainers.image.source="https://github.com/Azazel55605/tonearm" \
      org.opencontainers.image.licenses="MIT"

# Default target: adds ffmpeg, run as a separate process for transcoding (see docs/adr/0005).
FROM slim AS full
RUN apk add --no-cache ffmpeg chromaprint font-dejavu python3 nodejs && fpcalc -version
COPY --from=youtube /opt/tonearm-ytmusic /opt/tonearm-ytmusic
ENV TONEARM_YTMUSIC_PYTHON=/usr/bin/python3
RUN node --version && python3 -I -c 'import sys; sys.path.insert(0,"/opt/tonearm-ytmusic"); import yt_dlp, yt_dlp_ejs, ytmusicapi'
