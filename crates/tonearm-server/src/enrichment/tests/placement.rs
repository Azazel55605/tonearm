use super::super::origins::{OriginAction, OriginLookup};
use super::*;

fn preview() -> OriginLookup {
    serde_json::from_value(json!({"artistId":1,"online":true})).unwrap()
}

async fn mock(
    f: &mut Fixture,
    reply: impl Fn(usize, &Uri) -> axum::response::Response + Send + Sync + 'static,
) {
    let calls = f.calls.clone();
    let reply = Arc::new(reply);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    f.service.sources = http::Sources::local(&format!("http://{}", listener.local_addr().unwrap()));
    let app = Router::new().fallback(move |uri: Uri| {
        let calls = calls.clone();
        let reply = reply.clone();
        async move {
            let mut list = calls.lock().await;
            let response = reply(list.len(), &uri);
            list.push(uri);
            response
        }
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
}

fn lena() -> Value {
    json!({"name":"Lena","id":OTHER,"score":100,"country":"AT","begin-area":{"name":"Vienna","id":GROUP}})
}

#[tokio::test]
async fn busy_then_success_and_shared_names_use_the_begin_area_id_without_refetching() {
    let mut f = Fixture::new(false, false).await;
    mock(&mut f, |index,uri| match (index,uri.path()){
        (0,"/artist") => (StatusCode::SERVICE_UNAVAILABLE,[("Retry-After","1")]).into_response(),
        (1,"/artist") => Json(json!({"count":1,"artists":[lena()]})).into_response(),
        (2,"/search") => Json(json!({"results":[
            {"id":42,"name":"Vienna","latitude":38.9,"longitude":-77.2,"country_code":"US"},
            {"id":77,"name":"Vienna","latitude":48.2,"longitude":16.4,"country_code":"AT","country":"Austria"}]})).into_response(),
        (3,_) if uri.path()==format!("/area/{GROUP}") => Json(json!({"id":GROUP,"relations":[
            {"type":"geonames","url":{"resource":"https://example.org/42/"}},
            {"type":"geonames","url":{"resource":"http://sws.geonames.org/77/"}}]})).into_response(),
        _=> StatusCode::NOT_FOUND.into_response()
    }).await;
    assert!(
        f.service
            .control_origins(OriginAction::Start)
            .await
            .is_err()
    );
    assert!(
        f.service
            .control_origins(OriginAction::AfterScans { enabled: true })
            .await
            .is_err()
    );
    f.service.configure(ALL).await.unwrap();
    let hit = f.service.lookup_origin(preview()).await.unwrap();
    assert_eq!(hit["selected"]["id"], OTHER);
    assert_eq!(hit["places"][0]["id"], 77);
    assert_eq!(hit["certain"], true);
    assert_eq!(f.one::<i64>("SELECT count(*) FROM artist_origins").await, 0);
    let status = f
        .service
        .control_origins(OriginAction::Start)
        .await
        .unwrap();
    assert!(!status.after_scans);
    assert_eq!(status.pending, 1);
    assert!(
        f.service
            .control_origins(OriginAction::Start)
            .await
            .is_err()
    );
    f.service.origin_step().await.unwrap();
    f.service.origin_step().await.unwrap();
    let status = f.service.origin_status().await.unwrap();
    assert_eq!((status.state.as_str(), status.placed), ("done", 1));
    assert_eq!(
        f.one::<String>("SELECT label FROM artist_origins").await,
        "Vienna, Austria"
    );
    assert_eq!(f.one::<i64>("SELECT count(*) FROM person_matches").await, 0);
    assert_eq!(f.calls.lock().await.len(), 4);
    // Intentional removal is persistent across both kinds of run.
    sqlx::query("DELETE FROM artist_origins")
        .execute(&f.service.db)
        .await
        .unwrap();
    assert_eq!(
        f.service
            .control_origins(OriginAction::Start)
            .await
            .unwrap()
            .total,
        0
    );
    assert_eq!(
        f.service
            .control_origins(OriginAction::AfterScans { enabled: true })
            .await
            .unwrap()
            .pending,
        0
    );
    f.service.queue_origins(true).await.unwrap();
    assert_eq!(f.service.origin_status().await.unwrap().pending, 0);
}

#[tokio::test]
async fn tagged_artist_and_manually_corrected_during_lookup() {
    let mut f = Fixture::new(false, false).await;
    f.service.configure(ALL).await.unwrap();
    sqlx::query("UPDATE contributors SET mbid=?")
        .bind(OTHER)
        .execute(&f.service.db)
        .await
        .unwrap();
    f.service.queue_origins(false).await.unwrap();
    let calls = f.calls.clone();
    let db = f.service.db.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    f.service.sources = http::Sources::local(&format!("http://{}", listener.local_addr().unwrap()));
    let app = Router::new().fallback(move |uri: Uri| {
        let calls = calls.clone();
        let db = db.clone();
        async move {
            if uri.path() == "/search" {
                sqlx::query(
                    "INSERT INTO artist_origins VALUES('lena','Salzburg',47.8,13.04,'Booklet')",
                )
                .execute(&db)
                .await
                .unwrap();
            }
            calls.lock().await.push(uri.clone());
            remote(&uri, false)
        }
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    f.service.origin_step().await.unwrap();
    assert_eq!(f.calls.lock().await[0].path(), format!("/artist/{OTHER}"));
    assert_eq!(
        f.one::<String>("SELECT label FROM artist_origins").await,
        "Salzburg"
    );
    assert_eq!(f.service.origin_status().await.unwrap().skipped, 1);
}

#[tokio::test]
async fn scan_worker_skips_namesakes_and_rechecks_after_confirming_a_credit() {
    let f = Fixture::new(false, false).await;
    let service = Arc::new(f.service);
    service.watch_origins(&f.scanner);
    service.configure(ALL).await.unwrap();
    service.queue_origins(true).await.unwrap();
    assert_eq!(service.origin_status().await.unwrap().state, "idle");
    service
        .control_origins(OriginAction::AfterScans { enabled: true })
        .await
        .unwrap();
    let scan = async |generation| {
        f.scanner.start(true, None).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let status = service.origin_status().await.unwrap();
                if status.generation == generation && status.state == "done" {
                    return status;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap()
    };
    let status = scan(1).await;
    assert_eq!((status.placed, status.review), (0, 1));
    service.queue_origins(true).await.unwrap();
    assert_eq!(service.origin_status().await.unwrap().generation, 1);
    assert_eq!(f.calls.lock().await.len(), 1);
    let person: String = sqlx::query_scalar("SELECT person FROM contributors LIMIT 1")
        .fetch_one(&service.db)
        .await
        .unwrap();
    service
        .decide_person(
            &person,
            people::Decision::Select {
                artist_id: OTHER.to_owned(),
            },
        )
        .await
        .unwrap();
    let status = scan(2).await;
    assert_eq!((status.placed, status.review), (1, 0));
    // The second scan reuses the saved People decision.
    assert_eq!(f.calls.lock().await.len(), 3);
}

#[tokio::test]
async fn long_outage_pauses_the_job_and_disabling_metadata_cancels_it() {
    let mut f = Fixture::new(false, false).await;
    mock(&mut f, |_, _| {
        (StatusCode::TOO_MANY_REQUESTS, [("Retry-After", "90")]).into_response()
    })
    .await;
    f.service.configure(ALL).await.unwrap();
    f.service
        .control_origins(OriginAction::AfterScans { enabled: true })
        .await
        .unwrap();
    f.service.queue_origins(true).await.unwrap();
    f.service.origin_step().await.unwrap();
    assert!(f.service.origin_step().await.unwrap().unwrap() >= Duration::from_secs(88));
    let status = f.service.origin_status().await.unwrap();
    assert_eq!((status.pending, status.failed), (1, 0));
    assert!(status.message.unwrap().contains("MusicBrainz"));
    f.service.configure(OnlineSources::default()).await.unwrap();
    let status = f.service.origin_status().await.unwrap();
    assert_eq!(status.state, "stopped");
    assert!(!status.after_scans);
    assert!(f.service.origin_step().await.unwrap().is_none());
    assert_eq!(f.calls.lock().await.len(), 1);
}

#[tokio::test]
async fn associated_area_is_a_manual_hint_only() {
    let mut f = Fixture::new(false, false).await;
    mock(&mut f, |_, uri| {
        if uri.path() == format!("/artist/{OTHER}") {
            return Json(json!({"name":"Lena","id":OTHER,"area":{"name":"Vienna"}}))
                .into_response();
        }
        remote(uri, false)
    })
    .await;
    sqlx::query("UPDATE artists SET musicbrainz_id=?")
        .bind(OTHER)
        .execute(&f.service.db)
        .await
        .unwrap();
    f.service.configure(ALL).await.unwrap();
    f.service
        .control_origins(OriginAction::Start)
        .await
        .unwrap();
    f.service.origin_step().await.unwrap();
    assert_eq!(f.service.origin_status().await.unwrap().review, 1);
    assert_eq!(f.calls.lock().await.len(), 1);
    let hit = f.service.lookup_origin(preview()).await.unwrap();
    assert_eq!(hit["selected"]["area"], "Vienna");
    assert_eq!(hit["certain"], false);
    assert_eq!(hit["places"][0]["latitude"], 48.2);
}

#[tokio::test]
#[ignore = "uses the public MusicBrainz and Open-Meteo services for a fixed example"]
async fn public_artist_placement() {
    let mut f = Fixture::new(false, false).await;
    f.service.sources = http::Sources::new().unwrap();
    sqlx::query("UPDATE artists SET name='Portishead'")
        .execute(&f.service.db)
        .await
        .unwrap();
    f.service.configure(ALL).await.unwrap();
    let preview = f.service.lookup_origin(preview()).await.unwrap();
    assert_eq!(preview["selected"]["beginArea"], "Bristol");
    assert_eq!(preview["places"][0]["countryCode"], "GB");
    assert_eq!(preview["certain"], true);
    f.service.queue_origins(false).await.unwrap();
    f.service.origin_step().await.unwrap();
    assert!(
        f.one::<String>("SELECT label FROM artist_origins")
            .await
            .starts_with("Bristol")
    );
}

#[tokio::test]
async fn busy_area_verification_preserves_the_manual_draft_but_never_auto_saves() {
    let mut f = Fixture::new(false, false).await;
    mock(&mut f, |_, uri| match uri.path() {
        "/artist" => Json(json!({"count":1,"artists":[lena()]})).into_response(),
        "/search" => Json(json!({"results":[
            {"id":42,"name":"Vienna","latitude":38.9,"longitude":-77.2,"country_code":"US"},
            {"id":77,"name":"Vienna","latitude":48.2,"longitude":16.4,"country_code":"AT"}]}))
        .into_response(),
        _ => (StatusCode::SERVICE_UNAVAILABLE, [("Retry-After", "30")]).into_response(),
    })
    .await;
    f.service.configure(ALL).await.unwrap();
    let hit = f.service.lookup_origin(preview()).await.unwrap();
    assert_eq!(hit["certain"], false);
    assert_eq!(hit["places"][0]["id"], 77);
    assert!(hit["warning"].as_str().unwrap().contains("MusicBrainz"));
    f.service.queue_origins(false).await.unwrap();
    f.service.origin_step().await.unwrap();
    assert_eq!(f.service.origin_status().await.unwrap().pending, 1);
    f.service.control_origins(OriginAction::Stop).await.unwrap();
    assert_eq!(f.service.origin_status().await.unwrap().state, "stopped");
    assert_eq!(f.one::<i64>("SELECT count(*) FROM artist_origins").await, 0);
}

#[tokio::test]
async fn restart_resumes_pending_work_and_skips_an_artist_set_to_tags_only() {
    let f = Fixture::new(false, false).await;
    f.service.configure(ALL).await.unwrap();
    f.service.queue_origins(false).await.unwrap();
    let person: String = f.one("SELECT person FROM contributors LIMIT 1").await;
    f.service
        .decide_person(&person, people::Decision::Ignore)
        .await
        .unwrap();
    let recovered = Enrichment::new(
        f.service.db.clone(),
        http::Sources::local("http://127.0.0.1:0"),
        f.dir.path(),
    );
    assert_eq!(recovered.origin_status().await.unwrap().pending, 1);
    recovered.origin_step().await.unwrap();
    recovered.origin_step().await.unwrap();
    let status = recovered.origin_status().await.unwrap();
    assert_eq!((status.state.as_str(), status.skipped), ("done", 1));
    recovered.queue_origins(false).await.unwrap();
    assert_eq!(recovered.origin_status().await.unwrap().total, 0);
    assert!(recovered.lookup_origin(preview()).await.is_err());
    assert!(f.calls.lock().await.is_empty());
}
