CREATE TABLE artists (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE albums (
    id INTEGER PRIMARY KEY, title TEXT NOT NULL, artist_id INTEGER NOT NULL REFERENCES artists(id),
    release_key TEXT NOT NULL DEFAULT '', artwork_id INTEGER
);
CREATE TABLE tracks (
    id INTEGER PRIMARY KEY, title TEXT NOT NULL,
    artist_id INTEGER NOT NULL REFERENCES artists(id), album_id INTEGER NOT NULL REFERENCES albums(id),
    disc INTEGER, number INTEGER, genre TEXT, year INTEGER, composer TEXT,
    codec TEXT NOT NULL DEFAULT 'flac', sample_rate INTEGER, bit_depth INTEGER,
    lossless INTEGER NOT NULL DEFAULT 1, duration_ms INTEGER NOT NULL, added_at INTEGER NOT NULL,
    file_path TEXT NOT NULL, start_ms INTEGER NOT NULL DEFAULT 0
);

CREATE VIEW listening_tracks AS
SELECT t.id, json_array(t.file_path, t.start_ms) AS key, t.title,
       t.artist_id, ar.name AS artist, al.artist_id AS album_artist_id, aa.name AS album_artist,
       t.album_id, al.title AS album, t.disc, t.number, t.genre, t.year, t.composer, t.codec,
       t.sample_rate, t.bit_depth, t.lossless, t.duration_ms, t.added_at, al.artwork_id
FROM tracks t JOIN artists ar ON ar.id=t.artist_id JOIN albums al ON al.id=t.album_id
JOIN artists aa ON aa.id=al.artist_id;
CREATE VIEW listening_albums AS
SELECT al.id, json_array(lower(aa.name), lower(al.title), al.release_key) AS key, al.artwork_id
FROM albums al JOIN artists aa ON aa.id=al.artist_id;
CREATE VIEW listening_artists AS SELECT id, lower(name) AS key, name FROM artists;

CREATE TRIGGER listening_track_added AFTER INSERT ON tracks BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='track' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_tracks WHERE id=NEW.id);
    UPDATE plays SET track_id=NEW.id WHERE track_id IS NULL
        AND track_key=(SELECT key FROM listening_tracks WHERE id=NEW.id);
END;
CREATE TRIGGER listening_track_removed AFTER DELETE ON tracks BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='track' AND item_id=OLD.id;
    UPDATE plays SET track_id=NULL WHERE track_id=OLD.id;
END;
CREATE TRIGGER listening_album_added AFTER INSERT ON albums BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='album' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_albums WHERE id=NEW.id);
END;
CREATE TRIGGER listening_album_removed AFTER DELETE ON albums BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='album' AND item_id=OLD.id;
END;
CREATE TRIGGER listening_artist_added AFTER INSERT ON artists BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='artist' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_artists WHERE id=NEW.id);
END;
CREATE TRIGGER listening_artist_removed AFTER DELETE ON artists BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='artist' AND item_id=OLD.id;
END;

CREATE TABLE discovery_audio(track_id INTEGER PRIMARY KEY,profile TEXT,fade TEXT,channels INTEGER);
