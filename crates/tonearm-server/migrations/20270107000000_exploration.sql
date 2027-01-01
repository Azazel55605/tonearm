CREATE TABLE IF NOT EXISTS artist_origins (
    artist_key TEXT PRIMARY KEY NOT NULL,
    label TEXT NOT NULL, latitude REAL NOT NULL CHECK(latitude BETWEEN -90 AND 90),
    longitude REAL NOT NULL CHECK(longitude BETWEEN -180 AND 180),
    source TEXT NOT NULL
) STRICT;

-- Never infer an artist's origin from the country's release tag, a namesake
-- or the artist's current base. Ambiguous credit matches stay unlinked.
CREATE VIEW discovery_hints AS
WITH credits AS (
    SELECT t.artist_id, min(c.person) AS person
    FROM contributors c JOIN tracks t ON t.id=c.track_id
    JOIN artists a ON a.id=t.artist_id AND a.name=c.name COLLATE NOCASE
    WHERE t.id NOT IN (SELECT id FROM discovery_exclusions)
    GROUP BY t.artist_id HAVING count(DISTINCT c.person)=1
)
SELECT cr.artist_id,cr.person, m.profile->>'$.beginArea' AS begin_area,
       m.profile->>'$.area' AS area, m.profile->>'$.country' AS country
FROM credits cr LEFT JOIN person_matches m ON m.person=cr.person AND m.status IN ('tagged','selected');
