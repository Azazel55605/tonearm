use std::sync::Arc;

use axum::http::{StatusCode, Uri};
use axum::response::IntoResponse;
use axum::{Json, Router};
use serde_json::{Value, json};
use tonearm_library::testing::{self, FixtureTags};

use super::*;
use crate::api::library::track_lyrics;
use crate::artwork_store::ArtworkStore;

const RELEASE: &str = "11111111-1234-4567-89ab-0123456789ab";
const OTHER: &str = "22222222-1234-4567-89ab-0123456789ab";
const GROUP: &str = "33333333-1234-4567-89ab-0123456789ab";
const RECORDING: &str = "44444444-1234-4567-89ab-0123456789ab";
const ALL: OnlineSources = OnlineSources {
    music_brainz: true,
    cover_art: true,
    lrclib: true,
};

fn remote(uri: &Uri, ambiguous: bool) -> axum::response::Response {
    let path = uri.path();
    if path == "/search" {
        return Json(json!({"results":[{"name":"Vienna","latitude":48.2,"longitude":16.4,"country":"Austria"}]})).into_response();
    }
    if path == "/artist" {
        return Json(json!({"artists":[{"id":OTHER,"name":"Lena","country":"DE"},{"id":GROUP,"name":"Lena","disambiguation":"Drummer"}]})).into_response();
    }
    if path == format!("/artist/{OTHER}") {
        return Json(
            json!({"id":OTHER,"name":"Lena","type":"Person","begin-area":{"name":"Vienna"},"area":{"name":"Berlin"},"relations":[
            {"type":"member of band","artist":{"id":GROUP,"name":"The Players"}},
            {"type":"official homepage","url":{"resource":"https://artist.example/"}},
            {"type":"other","url":{"resource":"javascript:unsafe"}}]}),
        )
        .into_response();
    }
    if path == format!("/release/{RELEASE}") && uri.query().is_none() {
        return Json(
            json!({"release":format!("https://musicbrainz.org/release/{RELEASE}"),"images":[
            {"id":5,"types":["Front"]},{"id":6,"types":["Other"]},
            {"id":17,"types":["Booklet"],"image":"https://example.invalid/never"},
            {"id":17,"types":["Booklet"]},{"id":18,"types":["Back"],"approved":false}]}),
        )
        .into_response();
    }
    if path == format!("/release/{RELEASE}/17-1200") {
        return testing::png(32, 32, [10, 20, 30]).into_response();
    }
    if path == "/get" {
        return Json(
            json!({"trackName":"Needle","artistName":"Lena","albumName":"Quiet",
            "duration":194.0,"instrumental":false,"plainLyrics":"Plain",
            "syncedLyrics":"[00:02.30]Test line"}),
        )
        .into_response();
    }
    let candidate = |id| {
        json!({"id":id,"title":"Quiet","artist-credit":[{"name":"Lena"}],
        "date":"2021-06","track-count":1,"country":"DE","media":[{"format":"CD"}]})
    };
    if path == "/release" {
        let mut releases = vec![candidate(RELEASE)];
        if ambiguous {
            releases.push(candidate(OTHER));
        }
        return Json(json!({"count":releases.len(),"releases":releases})).into_response();
    }
    if path == format!("/release/{RELEASE}") || path == format!("/release/{OTHER}") {
        let mut value = candidate(path.trim_start_matches("/release/"));
        value["release-group"] = json!({"id":GROUP,"genres":[{"name":"ambient","count":3}]});
        value["media"] = json!([{"position":1,"tracks":[{"position":1,"title":"Needle","length":194_000,
            "recording":{"id":RECORDING}}]}]);
        return Json(value).into_response();
    }
    if path == format!("/release-group/{GROUP}/front-1200")
        || path == format!("/release/{OTHER}/front-1200")
    {
        return testing::png(256, 256, [10, 20, 30]).into_response();
    }
    StatusCode::NOT_FOUND.into_response()
}

struct Fixture {
    dir: tempfile::TempDir,
    service: Enrichment,
    scanner: Arc<Scanner>,
    calls: Arc<Mutex<Vec<Uri>>>,
    store: ArtworkStore,
}

