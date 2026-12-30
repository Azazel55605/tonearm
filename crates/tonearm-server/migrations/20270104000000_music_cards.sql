-- An opaque card reference is never a credential. Album rowids can be reused
-- after a scan, so remember loss of the original independently of the payload.
CREATE TABLE music_cards (
    id TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    owner INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    selection TEXT NOT NULL,
    album_id INTEGER REFERENCES albums(id) ON DELETE SET NULL,
    shared INTEGER NOT NULL DEFAULT 0,
    label TEXT NOT NULL,
    revision INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX music_cards_owner ON music_cards(owner, updated_at DESC);
CREATE INDEX music_cards_album ON music_cards(album_id);

-- Each credential has one purpose. Held state and sequence survive restarts.
CREATE TABLE automation_pairings (
    id TEXT PRIMARY KEY NOT NULL DEFAULT (lower(hex(randomblob(16)))),
    owner INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash BLOB UNIQUE NOT NULL,
    policy TEXT NOT NULL,
    sequence INTEGER NOT NULL DEFAULT 0,
    held TEXT,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX automation_owner ON automation_pairings(owner);
CREATE TRIGGER automation_role AFTER UPDATE OF role ON users
WHEN OLD.role = 'admin' AND NEW.role != 'admin' BEGIN
    DELETE FROM automation_pairings WHERE owner=NEW.id AND json_extract(policy,'$.type')='homeAssistant';
END;
