use super::*;
const API: &str = "/api/v1/integrations";
const MBID: &str = "a6081bc1-2a76-4984-b21f-38bc3dcca3a5";

pub(super) fn reply(path: &str, query: &str, auth: &str, body: &str) -> Option<Value> {
    let lb = auth == "Token private-code";
    let discogs = auth == "Discogs token=client-secret";
    Some(match path {
        "/1/validate-token" if lb => json!({"valid":true,"user_name":"fixture"}),
        "/1/submit-listens" if lb => {
            let value: Value = serde_json::from_str(body).unwrap();
            let listens = value["payload"].as_array().unwrap();
            assert_eq!(listens.len(), 2);
            assert_eq!(value["listen_type"], "import");
            assert!(
                listens
                    .iter()
                    .any(|v| v["track_metadata"]["additional_info"]["recording_mbid"] == MBID)
            );
            assert!(
                listens
                    .iter()
                    .any(|v| v["track_metadata"]["track_name"] == "Local")
            );
            assert!(
                !body.contains("trackId") && !body.contains("private") && !body.contains("skip")
            );
            json!({"status":"ok"})
        }
        "/1/cf/recommendation/user/fixture/recording" => {
            json!({"payload":{"mbids":[{"recording_mbid":MBID}]}})
        }
        "/1/user/fixture/listens" => {
            json!({"payload":{"listens":[{"listened_at":50,"track_metadata":{"track_name":"Name","artist_name":"Artist"}}]}})
        }
        "/oauth/identity" if discogs => json!({"username":"secret-user"}),
        "/database/search"
            if discogs
                && query.contains("artist=Test")
                && query.contains("release_title=First") =>
        {
            json!({"results":[{"id":42,"title":"Test - First","year":"2024"}]})
        }
        "/releases/42" if discogs => {
            json!({"id":42,"title":"First","tracklist":[{"position":"A1","title":"Song"}],"community":{"private":"client-secret"}})
        }
        _ => return None,
    })
}

