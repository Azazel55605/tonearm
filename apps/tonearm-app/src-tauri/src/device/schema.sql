CREATE TABLE IF NOT EXISTS roots (
    id INTEGER PRIMARY KEY AUTOINCREMENT, locator TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL, location TEXT NOT NULL, scanned_at INTEGER
);
-- A stopped app must finish applying a changed CUE sheet or cover on its next scan,
-- even when an earlier batch already saved the sidecar's new timestamp.
CREATE TABLE IF NOT EXISTS dirty_dirs (
    root INTEGER NOT NULL REFERENCES roots ON DELETE CASCADE,
    dir TEXT NOT NULL, PRIMARY KEY(root,dir)
);
CREATE TABLE IF NOT EXISTS files (
    id INTEGER PRIMARY KEY AUTOINCREMENT, root INTEGER NOT NULL REFERENCES roots ON DELETE CASCADE,
    rel TEXT NOT NULL, dir TEXT NOT NULL, locator TEXT NOT NULL, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
    UNIQUE (root,rel)
);
CREATE INDEX IF NOT EXISTS files_directory ON files(root,dir);
CREATE TABLE IF NOT EXISTS artists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE IF NOT EXISTS covers (
    id INTEGER PRIMARY KEY AUTOINCREMENT, hash BLOB NOT NULL UNIQUE, bytes BLOB NOT NULL, mime TEXT NOT NULL,
    width INTEGER NOT NULL, height INTEGER NOT NULL, dominant TEXT, vibrant TEXT
);
CREATE TABLE IF NOT EXISTS albums (
    id INTEGER PRIMARY KEY AUTOINCREMENT, release_key TEXT NOT NULL, title TEXT NOT NULL COLLATE NOCASE, artist INTEGER NOT NULL REFERENCES artists,
    added INTEGER NOT NULL, cover INTEGER REFERENCES covers, UNIQUE(title,artist,release_key)
);
CREATE INDEX IF NOT EXISTS albums_artist ON albums(artist);
CREATE TABLE IF NOT EXISTS tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT, file INTEGER NOT NULL REFERENCES files ON DELETE CASCADE,
    album INTEGER NOT NULL REFERENCES albums ON DELETE CASCADE, artist INTEGER NOT NULL REFERENCES artists,
    start INTEGER NOT NULL, title TEXT NOT NULL, metadata TEXT NOT NULL, cover INTEGER REFERENCES covers, lyrics TEXT, lyrics_source TEXT,
    UNIQUE(file,start)
);
CREATE INDEX IF NOT EXISTS tracks_album ON tracks(album);
CREATE INDEX IF NOT EXISTS tracks_artist ON tracks(artist);

-- Database keys are never reused. The app exposes the negative of each key.
CREATE VIEW IF NOT EXISTS track_rows AS
SELECT t.id, t.title, t.artist, t.album, a.artist AS album_artist, f.root, f.rel, f.dir,
       t.start, t.metadata->>'$.discNumber' AS disc, t.metadata->>'$.trackNumber' AS number,
       json_set(t.metadata,'$.id',-t.id,'$.title',t.title,
                '$.artist',json_object('id',-p.id,'name',p.name),
                '$.album',json_object('id',-a.id,'name',a.title),
                '$.albumArtist',json_object('id',-aa.id,'name',aa.name),
                '$.loudness',json_object('trackLufs',x.lufs,'trackPeakDb',x.peak_db,'albumLufs',la.lufs,'albumPeakDb',la.peak_db),
                '$.artworkId',-a.cover,'$.streamUrl','device:track/' || -t.id) AS data
FROM tracks t JOIN files f ON f.id=t.file JOIN albums a ON a.id=t.album
JOIN artists p ON p.id=t.artist JOIN artists aa ON aa.id=a.artist
LEFT JOIN device_levels x ON x.track_id=t.id LEFT JOIN device_album_levels la ON la.album_id=t.album;
CREATE VIEW IF NOT EXISTS album_rows AS
SELECT a.id, a.title, a.artist, p.name AS artist_name, a.added,
       min(t.metadata->>'$.year') AS year,
       json_object('id',-a.id,'title',a.title,'artist',json_object('id',-p.id,'name',p.name),
            'year',min(t.metadata->>'$.year'),'genre',min(t.metadata->>'$.genre'),
            'trackCount',count(t.id),'durationMs',sum(t.metadata->>'$.durationMs'),
            'musicbrainzReleaseId',min(t.metadata->>'$.musicbrainzReleaseId'),'addedAt',a.added,
            'format',json((SELECT json_remove(tt.metadata->'$.format','$.channels','$.bitrateKbps') FROM tracks tt WHERE tt.album=a.id
                        ORDER BY tt.metadata->>'$.format.lossless' DESC,tt.metadata->>'$.format.sampleRate' DESC,
                                 tt.metadata->>'$.format.bitDepth' DESC,tt.id LIMIT 1)),
            'artwork',json(CASE WHEN c.id IS NOT NULL THEN json_object('id',-c.id,'width',c.width,'height',c.height,
                     'dominant',c.dominant,'vibrant',c.vibrant,'url','/api/v1/artwork/' || -c.id) END)) AS data
FROM albums a JOIN artists p ON p.id=a.artist JOIN tracks t ON t.album=a.id
LEFT JOIN covers c ON c.id=a.cover GROUP BY a.id;
CREATE VIEW IF NOT EXISTS artist_rows AS
SELECT p.id,p.name,
       json_object('id',-p.id,'name',p.name,
          'albumCount',(SELECT count(*) FROM albums a WHERE a.artist=p.id),
          'trackCount',(SELECT count(*) FROM tracks t WHERE t.artist=p.id),
          'artworkId',-(SELECT a.cover FROM albums a WHERE a.artist=p.id AND a.cover IS NOT NULL ORDER BY a.id LIMIT 1)) AS data
FROM artists p;
