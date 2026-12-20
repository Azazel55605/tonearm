use super::{expanded::enable, *};

async fn list(f: &Fixture, path: &str) -> Value {
    let response = f.call(&f.admin, "GET", path, Value::Null, None).await;
    let status = response.status();
    let data = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(status, 200, "{path} {}", String::from_utf8_lossy(&data));
    serde_json::from_slice(&data).unwrap()
}

async fn public_audio(f: &Fixture, item: &Value) {
    assert_eq!(item["track"]["provider"]["live"], false);
    assert_eq!(item["track"]["format"]["codec"], "MP3");
    let path = item["track"]["streamUrl"].as_str().unwrap();
    let res = f
        .call(&f.admin, "GET", path, Value::Null, Some("bytes=0-262143"))
        .await;
    assert_eq!(res.status(), 206, "{path}");
    assert_eq!(res.headers()[header::ACCEPT_RANGES], "bytes");
    let audio = to_bytes(res.into_body(), 262_144).await.unwrap();
    let data = symphonia::core::io::ReadOnlySource::new(std::io::Cursor::new(audio.to_vec()));
    let mut decoder = tonearm_decode::Decoder::open(Box::new(data), Some("mp3")).unwrap();
    assert!(decoder.next_block().unwrap().is_some());
    let res = f
        .call(
            &f.admin,
            "GET",
            item["stream"].as_str().unwrap(),
            Value::Null,
            Some("bytes=123456-123967"),
        )
        .await;
    assert_eq!(res.status(), 206);
    assert_eq!(
        to_bytes(res.into_body(), 512).await.unwrap(),
        &audio[123_456..123_968]
    );
    eprintln!(
        "Decoded and compared ranges for {} · {}",
        item["title"], item["subtitle"]
    );
}

