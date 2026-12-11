CREATE TABLE playlists (
    id          TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    user_id     INTEGER NOT NULL CHECK (user_id=0),
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX playlists_user ON playlists(user_id, updated_at DESC);

-- Use the file path on desktop, the storage document path on Android, and
-- the granted root plus relative filename for providers with opaque document IDs.
CREATE VIEW playlist_tracks AS
SELECT t.id,
       CASE WHEN f.locator GLOB 'content://com.android.externalstorage.documents/tree/*/document/*'
                THEN 'content://com.android.externalstorage.documents' || substr(f.locator,instr(f.locator,'/document/'))
            WHEN f.locator GLOB 'content://*' THEN json_array(r.locator,f.rel)
            ELSE f.locator END AS file_path,
       t.start AS start_ms, t.metadata->>'$.durationMs' AS duration_ms, a.cover AS artwork_id
FROM tracks t JOIN files f ON f.id=t.file JOIN roots r ON r.id=f.root JOIN albums a ON a.id=t.album;

CREATE TABLE playlist_entries (
    id            TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    playlist_id   TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    position      INTEGER NOT NULL,
    track_id      INTEGER REFERENCES tracks(id) ON DELETE SET NULL,
    last_track_id INTEGER NOT NULL,
    file_path     TEXT NOT NULL,
    start_ms      INTEGER NOT NULL,
    added_at      INTEGER NOT NULL,
    UNIQUE (playlist_id, track_id),
    UNIQUE (playlist_id, file_path, start_ms)
) STRICT;
CREATE INDEX playlist_entries_order ON playlist_entries(playlist_id, position);
CREATE INDEX playlist_entries_track ON playlist_entries(track_id);
CREATE INDEX playlist_entries_missing ON playlist_entries(file_path, start_ms) WHERE track_id IS NULL;

-- The file and CUE offset identify the audio even if SQLite reuses its old track ID.
CREATE TRIGGER playlist_relink AFTER INSERT ON tracks BEGIN
    UPDATE playlist_entries SET track_id=NEW.id, last_track_id=NEW.id
    WHERE track_id IS NULL AND (file_path, start_ms) =
        (SELECT file_path, start_ms FROM playlist_tracks WHERE id=NEW.id);
END;

CREATE TRIGGER playlist_availability AFTER UPDATE OF track_id ON playlist_entries
WHEN OLD.track_id IS NOT NEW.track_id BEGIN
    UPDATE playlists SET updated_at=max(updated_at+1, CAST(unixepoch('subsec')*1000 AS INTEGER))
    WHERE id=NEW.playlist_id;
END;

CREATE VIEW playlist_summaries AS
SELECT p.id, p.user_id, p.name, p.description, p.updated_at,
       (SELECT count(*) FROM playlist_entries e WHERE e.playlist_id=p.id) AS track_count,
       (SELECT coalesce(sum(t.duration_ms),0) FROM playlist_entries e
        JOIN playlist_tracks t ON t.id=e.track_id WHERE e.playlist_id=p.id) AS duration_ms,
       (SELECT json_group_array(artwork_id) FROM (
           SELECT t.artwork_id FROM playlist_entries e JOIN playlist_tracks t ON t.id=e.track_id
           WHERE e.playlist_id=p.id AND t.artwork_id IS NOT NULL
           GROUP BY t.artwork_id ORDER BY min(e.position) LIMIT 4
       )) AS artwork_ids
FROM playlists p;
