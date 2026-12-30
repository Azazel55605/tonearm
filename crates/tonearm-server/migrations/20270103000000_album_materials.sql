-- A missing extras row identifies music scanned before the credits index.
CREATE TABLE track_extras (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    credits TEXT NOT NULL CHECK(json_valid(credits)),
    pictures TEXT NOT NULL CHECK(json_valid(pictures))
) STRICT;
CREATE TABLE contributors (
    person TEXT NOT NULL,
    track_id INTEGER NOT NULL REFERENCES track_extras(track_id) ON DELETE CASCADE,
    name TEXT NOT NULL, mbid TEXT,
    PRIMARY KEY (person, track_id)
) STRICT;
CREATE INDEX contributors_track ON contributors(track_id);
CREATE TRIGGER contributors_insert AFTER INSERT ON track_extras BEGIN
    INSERT INTO contributors(person,track_id,name,mbid)
    SELECT value->>'$.personId', NEW.track_id, min(value->>'$.name'), min(value->>'$.musicBrainzId')
    FROM json_each(NEW.credits) GROUP BY value->>'$.personId';
END;
CREATE TRIGGER contributors_update AFTER UPDATE OF credits ON track_extras WHEN OLD.credits<>NEW.credits BEGIN
    DELETE FROM contributors WHERE track_id=NEW.track_id;
    INSERT INTO contributors(person,track_id,name,mbid)
    SELECT value->>'$.personId', NEW.track_id, min(value->>'$.name'), min(value->>'$.musicBrainzId')
    FROM json_each(NEW.credits) GROUP BY value->>'$.personId';
END;

-- Decisions made by the admin are separate from tags and survive a rescan.
CREATE TABLE person_matches (
    person TEXT PRIMARY KEY NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('selected','tagged','review','ignored','missing')),
    candidates TEXT NOT NULL CHECK(json_valid(candidates)),
    profile TEXT CHECK(json_valid(profile)),
    updated INTEGER NOT NULL
) STRICT;
CREATE TABLE edition_images (
    release_id TEXT PRIMARY KEY NOT NULL, images TEXT NOT NULL CHECK(json_valid(images)), retry_at INTEGER NOT NULL
) STRICT;

DROP VIEW track_details;
CREATE VIEW track_details AS
SELECT t.*,ex.credits, CASE WHEN ar.name='Unknown artist' THEN COALESCE(t.identified_artist,ar.name) ELSE ar.name END AS artist_name,
       al.title AS album_title, COALESCE(NULLIF(al.musicbrainz_release_id,''), t.matched_release) AS musicbrainz_release_id,
       al.artist_id AS album_artist_id, aa.name AS album_artist_name, al.artwork_id,
       f.path, f.size AS file_size, f.root_id, f.dir, r.path AS root_path,
       json_object('trackLufs',x.lufs,'trackPeakDb',x.peak_db,'albumLufs',la.lufs,'albumPeakDb',la.peak_db) AS loudness,
       EXISTS(SELECT 1 FROM lyric_cache lc WHERE lc.track_id=t.id AND lc.text IS NOT NULL) AS cached_lyrics
FROM enriched_tracks t
LEFT JOIN track_extras ex ON ex.track_id=t.id
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id
JOIN files f ON f.id = t.file_id
JOIN library_roots r ON r.id = f.root_id
LEFT JOIN track_analysis x ON x.track_id=t.id
LEFT JOIN album_loudness la ON la.album_id=t.album_id;

CREATE VIEW contributor_names AS
SELECT person, min(name) AS name, min(mbid) AS mbid, count(*) AS tracks
FROM contributors GROUP BY person;
