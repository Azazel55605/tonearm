//! Use the installed Python interpreter and real worker protocol. The
//! fixture replaces only the network libraries and needs no Google account.
use super::*;

const SESSION: &str = "__Secure-3PAPISID=private-session; LOGIN_INFO=test";
const TRACK: &str = "/ytmusic/stream/NPdgPZ0u3zQ";

const WORKER: &str = concat!(
    "__name__ = 'fixture'\n",
    include_str!("worker.py"),
    r##"
class Library:
    def get_account_info(self):
        return {"accountName": "Listener"}

    def search(self, q, limit):
        assert q == "r&b"
        return [{"resultType": "song", "videoId":"NPdgPZ0u3zQ", "title":"Test song",
                 "artists":[{"name":"Sample"}], "duration_seconds":125,
                 "thumbnails":[{"url":"http://127.0.0.1/secret"}]},
                {"resultType":"playlist","browseId":"VL123","title":"Test list"},
                {"resultType":"song","videoId":"../../foo","title":"Invalid"}]

    def get_album(self, key):
        assert key == "MPRE1"
        return {"title":"Our album", "year":"2025", "thumbnails":[{"url":"https://lh3.googleusercontent.com/cover.jpg"}],
                "artists":[{"name":"Sample", "id":"UC11"}],
                "tracks":[{"videoId":v,"title":"Test song","trackNumber":i+1, "isExplicit":False}
                          for i,v in enumerate(["NPdgPZ0u3zQ","AAAAAAAAAAA","BBBBBBBBBBB"])]}

    def get_watch_playlist(self, videoId, limit):
        return {"lyrics":None if videoId == "BBBBBBBBBBB" else videoId,
                "tracks":[{"videoId":"NPdgPZ0u3zQ","title":"Test song","length":"2:05","album":{"id":"MPRE1"}}]}

    def get_lyrics(self, key, timestamps=False):
        if key == "AAAAAAAAAAA":
            if timestamps:
                raise KeyError("timed unavailable")
            return {"lyrics":"First\nSecond", "hasTimestamps":False}
        from types import SimpleNamespace
        assert timestamps
        return {"lyrics":[SimpleNamespace(start_time=2500, text="Second"),SimpleNamespace(start_time=100, text="First")],
                "source":"Test credits", "hasTimestamps":True}

    def get_playlist(self, key, limit):
        assert key == "VL123"
        return {"tracks": [{"videoId":"NPdgPZ0u3zQ","title":str(n),"isAvailable":False} for n in range(52)]}

def music(cookie):
    assert "private-session" not in repr(sys.argv)
    assert session_jar(cookie).getvalue().startswith("# Netscape")
    if "expired" in cookie:
        raise Failure("session")
    assert "private-session" in cookie
    return Library()

def audio(req, send, out):
    if req["id"] == "XXXXXXXXXXX":
        raise Failure("denied")
    if req["id"] == "YYYYYYYYYYY":
        raise Exception("https://cdn.test/?private-session")
    assert req["id"] == "NPdgPZ0u3zQ"
    if req["range"]:
        assert req["range"] == "bytes=3-5"
        send({"length":3, "range":"bytes 3-5/8", "bitrate":128, "rate":44100})
        out.write(b"456")
    else:
        send({"length":8, "bitrate":256 if req["quality"] == "high" else 128, "rate":44100})
        out.write(b"12345678")

sys.exit(run(json.load(sys.stdin), sys.stdout.buffer))
 "##
);

async fn fixture() -> Fixture {
    let mut f = Fixture::new().await;
    let mut providers = Providers::new().unwrap();
    providers.ytmusic = Some(ytmusic::Client::new("python3".into(), WORKER));
    providers.tidal = Some(tidal::Client::fixture("http://127.0.0.1"));
    f.state.providers = Arc::new(providers);
    f.app = router(f.state.clone());
    f
}

