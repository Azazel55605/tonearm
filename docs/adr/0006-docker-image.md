# 0006. Server container image

- **Status:** Accepted
- **Date:** 2026-12-07

## Context

The server targets NAS devices and small Linux hosts on amd64 and arm64.
Operators expect the conventions of popular self-hosted images: a small
image, non-root execution, `PUID`/`PGID` to match file ownership, a
read-only music mount and a health check.

## Decision

- **Build:** the Rust binary is cross-compiled on the build machine's native
  platform with `tonistiigi/xx` into a fully static musl binary
  (`xx-verify --static`). Only the small runtime stage runs under emulation
  for foreign architectures.
- **Runtime:** Alpine. Distroless was rejected because dropping privileges to
  a runtime-chosen `PUID`/`PGID` needs a shell and `su-exec`.
- **Entrypoint:** when started as root, creates the user/group, fixes
  ownership of `/config` only when it is wrong, refuses `PUID=0`, and
  `exec`s the server via `su-exec`. When started as non-root (`user:`), runs
  directly.
- **Volumes:** `/config` (state, read-write) and `/music` (read-only).
- **Health:** `GET /healthz`, used by the image `HEALTHCHECK`.
- **Shutdown:** the server handles SIGTERM and exits cleanly.
- **Targets:** `full` (default, with ffmpeg) and `slim` (see ADR 0005).

## NVIDIA runtime (2026-12-13)

The optional `nvidia` build target uses Debian with its NVENC-enabled
[FFmpeg package](https://packages.debian.org/trixie/ffmpeg) and `gosu`
for the same PUID/PGID behaviour. The NVIDIA Container Toolkit injects
the host GPU driver libraries. The [Compose override](../../docker-compose.nvidia.yml)
builds this target locally. The published full and slim images stay on Alpine.

## Consequences

- No QEMU-emulated Rust compilation, so multi-arch builds stay fast.
- The admin UI will be built in a Node stage and embedded in the binary
  once it is served by the server (Phase 1).
