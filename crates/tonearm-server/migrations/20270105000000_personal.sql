CREATE VIEW personal_authors AS
SELECT id,coalesce(nullif(display_name,''),username) AS name FROM users;
ALTER TABLE file_facts ADD COLUMN lrc_stamp TEXT;
ALTER TABLE file_facts ADD COLUMN lrc_text TEXT;
DROP VIEW track_details;
CREATE VIEW track_details AS
SELECT t.*,ex.credits, CASE WHEN ar.name='Unknown artist' THEN COALESCE(t.identified_artist,ar.name) ELSE ar.name END AS artist_name,
       al.title AS album_title, COALESCE(NULLIF(al.musicbrainz_release_id,''), t.matched_release) AS musicbrainz_release_id,
       al.artist_id AS album_artist_id, aa.name AS album_artist_name, al.artwork_id,
       f.path, f.size AS file_size, f.root_id, f.dir, r.path AS root_path,
       json_object('trackLufs',x.lufs,'trackPeakDb',x.peak_db,'albumLufs',la.lufs,'albumPeakDb',la.peak_db) AS loudness,
       EXISTS(SELECT 1 FROM lyric_cache lc WHERE lc.track_id=t.id AND lc.text IS NOT NULL)
       OR EXISTS(SELECT 1 FROM file_facts fact WHERE fact.file_id=t.file_id AND fact.lrc_text IS NOT NULL) AS cached_lyrics
FROM enriched_tracks t
LEFT JOIN track_extras ex ON ex.track_id=t.id
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id
JOIN files f ON f.id = t.file_id
JOIN library_roots r ON r.id = f.root_id
LEFT JOIN track_analysis x ON x.track_id=t.id
LEFT JOIN album_loudness la ON la.album_id=t.album_id;

CREATE VIEW personal_files AS
SELECT t.id,f.root_id AS root,substr(f.path,length(rtrim(r.path,'/'))+2) AS rel,
    t.start_ms,coalesce(nullif(t.lyrics,''),x.lrc_text,c.text) AS lyrics
