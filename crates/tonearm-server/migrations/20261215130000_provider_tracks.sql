-- These are per-account references, never files for the scanner. Keep IDs
-- stable across relinks and reboots. Audio and lyrics are fetched on demand.
CREATE TABLE provider_artwork (
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK(id BETWEEN 1125899906842624 AND 9007199254740991),
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL REFERENCES providers(provider),
    url TEXT NOT NULL,
    hash TEXT,
    UNIQUE(user_id, provider, url)
) STRICT;

CREATE TABLE provider_tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK(id BETWEEN 1125899906842624 AND 9007199254740991),
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL REFERENCES providers(provider),
    remote_id TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT,
    album TEXT,
    duration_ms INTEGER,
    artwork_id INTEGER REFERENCES provider_artwork(id) ON DELETE SET NULL,
    details TEXT NOT NULL,
    UNIQUE(user_id, provider, remote_id)
) STRICT;

-- Start at 2^50. Never reuse numbers from an account that has been deleted.
INSERT INTO sqlite_sequence(name, seq) VALUES
    ('provider_tracks', 1125899906842623), ('provider_artwork', 1125899906842623);

CREATE VIEW provider_listening_tracks AS
SELECT id, user_id, json_array(provider,remote_id) AS key, title,
       COALESCE(artist, CASE provider WHEN 'tunein' THEN 'TuneIn Radio' ELSE 'YouTube Music' END) AS artist,
       COALESCE(album,'') AS album
FROM provider_tracks;
