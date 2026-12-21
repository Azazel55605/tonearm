-- A fresh generation prevents a late decoder from writing over a rescan.
CREATE TABLE IF NOT EXISTS device_levels (
    generation INTEGER PRIMARY KEY AUTOINCREMENT,
    track_id INTEGER NOT NULL UNIQUE REFERENCES tracks ON DELETE CASCADE,
    lufs REAL, peak_db REAL, blocks TEXT
);
CREATE INDEX IF NOT EXISTS levels_pending ON device_levels(generation) WHERE blocks IS NULL;
CREATE TABLE IF NOT EXISTS device_album_levels (
    generation INTEGER PRIMARY KEY AUTOINCREMENT,
    album_id INTEGER NOT NULL UNIQUE REFERENCES albums ON DELETE CASCADE,
    dirty INTEGER NOT NULL DEFAULT 1, lufs REAL, peak_db REAL
);
CREATE INDEX IF NOT EXISTS local_albums_pending ON device_album_levels(generation) WHERE dirty=1;
INSERT OR IGNORE INTO device_levels(track_id) SELECT id FROM tracks;
CREATE TRIGGER IF NOT EXISTS levels_insert AFTER INSERT ON tracks BEGIN
    INSERT INTO device_levels(track_id) VALUES(NEW.id);
    DELETE FROM device_album_levels WHERE album_id=NEW.album;
END;
CREATE TRIGGER IF NOT EXISTS levels_changed AFTER UPDATE OF size,mtime,locator ON files
WHEN (OLD.size,OLD.mtime,OLD.locator) IS NOT (NEW.size,NEW.mtime,NEW.locator) BEGIN
    DELETE FROM device_album_levels WHERE album_id IN (SELECT album FROM tracks WHERE file=NEW.id);
    DELETE FROM device_levels WHERE track_id IN (SELECT id FROM tracks WHERE file=NEW.id);
    INSERT INTO device_levels(track_id) SELECT id FROM tracks WHERE file=NEW.id;
END;
CREATE TRIGGER IF NOT EXISTS levels_range AFTER UPDATE ON tracks
WHEN OLD.album!=NEW.album OR OLD.start!=NEW.start OR
     (OLD.metadata->>'$.endMs') IS NOT (NEW.metadata->>'$.endMs') OR
     (OLD.metadata->>'$.durationMs') IS NOT (NEW.metadata->>'$.durationMs') BEGIN
    DELETE FROM device_album_levels WHERE album_id IN (OLD.album, NEW.album);
    INSERT INTO device_album_levels(album_id) VALUES(OLD.album);
    DELETE FROM device_levels WHERE track_id=NEW.id;
    INSERT INTO device_levels(track_id) VALUES(NEW.id);
END;
CREATE TRIGGER IF NOT EXISTS levels_removed AFTER DELETE ON tracks BEGIN
    DELETE FROM device_album_levels WHERE album_id=OLD.album;
    INSERT INTO device_album_levels(album_id) SELECT id FROM albums WHERE id=OLD.album;
END;
CREATE TRIGGER IF NOT EXISTS levels_done AFTER UPDATE OF blocks ON device_levels BEGIN
    DELETE FROM device_album_levels WHERE album_id=(SELECT album FROM tracks WHERE id=NEW.track_id);
    INSERT INTO device_album_levels(album_id) SELECT album FROM tracks WHERE id=NEW.track_id;
END;
