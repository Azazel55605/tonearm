# 0004. Server database

- **Status:** Proposed (to be confirmed when Phase 1 starts)
- **Date:** 2026-12-07

## Context

The server is self-hosted, often on a NAS with modest hardware. Libraries range
from hundreds to hundreds of thousands of tracks. Operators expect a single
container with no external services.

## Decision

- SQLite in WAL mode, stored under `/config`.
- `sqlx` with embedded migrations; queries checked at compile time with
  offline metadata committed to the repository.
- FTS5 virtual table for search across titles, artists and albums.
- Backups use SQLite's online backup API so they are consistent while the
  server runs.

## Consequences

- No separate database container; backups are single files.
- Write concurrency is limited to one writer; scans batch their writes.
- SQLite must be built with FTS5 (bundled build via `libsqlite3-sys`).
