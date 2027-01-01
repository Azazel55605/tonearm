-- Favourites, plays and smart playlists. `user_id` is the server account, or 0 on a device.
-- Items are identified by a key that survives rescans (see each index's listening views);
-- `item_id`/`track_id` are NULL while the item is missing from the library.
CREATE TABLE IF NOT EXISTS favourites (
    user_id  INTEGER NOT NULL,
    kind     TEXT NOT NULL CHECK (kind IN ('track','album','artist')),
    item_id  INTEGER,
    item_key TEXT NOT NULL,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, kind, item_key)
) STRICT;
CREATE INDEX IF NOT EXISTS favourites_missing ON favourites (kind, item_key) WHERE item_id IS NULL;
CREATE INDEX IF NOT EXISTS favourites_item ON favourites (kind, item_id);

CREATE TABLE IF NOT EXISTS plays (
    id         TEXT NOT NULL,
    user_id    INTEGER NOT NULL,
    track_id   INTEGER,
    track_key  TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    played_ms  INTEGER NOT NULL,
    counted    INTEGER NOT NULL CHECK (counted IN (0,1)),
    title      TEXT NOT NULL,
    artist     TEXT NOT NULL,
    album      TEXT NOT NULL,
    PRIMARY KEY (user_id, id)
) STRICT;
CREATE INDEX IF NOT EXISTS plays_user_time ON plays (user_id, started_at DESC);
CREATE INDEX IF NOT EXISTS plays_track ON plays (user_id, track_id, counted);
CREATE INDEX IF NOT EXISTS plays_relink ON plays (track_id);
CREATE INDEX IF NOT EXISTS plays_missing ON plays (track_key) WHERE track_id IS NULL;

CREATE TABLE IF NOT EXISTS smart_playlists (
    id         TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    user_id    INTEGER NOT NULL,
    name       TEXT NOT NULL,
    rules      TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS smart_playlists_user ON smart_playlists (user_id, updated_at DESC);

CREATE VIEW IF NOT EXISTS discovery_exclusions AS SELECT NULL AS id WHERE 0;
-- The server supplies a slimmer projection with the same discovery fields.
CREATE VIEW IF NOT EXISTS discovery_tracks AS SELECT * FROM listening_tracks;
