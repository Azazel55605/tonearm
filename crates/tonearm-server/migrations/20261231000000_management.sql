-- Catalog-only management. All paths refer to the read-only library.
CREATE TABLE root_status (
    root_id INTEGER PRIMARY KEY REFERENCES library_roots ON DELETE CASCADE,
    checked_at INTEGER NOT NULL, identity TEXT, issue TEXT
) STRICT;
CREATE TABLE file_facts (
    file_id INTEGER PRIMARY KEY REFERENCES files ON DELETE CASCADE,
    digest TEXT, has_lrc INTEGER NOT NULL
) STRICT;
CREATE INDEX file_digest ON file_facts(digest);
CREATE TABLE move_candidates (
    id TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    file_id INTEGER NOT NULL REFERENCES files ON DELETE CASCADE,
    root_id INTEGER NOT NULL REFERENCES library_roots ON DELETE CASCADE,
    path TEXT NOT NULL, digest TEXT NOT NULL, dismissed INTEGER NOT NULL DEFAULT 0,
    UNIQUE(file_id,path)
) STRICT;
CREATE INDEX move_destination ON move_candidates(path);
CREATE TABLE folder_moves (
    revision INTEGER PRIMARY KEY, from_root INTEGER NOT NULL, from_path TEXT NOT NULL,
    to_root INTEGER NOT NULL, to_path TEXT NOT NULL
) STRICT;
CREATE TABLE folder_changes (
    id INTEGER PRIMARY KEY AUTOINCREMENT, root_id INTEGER NOT NULL REFERENCES library_roots ON DELETE CASCADE,
    path TEXT NOT NULL, previous TEXT, kind TEXT NOT NULL, at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE TRIGGER folder_added AFTER INSERT ON files BEGIN
    INSERT INTO folder_changes (root_id,path,kind) VALUES (NEW.root_id,NEW.path,'added');
END;
CREATE TRIGGER folder_updated AFTER UPDATE OF size,mtime,error,path ON files
WHEN OLD.path<>NEW.path OR (OLD.mtime<>-1 AND (OLD.size<>NEW.size OR OLD.mtime<>NEW.mtime OR OLD.error IS NOT NEW.error))
BEGIN
    INSERT INTO folder_changes (root_id,path,previous,kind)
    VALUES (NEW.root_id,NEW.path,nullif(OLD.path,NEW.path),iif(OLD.path=NEW.path,'updated','moved'));
    DELETE FROM move_candidates WHERE file_id=NEW.id;
END;
CREATE TRIGGER folder_removed AFTER DELETE ON files WHEN EXISTS(SELECT 1 FROM library_roots WHERE id=OLD.root_id) BEGIN
    INSERT INTO folder_changes (root_id,path,kind) VALUES (OLD.root_id,OLD.path,'removed');
END;
CREATE TABLE folder_settings (
    root_id INTEGER NOT NULL REFERENCES library_roots ON DELETE CASCADE, path TEXT NOT NULL,
    description TEXT NOT NULL, artwork_id INTEGER REFERENCES artwork ON DELETE SET NULL,
    play_order TEXT NOT NULL, recursive INTEGER NOT NULL, shuffle INTEGER NOT NULL,
    excluded INTEGER NOT NULL, PRIMARY KEY(root_id,path)
) STRICT;
CREATE VIEW discovery_exclusions AS
SELECT t.id FROM folder_settings s JOIN library_roots r ON s.root_id=r.id
JOIN files f ON f.root_id=r.id JOIN tracks t ON t.file_id=f.id
WHERE s.excluded=1 AND instr(f.dir,rtrim(r.path,'/')||'/'||iif(s.path='','',s.path||'/'))=1;
CREATE TABLE health_dismissals (id TEXT PRIMARY KEY NOT NULL, at INTEGER NOT NULL) STRICT;
CREATE TABLE edition_groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
    preferred INTEGER REFERENCES albums ON DELETE SET NULL
) STRICT;
CREATE TABLE edition_members (
    album_id INTEGER PRIMARY KEY REFERENCES albums ON DELETE CASCADE,
    group_id INTEGER NOT NULL REFERENCES edition_groups ON DELETE CASCADE
) STRICT;
CREATE TABLE backup_schedule (
    id INTEGER PRIMARY KEY CHECK(id=1), enabled INTEGER NOT NULL DEFAULT 0,
    interval_hours INTEGER NOT NULL DEFAULT 24, retain INTEGER NOT NULL DEFAULT 7,
    last_attempt INTEGER, last_success INTEGER, last_error TEXT
) STRICT;
INSERT INTO backup_schedule(id) VALUES(1);
-- Client download metadata follows verified renames, including single tracks.
CREATE TABLE file_moves (
    revision INTEGER PRIMARY KEY,
    file_id INTEGER NOT NULL REFERENCES files ON DELETE CASCADE,
    digest TEXT NOT NULL, from_root INTEGER NOT NULL, from_file TEXT NOT NULL,
    to_root INTEGER NOT NULL, to_name TEXT NOT NULL, to_file TEXT NOT NULL
) STRICT;
CREATE INDEX file_moves_file ON file_moves(file_id);
CREATE INDEX grouped_release_lookup ON album_matches(group_id) WHERE group_id IS NOT NULL;

-- Only pre-upgrade measurements need the bounded, one-off spectral check.
CREATE TABLE bandwidth_queue (
    generation INTEGER PRIMARY KEY REFERENCES track_analysis(generation) ON DELETE CASCADE
) STRICT;
INSERT INTO bandwidth_queue SELECT a.generation FROM track_analysis a JOIN tracks t ON t.id=a.track_id
WHERE a.blocks IS NOT NULL AND a.blocks!='null' AND t.lossless AND t.sample_rate BETWEEN 44100 AND 96000;
-- Relinking a large folder should not rescan each user's history per track.
CREATE INDEX move_playlist_path ON playlist_entries(file_path,start_ms);
CREATE INDEX move_history_key ON plays(track_key);
CREATE INDEX move_favourite_key ON favourites(item_key) WHERE kind='track';
CREATE INDEX move_station_key ON radio_stations(seed_key);
