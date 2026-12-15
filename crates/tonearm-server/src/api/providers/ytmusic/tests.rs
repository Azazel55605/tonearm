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