impl Fixture {
    async fn new(tagged: bool, ambiguous: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir(&music).unwrap();
        let extra = [("MUSICBRAINZ_ALBUMID", RELEASE)];
        let tags = FixtureTags {
            title: "Needle",
            artist: "Lena",
            album: "Quiet",
            extra: if tagged { &extra } else { &[] },
            ..Default::default()
        };
        testing::write_flac(
            &music.join("01.flac"),
            &tags,
            48_000,
            24,
            48_000 * 194,
            None,
        );
        let db = crate::db::open(&dir.path().join("test.db")).await.unwrap();
        sqlx::query("INSERT INTO library_roots(path,created_at) VALUES(?,1)")
            .bind(music.to_str())
            .execute(&db)
            .await
            .unwrap();
        let store = ArtworkStore::new(dir.path()).unwrap();
        let scanner = Scanner::new(db.clone(), store.clone());
        let calls = Arc::new(Mutex::new(Vec::new()));
        let log = calls.clone();
        let app = Router::new().fallback(move |uri: Uri| {
            let log = log.clone();
            async move {
                log.lock().await.push(uri.clone());
                remote(&uri, ambiguous)
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let sources = http::Sources::local(&format!("http://{}", listener.local_addr().unwrap()));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let service = Enrichment::new(db, sources, dir.path());
        let f = Self {
            dir,
            service,
            scanner,
            calls,
            store,
        };
        f.scan().await;
        f
    }

    async fn scan(&self) {
        let mut events = self.scanner.subscribe();
        self.scanner.start(true, None).await.unwrap();
        loop {
            let p = events.recv().await.unwrap();
            if p.phase == "done" {
                assert_eq!(p.status, "completed");
                assert_eq!(p.errors, 0);
                return;
            }
        }
    }

    async fn run(&self) {
        self.service
            .process_queue(&Arc::downgrade(&self.scanner))
            .await
            .unwrap();
    }

    async fn details(&self) -> Value {
        serde_json::to_value(self.service.details(1).await.unwrap()).unwrap()
    }

    async fn one<T>(&self, sql: &'static str) -> T
    where
        for<'r> T: sqlx::Decode<'r, sqlx::Sqlite> + sqlx::Type<sqlx::Sqlite> + Send + Unpin,
    {
        sqlx::query_scalar(sql)
            .fetch_one(&self.service.db)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn tagged_album_uses_release_then_group_and_rescan_prefers_local_art() {
    let f = Fixture::new(true, false).await;
    assert_eq!(
        f.service.settings().await.unwrap(),
        OnlineSources::default()
    );
    f.run().await;
    assert!(f.calls.lock().await.is_empty());
    let file = f.dir.path().join("music/01.flac");
    let before = std::fs::read(&file).unwrap();
    f.service.configure(ALL).await.unwrap();
    f.run().await;
    let calls = f.calls.lock().await.clone();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].path(), format!("/release/{RELEASE}"));
    assert_eq!(calls[1].path(), format!("/release/{RELEASE}/front-1200"));
    assert_eq!(
        calls[2].path(),
        format!("/release-group/{GROUP}/front-1200")
    );
    assert_eq!(
        f.one::<String>("SELECT genre FROM album_summaries").await,
        "ambient"
    );
    assert_eq!(f.one::<i64>("SELECT year FROM track_details").await, 2021);
    assert_eq!(
        f.one::<String>("SELECT musicbrainz_recording_id FROM track_details")
            .await,
        RECORDING
    );
    assert_eq!(f.one::<i64>("SELECT number FROM listening_tracks").await, 1);
    assert_eq!(
        f.one::<String>("SELECT release_key FROM albums").await,
        RELEASE
    );
    assert_eq!(f.one::<Option<i64>>("SELECT year FROM tracks").await, None);
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let hash = f
        .one::<String>("SELECT hash FROM artwork WHERE palette_dominant IS NOT NULL")
        .await;
    let thumb = f.store.read(&hash, Some(64)).await.unwrap();
    assert_eq!(tonearm_library::artwork::inspect(&thumb).unwrap().width, 64);
    f.scan().await;
    f.run().await;
    assert_eq!(f.calls.lock().await.len(), 3);
    std::fs::write(
        f.dir.path().join("music/cover.png"),
        testing::png(100, 100, [11, 22, 33]),
    )
    .unwrap();
    f.scan().await;
    assert!(f.details().await["coverSource"].is_null());
    f.service.decide(1, MatchAction::Ignore).await.unwrap();
    f.run().await;
    assert_eq!(
        f.one::<i64>("SELECT artwork_width FROM album_summaries")
            .await,
        100
    );
    assert_eq!(
        f.one::<Option<i64>>("SELECT year FROM album_summaries")
            .await,
        None
    );
}

#[tokio::test]
async fn title_search_checks_tracks_and_never_uses_an_ambiguous_edition() {
    let f = Fixture::new(false, true).await;
    f.service.configure(ALL).await.unwrap();
    f.run().await;
    assert_eq!(f.details().await["status"], "review");
    assert_eq!(f.details().await["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(f.calls.lock().await.len(), 1);
    assert_eq!(
        f.one::<Option<i64>>("SELECT year FROM album_summaries")
            .await,
        None
    );
    assert!(
        f.service
            .decide(
                1,
                MatchAction::Select {
                    release_id: "../artist".into()
                }
            )
            .await
            .is_err()
    );
    f.service
        .decide(
            1,
            MatchAction::Select {
                release_id: OTHER.into(),
            },
        )
        .await
        .unwrap();
    f.run().await;
    assert_eq!(f.details().await["status"], "selected");
    assert_eq!(
        f.one::<String>("SELECT musicbrainz_release_id FROM album_summaries")
            .await,
        OTHER
    );
    assert_eq!(f.one::<String>("SELECT release_key FROM albums").await, "");
    assert_eq!(f.calls.lock().await.len(), 3);
    f.service.decide(1, MatchAction::Ignore).await.unwrap();
    f.run().await;
    assert_eq!(
        f.one::<Option<i64>>("SELECT artwork_id FROM albums").await,
        None
    );
    assert_eq!(
        f.one::<Option<i64>>("SELECT track_number FROM track_details")
            .await,
        None
    );
    f.service.decide(1, MatchAction::Retry).await.unwrap();
    f.run().await;
    assert_eq!(f.details().await["status"], "review");
}

#[tokio::test]
async fn automatic_match_checks_duration_and_preserves_local_tags() {
    let f = Fixture::new(false, false).await;
    let db = &f.service.db;
    sqlx::query("UPDATE tracks SET genre='local'")
        .execute(db)
        .await
        .unwrap();
    f.service
        .configure(OnlineSources {
            cover_art: false,
            ..ALL
        })
        .await
        .unwrap();
    f.run().await;
    assert_eq!(f.details().await["status"], "matched");
    assert_eq!(
        f.one::<String>("SELECT genre FROM track_details").await,
        "local"
    );
    assert_eq!(
        f.one::<i64>("SELECT year FROM listening_tracks").await,
        2021
    );
    assert_eq!(f.calls.lock().await.len(), 2);
    sqlx::query("UPDATE tracks SET duration_ms=42000")
        .execute(db)
        .await
        .unwrap();
    f.run().await;
    assert_eq!(f.details().await["status"], "review");
    assert_eq!(
        f.one::<Option<i64>>("SELECT year FROM track_details").await,
        None
    );
}

#[tokio::test]
async fn lrclib_is_opt_in_cached_and_overridden_by_local_lyrics() {
    let f = Fixture::new(false, false).await;
    let db = &f.service.db;
    let load = || track_lyrics(db, &f.service, 1);
    assert!(load().await.is_err());
    assert!(f.calls.lock().await.is_empty());
    f.service.configure(ALL).await.unwrap();
    let (a, b) = tokio::join!(load(), load());
    assert_eq!(a.unwrap().source, "LRCLIB");
    assert_eq!(b.unwrap().lines[0].time_ms, Some(2300));
    assert_eq!(f.calls.lock().await.len(), 1);
    let uri = f.calls.lock().await[0].to_string();
    assert!(
        uri.contains("track_name=Needle")
            && uri.contains("artist_name=Lena")
            && uri.contains("duration=194")
            && uri.contains("album_name=Quiet")
    );
    assert!(!uri.contains("flac"));
    assert!(
        f.one::<bool>("SELECT cached_lyrics FROM track_details")
            .await
    );
    std::fs::write(f.dir.path().join("music/01.LRC"), "[00:01.00]Sidecar").unwrap();
    assert_eq!(load().await.unwrap().source, "01.LRC");
    sqlx::query("UPDATE tracks SET lyrics='Embedded'")
        .execute(db)
        .await
        .unwrap();
    assert_eq!(load().await.unwrap().lines[0].text, "Embedded");
    std::fs::remove_file(f.dir.path().join("music/01.LRC")).unwrap();
    sqlx::query("UPDATE tracks SET lyrics=NULL, title='Different'")
        .execute(db)
        .await
        .unwrap();
    assert!(load().await.is_err());
    assert!(load().await.is_err());
    assert_eq!(f.calls.lock().await.len(), 2);
}

#[tokio::test]
async fn cover_only_needs_no_metadata_search_and_local_ownership_survives_identical_bytes() {
    let f = Fixture::new(true, false).await;
    sqlx::query("UPDATE albums SET musicbrainz_release_id=?")
        .bind(OTHER)
        .execute(&f.service.db)
        .await
        .unwrap();
    f.service
        .configure(OnlineSources {
            cover_art: true,
            ..OnlineSources::default()
        })
        .await
        .unwrap();
    f.run().await;
    let calls = f.calls.lock().await.clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].path(), format!("/release/{OTHER}/front-1200"));
    assert!(f.details().await["coverSource"].is_string());
    std::fs::write(
        f.dir.path().join("music/cover.png"),
        testing::png(256, 256, [10, 20, 30]),
    )
    .unwrap();
    f.scan().await;
    f.service.decide(1, MatchAction::Ignore).await.unwrap();
    assert_eq!(
        f.one::<i64>("SELECT artwork_width FROM album_summaries")
            .await,
        256
    );
}

#[tokio::test]
async fn outages_are_retried_without_erasing_local_data_or_hammering_the_service() {
    let mut f = Fixture::new(false, false).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    f.service.sources = http::Sources::local(&format!("http://{}", listener.local_addr().unwrap()));
    let log = f.calls.clone();
    let app = Router::new().fallback(move |uri: Uri| {
        let log = log.clone();
        async move {
            log.lock().await.push(uri);
            (StatusCode::SERVICE_UNAVAILABLE, [("Retry-After", "30")])
        }
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    f.service.configure(ALL).await.unwrap();
    f.run().await;
    assert_eq!(f.details().await["status"], "retry");
    assert!(f.service.sources.music.cooling_down().await);
    f.run().await;
    assert_eq!(f.calls.lock().await.len(), 1);
    assert_eq!(
        f.one::<String>("SELECT title FROM album_summaries").await,
        "Quiet"
    );
    assert_eq!(
        f.one::<String>("SELECT title FROM track_details").await,
        "Needle"
    );
}

// Opt-in smoke test using only public examples from the service docs.
// No user library, account details, artwork or lyric text are logged.
#[tokio::test]
#[ignore = "uses the public MusicBrainz, Cover Art Archive and LRCLIB APIs"]
async fn public_services() {
    let mut f = Fixture::new(false, false).await;
    f.service.sources = http::Sources::new().unwrap();
    let db = &f.service.db;
    sqlx::query(
        "UPDATE albums SET musicbrainz_release_id='76df3287-6cda-33eb-8e9a-044b5e15ffdd',title=?",
    )
    .bind("Baldur's Gate 3 (Original Game Soundtrack)")
    .execute(db)
    .await
    .unwrap();
    sqlx::query("UPDATE artists SET name='Borislav Slavov'")
        .execute(db)
        .await
        .unwrap();
    sqlx::query("UPDATE tracks SET title='I Want to Live',duration_ms=233000")
        .execute(db)
        .await
        .unwrap();
    f.service.configure(ALL).await.unwrap();
    f.run().await;
    let details = f.details().await;
    let lyrics = track_lyrics(db, &f.service, 1).await;
    assert_eq!(
        (
            details["status"].as_str(),
            details["coverSource"].is_string(),
            lyrics.is_ok_and(|l| l.synced)
        ),
        (Some("matched"), true, true)
    );
}

#[tokio::test]
async fn enabling_metadata_catches_up_existing_albums_and_new_scans_wake_the_worker() {
    let f = Fixture::new(true, false).await;
    let service = Arc::new(f.service);
    service.watch(&f.scanner);
    service.configure(ALL).await.unwrap();
    let wait_for = |count: i64| {
        let db = service.db.clone();
        async move {
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let found:i64=sqlx::query_scalar("SELECT COUNT(*) FROM album_matches WHERE cover_id IS NOT NULL AND status='matched'")
                        .fetch_one(&db).await.unwrap();
                    if count==found {break}
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }).await.unwrap();
        }
    };
    wait_for(1).await;
    let extra = [("MUSICBRAINZ_ALBUMID", OTHER)];
    let tags = FixtureTags {
        title: "Needle",
        artist: "Lena",
        album: "Next",
        extra: &extra,
        ..Default::default()
    };
    testing::write_flac(
        &f.dir.path().join("music/02.flac"),
        &tags,
        48_000,
        24,
        48_000 * 194,
        None,
    );
    f.scanner.start(false, None).await.unwrap();
    wait_for(2).await;
    assert_eq!(f.calls.lock().await.len(), 5);
}

#[tokio::test]
async fn album_material_is_opt_in_cached_and_exact_to_one_edition() {
    let f = Fixture::new(true, false).await;
    assert_eq!(f.service.scans(1, RELEASE).await.unwrap().0, "disabled");
    f.service.configure(ALL).await.unwrap();
    assert_eq!(f.service.scans(1, OTHER).await.unwrap().0, "unmatched");
    assert!(f.calls.lock().await.is_empty());
    let (status, pages) = f.service.scans(1, RELEASE).await.unwrap();
    assert_eq!(status, "available");
    assert_eq!(pages.len(), 1);
    let page = &pages[0];
    assert_eq!(page.item.kind, tonearm_library::materials::Kind::Booklet);
    assert_eq!(page.item.source, "coverArtArchive");
    assert_eq!(f.calls.lock().await.len(), 1);
    for _ in 0..2 {
        assert_eq!(f.service.scans(1, RELEASE).await.unwrap().1.len(), 1);
        let bytes = f
            .service
            .page_bytes(1, RELEASE, page, f.dir.path())
            .await
            .unwrap();
        assert!(page.item.valid(&bytes));
    }
    assert_eq!(f.calls.lock().await.len(), 2);
    f.service.configure(OnlineSources::default()).await.unwrap();
    assert!(
        f.service
            .page_bytes(1, RELEASE, page, f.dir.path())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn person_names_require_review_and_preserve_tagged_credits() {
    use super::people::Decision;
    let f = Fixture::new(false, false).await;
    let id: String = f
        .one("SELECT person FROM contributor_names WHERE name='Lena' LIMIT 1")
        .await;
    let decide = async |d| f.service.decide_person(&id, d).await;
    assert!(decide(Decision::Lookup).await.is_err());
    assert!(f.calls.lock().await.is_empty());
    f.service.configure(ALL).await.unwrap();
    let review = decide(Decision::Lookup).await.unwrap();
    assert_eq!(review["status"], "review");
    assert_eq!(review["candidates"].as_array().unwrap().len(), 2);
    let reader = f.service.person(&id, false).await.unwrap();
    assert!(reader.get("candidates").is_none());
    assert!(reader["profile"].is_null());
    let result = decide(Decision::Select {
        artist_id: OTHER.to_owned(),
    })
    .await
    .unwrap();
    assert_eq!(result["status"], "selected");
    assert_eq!(result["profile"]["relationships"][0]["artist"]["id"], GROUP);
    let hint: (String, String) =
        sqlx::query_as("SELECT begin_area, area FROM discovery_hints WHERE person=?")
            .bind(&id)
            .fetch_one(&f.service.db)
            .await
            .unwrap();
    assert_eq!(hint, ("Vienna".into(), "Berlin".into()));
    assert_eq!(result["profile"]["links"].as_array().unwrap().len(), 1);
    assert_eq!(
        result["profile"]["sourceUrl"],
        format!("https://musicbrainz.org/artist/{OTHER}")
    );
    f.scan().await;
    assert_eq!(
        f.service.person(&id, false).await.unwrap()["profile"]["id"],
        OTHER
    );
    assert!(decide(Decision::Reset).await.unwrap()["profile"].is_null());
    assert_eq!(f.calls.lock().await.len(), 2);
}
#[tokio::test]
async fn origin_lookup_requires_both_opt_ins_and_never_commits_a_guess() {
    let f = Fixture::new(false, false).await;
    let artist: i64 = f
        .one("SELECT id FROM artists WHERE name='Lena' LIMIT 1")
        .await;
    let input = |online| {
        serde_json::from_value::<super::origins::OriginLookup>(
            json!({"artistId":artist,"online":online,"musicBrainzId":OTHER}),
        )
        .unwrap()
    };
    assert!(f.service.lookup_origin(input(true)).await.is_err());
    f.service.configure(ALL).await.unwrap();
    assert!(f.service.lookup_origin(input(false)).await.is_err());
    assert!(f.calls.lock().await.is_empty());
    let hit = f.service.lookup_origin(input(true)).await.unwrap();
    assert_eq!(hit["selected"]["beginArea"], "Vienna");
    assert_eq!(hit["places"][0]["longitude"], 16.4);
    let calls = f.calls.lock().await;
    assert_eq!(calls.len(), 2);
    assert!(calls[1].query().unwrap().contains("name=Vienna"));
    assert_eq!(f.one::<i64>("SELECT count(*) FROM artist_origins").await, 0);
    assert_eq!(f.one::<i64>("SELECT count(*) FROM person_matches").await, 0);
}

#[cfg(test)]
mod placement;
