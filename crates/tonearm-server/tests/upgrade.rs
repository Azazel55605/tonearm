//! Exercise the upgrade path on populated library data as well as a fresh DB.
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};

#[tokio::test]
async fn upgrade_from_015_preserves_library_history_and_manual_origins() {
    const RELEASE_015: i64 = 20_261_230_000_001;
    const BEFORE_PLACEMENT: i64 = 20_270_107_000_000;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tonearm.db");
    let mut conn = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    let migrations = sqlx::migrate!("./migrations");
    migrations.run_to(RELEASE_015, &mut conn).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO users (username,password_hash,role,created_at,updated_at) VALUES('sample','unused','admin',1,1);
        INSERT INTO library_roots(path,created_at) VALUES('/music',1);
        INSERT INTO files(root_id,path,kind,size,mtime,scanned_at) VALUES(1,'/music/file.flac','audio',1,1,1);
        INSERT INTO artists(name) VALUES('Test artist');
        INSERT INTO albums(artist_id,title,folder,created_at) VALUES(1,'Album','/music',1);
        INSERT INTO tracks(artist_id,file_id,album_id,title,duration_ms,codec,lossless,created_at,updated_at,start_ms)
        VALUES(1,1,1,'Track',92000,'FLAC',1,1,1,1200);
        INSERT INTO playlists(id,user_id,name,created_at,updated_at) VALUES('demo',1,'Queue',1,1);
        INSERT INTO playlist_entries(playlist_id,position,track_id,last_track_id,file_path,start_ms,added_at)
        VALUES('demo',0,1,1,'/music/file.flac',1200,1);
        INSERT INTO favourites SELECT 1,'track',id,key,1 FROM listening_tracks;
        INSERT INTO plays SELECT 'listen',1,id,key,1000,91000,1,title,artist,album FROM listening_tracks;
        UPDATE enrichment_settings SET music_brainz=1;"
    ).execute(&mut conn).await.unwrap();
    migrations
        .run_to(BEFORE_PLACEMENT, &mut conn)
        .await
        .unwrap();
    sqlx::query("INSERT INTO artist_origins VALUES('test artist','Vienna',48.2,16.3,'Booklet')")
        .execute(&mut conn)
        .await
        .unwrap();
    conn.close().await.unwrap();

    // Opening the same database twice must neither reapply data changes
    // nor opt an existing MusicBrainz user into online placement.
    for _ in 0..2 {
        let db = tonearm_server::db::open(&path).await.unwrap();
        // A pre-upgrade device may still hold IDs higher than any surviving
        // track. Keep that legacy range out of the allocator across reopens.
        let next: i64 = sqlx::query_scalar("SELECT last_id + 1 FROM track_id_sequence")
            .fetch_one(&db)
            .await
            .unwrap();
        assert!(next > i64::from(u32::MAX) && !tonearm_core::is_provider_id(next));
        let preserved: bool = sqlx::query_scalar(
            "SELECT EXISTS(
            SELECT 1 FROM listening_tracks t
            JOIN favourites f ON f.item_key=t.key AND f.user_id=1 AND f.item_id=t.id
            JOIN plays p ON p.track_key=t.key AND p.user_id=1 AND p.played_ms=91000
            JOIN playlist_entries e ON e.playlist_id='demo' AND e.track_id=t.id AND e.start_ms=1200
            JOIN origin_artists a ON a.id=t.artist_id
            JOIN artist_origins o ON o.artist_key=a.artist_key AND o.source='Booklet'
            JOIN origin_run r ON r.state='idle' AND NOT r.after_scans
            JOIN enrichment_settings s ON s.id=r.id AND s.music_brainz
            WHERE t.id=1 AND t.title='Track' AND t.artist='Test artist'
        )",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        assert!(preserved);
        assert!(
            sqlx::query("PRAGMA foreign_key_check")
                .fetch_all(&db)
                .await
                .unwrap()
                .is_empty()
        );
        let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(integrity, "ok");
        db.close().await;
    }
}
