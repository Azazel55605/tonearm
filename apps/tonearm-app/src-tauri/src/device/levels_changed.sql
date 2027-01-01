CREATE TRIGGER levels_changed AFTER UPDATE OF size,mtime,locator ON files
-- A first walk of an existing directory fills in the missing fraction.
-- Keep measurements if size, locator and the known whole seconds agree.
WHEN OLD.size != NEW.size OR OLD.locator != NEW.locator
  OR (OLD.mtime != NEW.mtime AND NOT (OLD.mtime > 0 AND OLD.mtime = NEW.mtime / 1000000000)) BEGIN
    DELETE FROM device_album_levels WHERE album_id IN (SELECT album FROM tracks WHERE file=NEW.id);
    DELETE FROM device_levels WHERE track_id IN (SELECT id FROM tracks WHERE file=NEW.id);
    INSERT INTO device_levels(track_id) SELECT id FROM tracks WHERE file=NEW.id;
END;
