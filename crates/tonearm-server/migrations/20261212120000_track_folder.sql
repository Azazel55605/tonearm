-- Tracks say which library folder they're in and where inside it, so the
-- apps can keep the folder tree for music that was downloaded.
DROP VIEW track_details;
CREATE VIEW track_details AS
SELECT t.*,
       ar.name AS artist_name,
       al.title AS album_title,
       al.artist_id AS album_artist_id,
       aa.name AS album_artist_name,
       al.artwork_id,
       f.path,
       f.size AS file_size,
       f.root_id,
       f.dir,
       r.path AS root_path
FROM tracks t
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id
JOIN files f ON f.id = t.file_id
JOIN library_roots r ON r.id = f.root_id;
