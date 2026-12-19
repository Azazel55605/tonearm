-- A cheap poll for changes, without exposing anyone else's activity or
-- requiring the scan scope. Each counter advances with the write that caused it.
CREATE TABLE download_revision (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL,
    instance TEXT NOT NULL
) STRICT;
INSERT INTO download_revision VALUES (1, 0, lower(hex(randomblob(16))));
CREATE TRIGGER download_track_insert AFTER INSERT ON tracks BEGIN
    UPDATE download_revision SET revision = revision + 1;
END;
CREATE TRIGGER download_track_update AFTER UPDATE ON tracks BEGIN
    UPDATE download_revision SET revision = revision + 1;
END;
CREATE TRIGGER download_track_delete AFTER DELETE ON tracks BEGIN
    UPDATE download_revision SET revision = revision + 1;
END;
CREATE TRIGGER download_artwork AFTER UPDATE OF artwork_id ON albums
WHEN OLD.artwork_id IS NOT NEW.artwork_id BEGIN
    UPDATE download_revision SET revision = revision + 1;
END;
CREATE TABLE download_account_revision (
    user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    favourites INTEGER NOT NULL DEFAULT 0,
    mixes INTEGER NOT NULL DEFAULT 0,
    playlists INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TRIGGER download_playlists_update AFTER UPDATE ON playlists
WHEN EXISTS (SELECT 1 FROM users WHERE id=NEW.user_id) BEGIN
    INSERT INTO download_account_revision (user_id, playlists) VALUES (NEW.user_id, 1)
    ON CONFLICT(user_id) DO UPDATE SET playlists=playlists+1;
END;
CREATE TRIGGER download_playlists_delete AFTER DELETE ON playlists
WHEN EXISTS (SELECT 1 FROM users WHERE id=OLD.user_id) BEGIN
    INSERT INTO download_account_revision (user_id, playlists) VALUES (OLD.user_id, 1)
    ON CONFLICT(user_id) DO UPDATE SET playlists=playlists+1;
END;
CREATE TRIGGER download_favourites_insert AFTER INSERT ON favourites
WHEN EXISTS (SELECT 1 FROM users WHERE id=NEW.user_id) BEGIN
    INSERT INTO download_account_revision (user_id, favourites) VALUES (NEW.user_id, 1)
    ON CONFLICT(user_id) DO UPDATE SET favourites=favourites+1;
END;
CREATE TRIGGER download_favourites_delete AFTER DELETE ON favourites
WHEN EXISTS (SELECT 1 FROM users WHERE id=OLD.user_id) BEGIN
    INSERT INTO download_account_revision (user_id, favourites) VALUES (OLD.user_id, 1)
    ON CONFLICT(user_id) DO UPDATE SET favourites=favourites+1;
END;
CREATE TRIGGER download_smart_playlists_update AFTER UPDATE ON smart_playlists
WHEN EXISTS (SELECT 1 FROM users WHERE id=NEW.user_id) BEGIN
    INSERT INTO download_account_revision (user_id, mixes) VALUES (NEW.user_id, 1)
    ON CONFLICT(user_id) DO UPDATE SET mixes=mixes+1;
END;
CREATE TRIGGER download_smart_playlists_delete AFTER DELETE ON smart_playlists
WHEN EXISTS (SELECT 1 FROM users WHERE id=OLD.user_id) BEGIN
    INSERT INTO download_account_revision (user_id, mixes) VALUES (OLD.user_id, 1)
    ON CONFLICT(user_id) DO UPDATE SET mixes=mixes+1;
END;
CREATE TRIGGER download_plays_insert AFTER INSERT ON plays
WHEN EXISTS (SELECT 1 FROM users WHERE id=NEW.user_id) BEGIN
    INSERT INTO download_account_revision (user_id, mixes) VALUES (NEW.user_id, 1)
    ON CONFLICT(user_id) DO UPDATE SET mixes=mixes+1;
END;
CREATE TRIGGER download_plays_delete AFTER DELETE ON plays
WHEN EXISTS (SELECT 1 FROM users WHERE id=OLD.user_id) BEGIN
    INSERT INTO download_account_revision (user_id, mixes) VALUES (OLD.user_id, 1)
    ON CONFLICT(user_id) DO UPDATE SET mixes=mixes+1;
END;
