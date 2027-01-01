-- Queues, pending plays and offline files can outlive a tracks row. Keep the
-- high-water mark outside tracks so even deleting every file cannot rewind it.
-- Existing catalogues can have deleted IDs above MAX(id) with no surviving
-- server reference. Start their new IDs in a separate range, still well below
-- provider IDs (2^50) and exactly representable in JavaScript. Keep live IDs,
-- foreign keys, CUE offsets and the existing relink triggers unchanged.
CREATE TABLE track_id_sequence (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    last_id INTEGER NOT NULL CHECK (last_id >= 0 AND last_id < (1 << 50))
) STRICT;

INSERT INTO track_id_sequence
SELECT 1, max(coalesce((SELECT max(id) FROM tracks), 0),
    CASE WHEN EXISTS (SELECT 1 FROM library_roots)
           OR (SELECT revision FROM download_revision WHERE id=1) > 0
         THEN (1 << 40) ELSE 0 END);

-- Only actual inserts advance the counter. Rescanning an existing file uses
-- ON CONFLICT DO UPDATE, which keeps the ID and consumes no sequence number.
CREATE TRIGGER track_id_issued AFTER INSERT ON tracks
WHEN NEW.id > (SELECT last_id FROM track_id_sequence)
BEGIN
    UPDATE track_id_sequence SET last_id = NEW.id;
END;