#[tokio::test]
#[ignore = "reads public ORF and ARD catalogues and audio from this server location"]
async fn public_replays() {
    let mut f = Fixture::new().await;
    f.state.providers = Arc::new(Providers::new().unwrap());
    f.app = router(f.state.clone());
    enable(&f, "orf").await;
    enable(&f, "ard").await;
    let orf = list(&f, "/orf/search?q=Journal").await;
    assert!(
        orf["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "album")
    );
    let days = list(&f, "/orf/browse?kind=category&id=shows-fm4").await;
    let day = days["items"][1]["id"].as_str().unwrap();
    let shows = list(&f, &format!("/orf/browse?kind=category&id={day}")).await;
    let id = shows["items"][0]["id"].as_str().unwrap();
    let parts = list(&f, &format!("/orf/browse?kind=album&id={id}")).await;
    public_audio(&f, &parts["items"][0]).await;

    let podcasts = list(&f, "/orf/browse?kind=category&id=podcasts-oe1").await;
    let id = podcasts["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|show| show["title"] == "Ö1 Journale")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let episodes = list(&f, &format!("/orf/browse?kind=album&id={id}")).await;
    public_audio(&f, &episodes["items"][0]).await;

    let ard = list(&f, "/ard/search?q=Tagesschau").await;
    assert!(
        ard["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "track")
    );
    let services = list(&f, "/ard/browse?kind=programmes").await;
    let service = services["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"] == "tagesschau")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let shows = list(&f, &format!("/ard/browse?kind=category&id={service}")).await;
    let id = shows["items"][0]["id"].as_str().unwrap();
    let episodes = list(&f, &format!("/ard/browse?kind=album&id={id}")).await;
    public_audio(&f, &episodes["items"][0]).await;
}

const JSON: &str = "200 OK\r\nContent-Type: application/json";
const PARTIAL: &str = "206 Partial Content\r\nContent-Type: audio/mpeg\r\nContent-Range: bytes 1-3/7\r\nAccept-Ranges: 0-6";

fn broadcast() -> Value {
    json!({
        "entity":"Broadcast", "id":42, "station":"fm4", "title":"Test show",
        "isOnDemand":true, "isGeoProtected":false, "state":"C",
        "start":"2025-01-01T10:00:00Z", "end":"2025-01-01T11:00:00Z", "expiry":"2099-01-01T11:00:00Z",
        "images":[{"versions":[{"width":600,"path":"https://img.example.org/fm4.jpg"}]}],
        "streams":[
            {"duration":64000,"start":"2025-01-01T10:01:00Z","urls":{"progressive":"https://cdn.test/file?offset=60000&offsetende=124000{&shoutcast}{&player}"}},
            {"duration":42000,"start":"2025-01-01T10:02:30Z","urls":{"progressive":"https://cdn.test/other.mp3"}}
        ]
    })
}

fn detail(row: &Value) -> Vec<u8> {
    json!({"payload":row,"timezoneOffset":-3_600_000})
        .to_string()
        .into_bytes()
}

#[tokio::test]
async fn orf_replay_preserves_edits_and_rechecks_saved_parts() {
    let mut f = Fixture::new().await;
    let path = "/fm4/api/json/5.0/broadcast/42";
    let mut row = broadcast();
    let mut expired = row.clone();
    expired["expiry"] = json!("2025-02-01T00:00:00Z");
    let mut blocked = row.clone();
    blocked["isGeoProtected"] = json!(true);
    let search = json!({"payload":[{"data":row},{"data":blocked},{"data":expired}]});
    let good = detail(&row);
    row["streams"].as_array_mut().unwrap().remove(0);
    let media = cdn(
        &mut f,
        vec![
            (
                "/radiothek/api/2.0/search/?q=test%26show&entity=broadcast&entity=podcast&limit=30",
                JSON,
                search.to_string().into_bytes(),
            ),
            (path, JSON, good.clone()),
            (path, JSON, good),
            (
                "/file?offset=60000&offsetende=124000&shoutcast=0",
                PARTIAL,
                b"123".to_vec(),
            ),
            (path, JSON, detail(&row)),
            (path, JSON, detail(&blocked)),
            (path, JSON, detail(&expired)),
        ],
    );
    enable(&f, "orf").await;
    let root = f
        .admin("GET", "/orf/browse?kind=replay", Value::Null, 200)
        .await;
    assert_eq!(root["items"].as_array().unwrap().len(), 12);
    let results = f
        .admin("GET", "/orf/search?q=test%26show", Value::Null, 200)
        .await;
    assert_eq!(results["items"].as_array().unwrap().len(), 1);
    assert_eq!(results["items"][0]["id"], "show-fm4-42");
    let show = f
        .admin(
            "GET",
            "/orf/browse?kind=album&id=show-fm4-42",
            Value::Null,
            200,
        )
        .await;
    let first = &show["items"][0];
    assert_eq!(first["title"], "Test show · 1/2");
    assert_eq!(first["subtitle"], "FM4 · 2025-01-01 · 11:00");
    assert_eq!(first["track"]["durationMs"], 64000);
    assert_eq!(first["track"]["provider"]["albumId"], "show-fm4-42");
    assert_eq!(first["track"]["provider"]["live"], false);
    assert!(first["track"]["artworkId"].is_number());
    assert_eq!(show["items"][1]["track"]["trackNumber"], 2);
    let stream = first["track"]["streamUrl"].as_str().unwrap();
    let now = format!("/orf/now-playing/{}", first["id"].as_str().unwrap());
    f.admin("GET", &now, Value::Null, 400).await;
    f.json(&f.other, "GET", stream, Value::Null, 404).await;
    f.json(
        &f.reader,
        "GET",
        first["stream"].as_str().unwrap(),
        Value::Null,
        403,
    )
    .await;
    let res = f
        .call(&f.admin, "GET", stream, Value::Null, Some("bytes=1-3"))
        .await;
    assert_eq!(res.status(), 206);
    assert_eq!(res.headers()[header::ACCEPT_RANGES], "bytes");
    assert_eq!(res.headers()[header::CONTENT_RANGE], "bytes 1-3/7");
    assert_eq!(to_bytes(res.into_body(), 10).await.unwrap(), "123");
    // Disappearing part, geo restriction, expired broadcast.
    for expected in [409, 502, 409] {
        f.admin("GET", stream, Value::Null, expected).await;
    }
    media.join().unwrap();
}

fn episode(id: usize) -> Value {
    json!({
        "id":id.to_string(),"title":"News", "duration":120,
        "programSet":{"id":"73","title":"Evening news"},
        "publicationStartDateAndTime":"2025-01-01T22:00:00+01:00",
        "audios":[{"url":"https://cdn.test/news.mp3","downloadUrl":"https://cdn.test/unused.mp3"}],
        "image":{"url1X1":"https://img.example.org/{width}/cover.jpg"}
    })
}

#[tokio::test]
async fn ard_browse_filters_unavailable_items_and_pages_by_source_offset() {
    let mut f = Fixture::new().await;
    let show = json!({"id":"73","title":"Evening news","numberOfElements":31});
    let service = json!({"id":"12","title":"News","programSets":{"nodes":[show]}});
    let directory = json!({"data":{"organizations":{"nodes":[{"name":"ARD","publicationServices":{"nodes":[service]}}]}}});
    let shows = json!({"data":{"publicationService":service}});
    let mut rows: Vec<_> = (1..=30).map(episode).collect();
    rows[0]["publicationStartDateAndTime"] = json!("2099-10-10T12:00:00Z");
    rows[1]["publicationEndDateAndTime"] = json!("2025-03-10T12:00:00Z");
    rows[2]["audios"][0]["url"] = Value::Null;
    let search = json!({"errors":[{"message":"editorial category error"}],"data":{"search":{
        "programSets":{"nodes":[show]},"items":{"nodes":rows[..4]}}}});
    let first =
        json!({"data":{"programSet":{"id":"73","numberOfElements":31,"items":{"nodes":rows}}}});
    let last = json!({"data":{"programSet":{"id":"73","numberOfElements":31,"items":{"nodes":[episode(31)]}}}});
    let media = cdn(
        &mut f,
        vec![
            ("/organizations", JSON, directory.to_string().into_bytes()),
            (
                "/publicationservices/12",
                JSON,
                shows.to_string().into_bytes(),
            ),
            (
                "/programsets/73?offset=0&limit=30",
                JSON,
                first.to_string().into_bytes(),
            ),
            (
                "/programsets/73?offset=30&limit=30",
                JSON,
                last.to_string().into_bytes(),
            ),
            (
                "/search?query=news&limit=12",
                JSON,
                search.to_string().into_bytes(),
            ),
        ],
    );
    enable(&f, "ard").await;
    let root = list(&f, "/ard/browse?kind=programmes").await;
    assert_eq!(root["items"][0]["id"], "shows-12");
    let shows = list(&f, "/ard/browse?kind=category&id=shows-12").await;
    assert_eq!(shows["items"][0]["id"], "show-73");
    let first = list(&f, "/ard/browse?kind=album&id=show-73").await;
    assert_eq!(first["items"].as_array().unwrap().len(), 27);
    assert_eq!(first["next"], "30");
    let last = list(&f, "/ard/browse?kind=album&id=show-73&cursor=30").await;
    assert_eq!(last["next"], Value::Null);
    assert_eq!(last["items"][0]["id"], "replay-31");
    let search = f.admin("GET", "/ard/search?q=news", Value::Null, 200).await;
    assert_eq!(search["items"].as_array().unwrap().len(), 2);
    assert_eq!(search["items"][1]["track"], first["items"][0]["track"]);
    assert_eq!(
        search["items"][1]["artwork"],
        "https://img.example.org/600/cover.jpg"
    );
    media.join().unwrap();
}

#[tokio::test]
async fn ard_receiver_and_web_recheck_the_episode_and_reject_blocked_audio() {
    let mut f = Fixture::new().await;
    let search = json!({"data":{"search":{"items":{"nodes":[episode(7)]}}}});
    let info = json!({"data":{"item":episode(7)}}).to_string().into_bytes();
    let media = cdn(
        &mut f,
        vec![
            (
                "/search?query=news&limit=12",
                JSON,
                search.to_string().into_bytes(),
            ),
            ("/items/7", JSON, info.clone()),
            (
                "/news.mp3",
                "200 OK\r\nContent-Type: audio/mpeg",
                b"1234".to_vec(),
            ),
            ("/items/7", JSON, info.clone()),
            ("/news.mp3", "451 Unavailable For Legal Reasons", vec![]),
            ("/items/7", JSON, info),
            (
                "/news.mp3",
                "200 OK\r\nContent-Type: text/html",
                b"Unavailable".to_vec(),
            ),
            ("/items/7", "410 Gone", vec![]),
        ],
    );
    enable(&f, "ard").await;
    let search = f.admin("GET", "/ard/search?q=news", Value::Null, 200).await;
    let item = &search["items"][0];
    assert_eq!(item["track"]["durationMs"], 120_000);
    let desc = format!("/api/v1/cast/tracks/{}", item["track"]["id"]);
    let ready = f.admin("GET", &desc, Value::Null, 200).await;
    assert_eq!(ready["mime"], "audio/mpeg");
    assert_eq!(ready["live"], false);
    let stream = item["stream"].as_str().unwrap();
    let err = f.admin("GET", stream, Value::Null, 502).await;
    assert!(
        err["error"]["message"]
            .as_str()
            .unwrap()
            .contains("location")
    );
    f.admin("GET", stream, Value::Null, 502).await;
    f.admin("GET", &desc, Value::Null, 409).await;
    media.join().unwrap();
}

#[tokio::test]
async fn replay_ids_never_select_arbitrary_locations() {
    let f = Fixture::new().await;
    enable(&f, "ard").await;
    enable(&f, "orf").await;
    for path in [
        "/ard/browse?kind=category&id=shows-localhost",
        "/orf/browse?kind=category&id=day-oe1-20260631",
        "/orf/browse?kind=album&id=show-other-1",
        "/ard/browse?kind=album&id=show-1&cursor=not-a-number",
        "/orf/stream/replay-fm4-other-1",
        "/ard/stream/replay-localhost",
    ] {
        f.admin("GET", path, Value::Null, 400).await;
    }
}

#[tokio::test]
async fn orf_podcasts_use_the_same_episode_in_search_and_browse_and_refresh_the_link() {
    let mut f = Fixture::new().await;
    let show = json!({"entity":"Podcast","id":9,"station":"oe1","title":"The news",
        "isOnline":true,"episodeCount":3,
        "image":{"versions":{"id3art":{"path":"https://img.example.org/news.jpg"}}}});
    let mut item = json!({"entity":"Episode","guid":"news_a-1","title":"Morning",
        "published":"2024-01-01T10:00:00Z","expiry":"2099-01-01T00:00:00Z","duration":12000,
        "enclosures":[{"type":"audio/mpeg","url":"https://cdn.test/old.mp3"}]});
    let mut expired = item.clone();
    expired["expiry"] = json!("2024-01-02T00:00:00Z");
    let mut other = item.clone();
    other["enclosures"][0]["type"] = json!("video/mp4");
    let mut album = show.clone();
    album["episodes"] = json!([expired, other, item]);
    item["podcast"] = show.clone();
    let results = json!({"payload":[{"data":item}]});
    item["enclosures"][0]["url"] = json!("https://cdn.test/file.mp3");
    let current = json!({"payload":item});
    item["podcast"]["isOnline"] = json!(false);
    let withdrawn = json!({"payload":item});
    let path = "/radiothek/api/2.0/episode/news_a-1";
    let media = cdn(
        &mut f,
        vec![
            (
                "/radiothek/api/2.0/podcasts/oe1",
                JSON,
                json!({"payload":[show]}).to_string().into_bytes(),
            ),
            (
                "/radiothek/api/2.0/podcast/9?episodes",
                JSON,
                json!({"payload":album}).to_string().into_bytes(),
            ),
            (
                "/radiothek/api/2.0/search/?q=morning&entity=broadcast&entity=podcast&limit=30",
                JSON,
                results.to_string().into_bytes(),
            ),
            (path, JSON, current.to_string().into_bytes()),
            ("/file.mp3", PARTIAL, b"123".to_vec()),
            (path, JSON, withdrawn.to_string().into_bytes()),
        ],
    );
    enable(&f, "orf").await;
    let shows = list(&f, "/orf/browse?kind=category&id=podcasts-oe1").await;
    assert_eq!(shows["items"][0]["id"], "podcast-9");
    let episodes = f
        .admin(
            "GET",
            "/orf/browse?kind=album&id=podcast-9",
            Value::Null,
            200,
        )
        .await;
    assert_eq!(episodes["items"].as_array().unwrap().len(), 1);
    let track = &episodes["items"][0]["track"];
    assert_eq!(track["provider"]["live"], false);
    assert_eq!(track["provider"]["albumId"], "podcast-9");
    assert_eq!(track["durationMs"], 12000);
    assert!(track["artworkId"].is_number());
    let search = f
        .admin("GET", "/orf/search?q=morning", Value::Null, 200)
        .await;
    assert_eq!(search["items"][1]["track"], *track);
    let url = track["streamUrl"].as_str().unwrap();
    let res = f
        .call(&f.admin, "GET", url, Value::Null, Some("bytes=1-3"))
        .await;
    assert_eq!(res.status(), 206);
    assert_eq!(to_bytes(res.into_body(), 10).await.unwrap(), "123");
    f.admin("GET", url, Value::Null, 409).await;
    media.join().unwrap();
}
