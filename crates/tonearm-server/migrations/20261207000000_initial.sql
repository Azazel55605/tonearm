-- Initial schema. Times are Unix seconds (UTC).

CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT;

-- Accounts ------------------------------------------------------------------

CREATE TABLE users (
    id            INTEGER PRIMARY KEY NOT NULL,
    username      TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password_hash TEXT NOT NULL,
    role          TEXT NOT NULL CHECK (role IN ('admin', 'user')),
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
) STRICT;

-- Interactive logins. Only a SHA-256 hash of the token is stored.
CREATE TABLE sessions (
    id           INTEGER PRIMARY KEY NOT NULL,
    user_id      INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash   BLOB NOT NULL UNIQUE,
    user_agent   TEXT,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL
) STRICT;
CREATE INDEX sessions_user ON sessions (user_id);

-- Tokens for apps and automation, limited to scopes. Hash only.
CREATE TABLE api_tokens (
    id           INTEGER PRIMARY KEY NOT NULL,
    user_id      INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    token_hash   BLOB NOT NULL UNIQUE,
    scopes       TEXT NOT NULL, -- space separated
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER,
    expires_at   INTEGER
) STRICT;
CREATE INDEX api_tokens_user ON api_tokens (user_id);

-- Library -------------------------------------------------------------------

CREATE TABLE library_roots (
    id         INTEGER PRIMARY KEY NOT NULL,
    path       TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
) STRICT;

-- Every indexed file: audio, CUE sheets and images.
CREATE TABLE files (
    id         INTEGER PRIMARY KEY NOT NULL,
    root_id    INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    path       TEXT NOT NULL UNIQUE,
    kind       TEXT NOT NULL CHECK (kind IN ('audio', 'cue', 'image')),
    size       INTEGER NOT NULL,
    mtime      INTEGER NOT NULL,
    scanned_at INTEGER NOT NULL,
    error      TEXT -- why the file could not be read, if it couldn't
) STRICT;
CREATE INDEX files_root ON files (root_id);

CREATE TABLE artwork (
    id               INTEGER PRIMARY KEY NOT NULL,
    hash             TEXT NOT NULL UNIQUE, -- SHA-256 of the original bytes
    source           TEXT NOT NULL CHECK (source IN ('file', 'embedded')),
    source_path      TEXT NOT NULL,
    mime             TEXT NOT NULL,
    width            INTEGER NOT NULL,
    height           INTEGER NOT NULL,
    palette_dominant TEXT,
    palette_vibrant  TEXT,
    created_at       INTEGER NOT NULL
) STRICT;

CREATE TABLE artists (
    id             INTEGER PRIMARY KEY NOT NULL,
    name           TEXT NOT NULL UNIQUE COLLATE NOCASE,
    musicbrainz_id TEXT
) STRICT;

CREATE TABLE albums (
    id                     INTEGER PRIMARY KEY NOT NULL,
    title                  TEXT NOT NULL COLLATE NOCASE,
    artist_id              INTEGER NOT NULL REFERENCES artists (id),
    -- Separates editions that share artist and title: the MusicBrainz release id, or ''.
    release_key            TEXT NOT NULL DEFAULT '',
    year                   INTEGER,
    genre                  TEXT,
    musicbrainz_release_id TEXT,
    artwork_id             INTEGER REFERENCES artwork (id) ON DELETE SET NULL,
    folder                 TEXT NOT NULL,
    created_at             INTEGER NOT NULL,
    UNIQUE (artist_id, title, release_key)
) STRICT;
CREATE INDEX albums_artist ON albums (artist_id);

CREATE TABLE tracks (
    id                       INTEGER PRIMARY KEY NOT NULL,
    file_id                  INTEGER NOT NULL REFERENCES files (id) ON DELETE CASCADE,
    -- Set when the track comes from a CUE sheet; it then covers part of the file.
    cue_file_id              INTEGER REFERENCES files (id) ON DELETE CASCADE,
    album_id                 INTEGER NOT NULL REFERENCES albums (id),
    artist_id                INTEGER NOT NULL REFERENCES artists (id),
    title                    TEXT NOT NULL,
    track_number             INTEGER,
    disc_number              INTEGER,
    year                     INTEGER,
    genre                    TEXT,
    composer                 TEXT,
    duration_ms              INTEGER NOT NULL,
    start_ms                 INTEGER NOT NULL DEFAULT 0,
    end_ms                   INTEGER,
    codec                    TEXT NOT NULL,
    sample_rate              INTEGER,
    bit_depth                INTEGER,
    channels                 INTEGER,
    bitrate_kbps             INTEGER,
    lossless                 INTEGER NOT NULL,
    musicbrainz_recording_id TEXT,
    replaygain_track_gain    REAL,
    replaygain_track_peak    REAL,
    replaygain_album_gain    REAL,
    replaygain_album_peak    REAL,
    lyrics                   TEXT,
    created_at               INTEGER NOT NULL,
    updated_at               INTEGER NOT NULL
) STRICT;
CREATE INDEX tracks_album ON tracks (album_id, disc_number, track_number);
CREATE INDEX tracks_artist ON tracks (artist_id);
-- A track is identified by its file and where in the file it starts, so ids
-- survive rescans.
CREATE UNIQUE INDEX tracks_position ON tracks (file_id, start_ms);
CREATE INDEX tracks_cue ON tracks (cue_file_id);

