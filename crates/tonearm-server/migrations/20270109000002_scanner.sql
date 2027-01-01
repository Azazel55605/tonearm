-- Keep the existing seconds field for callers and remember the fractional
-- part independently. A legacy row gets its baseline on the first walk,
-- without evicting valid measurements, matches or generating folder events.
ALTER TABLE files ADD COLUMN mtime_ns INTEGER;
DROP TRIGGER analyse_file;
CREATE TRIGGER analyse_file AFTER UPDATE OF size, mtime,mtime_ns, path ON files
WHEN (OLD.mtime_ns IS NOT NULL AND OLD.mtime_ns IS NOT NEW.mtime_ns) OR (OLD.size, OLD.mtime, OLD.path) IS NOT (NEW.size, NEW.mtime, NEW.path) BEGIN
    DELETE FROM track_analysis WHERE track_id IN (SELECT id FROM tracks WHERE file_id = NEW.id);
    INSERT INTO track_analysis(track_id) SELECT id FROM tracks WHERE file_id = NEW.id;
END;
DROP TRIGGER acoustic_audio_changed;
CREATE TRIGGER acoustic_audio_changed AFTER UPDATE OF size,mtime,mtime_ns ON files
WHEN (OLD.mtime_ns IS NOT NULL AND OLD.mtime_ns IS NOT NEW.mtime_ns) OR OLD.size != NEW.size OR OLD.mtime != NEW.mtime BEGIN
    DELETE FROM recording_tags WHERE track_id IN (SELECT id FROM tracks WHERE file_id=NEW.id OR cue_file_id=NEW.id);
END;
DROP TRIGGER folder_updated;
CREATE TRIGGER folder_updated AFTER UPDATE OF size,mtime,mtime_ns,error,path ON files
WHEN OLD.path<>NEW.path OR (OLD.mtime<>-1 AND ((OLD.mtime_ns IS NOT NULL AND OLD.mtime_ns IS NOT NEW.mtime_ns) OR OLD.size<>NEW.size OR OLD.mtime<>NEW.mtime OR OLD.error IS NOT NEW.error))
BEGIN
    INSERT INTO folder_changes (root_id,path,previous,kind)
    VALUES (NEW.root_id,NEW.path,nullif(OLD.path,NEW.path),iif(OLD.path=NEW.path,'updated','moved'));
    DELETE FROM move_candidates WHERE file_id=NEW.id;
END;

-- Artwork is deduplicated by hash. Keep the current source for each album
-- separately so identical images in different folders have independent lives.
CREATE TABLE local_covers (
    album_id INTEGER NOT NULL REFERENCES albums(id) ON DELETE CASCADE,
    artwork_id INTEGER NOT NULL REFERENCES artwork(id) ON DELETE CASCADE,
    folder TEXT NOT NULL, PRIMARY KEY(album_id,folder)
) STRICT;
INSERT INTO local_covers
SELECT a.id,a.artwork_id,a.folder FROM albums a
WHERE a.artwork_id IS NOT NULL
AND NOT EXISTS(SELECT 1 FROM album_matches m WHERE m.album_id=a.id AND m.cover_id=a.artwork_id);

-- Sidecar-only edits must wake saved collections without changing the audio
-- digest. Expose an opaque token instead of file paths or timestamps.
ALTER TABLE file_facts ADD COLUMN lyrics_revision TEXT;
UPDATE file_facts SET lyrics_revision=lower(hex(randomblob(8))) WHERE lrc_text IS NOT NULL;
CREATE TRIGGER lyrics_changed AFTER UPDATE OF lrc_text ON file_facts
WHEN OLD.lrc_text IS NOT NEW.lrc_text BEGIN
    UPDATE file_facts SET lyrics_revision=CASE WHEN NEW.lrc_text IS NOT NULL THEN lower(hex(randomblob(8))) END WHERE file_id=NEW.file_id;
    UPDATE download_revision SET revision=revision+1;
END;
UPDATE download_revision SET revision=revision+1;
DROP VIEW track_details;
CREATE VIEW track_details AS
SELECT t.*,ex.credits, CASE WHEN ar.name='Unknown artist' THEN COALESCE(t.identified_artist,ar.name) ELSE ar.name END AS artist_name,
       al.title AS album_title, COALESCE(NULLIF(al.musicbrainz_release_id,''), t.matched_release) AS musicbrainz_release_id,
       al.artist_id AS album_artist_id, aa.name AS album_artist_name, al.artwork_id,
       f.path, f.size AS file_size, f.root_id, f.dir, r.path AS root_path, fact.digest AS file_digest, fact.lyrics_revision,
       json_object('trackLufs',x.lufs,'trackPeakDb',x.peak_db,'albumLufs',la.lufs,'albumPeakDb',la.peak_db) AS loudness,
       EXISTS(SELECT 1 FROM lyric_cache lc WHERE lc.track_id=t.id AND lc.text IS NOT NULL)
       OR fact.lrc_text IS NOT NULL AS cached_lyrics
FROM enriched_tracks t
LEFT JOIN track_extras ex ON ex.track_id=t.id
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id
JOIN files f ON f.id = t.file_id
LEFT JOIN file_facts fact ON fact.file_id=f.id
JOIN library_roots r ON r.id = f.root_id
LEFT JOIN track_analysis x ON x.track_id=t.id
LEFT JOIN album_loudness la ON la.album_id=t.album_id;
