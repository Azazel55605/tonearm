# syntax=docker/dockerfile:1
#
# Tonearm server image.
#
#   docker build -t tonearm .                 # default: includes ffmpeg for transcoding
#   docker build -t tonearm:slim --target slim .
#
# The Rust binary is cross-compiled on the build machine's native platform
# (no QEMU) using tonistiigi/xx, then copied into a small Alpine runtime.

ARG ALPINE_VERSION=3.25

FROM --platform=$BUILDPLATFORM tonistiigi/xx:1.10.0 AS xx

FROM --platform=$BUILDPLATFORM rust:1-alpine AS builder
COPY --from=xx / /
RUN apk add --no-cache clang lld
ARG TARGETPLATFORM
RUN xx-apk add --no-cache musl-dev gcc
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
# Workspace member; only its manifest and sources are needed for Cargo to load the workspace.
COPY apps/tonearm-app/src-tauri/Cargo.toml apps/tonearm-app/src-tauri/build.rs apps/tonearm-app/src-tauri/
COPY apps/tonearm-app/src-tauri/src apps/tonearm-app/src-tauri/src
COPY fixtures ./fixtures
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
      org.opencontainers.image.source="https://github.com/Azazel55605/tonearm"

# Default target: adds ffmpeg, run as a separate process for transcoding (see docs/adr/0005).
FROM slim AS full
RUN apk add --no-cache ffmpeg
