-- A NULL result is a durable job. Every replacement gets a fresh generation
-- so a worker finishing a previous version cannot publish stale measurements.
CREATE TABLE track_analysis (
    generation INTEGER PRIMARY KEY AUTOINCREMENT,
    track_id INTEGER NOT NULL UNIQUE REFERENCES tracks(id) ON DELETE CASCADE,
    result TEXT
) STRICT;
CREATE INDEX analysis_pending ON track_analysis(generation) WHERE result IS NULL;
INSERT INTO track_analysis(track_id) SELECT id FROM tracks;

CREATE TRIGGER analyse_insert AFTER INSERT ON tracks BEGIN
    INSERT INTO track_analysis(track_id) VALUES (NEW.id);
END;
CREATE TRIGGER analyse_range AFTER UPDATE OF file_id, start_ms, end_ms, duration_ms ON tracks
WHEN (OLD.file_id, OLD.start_ms, OLD.end_ms, OLD.duration_ms)
  IS NOT (NEW.file_id, NEW.start_ms, NEW.end_ms, NEW.duration_ms) BEGIN
    DELETE FROM track_analysis WHERE track_id = NEW.id;
    INSERT INTO track_analysis(track_id) VALUES (NEW.id);
END;
CREATE TRIGGER analyse_file AFTER UPDATE OF size, mtime, path ON files
WHEN (OLD.size, OLD.mtime, OLD.path) IS NOT (NEW.size, NEW.mtime, NEW.path) BEGIN
    DELETE FROM track_analysis WHERE track_id IN (SELECT id FROM tracks WHERE file_id = NEW.id);
    INSERT INTO track_analysis(track_id) SELECT id FROM tracks WHERE file_id = NEW.id;
END;