#[tokio::test]
async fn sessions_are_private_and_rejected_relinks_keep_the_old_account() {
    let f = fixture().await;
    let link = json!({"cookie":SESSION});
    let on = json!({"enabled":true});
    f.admin("POST", "/ytmusic/login", link.clone(), 409).await;
    f.json(&f.other, "PUT", "/ytmusic", on.clone(), 403).await;
    f.admin("PUT", "/ytmusic", on, 204).await;
    assert_eq!(
        f.admin("GET", "", Value::Null, 200).await[2]["access"],
        "login"
    );
    f.json(&f.reader, "POST", "/ytmusic/login", link.clone(), 403)
        .await;
    f.json(
        &f.other,
        "POST",
        "/ytmusic/login",
        json!({"importAndRemove":true}),
        403,
    )
    .await;
    f.admin("POST", "/ytmusic/login", json!({"cookie":"invalid"}), 422)
        .await;
    f.admin(
        "POST",
        "/ytmusic/login",
        json!({"cookie":format!("{SESSION}\r\nCookie: foo")}),
        422,
    )
    .await;
    f.admin("POST", "/ytmusic/login", link, 204).await;
    let old: Vec<u8> = sqlx::query_scalar(
        "SELECT credentials FROM provider_accounts WHERE provider='ytmusic' AND user_id=1",
    )
    .fetch_one(&f.state.db)
    .await
    .unwrap();
    assert!(!String::from_utf8_lossy(&old).contains("private-session"));
    f.admin(
        "POST",
        "/ytmusic/login",
        json!({"cookie":"__Secure-3PAPISID=expired"}),
        409,
    )
    .await;
    let sources = f.admin("GET", "", Value::Null, 200).await;
    assert_eq!(sources[2]["username"], "Listener");
    assert_eq!(sources[2]["access"], "playback");
    assert_eq!(sources[2]["quality"], "high");
    assert_eq!(
        f.json(&f.other, "GET", "", Value::Null, 200).await[2]["linked"],
        false
    );
    f.json(&f.reader, "GET", TRACK, Value::Null, 403).await;
    f.json(&f.other, "GET", TRACK, Value::Null, 409).await;
    sqlx::query(
        "INSERT INTO provider_accounts(user_id,provider,credentials) VALUES(2,'ytmusic',?)",
    )
    .bind(old)
    .execute(&f.state.db)
    .await
    .unwrap();
    f.json(&f.other, "GET", TRACK, Value::Null, 409).await;
    let res = f.call(&f.admin, "GET", TRACK, Value::Null, None).await;
    assert_eq!(res.headers()["x-tonearm-quality"], "HIGH");
    assert_eq!(
        to_bytes(res.into_body(), 32).await.unwrap().as_ref(),
        b"12345678"
    );
    f.admin("PUT", "/ytmusic", json!({"enabled":false}), 204)
        .await;
    f.admin("GET", TRACK, Value::Null, 409).await;
    f.admin("DELETE", "/ytmusic/account", Value::Null, 204)
        .await;
    assert_eq!(
        f.admin("GET", "", Value::Null, 200).await[2]["linked"],
        false
    );
}

#[tokio::test]
async fn file_link_catalogue_paging_quality_and_partial_audio() {
    let f = fixture().await;
    f.admin("PUT", "/ytmusic", json!({"enabled":true}), 204)
        .await;
    let path = f.state.settings.paths.config_dir.join("ytmusic-1.txt");
    let file = json!({"importAndRemove":true});
    f.admin("POST", "/ytmusic/login", file.clone(), 422).await;
    std::fs::write(&path, "__Secure-3PAPISID=expired").unwrap();
    f.admin("POST", "/ytmusic/login", file.clone(), 409).await;
    assert!(path.exists());
    std::fs::write(&path, format!("Cookie: {SESSION}\n")).unwrap();
    f.admin("POST", "/ytmusic/login", file, 204).await;
    assert!(!path.exists());
    f.admin("PUT", "/ytmusic/account", json!({"quality":"max"}), 422)
        .await;
    f.admin("PUT", "/tidal/account", json!({"quality":"normal"}), 409)
        .await;
    f.admin("PUT", "/ytmusic/account", json!({"quality":"normal"}), 204)
        .await;
    assert_eq!(
        f.admin("GET", "", Value::Null, 200).await[2]["username"],
        "Listener"
    );

    let page = f
        .admin("GET", "/ytmusic/search?q=r%26b", Value::Null, 200)
        .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    let song = &page["items"][0];
    assert_eq!(song["durationMs"], 125_000);
    assert_eq!(song["subtitle"], "Sample");
    assert!(song["artwork"].is_null());
    assert_eq!(song["stream"], format!("/api/v1/providers{TRACK}"));
    let list = "/ytmusic/browse?kind=playlist&id=VL123";
    let tracks = f.admin("GET", list, Value::Null, 200).await;
    assert_eq!(tracks["next"], "50");
    assert!(tracks["items"][0]["stream"].is_null());
    assert_eq!(
        f.admin("GET", &format!("{list}&cursor=50"), Value::Null, 200)
            .await["items"][0]["title"],
        "50"
    );
    for path in [
        "/ytmusic/browse?kind=playlist",
        "/ytmusic/browse?kind=tracks&cursor=1",
        "/ytmusic/browse?kind=unknown",
        "/ytmusic/stream/invalid",
    ] {
        f.admin("GET", path, Value::Null, 400).await;
    }
    let full = f.call(&f.admin, "GET", TRACK, Value::Null, None).await;
    assert_eq!(full.headers()["x-tonearm-bitrate"], "128");
    assert_eq!(full.headers()[header::CONTENT_TYPE], "audio/mp4");
    assert_eq!(full.headers()[header::CACHE_CONTROL], "private, no-store");
    let partial = f
        .call(&f.admin, "GET", TRACK, Value::Null, Some("bytes=3-5"))
        .await;
    assert_eq!(partial.status(), 206);
    assert_eq!(partial.headers()[header::CONTENT_RANGE], "bytes 3-5/8");
    assert_eq!(partial.headers()["x-tonearm-sample-rate"], "44100");
    assert_eq!(
        to_bytes(partial.into_body(), 8).await.unwrap().as_ref(),
        b"456"
    );
    let invalid = f
        .call(&f.admin, "GET", TRACK, Value::Null, Some("bytes=0-1,4-5"))
        .await;
    assert_eq!(invalid.status(), 416);
    let denied = f
        .admin("GET", "/ytmusic/stream/XXXXXXXXXXX", Value::Null, 502)
        .await;
    assert!(
        denied["error"]["message"]
            .as_str()
            .unwrap()
            .contains("denied")
    );
    f.admin("GET", "/ytmusic/stream/YYYYYYYYYYY", Value::Null, 502)
        .await;
}

