-- External lookups are opt-in. Keep results apart from tags, scan identity
-- (including release_key), and the actual files.
CREATE TABLE enrichment_settings (
    id INTEGER PRIMARY KEY CHECK(id=1),
    music_brainz INTEGER NOT NULL DEFAULT 0,
    cover_art INTEGER NOT NULL DEFAULT 0,
    lrclib INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO enrichment_settings(id) VALUES(1);

CREATE TABLE album_matches (
    album_id INTEGER PRIMARY KEY REFERENCES albums(id) ON DELETE CASCADE,
    release_id TEXT,
    group_id TEXT,
    year INTEGER,
    genre TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    candidates TEXT NOT NULL DEFAULT '[]',
    lookup_after INTEGER NOT NULL DEFAULT 0,
    cover_after INTEGER NOT NULL DEFAULT 0,
    cover_source TEXT,
    cover_id INTEGER REFERENCES artwork(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX album_match_status ON album_matches(status, album_id);

-- A NULL time means the source is not applicable to this album. Both
-- the worker and the admin progress counter use this same queue.
CREATE VIEW album_lookups AS
SELECT a.id, COALESCE(m.lookup_after,0) AS metadata_at,
       CASE WHEN a.artwork_id IS NULL AND length(COALESCE(m.release_id,a.musicbrainz_release_id))=36
            THEN COALESCE(m.cover_after,0) END AS cover_at
FROM albums a LEFT JOIN album_matches m ON m.album_id=a.id
WHERE COALESCE(m.status,'')!='ignored';

CREATE TABLE track_matches (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    album_id INTEGER NOT NULL REFERENCES album_matches(album_id) ON DELETE CASCADE,
    recording_id TEXT,
    track_number INTEGER,
    disc_number INTEGER
) STRICT;
CREATE INDEX track_matches_album ON track_matches(album_id);

CREATE TABLE lyric_cache (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    text TEXT,
    retry_after INTEGER NOT NULL
) STRICT;

-- Full scans also upsert unchanged rows. Only invalidate changed inputs.
CREATE TRIGGER lookup_track_changed AFTER UPDATE ON tracks
WHEN OLD.album_id != NEW.album_id OR OLD.artist_id != NEW.artist_id
  OR OLD.title != NEW.title OR OLD.duration_ms != NEW.duration_ms
  OR OLD.musicbrainz_recording_id IS NOT NEW.musicbrainz_recording_id
  OR OLD.track_number IS NOT NEW.track_number OR OLD.disc_number IS NOT NEW.disc_number
BEGIN
    DELETE FROM lyric_cache WHERE track_id=NEW.id;
    DELETE FROM track_matches WHERE track_id=NEW.id;
    UPDATE album_matches SET lookup_after=0 WHERE album_id IN (NEW.album_id, OLD.album_id);
END;
CREATE TRIGGER lookup_track_added AFTER INSERT ON tracks BEGIN
    UPDATE album_matches SET lookup_after=0 WHERE album_id=NEW.album_id;
END;
CREATE TRIGGER lookup_track_removed AFTER DELETE ON tracks BEGIN
    UPDATE album_matches SET lookup_after=0 WHERE album_id=OLD.album_id;
END;

-- Artwork uses the existing content-addressed store and album link, so that
-- artist lists, folders, casting and downloads see exactly the same cover.
-- Even if the hashes are identical a scanner write takes local ownership.
CREATE TRIGGER lookup_local_cover AFTER UPDATE OF artwork_id ON albums BEGIN
    UPDATE album_matches SET cover_id=NULL, cover_source=NULL WHERE album_id=NEW.id;
END;
CREATE TRIGGER lookup_forget AFTER DELETE ON album_matches BEGIN
    UPDATE albums SET artwork_id=NULL WHERE id=OLD.album_id AND artwork_id=OLD.cover_id;
    UPDATE download_revision SET revision=revision+1;
END;
CREATE TRIGGER lookup_published AFTER UPDATE OF release_id, year, genre ON album_matches
WHEN NEW.release_id IS NULL AND OLD.release_id IS NOT NULL BEGIN
    UPDATE download_revision SET revision=revision+1;
END;

DROP VIEW album_summaries;
CREATE VIEW album_summaries AS
SELECT al.id, al.title, COALESCE(al.year, m.year) AS year,
       COALESCE(NULLIF(al.genre,''),m.genre) AS genre,
       COALESCE(NULLIF(al.musicbrainz_release_id,''),m.release_id) AS musicbrainz_release_id,
       al.created_at, ar.id AS artist_id, ar.name AS artist_name,
       aw.id AS artwork_id, aw.width AS artwork_width, aw.height AS artwork_height,
       aw.palette_dominant, aw.palette_vibrant,
       (SELECT COUNT(*) FROM tracks t WHERE t.album_id = al.id) AS track_count,
       (SELECT COALESCE(SUM(t.duration_ms), 0) FROM tracks t WHERE t.album_id = al.id) AS duration_ms,
       best.codec AS best_codec, best.sample_rate AS best_sample_rate,
       best.bit_depth AS best_bit_depth, best.lossless AS best_lossless
FROM albums al
JOIN artists ar ON ar.id = al.artist_id
LEFT JOIN album_matches m ON m.album_id=al.id
LEFT JOIN artwork aw ON aw.id = al.artwork_id
LEFT JOIN tracks best ON best.id = (
    SELECT t.id FROM tracks t WHERE t.album_id = al.id
    ORDER BY t.lossless DESC, t.bit_depth DESC, t.sample_rate DESC LIMIT 1
);

CREATE VIEW enriched_tracks AS
SELECT t.id, t.file_id, t.cue_file_id, t.album_id, t.artist_id, t.title,
       COALESCE(t.track_number,tm.track_number) AS track_number,
       COALESCE(t.disc_number,tm.disc_number) AS disc_number,
       COALESCE(t.year,m.year) AS year, COALESCE(NULLIF(t.genre,''),m.genre) AS genre,
       t.composer,t.duration_ms,t.start_ms,t.end_ms,t.codec,t.sample_rate,t.bit_depth,
       t.channels,t.bitrate_kbps,t.lossless,
       COALESCE(NULLIF(t.musicbrainz_recording_id,''),tm.recording_id) AS musicbrainz_recording_id,
       t.replaygain_track_gain,t.replaygain_track_peak,t.replaygain_album_gain,t.replaygain_album_peak,
       t.lyrics,t.created_at,t.updated_at
FROM tracks t
LEFT JOIN track_matches tm ON tm.track_id=t.id AND tm.album_id=t.album_id
LEFT JOIN album_matches m ON m.album_id=t.album_id;

DROP VIEW track_details;
CREATE VIEW track_details AS
SELECT t.*, ar.name AS artist_name, al.title AS album_title,
       al.artist_id AS album_artist_id, aa.name AS album_artist_name, al.artwork_id,
       f.path, f.size AS file_size, f.root_id, f.dir, r.path AS root_path,
       EXISTS(SELECT 1 FROM lyric_cache lc WHERE lc.track_id=t.id AND lc.text IS NOT NULL) AS cached_lyrics
FROM enriched_tracks t
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id
JOIN files f ON f.id = t.file_id
JOIN library_roots r ON r.id = f.root_id;

DROP VIEW listening_tracks;
CREATE VIEW listening_tracks AS
SELECT t.id, json_array(pt.file_path, pt.start_ms) AS key, t.title,
       t.artist_id, ar.name AS artist, al.artist_id AS album_artist_id, aa.name AS album_artist,
       t.album_id, al.title AS album, t.disc_number AS disc, t.track_number AS number,
       t.genre, t.year, t.composer, t.codec, t.sample_rate, t.bit_depth, t.lossless,
       t.duration_ms, t.created_at * 1000 AS added_at, al.artwork_id
FROM enriched_tracks t
JOIN playlist_tracks pt ON pt.id = t.id
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id;