-- Scans ---------------------------------------------------------------------

CREATE TABLE scan_jobs (
    id           INTEGER PRIMARY KEY NOT NULL,
    status       TEXT NOT NULL CHECK (status IN ('running', 'completed', 'failed', 'cancelled')),
    full_rescan  INTEGER NOT NULL DEFAULT 0,
    started_at   INTEGER NOT NULL,
    finished_at  INTEGER,
    files_found  INTEGER NOT NULL DEFAULT 0,
    files_done   INTEGER NOT NULL DEFAULT 0,
    added        INTEGER NOT NULL DEFAULT 0,
    updated      INTEGER NOT NULL DEFAULT 0,
    removed      INTEGER NOT NULL DEFAULT 0,
    errors       INTEGER NOT NULL DEFAULT 0,
    message      TEXT,
    started_by   INTEGER REFERENCES users (id) ON DELETE SET NULL
) STRICT;

-- Search --------------------------------------------------------------------

-- One row per artist, album and track; kept in sync by triggers.
CREATE VIRTUAL TABLE search USING fts5 (
    kind UNINDEXED,
    ref_id UNINDEXED,
    name,
    context,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER artists_ai AFTER INSERT ON artists BEGIN
    INSERT INTO search (kind, ref_id, name, context) VALUES ('artist', NEW.id, NEW.name, '');
END;
CREATE TRIGGER artists_au AFTER UPDATE OF name ON artists BEGIN
    UPDATE search SET name = NEW.name WHERE kind = 'artist' AND ref_id = NEW.id;
END;
CREATE TRIGGER artists_ad AFTER DELETE ON artists BEGIN
    DELETE FROM search WHERE kind = 'artist' AND ref_id = OLD.id;
END;

CREATE TRIGGER albums_ai AFTER INSERT ON albums BEGIN
    INSERT INTO search (kind, ref_id, name, context)
    VALUES ('album', NEW.id, NEW.title, (SELECT name FROM artists WHERE id = NEW.artist_id));
END;
CREATE TRIGGER albums_ad AFTER DELETE ON albums BEGIN
    DELETE FROM search WHERE kind = 'album' AND ref_id = OLD.id;
END;

CREATE TRIGGER tracks_ai AFTER INSERT ON tracks BEGIN
    INSERT INTO search (kind, ref_id, name, context)
    VALUES ('track', NEW.id, NEW.title,
            (SELECT name FROM artists WHERE id = NEW.artist_id) || ' ' ||
            (SELECT title FROM albums WHERE id = NEW.album_id));
END;
CREATE TRIGGER tracks_au AFTER UPDATE ON tracks BEGIN
    UPDATE search
    SET name = NEW.title,
        context = (SELECT name FROM artists WHERE id = NEW.artist_id) || ' ' ||
                  (SELECT title FROM albums WHERE id = NEW.album_id)
    WHERE kind = 'track' AND ref_id = NEW.id;
END;
CREATE TRIGGER tracks_ad AFTER DELETE ON tracks BEGIN
    DELETE FROM search WHERE kind = 'track' AND ref_id = OLD.id;
END;

-- Read models ---------------------------------------------------------------

CREATE VIEW artist_summaries AS
SELECT ar.id,
       ar.name,
       (SELECT COUNT(*) FROM albums al WHERE al.artist_id = ar.id) AS album_count,
       (SELECT COUNT(*) FROM tracks t WHERE t.artist_id = ar.id) AS track_count
FROM artists ar;

CREATE VIEW album_summaries AS
SELECT al.id,
       al.title,
       al.year,
       al.genre,
       al.musicbrainz_release_id,
       al.created_at,
       ar.id AS artist_id,
       ar.name AS artist_name,
       aw.id AS artwork_id,
       aw.width AS artwork_width,
       aw.height AS artwork_height,
       aw.palette_dominant,
       aw.palette_vibrant,
       (SELECT COUNT(*) FROM tracks t WHERE t.album_id = al.id) AS track_count,
       (SELECT COALESCE(SUM(t.duration_ms), 0) FROM tracks t WHERE t.album_id = al.id) AS duration_ms,
       best.codec AS best_codec,
       best.sample_rate AS best_sample_rate,
       best.bit_depth AS best_bit_depth,
       best.lossless AS best_lossless
FROM albums al
JOIN artists ar ON ar.id = al.artist_id
LEFT JOIN artwork aw ON aw.id = al.artwork_id
LEFT JOIN tracks best ON best.id = (
    SELECT t.id FROM tracks t WHERE t.album_id = al.id
    ORDER BY t.lossless DESC, t.bit_depth DESC, t.sample_rate DESC LIMIT 1
);

CREATE VIEW track_details AS
SELECT t.*,
       ar.name AS artist_name,
       al.title AS album_title,
       al.artist_id AS album_artist_id,
       aa.name AS album_artist_name,
       al.artwork_id,
       f.path,
       f.size AS file_size
FROM tracks t
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id
JOIN files f ON f.id = t.file_id;
