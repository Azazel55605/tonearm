-- Single, resumable library job. Separate opt-in from album metadata.
CREATE TABLE origin_run (
    id INTEGER PRIMARY KEY CHECK(id=1),
    after_scans INTEGER NOT NULL DEFAULT 0,
    generation INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL DEFAULT 'idle' CHECK(state IN ('idle','running','done','stopped')),
    from_scan INTEGER NOT NULL DEFAULT 0,
    retry_at INTEGER NOT NULL DEFAULT 0,
    message TEXT
) STRICT;
INSERT INTO origin_run(id) VALUES(1);

CREATE TABLE origin_checks (
    artist_key TEXT PRIMARY KEY NOT NULL,
    artist_id INTEGER NOT NULL,
    mbid TEXT,
    generation INTEGER NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('pending','placed','review','failed','skipped','removed')),
    attempts INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX origin_pending ON origin_checks(generation,status,artist_id);

-- Keep a deliberate removal off the map, even if a lookup was in flight.
CREATE TRIGGER origin_removed AFTER DELETE ON artist_origins BEGIN
    INSERT INTO origin_checks(artist_key,artist_id,generation,status)
    VALUES(OLD.artist_key,0,0,'removed')
    ON CONFLICT(artist_key) DO UPDATE SET status='removed';
END;
CREATE TRIGGER stop_origin_run AFTER UPDATE OF music_brainz ON enrichment_settings
WHEN NEW.music_brainz=0 BEGIN
    UPDATE origin_run SET after_scans=0, retry_at=0, message=NULL,
        state=CASE WHEN state='running' THEN 'stopped' ELSE state END;
END;

-- Resolve only same-name credits on eligible tracks. Multiple IDs for
-- a shared name must not collapse into an arbitrary person. An explicit
-- People decision takes precedence over that credit's original tag.
CREATE VIEW origin_artists AS
SELECT a.id, a.name, lower(a.name) AS artist_key,
       coalesce((
           SELECT CASE
              WHEN max(m.status='ignored') THEN 'ignored'
              WHEN count(DISTINCT coalesce(m.profile->>'$.id', c.mbid))>1 THEN 'ambiguous'
              ELSE min(coalesce(m.profile->>'$.id', c.mbid)) END
           FROM tracks t JOIN contributors c ON c.track_id=t.id
           LEFT JOIN person_matches m ON m.person=c.person
           WHERE t.artist_id=a.id AND c.name=a.name COLLATE NOCASE
             AND t.duration_ms>0 AND t.id NOT IN (SELECT id FROM discovery_exclusions)
       ),nullif(a.musicbrainz_id,'')) AS mbid
FROM artists a
WHERE EXISTS(SELECT 1 FROM tracks t WHERE t.artist_id=a.id AND t.duration_ms>0
             AND t.id NOT IN (SELECT id FROM discovery_exclusions));

CREATE INDEX origin_profiles ON person_matches(profile->>'$.id') WHERE status IN ('selected','tagged');
