CREATE VIEW IF NOT EXISTS playlist_access AS SELECT id AS playlist_id,user_id,'owner' AS role FROM playlists;
CREATE VIEW IF NOT EXISTS personal_authors AS SELECT 0 AS id,'This device' AS name;
CREATE VIEW IF NOT EXISTS personal_files AS
SELECT t.id,f.root,f.rel,t.start AS start_ms,t.lyrics FROM tracks t JOIN files f ON f.id=t.file;
CREATE VIEW IF NOT EXISTS personal_roots AS SELECT id,name FROM roots;
