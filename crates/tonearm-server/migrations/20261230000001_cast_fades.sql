-- Shared settings are independent of the controlling app. Each member keeps
-- its group's preference so it survives a disconnect or server restart.
ALTER TABLE cast_devices ADD COLUMN crossfade TEXT NOT NULL DEFAULT '{"enabled":false,"seconds":6}';
ALTER TABLE sendspin_players ADD COLUMN crossfade TEXT NOT NULL DEFAULT '{"enabled":false,"seconds":6}';
