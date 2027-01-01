CREATE TABLE IF NOT EXISTS artist_origins (
    artist_key TEXT PRIMARY KEY NOT NULL,
    label TEXT NOT NULL, latitude REAL NOT NULL CHECK(latitude BETWEEN -90 AND 90),
    longitude REAL NOT NULL CHECK(longitude BETWEEN -180 AND 180),
    source TEXT NOT NULL
) STRICT;
CREATE VIEW IF NOT EXISTS discovery_hints AS
SELECT NULL AS artist_id,NULL AS person,NULL AS begin_area,NULL AS area,NULL AS country WHERE 0;