FROM tracks t JOIN files f ON f.id=t.file_id JOIN library_roots r ON r.id=f.root_id
LEFT JOIN file_facts x ON x.file_id=f.id LEFT JOIN lyric_cache c ON c.track_id=t.id;
CREATE VIEW personal_roots AS SELECT id,path AS name FROM library_roots;
-- Common to both libraries. Keys survive rescanning and never alias a reused track id.
CREATE TABLE IF NOT EXISTS playlist_versions (
    playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    version INTEGER NOT NULL, author TEXT NOT NULL, operation TEXT NOT NULL,
    name TEXT NOT NULL, description TEXT NOT NULL, entries TEXT NOT NULL,
    PRIMARY KEY (playlist_id,version)
) STRICT;
CREATE TABLE IF NOT EXISTS playlist_archive (
    id TEXT PRIMARY KEY, playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    file_path TEXT NOT NULL, start_ms INTEGER NOT NULL, added_at INTEGER NOT NULL,
    last_track_id INTEGER NOT NULL, title TEXT, artist TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS archive_path ON playlist_archive(file_path,start_ms);
CREATE INDEX IF NOT EXISTS archive_playlist ON playlist_archive(playlist_id);
CREATE VIEW IF NOT EXISTS playlist_snapshot AS
SELECT p.id,p.updated_at,p.name,p.description,
    (SELECT json_group_array(id ORDER BY position) FROM playlist_entries WHERE playlist_id=p.id) AS entries
FROM playlists p;
CREATE VIEW IF NOT EXISTS archive_entries AS
SELECT e.id,e.playlist_id,e.file_path,e.start_ms,e.added_at,e.last_track_id,t.title,t.artist
FROM playlist_entries e LEFT JOIN listening_tracks t ON t.id=e.track_id;
INSERT OR IGNORE INTO playlist_archive SELECT * FROM archive_entries;
INSERT OR IGNORE INTO playlist_versions
SELECT id,updated_at,'','baseline',name,description,entries FROM playlist_snapshot;

CREATE TABLE IF NOT EXISTS playlist_folders (
    id TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
    user_id INTEGER NOT NULL, name TEXT NOT NULL COLLATE NOCASE, UNIQUE(user_id,name)
) STRICT;
CREATE TABLE IF NOT EXISTS playlist_locations (
    user_id INTEGER NOT NULL, playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    folder_id TEXT NOT NULL REFERENCES playlist_folders(id) ON DELETE CASCADE,
    PRIMARY KEY(user_id,playlist_id)
) STRICT;
CREATE TABLE IF NOT EXISTS personal_tags (
    id TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
    user_id INTEGER NOT NULL, name TEXT NOT NULL COLLATE NOCASE, UNIQUE(user_id,name)
) STRICT;
CREATE TABLE IF NOT EXISTS tag_items (
    tag_id TEXT NOT NULL REFERENCES personal_tags(id) ON DELETE CASCADE, kind TEXT NOT NULL,
    item_key TEXT NOT NULL, PRIMARY KEY(tag_id,kind,item_key)
) STRICT;
CREATE INDEX IF NOT EXISTS tag_targets ON tag_items(kind,item_key);
CREATE TRIGGER IF NOT EXISTS forget_playlist_tags AFTER DELETE ON playlists BEGIN
    DELETE FROM tag_items WHERE kind='playlist' AND item_key=OLD.id;
END;
-- A smart rule or filter includes music in tagged albums and visible tagged playlists.
CREATE VIEW IF NOT EXISTS personal_tag_tracks AS
SELECT i.tag_id,t.id AS track_id FROM tag_items i JOIN listening_tracks t ON t.key=i.item_key WHERE i.kind='track'
UNION ALL
SELECT i.tag_id,t.id FROM tag_items i JOIN listening_albums a ON a.key=i.item_key
JOIN listening_tracks t ON t.album_id=a.id WHERE i.kind='album'
UNION ALL
SELECT i.tag_id,e.track_id FROM tag_items i JOIN personal_tags g ON g.id=i.tag_id
JOIN playlist_access a ON a.playlist_id=i.item_key AND a.user_id=g.user_id
JOIN playlist_entries e ON e.playlist_id=a.playlist_id WHERE i.kind='playlist' AND e.track_id IS NOT NULL;

CREATE TABLE IF NOT EXISTS personal_notes (
    user_id INTEGER NOT NULL, kind TEXT NOT NULL, item_key TEXT NOT NULL, body TEXT NOT NULL,
    published INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL,
    PRIMARY KEY(user_id,kind,item_key)
) STRICT;
CREATE INDEX IF NOT EXISTS reviews ON personal_notes(kind,item_key,published);
CREATE TABLE IF NOT EXISTS bookmarks (
    id TEXT PRIMARY KEY DEFAULT (lower(hex(randomblob(16)))),
    user_id INTEGER NOT NULL, track_key TEXT NOT NULL, position_ms INTEGER NOT NULL,
    name TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS bookmark_track ON bookmarks(user_id,track_key,position_ms);
CREATE TABLE IF NOT EXISTS library_additions (
    id INTEGER PRIMARY KEY AUTOINCREMENT, track_key TEXT NOT NULL UNIQUE,
    added_at INTEGER NOT NULL, track_id INTEGER REFERENCES tracks(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX IF NOT EXISTS addition_track ON library_additions(track_id);
-- Do not notify about a preexisting library when upgrading.
INSERT OR IGNORE INTO library_additions(track_key,added_at,track_id)
SELECT json_array(file_path,start_ms),0,id FROM playlist_tracks;
CREATE TRIGGER IF NOT EXISTS library_arrival AFTER INSERT ON tracks BEGIN
    INSERT INTO library_additions(track_key,added_at,track_id)
    SELECT json_array(file_path,start_ms),CAST(unixepoch('subsec')*1000 AS INTEGER),NEW.id
    FROM playlist_tracks WHERE id=NEW.id
    ON CONFLICT(track_key) DO UPDATE SET track_id=excluded.track_id;
END;
CREATE TABLE IF NOT EXISTS inbox_settings (
    user_id INTEGER PRIMARY KEY, sources TEXT, read_through INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TRIGGER personal_user_removed AFTER DELETE ON users BEGIN
    DELETE FROM playlist_folders WHERE user_id=OLD.id;
    DELETE FROM playlist_locations WHERE user_id=OLD.id;
    DELETE FROM personal_tags WHERE user_id=OLD.id;
    DELETE FROM personal_notes WHERE user_id=OLD.id;
    DELETE FROM bookmarks WHERE user_id=OLD.id;
    DELETE FROM inbox_settings WHERE user_id=OLD.id;
END;
