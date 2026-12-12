-- Favourites, plays and smart playlists per account (see the tonearm-listening crate).
CREATE TABLE favourites (
    user_id  INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind     TEXT NOT NULL CHECK (kind IN ('track','album','artist')),
    item_id  INTEGER,
    item_key TEXT NOT NULL,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, kind, item_key)
) STRICT;
CREATE INDEX favourites_missing ON favourites (kind, item_key) WHERE item_id IS NULL;
CREATE INDEX favourites_item ON favourites (kind, item_id);

CREATE TABLE plays (
    id         TEXT NOT NULL,
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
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
CREATE INDEX plays_user_time ON plays (user_id, started_at DESC);
CREATE INDEX plays_track ON plays (user_id, track_id, counted);
CREATE INDEX plays_relink ON plays (track_id);
CREATE INDEX plays_missing ON plays (track_key) WHERE track_id IS NULL;

CREATE TABLE smart_playlists (
    id         TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    rules      TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX smart_playlists_user ON smart_playlists (user_id, updated_at DESC);

-- What the listening crate reads. Keys survive rescans: file + CUE offset for tracks,
-- album artist + title + release for albums, the name for artists. Times are ms.
CREATE VIEW listening_tracks AS
SELECT t.id, json_array(pt.file_path, pt.start_ms) AS key, t.title,
       t.artist_id, ar.name AS artist, al.artist_id AS album_artist_id, aa.name AS album_artist,
       t.album_id, al.title AS album, t.disc_number AS disc, t.track_number AS number,
       t.genre, t.year, t.composer, t.codec, t.sample_rate, t.bit_depth, t.lossless,
       t.duration_ms, t.created_at * 1000 AS added_at, al.artwork_id
FROM tracks t
JOIN playlist_tracks pt ON pt.id = t.id
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id;

CREATE VIEW listening_albums AS
SELECT al.id, json_array(lower(aa.name), lower(al.title), al.release_key) AS key, al.artwork_id
FROM albums al JOIN artists aa ON aa.id = al.artist_id;

CREATE VIEW listening_artists AS SELECT id, lower(name) AS key, name FROM artists;

CREATE TRIGGER listening_track_added AFTER INSERT ON tracks BEGIN
    UPDATE favourites SET item_id = NEW.id WHERE kind = 'track' AND item_id IS NULL
        AND item_key = (SELECT key FROM listening_tracks WHERE id = NEW.id);
    UPDATE plays SET track_id = NEW.id WHERE track_id IS NULL
        AND track_key = (SELECT key FROM listening_tracks WHERE id = NEW.id);
END;
CREATE TRIGGER listening_track_removed AFTER DELETE ON tracks BEGIN
    UPDATE favourites SET item_id = NULL WHERE kind = 'track' AND item_id = OLD.id;
    UPDATE plays SET track_id = NULL WHERE track_id = OLD.id;
END;
CREATE TRIGGER listening_album_added AFTER INSERT ON albums BEGIN
    UPDATE favourites SET item_id = NEW.id WHERE kind = 'album' AND item_id IS NULL
        AND item_key = (SELECT key FROM listening_albums WHERE id = NEW.id);
END;
CREATE TRIGGER listening_album_removed AFTER DELETE ON albums BEGIN
    UPDATE favourites SET item_id = NULL WHERE kind = 'album' AND item_id = OLD.id;
END;
CREATE TRIGGER listening_artist_added AFTER INSERT ON artists BEGIN
    UPDATE favourites SET item_id = NEW.id WHERE kind = 'artist' AND item_id IS NULL
        AND item_key = (SELECT key FROM listening_artists WHERE id = NEW.id);
END;
CREATE TRIGGER listening_artist_removed AFTER DELETE ON artists BEGIN
    UPDATE favourites SET item_id = NULL WHERE kind = 'artist' AND item_id = OLD.id;
END;
