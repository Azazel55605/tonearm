-- Personal subscriptions are separate from the shared file library. All URLs,
-- including cover and enclosure links, are encrypted with an external key.
INSERT INTO providers(provider) VALUES ('podcasts');
CREATE TABLE podcast_feeds (
    id TEXT PRIMARY KEY NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    digest TEXT NOT NULL,
    source BLOB NOT NULL,
    title TEXT NOT NULL,
    author TEXT,
    artwork_id INTEGER REFERENCES provider_artwork(id) ON DELETE SET NULL,
    refreshed INTEGER NOT NULL,
    next_refresh INTEGER NOT NULL,
    failed INTEGER NOT NULL DEFAULT 0,
    UNIQUE(user_id, digest)
) STRICT;
CREATE INDEX podcast_due ON podcast_feeds(next_refresh);
CREATE TABLE podcast_episodes (
    track_id INTEGER PRIMARY KEY REFERENCES provider_tracks(id) ON DELETE CASCADE,
    feed_id TEXT NOT NULL REFERENCES podcast_feeds(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    published INTEGER,
    enclosure BLOB NOT NULL
) STRICT;
CREATE INDEX podcast_order ON podcast_episodes(feed_id,position);

CREATE TABLE brainz_accounts (
    user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    username TEXT NOT NULL,
    token BLOB NOT NULL,
    since_ms INTEGER,
    generation TEXT NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    last_sent INTEGER,
    retry_at INTEGER NOT NULL DEFAULT 0,
    failures INTEGER NOT NULL DEFAULT 0,
    error TEXT
) STRICT;
CREATE TABLE brainz_queue (
    user_id INTEGER NOT NULL REFERENCES brainz_accounts(user_id) ON DELETE CASCADE,
    device INTEGER NOT NULL,
    play_id TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT NOT NULL,
    recording TEXT,
    PRIMARY KEY (user_id,device,play_id)
) STRICT;
CREATE INDEX brainz_order ON brainz_queue(user_id,started_at);
-- An offline phone might retry after a successful response was lost. Keep
-- receipts for the accepted upload window, without storing device play history.
CREATE TABLE brainz_receipts (
    user_id INTEGER NOT NULL REFERENCES brainz_accounts(user_id) ON DELETE CASCADE,
    play_id TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    PRIMARY KEY(user_id, play_id)
) STRICT;
-- Same boundary for server music on native players, shared rooms and receivers.
-- Provider IDs (including podcasts) and skips never enter the queue.
CREATE TRIGGER brainz_counted AFTER INSERT ON plays WHEN new.counted=1 AND
    EXISTS(SELECT 1 FROM brainz_accounts WHERE user_id=new.user_id AND since_ms<=new.started_at)
BEGIN
    INSERT OR IGNORE INTO brainz_queue
    SELECT new.user_id,0,new.id,new.started_at,new.title,new.artist,new.album,t.musicbrainz_recording_id
    FROM enriched_tracks t WHERE t.id=new.track_id AND trim(new.title)<>'' AND trim(new.artist)<>'';
END;
CREATE TRIGGER brainz_forget AFTER DELETE ON plays BEGIN
    DELETE FROM brainz_queue WHERE user_id=old.user_id AND device=0 AND play_id=old.id;
END;

-- Only the admin's choice of release number persists. Fetch metadata on demand.
CREATE TABLE discogs_account (
    id INTEGER PRIMARY KEY CHECK(id=1),
    token BLOB NOT NULL
) STRICT;
CREATE TABLE discogs_releases (
    album_id INTEGER PRIMARY KEY REFERENCES albums(id) ON DELETE CASCADE,
    release_id INTEGER NOT NULL CHECK(release_id>0)
) STRICT;
