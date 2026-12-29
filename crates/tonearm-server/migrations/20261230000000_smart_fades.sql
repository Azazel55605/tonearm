-- Keep waveform, loudness and album measurements available during the upgrade.
-- Scans already replace the whole row on file or CUE changes, resetting the version.
-- New files take the usual full analysis path. JSON null blocks mark unsupported files.
ALTER TABLE track_analysis ADD COLUMN fade_version INTEGER NOT NULL DEFAULT 0;
CREATE INDEX fade_pending ON track_analysis(generation)
    WHERE fade_version=0 AND blocks!='null';