async fn linked() -> (Fixture, i64) {
    let f = fixture().await;
    f.admin("PUT", "/ytmusic", json!({"enabled":true}), 204)
        .await;
    f.admin("POST", "/ytmusic/login", json!({"cookie":SESSION}), 204)
        .await;
    let groups = f.admin("GET", "/search?q=r%26b", Value::Null, 200).await;
    assert_eq!(groups.as_array().unwrap().len(), 1);
    assert_eq!(groups[0]["provider"], "ytmusic");
    assert!(groups[0]["items"][1]["track"].is_null());
    let id = groups[0]["items"][0]["track"]["id"].as_i64().unwrap();
    assert!(tonearm_core::is_provider_id(id) && id < (1 << 53));
    (f, id)
}

#[tokio::test]
async fn album_tracks_keep_metadata_and_load_timed_plain_or_missing_lyrics() {
    let (f, id) = linked().await;
    let album = f
        .admin(
            "GET",
            "/ytmusic/browse?kind=album&id=MPRE1",
            Value::Null,
            200,
        )
        .await;
    let songs = &album["items"];
    let t = &songs[0]["track"];
    assert_eq!(t["id"], id);
    assert_eq!(t["year"], 2025);
    assert_eq!(t["trackNumber"], 1);
    assert_eq!(t["album"]["name"], "Our album");
    assert_eq!(t["artist"]["name"], "Sample");
    assert_eq!(t["provider"]["albumId"], "MPRE1");
    assert_eq!(t["provider"]["artistId"], "UC11");
    assert_eq!(t["provider"]["explicit"], false);
    assert_eq!(t["durationMs"], 125_000);
    assert_eq!(t["album"]["id"], songs[1]["track"]["album"]["id"]);
    assert_eq!(t["artworkId"], songs[1]["artworkId"]);
    assert!(t["artworkId"].is_number());
    let page = f
        .admin("GET", "/ytmusic/search?q=r%26b", Value::Null, 200)
        .await;
    assert_eq!(page["items"][0]["track"], *t);
    let details = f
        .admin(
            "GET",
            "/ytmusic/browse?kind=track&id=NPdgPZ0u3zQ",
            Value::Null,
            200,
        )
        .await;
    let rich = &details["items"][0]["track"];
    assert_eq!(rich["id"], id);
    assert_eq!(rich["provider"]["lyricsAvailable"], true);
    assert_eq!(rich["artworkId"], t["artworkId"]);
    assert_eq!(rich["trackNumber"], 1);
    let path = |id: i64| format!("/api/v1/tracks/{id}/lyrics");
    let timed = f.admin("GET", &path(id), Value::Null, 200).await;
    assert_eq!(timed["synced"], true);
    assert_eq!(timed["source"], "YouTube Music · Test credits");
    assert_eq!(timed["lines"][0], json!({"timeMs":100,"text":"First"}));
    let plain = f
        .admin(
            "GET",
            &path(songs[1]["track"]["id"].as_i64().unwrap()),
            Value::Null,
            200,
        )
        .await;
    assert_eq!(plain["synced"], false);
    assert_eq!(plain["lines"][1], json!({"timeMs":null,"text":"Second"}));
    f.admin(
        "GET",
        &path(songs[2]["track"]["id"].as_i64().unwrap()),
        Value::Null,
        404,
    )
    .await;
    f.json(&f.other, "GET", &path(id), Value::Null, 404).await;
    f.json(
        &f.other,
        "GET",
        &format!("/api/v1/artwork/{}", t["artworkId"]),
        Value::Null,
        404,
    )
    .await;
}

