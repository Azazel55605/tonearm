-- Only the scanner writes local tags. Fingerprints never enter the public views.
CREATE TABLE recording_tags (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    acoustid_id TEXT,
    fingerprint TEXT,
    token BLOB NOT NULL DEFAULT (randomblob(16)),
    missing_title INTEGER NOT NULL,
    incomplete INTEGER NOT NULL,
    extra TEXT NOT NULL
) STRICT;

CREATE TABLE acoustid_settings (
    id INTEGER PRIMARY KEY CHECK(id=1),
    enabled INTEGER NOT NULL DEFAULT 0,
    mode TEXT NOT NULL DEFAULT 'missing',
    credentials BLOB,
    revision INTEGER NOT NULL DEFAULT 0,
    message TEXT,
    resume_at INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO acoustid_settings(id) VALUES(1);

CREATE TABLE recording_matches (
    track_id INTEGER PRIMARY KEY REFERENCES recording_tags(track_id) ON DELETE CASCADE,
    status TEXT NOT NULL,
    manual INTEGER NOT NULL DEFAULT 0,
    source TEXT,
    candidates TEXT NOT NULL DEFAULT '[]',
    acoustid_id TEXT,
    recording_id TEXT,
    title TEXT,
    artist TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    retry_at INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX recording_match_status ON recording_matches(status,track_id);
CREATE INDEX recording_tags_incomplete ON recording_tags(track_id) WHERE incomplete=1;

-- Reuse the same eligibility check when dispatching, sending and saving.
-- Keep the manual queue separate so automatic work can skip complete files
-- using the partial index, even on a large, well-tagged library.
CREATE VIEW recording_lookups AS
SELECT g.track_id AS id,g.token,s.revision,COALESCE(m.retry_at,0) AS retry_at,1 AS manual
FROM acoustid_settings s JOIN recording_matches m ON m.manual=1
JOIN recording_tags g ON g.track_id=m.track_id
WHERE s.enabled AND m.status IN ('queued','retry')
UNION ALL
SELECT g.track_id,g.token,s.revision,COALESCE(m.retry_at,0),0
FROM acoustid_settings s JOIN recording_tags g ON g.incomplete=1
JOIN tracks t ON t.id=g.track_id
LEFT JOIN recording_matches m ON m.track_id=t.id
LEFT JOIN track_matches tm ON tm.track_id=t.id AND tm.album_id=t.album_id
WHERE s.enabled AND s.mode='missing' AND NULLIF(t.musicbrainz_recording_id,'') IS NULL
  AND tm.recording_id IS NULL
  AND (m.track_id IS NULL OR (m.manual=0 AND m.status='retry'));

CREATE TRIGGER acoustic_audio_changed AFTER UPDATE OF size,mtime ON files
WHEN OLD.size != NEW.size OR OLD.mtime != NEW.mtime BEGIN
    DELETE FROM recording_tags WHERE track_id IN (SELECT id FROM tracks WHERE file_id=NEW.id OR cue_file_id=NEW.id);
END;
CREATE TRIGGER acoustic_track_changed AFTER UPDATE ON tracks
WHEN OLD.duration_ms != NEW.duration_ms OR OLD.start_ms != NEW.start_ms
  OR OLD.end_ms IS NOT NEW.end_ms OR OLD.album_id != NEW.album_id
  OR OLD.artist_id != NEW.artist_id OR OLD.title != NEW.title
  OR OLD.musicbrainz_recording_id IS NOT NEW.musicbrainz_recording_id BEGIN
    DELETE FROM recording_tags WHERE track_id=NEW.id;
END;
CREATE TRIGGER acoustic_tags_changed AFTER UPDATE ON recording_tags
WHEN OLD.acoustid_id IS NOT NEW.acoustid_id OR OLD.fingerprint IS NOT NEW.fingerprint
  OR OLD.missing_title != NEW.missing_title OR OLD.incomplete != NEW.incomplete BEGIN
    DELETE FROM recording_matches WHERE track_id=NEW.track_id;
    UPDATE recording_tags SET token=randomblob(16) WHERE track_id=NEW.track_id;
END;
CREATE TRIGGER acoustic_match_changed AFTER UPDATE ON recording_matches
WHEN OLD.recording_id IS NOT NEW.recording_id BEGIN
    UPDATE download_revision SET revision=revision+1;
    UPDATE search SET (name,context)=(SELECT title,artist_name||' '||album_title FROM track_details WHERE id=NEW.track_id)
        WHERE kind='track' AND ref_id=NEW.track_id;
    UPDATE album_matches SET lookup_after=0 WHERE album_id=(SELECT album_id FROM tracks WHERE id=NEW.track_id)
        AND status NOT IN ('selected','ignored');
END;
CREATE TRIGGER acoustic_match_added AFTER INSERT ON recording_matches
WHEN NEW.recording_id IS NOT NULL BEGIN
    UPDATE download_revision SET revision=revision+1;
    UPDATE search SET (name,context)=(SELECT title,artist_name||' '||album_title FROM track_details WHERE id=NEW.track_id)
        WHERE kind='track' AND ref_id=NEW.track_id;
    UPDATE album_matches SET lookup_after=0 WHERE album_id=(SELECT album_id FROM tracks WHERE id=NEW.track_id)
        AND status NOT IN ('selected','ignored');
END;

-- A full scan also updates unchanged tracks. Preserve accepted search
-- metadata while the same recording is still attached.
DROP TRIGGER tracks_au;
CREATE TRIGGER tracks_au AFTER UPDATE ON tracks
WHEN OLD.title!=NEW.title OR OLD.artist_id!=NEW.artist_id OR OLD.album_id!=NEW.album_id BEGIN
    UPDATE search SET name=NEW.title,
        context=(SELECT name FROM artists WHERE id=NEW.artist_id)||' '||
                (SELECT title FROM albums WHERE id=NEW.album_id)
        WHERE kind='track' AND ref_id=NEW.id;
END;
CREATE TRIGGER acoustic_match_removed AFTER DELETE ON recording_matches
WHEN OLD.recording_id IS NOT NULL AND EXISTS(SELECT 1 FROM tracks WHERE id=OLD.track_id) BEGIN
    UPDATE download_revision SET revision=revision+1;
    UPDATE search SET (name,context)=(SELECT title,artist_name||' '||album_title FROM track_details WHERE id=OLD.track_id)
        WHERE kind='track' AND ref_id=OLD.track_id;
END;

DROP VIEW track_details;
DROP VIEW enriched_tracks;
CREATE VIEW enriched_tracks AS
SELECT t.id, t.file_id, t.cue_file_id, t.album_id, t.artist_id,
       CASE WHEN g.missing_title THEN COALESCE(r.title,t.title) ELSE t.title END AS title,
       COALESCE(t.track_number,tm.track_number) AS track_number,
       COALESCE(t.disc_number,tm.disc_number) AS disc_number,
       COALESCE(t.year,m.year) AS year, COALESCE(NULLIF(t.genre,''),m.genre) AS genre,
       t.composer,t.duration_ms,t.start_ms,t.end_ms,t.codec,t.sample_rate,t.bit_depth,
       t.channels,t.bitrate_kbps,t.lossless,
       COALESCE(NULLIF(t.musicbrainz_recording_id,''),r.recording_id,tm.recording_id) AS musicbrainz_recording_id,
       t.replaygain_track_gain,t.replaygain_track_peak,t.replaygain_album_gain,t.replaygain_album_peak,
       t.lyrics,t.created_at,t.updated_at,
       COALESCE(g.acoustid_id,r.acoustid_id) AS acoustid_id, g.fingerprint IS NOT NULL AS has_acoustid_fingerprint,
       g.extra AS recording_tags, r.artist AS identified_artist, r.title AS identified_title,
       CASE WHEN r.recording_id IS NOT NULL THEN r.source END AS identification_source,
       m.release_id AS matched_release
FROM tracks t
LEFT JOIN track_matches tm ON tm.track_id=t.id AND tm.album_id=t.album_id
LEFT JOIN album_matches m ON m.album_id=t.album_id
LEFT JOIN recording_tags g ON g.track_id=t.id
LEFT JOIN recording_matches r ON r.track_id=t.id;

CREATE VIEW track_details AS
SELECT t.*, CASE WHEN ar.name='Unknown artist' THEN COALESCE(t.identified_artist,ar.name) ELSE ar.name END AS artist_name,
       al.title AS album_title, COALESCE(NULLIF(al.musicbrainz_release_id,''), t.matched_release) AS musicbrainz_release_id,
       al.artist_id AS album_artist_id, aa.name AS album_artist_name, al.artwork_id,
       f.path, f.size AS file_size, f.root_id, f.dir, r.path AS root_path,
       EXISTS(SELECT 1 FROM lyric_cache lc WHERE lc.track_id=t.id AND lc.text IS NOT NULL) AS cached_lyrics
FROM enriched_tracks t
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id
JOIN files f ON f.id = t.file_id
JOIN library_roots r ON r.id = f.root_id;
