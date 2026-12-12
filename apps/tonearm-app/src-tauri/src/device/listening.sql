-- The views and triggers the listening crate expects (see crates/tonearm-listening).
-- Format fields live in each track's metadata JSON; `added` is ms already.
CREATE VIEW IF NOT EXISTS listening_tracks AS
SELECT t.id, json_array(pt.file_path, pt.start_ms) AS key, t.title,
       t.artist AS artist_id, p.name AS artist, a.artist AS album_artist_id, aa.name AS album_artist,
       t.album AS album_id, a.title AS album,
       t.metadata->>'$.discNumber' AS disc, t.metadata->>'$.trackNumber' AS number,
       t.metadata->>'$.genre' AS genre, t.metadata->>'$.year' AS year,
       t.metadata->>'$.composer' AS composer, t.metadata->>'$.format.codec' AS codec,
       t.metadata->>'$.format.sampleRate' AS sample_rate, t.metadata->>'$.format.bitDepth' AS bit_depth,
       t.metadata->>'$.format.lossless' AS lossless, t.metadata->>'$.durationMs' AS duration_ms,
       a.added AS added_at, a.cover AS artwork_id
FROM tracks t
JOIN playlist_tracks pt ON pt.id=t.id
JOIN artists p ON p.id=t.artist
JOIN albums a ON a.id=t.album
JOIN artists aa ON aa.id=a.artist;

CREATE VIEW IF NOT EXISTS listening_albums AS
SELECT a.id, json_array(lower(aa.name), lower(a.title), a.release_key) AS key, a.cover AS artwork_id
FROM albums a JOIN artists aa ON aa.id=a.artist;

CREATE VIEW IF NOT EXISTS listening_artists AS SELECT id, lower(name) AS key, name FROM artists;

CREATE TRIGGER IF NOT EXISTS listening_track_added AFTER INSERT ON tracks BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='track' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_tracks WHERE id=NEW.id);
    UPDATE plays SET track_id=NEW.id WHERE track_id IS NULL
        AND track_key=(SELECT key FROM listening_tracks WHERE id=NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS listening_track_removed AFTER DELETE ON tracks BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='track' AND item_id=OLD.id;
    UPDATE plays SET track_id=NULL WHERE track_id=OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS listening_album_added AFTER INSERT ON albums BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='album' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_albums WHERE id=NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS listening_album_removed AFTER DELETE ON albums BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='album' AND item_id=OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS listening_artist_added AFTER INSERT ON artists BEGIN
    UPDATE favourites SET item_id=NEW.id WHERE kind='artist' AND item_id IS NULL
        AND item_key=(SELECT key FROM listening_artists WHERE id=NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS listening_artist_removed AFTER DELETE ON artists BEGIN
    UPDATE favourites SET item_id=NULL WHERE kind='artist' AND item_id=OLD.id;
END;
