-- Folder browsing and excluded subfolders.

-- Subfolders of a library folder that scans skip, with everything inside them.
CREATE TABLE library_excludes (
    id         INTEGER PRIMARY KEY NOT NULL,
    root_id    INTEGER NOT NULL REFERENCES library_roots (id) ON DELETE CASCADE,
    path       TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX library_excludes_root ON library_excludes (root_id);

-- The folder a file is in, ending with '/': rtrim strips every character that
-- isn't a '/' from the end, which leaves the path up to the last separator.
ALTER TABLE files ADD COLUMN dir TEXT
    GENERATED ALWAYS AS (rtrim(path, replace(path, '/', ''))) VIRTUAL;
CREATE INDEX files_dir ON files (dir);
