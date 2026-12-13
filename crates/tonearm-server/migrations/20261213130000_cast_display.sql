-- Keep user preferences separate from the discovery record, which is refreshed on every scan.
ALTER TABLE cast_devices ADD COLUMN display TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(display));
