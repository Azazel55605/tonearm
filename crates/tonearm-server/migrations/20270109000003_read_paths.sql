-- A root and its directory range are queried together. The old root-only
-- index made SQLite sort the entire subtree before returning the first page.
CREATE INDEX files_root_dir ON files(root_id, dir);
DROP INDEX files_root;

-- Walk from the (usually empty) list of excluded folders into that range.
-- '/' sorts immediately before '0', including for paths with non-ASCII names.
DROP VIEW discovery_exclusions;
CREATE VIEW discovery_exclusions AS
SELECT t.id FROM folder_settings s
CROSS JOIN library_roots r ON s.root_id=r.id
CROSS JOIN files f ON f.root_id=r.id
    AND f.dir>=rtrim(r.path,'/')||'/'||iif(s.path='','',s.path||'/')
    AND f.dir<rtrim(r.path,'/')||iif(s.path='','','/'||s.path)||'0'
JOIN tracks t ON t.file_id=f.id
WHERE s.excluded=1;

-- The automatic mixes and discovery counts don't need file paths, tag JSON
-- or credits. Preserve the enriched disc/track order used to break ties.
CREATE VIEW discovery_tracks AS
SELECT t.id,t.duration_ms,t.artist_id,t.album_id,t.created_at*1000 AS added_at,
       a.artwork_id,a.artist_id AS album_artist_id,a.title AS album,aa.name AS album_artist,
       coalesce(t.disc_number,m.disc_number) AS disc,coalesce(t.track_number,m.track_number) AS number
FROM tracks t JOIN albums a ON a.id=t.album_id
LEFT JOIN artists aa ON aa.id=a.artist_id
LEFT JOIN track_matches m ON m.track_id=t.id AND m.album_id=t.album_id;

-- Resolve only the artists on the requested page. An ambiguous credit
-- (including one in another album) still cannot supply a location hint.
DROP VIEW discovery_hints;
CREATE VIEW discovery_hints AS
SELECT cr.artist_id, cr.person, m.profile->>'$.beginArea' AS begin_area,
       m.profile->>'$.area' AS area, m.profile->>'$.country' AS country
FROM (
    SELECT a.id AS artist_id, (
        SELECT min(c.person) FROM tracks t JOIN contributors c ON c.track_id=t.id
        WHERE t.artist_id=a.id AND a.name=c.name COLLATE NOCASE
          AND t.id NOT IN (SELECT id FROM discovery_exclusions)
        HAVING count(DISTINCT c.person)=1
    ) AS person
    FROM artists a
) cr LEFT JOIN person_matches m ON m.person=cr.person AND m.status IN ('tagged','selected')
WHERE cr.person IS NOT NULL;

-- Pending and unusable profiles vastly outnumber completed analysis on a
-- new server. This also covers the ID-only universe browse.
CREATE INDEX available_profiles ON track_analysis(track_id)
WHERE profile IS NOT NULL AND profile<>'null';

-- Merge the normal alphabetical order with the few identified titles
-- without sorting every track's full metadata on each browser page.
CREATE INDEX tracks_by_title ON tracks(title COLLATE NOCASE,id);
CREATE INDEX identified_titles ON recording_matches(title COLLATE NOCASE,track_id)
WHERE title IS NOT NULL;
