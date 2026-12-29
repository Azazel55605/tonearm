-- One Noise identity across restarts. Kiosks only retain an opaque scoped token.
CREATE TABLE sendspin_identity (
    id INTEGER PRIMARY KEY CHECK(id=1),
    secret TEXT NOT NULL
) STRICT;
CREATE TABLE sendspin_players (
    id TEXT PRIMARY KEY,
    owner INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('browser','sendspin')),
    credential TEXT UNIQUE NOT NULL,
    group_id TEXT NOT NULL,
    group_name TEXT NOT NULL,
    volume INTEGER NOT NULL DEFAULT 80 CHECK(volume BETWEEN 0 AND 100),
    muted INTEGER NOT NULL DEFAULT 0,
    delay_ms INTEGER NOT NULL DEFAULT 0 CHECK(delay_ms BETWEEN -500 AND 500)
) STRICT;
CREATE INDEX sendspin_owner ON sendspin_players(owner, group_id);
