-- Keep existing analysis readable during a one-time backfill of gated blocks.
ALTER TABLE track_analysis ADD COLUMN blocks TEXT;
ALTER TABLE track_analysis ADD COLUMN lufs REAL;
ALTER TABLE track_analysis ADD COLUMN peak_db REAL;
UPDATE track_analysis SET lufs=result->>'$.loudnessLufs', peak_db=result->>'$.truePeakDb'
 WHERE result IS NOT NULL;
CREATE INDEX blocks_pending ON track_analysis(generation) WHERE blocks IS NULL;
ALTER TABLE cast_devices ADD COLUMN normalization TEXT NOT NULL DEFAULT '{}';

CREATE TABLE album_loudness (
    generation INTEGER PRIMARY KEY AUTOINCREMENT,
    album_id INTEGER NOT NULL UNIQUE REFERENCES albums(id) ON DELETE CASCADE,
    dirty INTEGER NOT NULL DEFAULT 1,
    lufs REAL,
    peak_db REAL
) STRICT;
CREATE INDEX albums_pending ON album_loudness(generation) WHERE dirty=1;

-- An album only becomes usable once every track has been measured. Replacing
-- the row invalidates any aggregation still running for the old membership.
CREATE TRIGGER loudness_new_track AFTER INSERT ON tracks BEGIN
    DELETE FROM album_loudness WHERE album_id=NEW.album_id;
END;
CREATE TRIGGER loudness_reset AFTER INSERT ON track_analysis BEGIN
    DELETE FROM album_loudness WHERE album_id=(SELECT album_id FROM tracks WHERE id=NEW.track_id);
END;
CREATE TRIGGER loudness_finished AFTER UPDATE OF blocks ON track_analysis BEGIN
    UPDATE download_revision SET revision=revision+1
        WHERE NEW.lufs IS NOT OLD.lufs OR NEW.peak_db IS NOT OLD.peak_db;
    INSERT INTO album_loudness(album_id) SELECT album_id FROM tracks WHERE id=NEW.track_id
    ON CONFLICT(album_id) DO UPDATE SET generation=excluded.generation,dirty=1,lufs=NULL,peak_db=NULL;
END;
CREATE TRIGGER loudness_removed AFTER DELETE ON tracks BEGIN
    INSERT INTO album_loudness(album_id) SELECT id FROM albums WHERE id=OLD.album_id
    ON CONFLICT(album_id) DO UPDATE SET generation=excluded.generation,dirty=1,lufs=NULL,peak_db=NULL;
END;
CREATE TRIGGER loudness_moved AFTER UPDATE OF album_id ON tracks WHEN OLD.album_id!=NEW.album_id BEGIN
    INSERT INTO album_loudness(album_id) VALUES(OLD.album_id),(NEW.album_id)
    ON CONFLICT(album_id) DO UPDATE SET generation=excluded.generation,dirty=1,lufs=NULL,peak_db=NULL;
END;
CREATE TRIGGER loudness_published AFTER UPDATE OF dirty ON album_loudness
WHEN NEW.dirty=0 AND NEW.lufs IS NOT NULL BEGIN
    UPDATE download_revision SET revision=revision+1;
END;

DROP VIEW track_details;
CREATE VIEW track_details AS
SELECT t.*, CASE WHEN ar.name='Unknown artist' THEN COALESCE(t.identified_artist,ar.name) ELSE ar.name END AS artist_name,
       al.title AS album_title, COALESCE(NULLIF(al.musicbrainz_release_id,''), t.matched_release) AS musicbrainz_release_id,
       al.artist_id AS album_artist_id, aa.name AS album_artist_name, al.artwork_id,
       f.path, f.size AS file_size, f.root_id, f.dir, r.path AS root_path,
       json_object('trackLufs',x.lufs,'trackPeakDb',x.peak_db,'albumLufs',la.lufs,'albumPeakDb',la.peak_db) AS loudness,
       EXISTS(SELECT 1 FROM lyric_cache lc WHERE lc.track_id=t.id AND lc.text IS NOT NULL) AS cached_lyrics
FROM enriched_tracks t
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id
JOIN files f ON f.id = t.file_id
JOIN library_roots r ON r.id = f.root_id
LEFT JOIN track_analysis x ON x.track_id=t.id
LEFT JOIN album_loudness la ON la.album_id=t.album_id;
