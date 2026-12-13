-- Resume belongs to the account, independent of the lifetime of a login or play.
CREATE TABLE connect_resume (
    user_id INTEGER PRIMARY KEY NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    saved_at INTEGER NOT NULL,
    queue TEXT NOT NULL
) STRICT;

CREATE TABLE connect_schedules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    player TEXT NOT NULL,
    player_name TEXT NOT NULL,
    output TEXT NOT NULL,
    output_name TEXT NOT NULL,
    name TEXT NOT NULL,
    tracks TEXT NOT NULL,
    next_at INTEGER,
    daily INTEGER NOT NULL,
    result TEXT
) STRICT;
CREATE INDEX connect_due ON connect_schedules(next_at) WHERE next_at IS NOT NULL;
