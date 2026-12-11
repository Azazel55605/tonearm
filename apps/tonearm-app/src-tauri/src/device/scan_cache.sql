CREATE TABLE file_issues (
    file INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    message TEXT NOT NULL
);
CREATE TABLE cover_thumbnails (
    cover INTEGER NOT NULL REFERENCES covers(id) ON DELETE CASCADE,
    size INTEGER NOT NULL,
    jpeg BLOB NOT NULL,
    PRIMARY KEY (cover, size)
) WITHOUT ROWID;
