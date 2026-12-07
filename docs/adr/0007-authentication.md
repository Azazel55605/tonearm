# 0007. Authentication

- **Status:** Proposed (to be confirmed when Phase 1 starts)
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
- Roles: `admin` and `user` initially.
- The OpenSubsonic layer supports the API-key authentication extension only;
  legacy password/token authentication is not offered.

## Consequences

- A database leak does not expose passwords or usable tokens.
- Some older Subsonic clients that do not support API keys will not work.