#[tokio::test]
async fn native_queue_history_hearts_and_audio_are_private() {
    let (f, id) = linked().await;
    let track = format!("/api/v1/tracks/{id}");
    let queue = format!("/api/v1/cast/queue/tracks?ids={id}");
    let t = f.admin("GET", &track, Value::Null, 200).await;
    assert_eq!(t["provider"]["id"], "NPdgPZ0u3zQ");
    assert_eq!(f.admin("GET", &queue, Value::Null, 200).await[0], t);
    assert_eq!(
        f.json(&f.other, "GET", &queue, Value::Null, 200).await,
        json!([])
    );
    let stream = t["streamUrl"].as_str().unwrap();
    let partial = f
        .call(&f.admin, "GET", stream, Value::Null, Some("bytes=3-5"))
        .await;
    assert_eq!(partial.status(), 206);
    assert_eq!(to_bytes(partial.into_body(), 32).await.unwrap(), "456");
    f.json(&f.other, "GET", stream, Value::Null, 404).await;
    f.json(&f.reader, "GET", stream, Value::Null, 403).await;
    f.json(&f.other, "GET", &track, Value::Null, 404).await;
    let heart = format!("/api/v1/favourites/track/{id}");
    f.json(&f.other, "PUT", &heart, Value::Null, 404).await;
    f.admin("PUT", &heart, Value::Null, 204).await;
    let hearts = f
        .admin("GET", "/api/v1/favourites?kind=track", Value::Null, 200)
        .await;
    assert_eq!(hearts["items"][0]["item"], t);
    f.admin("POST","/api/v1/plays",json!({"plays":[{"id":"song1","trackId":id,"startedAt":1,"playedMs":100_000,"counted":true}]}),200).await;
    assert_eq!(
        f.admin("GET", "/api/v1/plays", Value::Null, 200).await["plays"][0]["track"],
        t
    );
    f.admin(
        "POST",
        "/api/v1/playback",
        json!({"trackId":id,"positionMs":1000,"state":"playing"}),
        200,
    )
    .await;
    f.admin("PUT", "/ytmusic", json!({"enabled":false}), 204)
        .await;
    f.admin("GET", stream, Value::Null, 409).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn direct_and_hosted_receivers_use_private_tracks_and_revocable_ranges() {
    let (f, id) = linked().await;
    let direct = format!("/api/v1/cast/tracks/{id}");
    let desc = f
        .admin(
            "GET",
            &format!("{direct}?chromecast=true"),
            Value::Null,
            200,
        )
        .await;
    assert_eq!(desc["mime"], "audio/mp4");
    assert_eq!(desc["audio"]["converted"], false);
    let path = format!("{direct}/audio?chromecast=true");
    f.json(&f.other, "GET", &path, Value::Null, 404).await;
    let audio = f
        .call(&f.admin, "GET", &path, Value::Null, Some("bytes=1-2"))
        .await;
    assert_eq!(audio.status(), 206);
    assert_eq!(to_bytes(audio.into_body(), 32).await.unwrap(), "23");
    let receiver = tonearm_cast::testing::Renderer::start().await;
    let saved = f
        .admin(
            "POST",
            "/api/v1/cast/devices",
            json!({"name":"Kitchen","address":receiver.device.address,"protocol":"upnp"}),
            200,
        )
        .await;
    let session = format!("/api/v1/cast/devices/{}/session", saved["id"]);
    let load = json!({"command":{"type":"load","ids":[id],"index":0}});
    f.json(&f.other, "POST", &session, load.clone(), 404).await;
    f.json(
        &f.other,
        "POST",
        &session,
        json!({"command":{"type":"insert","ids":[id],"next":true}}),
        404,
    )
    .await;
    let playing = f.admin("POST", &session, load, 200).await;
    assert_eq!(playing["state"], "playing");
    let url = url::Url::parse(&receiver.url()).unwrap();
    assert!(!url.as_str().contains("NPdgPZ0u3zQ"));
    let fetch = || {
        f.app.clone().oneshot(
            Request::builder()
                .uri(url.path())
                .header("Range", "bytes=1-2")
                .body(Body::empty())
                .unwrap(),
        )
    };
    assert_eq!(fetch().await.unwrap().status(), 206);
    f.admin("PUT", "/ytmusic", json!({"enabled":false}), 204)
        .await;
    assert_eq!(fetch().await.unwrap().status(), 404);
    f.admin("PUT", "/ytmusic", json!({"enabled":true}), 204)
        .await;
    f.json(
        &f.other,
        "POST",
        &session,
        json!({"command":{"type":"stop"}}),
        200,
    )
    .await;
    assert_eq!(fetch().await.unwrap().status(), 404);
    f.admin("DELETE", "/ytmusic/account", Value::Null, 204)
        .await;
    f.admin("GET", &path, Value::Null, 409).await;
}
