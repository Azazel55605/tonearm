//! A repeatable local timing check. There are deliberately no machine-specific
//! latency thresholds in CI. The normal integration tests check the results.
use super::{Server, setup};
use axum::http::StatusCode;
use serde_json::json;
use std::time::Instant;

#[tokio::test]
#[ignore = "builds a disposable 100,000-track catalogue and times the HTTP handlers"]
async fn large_library_timings() {
    let server = Server::new().await;
    let token = setup(&server).await;
    let db = tonearm_server::db::open(&server.dir.path().join("config/tonearm.db"))
        .await
        .unwrap();
    // Ten tracks per album and directory. Credits are populated. Covers,
    // lyrics and analysis are absent to stress the health and discovery views.
    sqlx::raw_sql(
        "BEGIN IMMEDIATE;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<10000)
         INSERT INTO artists(name) SELECT 'Performer '||i FROM n;
         INSERT INTO albums(artist_id,title,folder,created_at)
         SELECT a.id,'Title '||a.id,r.path||'/'||a.id,1 FROM artists a CROSS JOIN library_roots r;
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<10)
         INSERT INTO files(root_id,path,kind,size,mtime,scanned_at)
         SELECT 1,folder||'/'||i||'.flac','audio',1024,1,1 FROM albums CROSS JOIN n ORDER BY id,i;
         INSERT INTO tracks(artist_id,file_id,album_id,title,duration_ms,codec,lossless,created_at,updated_at,track_number)
         SELECT (id-1)/10+1,id,(id-1)/10+1,'Test track '||id,92000,'FLAC',1,1,1,(id-1)%10+1 FROM files;
         INSERT INTO track_extras(credits,pictures,track_id)
         SELECT json_array(json_object('name','Performer '||artist_id,'role','artist','personId','p'||artist_id)), '[]',id
         FROM tracks;
         COMMIT;",
    )
    .execute(&db)
    .await
    .unwrap();
    db.close().await;

    for route in [
        "library/stats",
        "artists?limit=100",
        "albums?limit=100",
        "search?q=Test&limit=20",
        "search?q=99999&limit=20",
        "library/folders?root=1&path=",
        "library/folders/tracks?root=1&path=&playback=true",
        "library/health?groupBy=severity",
        "library/health?kind=missingArtwork&limit=100",
        "discovery/map",
        "discovery/universe",
        "mixes",
    ] {
        let path = format!("/api/v1/{route}");
        let mut elapsed = [0; 3];
        let mut bytes = 0;
        for ms in &mut elapsed {
            let start = Instant::now();
            let reply = if route.starts_with("discovery/") {
                server
                    .call("POST", &path, Some(&token), Some(json!({})), &[])
                    .await
            } else {
                server.get(&path, &token).await
            };
            *ms = start.elapsed().as_millis();
            assert_eq!(reply.status, StatusCode::OK, "{route}");
            bytes = reply.body.len();
            if route.starts_with("library/health") {
                let findings = if route.contains("missingArtwork") {
                    100_000
                } else {
                    200_000
                };
                assert_eq!(reply.json()["findings"], findings);
            }
        }
        elapsed.sort_unstable();
        println!("{route}   {} ms   {bytes} bytes", elapsed[1]);
    }
}
