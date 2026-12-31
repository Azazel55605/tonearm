# 0007. Authentication

- **Status:** Accepted (Phase 1)
- **Date:** 2026-12-07

## Context

The server has multiple users with roles, is used by first-party apps and the
admin UI, and should later expose an OpenSubsonic-compatible API for
third-party clients. Legacy Subsonic authentication (`t` + `s` token, or a
plaintext/hex password parameter) requires the server to be able to recover
each user's password.

## Decision

- Passwords are hashed with Argon2id and never stored recoverably.
- Interactive logins create session tokens; automation uses scoped API
  tokens. Both are random, shown once, and stored only as hashes.
- Roles: `admin` and `user` initially. Scopes: `read`, `stream`, `scan`,
  `admin`. Admins hold all four, users `read` and `stream`. An API token's
  scopes are limited to its owner's current role, so demoting a user also
  narrows their tokens.
- Tokens are 32 random bytes, base64url, prefixed `tas_` (session) or `tak_`
  (API token); only their SHA-256 is stored. Clients send
  `Authorization: Bearer …`; the admin UI uses an `HttpOnly`, `SameSite=Strict`
  cookie instead.
- The [signed-in browser player](../browser-player.md) uses a separate
  `tap_` session. Its `tonearm_player` cookie is scoped to `/api/v1/player`.
  It grants only read and stream access, including for admin accounts.
  Only the player adapter accepts it. The adapter ignores the admin cookie
  and bearer tokens. Media URLs carry a public session identifier to reject
  stale tabs after an account switch. Authentication still requires the cookie.
- Sessions slide: each use extends them up to `session_days`. A password
  change or reset ends the user's other sessions.
- Ten failed logins for a username within 15 minutes block it for the rest of
  that window. Unknown usernames are checked against a dummy hash so timing
  doesn't reveal which accounts exist.
- The first admin is created in the browser (`/api/v1/setup`, open only while
  no account exists) or from `TONEARM_ADMIN_USER` / `TONEARM_ADMIN_PASSWORD`.
- The OpenSubsonic layer supports the API-key authentication extension only;
  legacy password/token authentication is not offered.

## Consequences

- A database leak does not expose passwords or usable tokens.
- Some older Subsonic clients that do not support API keys will not work.
