-- Reuse the scanner's file digest for downloads, including CUE cuts that
-- share a source. No filesystem reads or new hashing during library queries.
DROP VIEW track_details;
CREATE VIEW track_details AS
SELECT t.*,ex.credits, CASE WHEN ar.name='Unknown artist' THEN COALESCE(t.identified_artist,ar.name) ELSE ar.name END AS artist_name,
       al.title AS album_title, COALESCE(NULLIF(al.musicbrainz_release_id,''), t.matched_release) AS musicbrainz_release_id,
       al.artist_id AS album_artist_id, aa.name AS album_artist_name, al.artwork_id,
       f.path, f.size AS file_size, f.root_id, f.dir, r.path AS root_path, fact.digest AS file_digest,
       json_object('trackLufs',x.lufs,'trackPeakDb',x.peak_db,'albumLufs',la.lufs,'albumPeakDb',la.peak_db) AS loudness,
       EXISTS(SELECT 1 FROM lyric_cache lc WHERE lc.track_id=t.id AND lc.text IS NOT NULL)
       OR fact.lrc_text IS NOT NULL AS cached_lyrics
FROM enriched_tracks t
LEFT JOIN track_extras ex ON ex.track_id=t.id
JOIN artists ar ON ar.id = t.artist_id
JOIN albums al ON al.id = t.album_id
JOIN artists aa ON aa.id = al.artist_id
JOIN files f ON f.id = t.file_id
LEFT JOIN file_facts fact ON fact.file_id=f.id
JOIN library_roots r ON r.id = f.root_id
LEFT JOIN track_analysis x ON x.track_id=t.id
LEFT JOIN album_loudness la ON la.album_id=t.album_id;
