-- Artists get a cover from one of their albums (the newest with artwork).
DROP VIEW artist_summaries;
CREATE VIEW artist_summaries AS
SELECT ar.id,
       ar.name,
       (SELECT COUNT(*) FROM albums al WHERE al.artist_id = ar.id) AS album_count,
       (SELECT COUNT(*) FROM tracks t WHERE t.artist_id = ar.id) AS track_count,
       (SELECT al.artwork_id FROM albums al
         WHERE al.artist_id = ar.id AND al.artwork_id IS NOT NULL
         ORDER BY al.year DESC, al.id DESC LIMIT 1) AS artwork_id
FROM artists ar;
