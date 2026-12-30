CREATE TABLE IF NOT EXISTS discovery_settings (
    id INTEGER PRIMARY KEY CHECK(id=1), enabled INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT OR IGNORE INTO discovery_settings(id) VALUES(1);
CREATE TABLE IF NOT EXISTS device_profiles (
    generation INTEGER PRIMARY KEY REFERENCES device_levels(generation) ON DELETE CASCADE,
    profile TEXT
) STRICT;
CREATE INDEX IF NOT EXISTS device_profile_pending ON device_profiles(generation) WHERE profile IS NULL;
INSERT OR IGNORE INTO device_profiles(generation) SELECT generation FROM device_levels;
CREATE TRIGGER IF NOT EXISTS profile_insert AFTER INSERT ON device_levels BEGIN
    INSERT INTO device_profiles(generation) VALUES(NEW.generation);
END;
CREATE VIEW IF NOT EXISTS discovery_audio AS
SELECT x.track_id, p.profile,f.result AS fade,t.metadata->>'$.format.channels' AS channels
FROM device_levels x JOIN tracks t ON t.id=x.track_id
LEFT JOIN device_profiles p ON p.generation=x.generation
LEFT JOIN device_fades f ON f.generation=x.generation;