async fn fixture() -> Fixture {
    let f = Fixture::new().await;
    sqlx::raw_sql("INSERT INTO library_roots(id,path,created_at) VALUES (1,'test',0);
         INSERT INTO artists(id,name) VALUES (1,'Test');
         INSERT INTO albums(id,title,artist_id,folder,created_at) VALUES (1,'First',1,'test',0);
         INSERT INTO files(id,root_id,path,kind,size,mtime,scanned_at) VALUES (1,1,'test/sample.wav','audio',1,1,1);
         INSERT INTO tracks(id,file_id,album_id,artist_id,title,duration_ms,codec,lossless,created_at,updated_at,musicbrainz_recording_id)
            VALUES(1,1,1,1,'Song',60000,'wav',1,0,0,'a6081bc1-2a76-4984-b21f-38bc3dcca3a5');")
            .execute(&f.state.db).await.unwrap();
    f
}

async fn call(f: &Fixture, action: Value) -> Value {
    f.admin("POST", API, action, 200).await
}

#[tokio::test]
async fn listenbrainz_counts_only_after_consent_and_revokes_offline_devices() {
    let f = fixture().await;
    f.json(&f.reader, "POST", API, json!({"type":"status"}), 403)
        .await;
    let linked = call(
        &f,
        json!({"type":"listenBrainzLink","token":"private-code"}),
    )
    .await;
    assert_eq!(linked["listenBrainz"]["sharing"], false);
    let status = call(&f, json!({"type":"listenBrainzSharing","enabled":true})).await;
    let state = &status["listenBrainz"];
    let now = state["since"].as_i64().unwrap();
    let play = |id: &str, started: i64, counted: bool| json!({"id":id,"startedAt":started,"trackId":1,"playedMs":40000,"counted":counted});
    let listens = json!({"plays":[play("old",now-10000,true),play("skip",now,false),play("new",now,true),play("new",now,true)]});
    let res = f
        .call(&f.admin, "POST", "/api/v1/plays", listens, None)
        .await;
    assert!(res.status().is_success());
    let device = json!({"type":"deviceListens","generation":state["generation"],"plays":[{"id":"local","title":"Local","artist":"Band","album":"Album","startedAt":now}]});
    assert_eq!(call(&f, device.clone()).await["accepted"], 1);
    assert_eq!(call(&f, device.clone()).await["accepted"], 0);
    assert_eq!(
        f.json(&f.other, "POST", API, device.clone(), 200).await["active"],
        false
    );
    assert_eq!(
        call(&f, json!({"type":"status"})).await["listenBrainz"]["pending"],
        2
    );
    let sent = call(&f, json!({"type":"listenBrainzRetry"})).await;
    assert_eq!(sent["listenBrainz"]["pending"], 0);
    assert!(sent["listenBrainz"]["lastSent"].is_number());
    assert_eq!(call(&f, device.clone()).await["accepted"], 0);
    let discovery = call(&f, json!({"type":"listenBrainzDiscover"})).await;
    assert_eq!(discovery["tracks"][0]["id"], 1);
    assert_eq!(discovery["recent"][0]["startedAt"], 50000);
    call(&f, json!({"type":"listenBrainzSharing","enabled":false})).await;
    call(&f, json!({"type":"listenBrainzSharing","enabled":true})).await;
    assert_eq!(call(&f, device).await["active"], false);
    assert_eq!(
        call(&f, json!({"type":"listenBrainzUnlink"})).await["listenBrainz"]["linked"],
        false
    );
}

#[tokio::test]
async fn discogs_only_admin_can_match_and_disconnect() {
    let f = fixture().await;
    let action = json!({"type":"discogsLink","token":"client-secret"});
    f.json(&f.other, "POST", API, action.clone(), 403).await;
    assert_eq!(call(&f, action).await["linked"], true);
    let found = call(&f, json!({"type":"discogsSearch","albumId":1})).await;
    assert_eq!(found["items"][0]["id"], 42);
    let choose = json!({"type":"discogsMatch","albumId":1,"releaseId":42});
    f.json(&f.other, "POST", API, choose.clone(), 403).await;
    let result = call(&f, choose).await;
    assert_eq!(result["release"]["tracks"][0]["position"], "A1");
    let read = json!({"type":"discogsRelease","albumId":1});
    assert_eq!(
        f.json(&f.reader, "POST", API, read.clone(), 200).await,
        result
    );
    call(&f, json!({"type":"discogsUnlink"})).await;
    assert_eq!(call(&f, read).await["release"], Value::Null);
}

#[tokio::test]
async fn subscriptions_encrypt_links_refresh_in_place_and_play_private_ranges() {
    let mut f = Fixture::new().await;
    let xml = br#"<rss xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd"><channel>
        <title>My show</title><itunes:author>Ann</itunes:author><itunes:image href="/cover?private-code"/>
        <item><title>First</title><pubDate>Wed, 01 Jan 2025 00:00:00 +0000</pubDate><guid>private-code</guid><itunes:duration>10:23</itunes:duration>
        <enclosure url="https://cdn.test/file?private-code" type="audio/mpeg"/></item></channel></rss>"#;
    let feed = (
        "/feed?private-code",
        "200 OK\r\nContent-Type: application/rss+xml",
        xml.to_vec(),
    );
    let media = cdn(
        &mut f,
        vec![
            feed.clone(),
            feed,
            ("/feed?private-code", "503 Unavailable", vec![]),
            ("/renew?private-code", "200 OK", xml.to_vec()),
            (
                "/file?private-code",
                "206 Partial Content\r\nContent-Type: audio/mpeg\r\nContent-Range: bytes 1-3/7",
                vec![4, 5, 6],
            ),
        ],
    );
    let add = json!({"type":"podcastAdd","url":"https://cdn.test/feed?private-code"});
    f.admin("POST", API, add.clone(), 409).await;
    expanded::enable(&f, "podcasts").await;
    f.admin(
        "POST",
        API,
        json!({"type":"podcastAdd","url":"https://127.0.0.1/feed"}),
        400,
    )
    .await;
    let status = call(&f, add.clone()).await;
    let id = status["podcasts"]["feeds"][0]["id"].as_str().unwrap();
    f.admin("POST", API, add, 409).await;
    let page = format!("/podcasts/browse?kind=album&id={id}");
    let list = f.admin("GET", &page, Value::Null, 200).await;
    let first = &list["items"][0];
    assert_eq!(first["durationMs"], 623_000);
    assert_eq!(first["publishedAt"], 1_735_689_600_000_i64);
    let track = &first["track"];
    assert_eq!(track["artist"]["name"], "Ann");
    assert_eq!(track["format"]["codec"], "MP3");
    assert!(track["artworkId"].is_number());
    let refresh = json!({"type":"podcastRefresh","id":id});
    call(&f, refresh.clone()).await;
    f.admin("POST", API, refresh, 502).await;
    assert_eq!(
        f.admin("GET", "/podcasts/search?q=first", Value::Null, 200)
            .await,
        list
    );
    let plain: bool = sqlx::query_scalar(
        "SELECT instr(source,'private-code') OR instr(enclosure,'private-code') OR instr(url,'private-code')
        FROM podcast_feeds, podcast_episodes, provider_artwork").fetch_one(&f.state.db).await.unwrap();
    assert!(!plain);
    assert_eq!(
        f.json(&f.other, "GET", &page, Value::Null, 200).await["items"],
        json!([])
    );
    let replace =
        json!({"type":"podcastReplace","id":id,"url":"https://cdn.test/renew?private-code"});
    f.json(&f.other, "POST", API, replace.clone(), 404).await;
    assert_eq!(
        call(&f, replace).await["podcasts"]["feeds"][0]["failed"],
        false
    );
    assert_eq!(f.admin("GET", &page, Value::Null, 200).await, list);
    let path = first["stream"].as_str().unwrap();
    f.json(&f.other, "GET", path, Value::Null, 404).await;
    let res = f
        .call(
            &f.admin,
            "GET",
            track["streamUrl"].as_str().unwrap(),
            Value::Null,
            Some("bytes=1-3"),
        )
        .await;
    assert_eq!(res.status(), 206);
    assert_eq!(&to_bytes(res.into_body(), 3).await.unwrap()[..], &[4, 5, 6]);
    media.join().unwrap();
    let remove = json!({"type":"podcastRemove","id":id});
    f.json(&f.other, "POST", API, remove.clone(), 404).await;
    call(&f, remove).await;
    f.admin("GET", path, Value::Null, 404).await;
}
