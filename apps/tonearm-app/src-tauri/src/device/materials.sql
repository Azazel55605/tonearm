CREATE TABLE IF NOT EXISTS track_pictures (
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    pictures TEXT NOT NULL CHECK(json_valid(pictures))
) STRICT;
CREATE TABLE IF NOT EXISTS contributors (
    person TEXT NOT NULL, track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    PRIMARY KEY (person, track_id)
) STRICT;
CREATE INDEX IF NOT EXISTS contributors_track ON contributors(track_id);
CREATE TRIGGER IF NOT EXISTS contributors_insert AFTER INSERT ON tracks BEGIN
    INSERT INTO contributors SELECT DISTINCT value->>'$.personId', NEW.id FROM json_each(NEW.metadata,'$.credits');
END;
CREATE TRIGGER IF NOT EXISTS contributors_update AFTER UPDATE OF metadata ON tracks
WHEN OLD.metadata->'$.credits' IS NOT NEW.metadata->'$.credits' BEGIN
    DELETE FROM contributors WHERE track_id=NEW.id;
    INSERT INTO contributors SELECT DISTINCT value->>'$.personId', NEW.id FROM json_each(NEW.metadata,'$.credits');
END;
INSERT OR IGNORE INTO dirty_dirs(root,dir) SELECT DISTINCT root,dir FROM files;
