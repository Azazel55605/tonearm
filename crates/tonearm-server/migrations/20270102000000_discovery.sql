CREATE TABLE IF NOT EXISTS mix_recipes (
    id TEXT PRIMARY KEY NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    recipe TEXT NOT NULL CHECK(json_valid(recipe)),
    identities TEXT NOT NULL CHECK(json_valid(identities)),
    updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS mix_recipe_owner ON mix_recipes(user_id,updated_at DESC);

-- The scan invalidates this field with the rest of the measurement on file/CUE changes.
-- SQL NULL means waiting. JSON null means no usable profile.
ALTER TABLE track_analysis ADD COLUMN profile TEXT;
CREATE INDEX profile_pending ON track_analysis(generation) WHERE profile IS NULL AND blocks!='null';
CREATE VIEW discovery_audio AS
SELECT a.track_id,a.profile,a.result->>'$.smartFade' AS fade,t.channels FROM track_analysis a JOIN tracks t ON t.id=a.track_id;

-- Published programme order and start time define a playhead even with no listeners.
CREATE TABLE broadcasts (
    id TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    owner INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL, zone TEXT NOT NULL, artwork_id INTEGER REFERENCES artwork(id) ON DELETE SET NULL,
    requests INTEGER NOT NULL, schedule TEXT NOT NULL CHECK(json_valid(schedule)),
    revision INTEGER NOT NULL, published_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX broadcast_owner ON broadcasts(owner);
CREATE TABLE broadcast_members (
    station TEXT NOT NULL REFERENCES broadcasts(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY(station,user_id)
) STRICT;
CREATE INDEX broadcast_member ON broadcast_members(user_id);
CREATE TABLE broadcast_tracks (
    station TEXT NOT NULL REFERENCES broadcasts(id) ON DELETE CASCADE,
    programme INTEGER NOT NULL, position INTEGER NOT NULL,
    track_id INTEGER REFERENCES tracks(id) ON DELETE SET NULL,
    track_key TEXT NOT NULL, duration_ms INTEGER NOT NULL CHECK(duration_ms>0),
    PRIMARY KEY(station,programme,position)
) STRICT;
CREATE INDEX broadcast_track ON broadcast_tracks(track_id);
CREATE INDEX broadcast_identity ON broadcast_tracks(track_key);
CREATE TRIGGER broadcast_relink AFTER INSERT ON tracks BEGIN
    UPDATE broadcast_tracks SET track_id=NEW.id WHERE track_id IS NULL
      AND track_key=(SELECT key FROM listening_tracks WHERE id=NEW.id)
      AND duration_ms=NEW.duration_ms;
END;
-- Keep the owner's editable track list aligned too. A missing slot is 0,
-- never a stale ID that could later be re-used for a different recording.
CREATE TRIGGER broadcast_source AFTER UPDATE OF track_id ON broadcast_tracks
WHEN OLD.track_id IS NOT NEW.track_id BEGIN
    UPDATE broadcasts
       SET revision=revision+1,
           schedule=json_set(schedule,'$['||NEW.programme||'].source.trackIds['||NEW.position||']',coalesce(NEW.track_id,0))
     WHERE id=NEW.station AND json_extract(schedule,'$['||NEW.programme||'].source.kind')='tracks';
END;
CREATE TABLE broadcast_requests (
    station TEXT NOT NULL REFERENCES broadcasts(id) ON DELETE CASCADE,
    requester INTEGER REFERENCES users(id) ON DELETE SET NULL,
    at_ms INTEGER NOT NULL, duration_ms INTEGER NOT NULL CHECK(duration_ms>0),
    track_id INTEGER REFERENCES tracks(id) ON DELETE SET NULL,
    PRIMARY KEY(station,at_ms)
) STRICT;
CREATE INDEX broadcast_request_track ON broadcast_requests(track_id);
