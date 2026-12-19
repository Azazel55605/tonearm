-- Only server playlists can be shared. The owner's permissions are implicit.
CREATE TABLE playlist_members (
    playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK(role IN ('viewer', 'editor')),
    PRIMARY KEY (playlist_id, user_id)
) STRICT;
CREATE INDEX playlist_members_user ON playlist_members(user_id, playlist_id);

CREATE VIEW playlist_access AS
SELECT id AS playlist_id, user_id, 'owner' AS role FROM playlists
UNION ALL
SELECT playlist_id, user_id, role FROM playlist_members;

CREATE VIEW visible_playlists AS
SELECT s.*, a.user_id AS viewer_id, a.role,
       coalesce(nullif(u.display_name,''), u.username) AS owner_name,
       (SELECT count(*) FROM playlist_members m WHERE m.playlist_id=s.id) AS member_count
FROM playlist_summaries s JOIN playlist_access a ON s.id=a.playlist_id
JOIN users u ON u.id=s.user_id;

-- Collaborators also follow changes to downloaded playlists. The existing
-- owner triggers continue to cover the owner's downloads.
CREATE TRIGGER shared_download_update AFTER UPDATE ON playlists BEGIN
    INSERT INTO download_account_revision(user_id,playlists)
    SELECT m.user_id,1 FROM playlist_members m JOIN users u ON u.id=m.user_id
    WHERE m.playlist_id=NEW.id
    ON CONFLICT(user_id) DO UPDATE SET playlists=playlists+1;
END;
CREATE TRIGGER shared_download_add AFTER INSERT ON playlist_members BEGIN
    INSERT INTO download_account_revision(user_id,playlists) VALUES(NEW.user_id,1)
    ON CONFLICT(user_id) DO UPDATE SET playlists=playlists+1;
END;
CREATE TRIGGER shared_download_remove AFTER DELETE ON playlist_members
WHEN EXISTS(SELECT 1 FROM users WHERE id=OLD.user_id) BEGIN
    INSERT INTO download_account_revision(user_id,playlists) VALUES(OLD.user_id,1)
    ON CONFLICT(user_id) DO UPDATE SET playlists=playlists+1;
END;
