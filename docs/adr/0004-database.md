# 0004. Server database

- **Status:** Accepted (Phase 1)
- **Date:** 2026-12-07

## Context

The server is self-hosted, often on a NAS with modest hardware. Libraries range
from hundreds to hundreds of thousands of tracks. Operators expect a single
container with no external services.

## Decision

- SQLite in WAL mode, stored under `/config`.
- `sqlx` with embedded migrations. Writes and authentication queries are
  checked at compile time (`query!`), with offline metadata committed in
  `.sqlx/` so builds need no database. Regenerate it after changing a query:
  `cargo sqlx prepare --workspace -- --all-targets` with `DATABASE_URL` set.
- Read queries for the library go through three views (`artist_summaries`,
  `album_summaries`, `track_details`) and use runtime-checked `query_as` with
  `QueryBuilder` for sorting and paging. The views keep the SQL in one place;
  the API integration test covers these queries instead of the compiler.
- Tables are `STRICT`; foreign keys are on; artwork rows are shared by hash.
- FTS5 virtual table for search across titles, artists and albums.
- Backups use SQLite's online backup API so they are consistent while the
  server runs (not built yet; until then, stop the server before copying
  `tonearm.db`).

## Consequences

- No separate database container; backups are single files.
- Write concurrency is limited to one writer; scans batch their writes.
- SQLite must be built with FTS5 (bundled build via `libsqlite3-sys`).
- Search uses FTS5 with `unicode61 remove_diacritics 2`, so "cafe" finds
  "Café"; triggers keep the index in step with artists, albums and tracks.
- A query change without regenerating `.sqlx/` fails CI (`SQLX_OFFLINE`).
