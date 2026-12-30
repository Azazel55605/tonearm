-- Only portable scene definitions. Local bindings and automatic runs are never registered here.
CREATE TABLE listening_scenes (
    user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision > 0),
    scenes TEXT NOT NULL CHECK (json_valid(scenes))
) STRICT;
