//! Exercise the real router, migrations, permissions, OAuth client and audio relay
//! without requiring a subscription or network access.
use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, Uri, header};
use axum::response::IntoResponse;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::*;
use crate::{auth, config, router};

#[path = "expanded_tests.rs"]
mod expanded;
#[path = "integrations/tests.rs"]
mod integrations_api;
#[path = "replay/tests.rs"]
mod recordings;
#[path = "ytmusic/tests.rs"]
mod youtube;

pub(super) struct Fixture {
    _dir: tempfile::TempDir,
    pub(super) state: AppState,
    app: Router,
    admin: String,
    other: String,
    reader: String,
}

impl Fixture {
    pub(super) async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let settings = config::load(&|k| {
            (k == "TONEARM_CONFIG_DIR").then(|| dir.path().to_str().unwrap().into())
        })
        .unwrap();
        let mut state = AppState::start(settings).await.unwrap();
        sqlx::query("INSERT INTO users (username,password_hash,role,created_at,updated_at) VALUES ('owner','','admin',1,1),('guest','','user',1,1)")
            .execute(&state.db).await.unwrap();
        let admin = auth::create_api_token(&state, 1, "owner", auth::Role::Admin.scopes(), None)
            .await
            .unwrap()
            .1;
        let other = auth::create_api_token(&state, 2, "guest", auth::Role::User.scopes(), None)
            .await
            .unwrap()
            .1;
        let reader = auth::create_api_token(&state, 2, "reader", &[Scope::Read], None)
            .await
            .unwrap()
            .1;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            axum::serve(listener, Router::new().fallback(service))
                .await
                .unwrap();
        });
        let providers = Arc::get_mut(&mut state.providers).unwrap();
        providers.brainz = format!("{origin}/1");
        providers.discogs.clone_from(&origin);
        providers.tunein.clone_from(&origin);
        providers.orf.clone_from(&origin);
        providers.ard.clone_from(&origin);
        providers.tidal = Some(tidal::Client::fixture(&origin));
        Self {
            app: router(state.clone()),
            state,
            admin,
            other,
            reader,
            _dir: dir,
        }
    }

    async fn call(
        &self,
        user: &str,
        method: &str,
        path: &str,
        data: Value,
        range: Option<&str>,
    ) -> Response {
        let mut req = Request::builder()
            .method(method)
            .uri(if path.starts_with("/api/v1/") {
                path.to_owned()
            } else {
                format!("/api/v1/providers{path}")
            })
            .header(header::AUTHORIZATION, format!("Bearer {user}"))
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(value) = range {
            req = req.header(header::RANGE, value);
        }
        let body = if data.is_null() {
            Body::empty()
        } else {
            Body::from(data.to_string())
        };
        self.app
            .clone()
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap()
    }
    async fn json(&self, user: &str, method: &str, path: &str, data: Value, status: u16) -> Value {
        let res = self.call(user, method, path, data, None).await;
        let code = res.status();
        let bytes = to_bytes(res.into_body(), 65536).await.unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        for secret in [
            "client-secret",
            "private-code",
            "oauth-access",
            "oauth-refresh",
            "cdn.test",
            "private-session",
        ] {
            assert!(!text.contains(secret), "leaked server-only data");
        }
        assert_eq!(code.as_u16(), status, "{method} {path}: {text}");
        if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        }
    }

    pub(super) async fn admin(&self, method: &str, path: &str, data: Value, status: u16) -> Value {
        self.json(&self.admin, method, path, data, status).await
    }
    async fn link(&self) {
        self.admin("PUT", "/tidal", json!({"enabled":true}), 204)
            .await;
        let code = self.admin("POST", "/tidal/login", Value::Null, 200).await;
        assert_eq!(code["userCode"], "TEST");
        self.json(&self.other, "POST", "/tidal/login/poll", Value::Null, 409)
            .await;
        tokio::time::sleep(Duration::from_millis(1050)).await;
        assert_eq!(
            self.admin("POST", "/tidal/login/poll", Value::Null, 200)
                .await["linked"],
            true
        );
    }
}

fn catalog() -> Value {
    json!({
        "data":[{"type":"searchResults","id":"query","relationships":{"tracks":{"data":[{"type":"tracks","id":"42"}]}}}],
        "included":[
            {"type":"artists","id":"99","attributes":{"name":"Test artist"}},
            {"type":"tracks","id":"42","attributes":{"title":"First","duration":"PT1M2.125S","availability":["STREAM"]},"relationships":{"artists":{"data":[{"type":"artists","id":"99"}]}}}
        ]
    })
}

fn playback(id: &str) -> Value {
    let (mime, encoded) = if id == "44" {
        let xml = r#"<MPD><Period><AdaptationSet><Representation codecs="flac">
          <SegmentTemplate initialization="https://cdn.test/init"
              media="https://cdn.test/segment-$Number$" startNumber="3">
            <SegmentTimeline><S d="100" r="1"/></SegmentTimeline>
          </SegmentTemplate>
        </Representation></AdaptationSet></Period></MPD>"#;
        ("application/dash+xml", STANDARD.encode(xml))
    } else {
        (
            "application/vnd.tidal.bts",
            STANDARD.encode(
                json!({
                    "mimeType":"audio/flac","urls":["https://cdn.test/file?sig=private-code"],
                    "encryptionType":if id=="43"{"DRM"}else{"NONE"}
                })
                .to_string(),
            ),
        )
    };
    json!({"audioQuality":"HI_RES_LOSSLESS","manifestMimeType":mime,"manifest":encoded,"sampleRate":96000,"bitDepth":24})
}

async fn service(uri: Uri, headers: HeaderMap, body: String) -> Response {
    let query = uri.query().unwrap_or_default();
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if let Some(reply) = integrations_api::reply(uri.path(), query, bearer, &body) {
        return Json(reply).into_response();
    }
    let reply = match uri.path() {
        "/radiothek/api/2.0/search/" => json!({"payload":[]}),
        "/search" => json!({"data":{"search":{"items":{"nodes":[]},"programSets":{"nodes":[]}}}}),
        "/Search.ashx" if query.contains("query=indie%26rock") => {
            json!({"head":{"status":"200"},"body":[{"children":[
            {"type":"audio","text":"Station","guide_id":"s42","current_track":"Artist","image":"http://cdn.tunein.com/station.png","bitrate":"128","genre":"Jazz","URL":"http://127.0.0.1/private"},
            {"type":"audio","text":"Duplicate","guide_id":"s42"},{"type":"audio","text":"Program","guide_id":"p42"}]}]})
        }
        "/Browse.ashx" if query.contains("username=public") => {
            json!({"head":{"status":"200"},"body":[{"type":"audio","text":"Preset","guide_id":"s42"}]})
        }
        "/Tune.ashx" => json!({"head":{"status":200},"body":[
            {"media_type":"aac","url":"https://127.0.0.1/private","bitrate":320},
            {"media_type":"mp3","url":"https://cdn.test/radio","bitrate":128}]}),
        "/device_authorization"
            if body.contains("client_id=client")
                && body.contains("scope=r_usr")
                && !body.contains("w_usr") =>
        {
            json!({"userCode":"TEST","deviceCode":"private-code","expiresIn":300,"interval":1,
                "verificationUriComplete":"link.tidal.com/TEST"})
        }
        "/token"
            if bearer.starts_with("Basic ") && body.contains("grant_type=client_credentials") =>
        {
            json!({"access_token":"catalog","expires_in":3600})
        }
        "/token" if bearer.starts_with("Basic ") && body.contains("device_code=private-code") => {
            json!({"access_token":"oauth-access","refresh_token":"oauth-refresh","expires_in":3600})
        }
        "/token" if body.contains("device_code=wait") => {
            return (StatusCode::BAD_REQUEST, Json(json!({"error":"slow_down"}))).into_response();
        }
        "/token"
            if bearer.starts_with("Basic ") && body.contains("refresh_token=oauth-refresh") =>
        {
            json!({"access_token":"new-access","refresh_token":"rotated","expires_in":3600})
        }
        "/sessions" if bearer == "Bearer oauth-access" => {
            json!({"countryCode":"DE","sessionId":"session"})
        }
        "/searchResults"
            if query.contains("countryCode=DE")
                && query.contains("filter%5Bquery%5D=test")
                && matches!(
                    bearer,
                    "Bearer catalog" | "Bearer oauth-access" | "Bearer new-access"
                ) =>
        {
            catalog()
        }
        "/userCollectionTracks/me/relationships/items" if bearer == "Bearer oauth-access" => {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"expired"}))).into_response();
        }
        "/userCollectionTracks/me/relationships/items" if bearer == "Bearer new-access" => {
            let mut list = catalog();
            list["data"] = json!([{"id":"42","type":"tracks"}]);
            list["links"] = json!({"next":"https://untrusted.invalid/?page%5Bcursor%5D=abc%2B1"});
            list
        }
        path if path.ends_with("/playbackinfopostpaywall")
            && query.contains("assetpresentation=FULL")
            && query.contains("sessionId=session")
            && query.contains("audioquality=HI_RES_LOSSLESS")
            && matches!(bearer, "Bearer oauth-access" | "Bearer new-access") =>
        {
            playback(path.split('/').nth(2).unwrap())
        }
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error":"unexpected request"})),
            )
                .into_response();
        }
    };
    Json(reply).into_response()
}

// A real local TLS endpoint. Only this test client trusts the generated root.
fn cdn(
    f: &mut Fixture,
    responses: Vec<(&'static str, &'static str, Vec<u8>)>,
) -> std::thread::JoinHandle<()> {
    let cert = rcgen::generate_simple_self_signed(vec!["cdn.test".into()]).unwrap();
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.cert.der().clone()],
            rustls::pki_types::PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()).into(),
        )
        .unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    // Clone the clients for this test without modifying another router.
    let mut providers = Providers::new().unwrap();
    providers.tidal = Some(tidal::Client::fixture(&f.state.providers.tunein));
    providers.tunein.clone_from(&f.state.providers.tunein);
    providers.archive = "https://cdn.test".into();
    providers.orf = "https://cdn.test".into();
    providers.ard = "https://cdn.test".into();
    providers
        .http
        .use_test_cdn(listener.local_addr().unwrap(), cert.cert.der());
    f.state.providers = Arc::new(providers);
    f.app = router(f.state.clone());
    std::thread::spawn(move || {
        let config = Arc::new(config);
        for (path, headers, bytes) in responses {
            let socket = listener.accept().unwrap().0;
            socket
                .set_read_timeout(Some(Duration::from_secs(8)))
                .unwrap();
            let conn = rustls::ServerConnection::new(config.clone()).unwrap();
            let mut io = rustls::StreamOwned::new(conn, socket);
            let request = BufReader::new(&mut io)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase();
            assert!(request.starts_with(&format!("get {path} ")));
            assert!(!request.contains("authorization") && !request.contains("cookie"));
            if path.starts_with("/file") {
                assert!(request.contains("range: bytes=1-3"));
            }
            write!(
                io,
                "HTTP/1.1 {headers}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                bytes.len()
            )
            .unwrap();
            io.write_all(&bytes).unwrap();
            io.flush().unwrap();
        }
    })
}

#[tokio::test]
async fn radio_is_opt_in_presets_are_personal_and_streams_are_live() {
    let mut f = Fixture::new().await;
    let media = cdn(
        &mut f,
        vec![(
            "/radio",
            "200 OK\r\nContent-Type: audio/mpeg\r\nSet-Cookie: private-code",
            vec![1, 2, 3],
        )],
    );
    let query = "/tunein/search?q=indie%26rock";
    f.admin("GET", query, Value::Null, 409).await;
    let on = json!({"enabled":true});
    f.json(&f.other, "PUT", "/tunein", on.clone(), 403).await;
    f.admin("PUT", "/tunein", on, 204).await;
    f.json(
        &f.reader,
        "PUT",
        "/tunein/account",
        json!({"username":"public"}),
        403,
    )
    .await;
    f.admin(
        "PUT",
        "/tunein/account",
        json!({"username":"email@example.org"}),
        422,
    )
    .await;
    f.admin(
        "PUT",
        "/tunein/account",
        json!({"username":" public "}),
        204,
    )
    .await;
    let rows = f.admin("GET", query, Value::Null, 200).await;
    assert_eq!(rows["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        rows["items"][0]["stream"],
        "/api/v1/providers/tunein/stream/s42"
    );
    assert_eq!(rows["items"][0]["live"], true);
    assert_eq!(
        f.admin("GET", "/tunein/browse?kind=presets", Value::Null, 200)
            .await["items"][0]["title"],
        "Preset"
    );
    f.json(
        &f.other,
        "GET",
        "/tunein/browse?kind=presets",
        Value::Null,
        409,
    )
    .await;
    f.admin("GET", "/tunein/stream/42", Value::Null, 400).await;
    f.json(&f.reader, "GET", "/tunein/stream/s42", Value::Null, 403)
        .await;
    let audio = f
        .call(
            &f.admin,
            "GET",
            "/tunein/stream/s42",
            Value::Null,
            Some("bytes=1-3"),
        )
        .await;
    assert_eq!(audio.status(), 200);
    assert_eq!(audio.headers()[header::ACCEPT_RANGES], "none");
    assert!(!audio.headers().contains_key(header::SET_COOKIE));
    assert_eq!(
        to_bytes(audio.into_body(), 128).await.unwrap().as_ref(),
        [1, 2, 3]
    );
    media.join().unwrap();
    f.admin("PUT", "/tunein", json!({"enabled":false}), 204)
        .await;
    f.admin("GET", "/tunein/stream/s42", Value::Null, 409).await;
    f.admin("DELETE", "/tunein/account", Value::Null, 204).await;
}

#[tokio::test]
async fn tidal_approval_finishes_without_a_browser_and_is_private_and_resumable() {
    let f = Fixture::new().await;
    f.admin("PUT", "/tidal", json!({"enabled":true}), 204).await;
    let path = "/tidal/login";
    let login = f.admin("POST", path, Value::Null, 200).await;
    assert_eq!(
        login["verificationUriComplete"],
        "https://link.tidal.com/TEST"
    );
    assert_eq!(f.admin("POST", path, Value::Null, 200).await, login);
    assert_eq!(
        f.admin("GET", path, Value::Null, 200).await["pending"],
        login
    );
    f.json(&f.reader, "GET", path, Value::Null, 403).await;
    assert_eq!(
        f.json(&f.other, "GET", path, Value::Null, 200).await,
        json!({"linked":false,"pending":null})
    );
    let cancel = format!("{path}/{}", login["loginId"].as_str().unwrap());
    f.json(&f.other, "DELETE", &cancel, Value::Null, 204).await;
    // Neither GET nor the test client exchanges the token.
    tokio::time::timeout(Duration::from_secs(5), async {
        while !f.admin("GET", path, Value::Null, 200).await["linked"]
            .as_bool()
            .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    f.admin("DELETE", &cancel, Value::Null, 204).await;
    assert_eq!(
        f.admin("GET", path, Value::Null, 200).await,
        json!({"linked":true,"pending":null})
    );
}

#[tokio::test]
async fn cancelling_or_disabling_tidal_prevents_late_linking_and_preserves_preferences() {
    let f = Fixture::new().await;
    f.admin("PUT", "/tidal", json!({"enabled":true}), 204).await;
    f.admin("PUT", "/tidal/account", json!({"quality":"max"}), 204)
        .await;
    let path = "/tidal/login";
    let login = f.admin("POST", path, Value::Null, 200).await;
    let cancel = format!("{path}/{}", login["loginId"].as_str().unwrap());
    f.admin("DELETE", &cancel, Value::Null, 204).await;
    let next = f.admin("POST", path, Value::Null, 200).await;
    assert_ne!(next["loginId"], login["loginId"]);
    f.admin("DELETE", &cancel, Value::Null, 204).await;
    assert_eq!(
        f.admin("GET", path, Value::Null, 200).await["pending"],
        next
    );
    f.admin("PUT", "/tidal", json!({"enabled":false}), 204)
        .await;
    f.admin("PUT", "/tidal", json!({"enabled":true}), 204).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        f.admin("GET", path, Value::Null, 200).await,
        json!({"linked":false,"pending":null})
    );
    assert_eq!(
        f.admin("GET", "", Value::Null, 200).await[1]["quality"],
        "max"
    );
}

#[tokio::test]
async fn tidal_uses_device_login_rotates_tokens_and_preserves_a_file_range() {
    let mut f = Fixture::new().await;
    let media = cdn(
        &mut f,
        vec![(
            "/file?sig=private-code",
            "206 Partial Content\r\nContent-Range: bytes 1-3/10",
            vec![1, 2, 3],
        )],
    );
    f.link().await;
    let search = "/tidal/search?q=test";
    let personal = f.admin("GET", search, Value::Null, 200).await;
    assert_eq!(personal["items"][0]["subtitle"], "Test artist");
    assert_eq!(personal["items"][0]["durationMs"], 62125);
    assert_eq!(
        personal["items"][0]["stream"],
        "/api/v1/providers/tidal/stream/42"
    );
    let public = f.json(&f.other, "GET", search, Value::Null, 200).await;
    assert!(public["items"][0]["stream"].is_null());
    let tracks = "/tidal/browse?kind=tracks";
    f.json(&f.other, "GET", tracks, Value::Null, 409).await;
    f.json(&f.other, "GET", "/tidal/stream/42", Value::Null, 409)
        .await;
    let (one, two) = tokio::join!(
        f.admin("GET", tracks, Value::Null, 200),
        f.admin("GET", tracks, Value::Null, 200)
    );
    assert_eq!(one["next"], "abc+1");
    assert_eq!(one, two);
    let sealed: Vec<u8> = sqlx::query_scalar(
        "SELECT credentials FROM provider_accounts WHERE user_id=1 AND challenge IS NULL",
    )
    .fetch_one(&f.state.db)
    .await
    .unwrap();
    let raw = String::from_utf8_lossy(&sealed);
    assert!(!raw.contains("rotated") && !raw.contains("new-access"));
    f.admin("PUT", "/tidal/account", json!({"quality":"max"}), 204)
        .await;
    f.admin("GET", "/tidal/stream/43", Value::Null, 502).await;
    let response = f
        .call(
            &f.admin,
            "GET",
            "/tidal/stream/42",
            Value::Null,
            Some("bytes=1-3"),
        )
        .await;
    assert_eq!(response.status(), 206);
    assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 1-3/10");
    assert_eq!(response.headers()["x-tonearm-sample-rate"], "96000");
    assert_eq!(
        to_bytes(response.into_body(), 64).await.unwrap().as_ref(),
        [1, 2, 3]
    );
    media.join().unwrap();
    f.admin("DELETE", "/tidal/account", Value::Null, 204).await;
    f.admin("GET", "/tidal/stream/42", Value::Null, 409).await;
}

#[tokio::test]
async fn dash_is_remuxed_to_lossless_flac_in_segment_order() {
    let Ok(audio) = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=960:sample_rate=96000:duration=0.1",
            "-c:a",
            "flac",
            "-strict",
            "experimental",
            "-movflags",
            "frag_keyframe+empty_moov+default_base_moof",
            "-f",
            "mp4",
            "pipe:1",
        ])
        .output()
    else {
        return;
    };
    assert!(audio.status.success());
    let bytes = audio.stdout;
    let mut f = Fixture::new().await;
    let media = cdn(
        &mut f,
        vec![
            ("/init", "200 OK", bytes[..100].to_vec()),
            ("/segment-3", "200 OK", bytes[100..600].to_vec()),
            ("/segment-4", "200 OK", bytes[600..].to_vec()),
        ],
    );
    f.link().await;
    f.admin("PUT", "/tidal/account", json!({"quality":"max"}), 204)
        .await;
    let reply = f
        .call(&f.admin, "GET", "/tidal/stream/44", Value::Null, None)
        .await;
    assert_eq!(reply.status(), 200);
    assert_eq!(reply.headers()[header::CONTENT_TYPE], "audio/flac");
    let file = to_bytes(reply.into_body(), 1_000_000).await.unwrap();
    assert!(file.starts_with(b"fLaC"));
    let pcm = |data: &[u8]| {
        let mut cmd = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i", "pipe:0", "-f", "s16le", "pipe:1"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        cmd.stdin.take().unwrap().write_all(data).unwrap();
        let result = cmd.wait_with_output().unwrap();
        assert!(result.status.success());
        result.stdout
    };
    let decoded = pcm(&file);
    assert_eq!(decoded.len(), 19200);
    assert_eq!(decoded, pcm(&bytes));
    media.join().unwrap();
}

#[tokio::test]
async fn provider_registry_requires_read_and_reports_missing_credentials() {
    let mut f = Fixture::new().await;
    let mut providers = Providers::new().unwrap();
    providers.tidal = None;
    providers.ytmusic = None;
    f.state.providers = Arc::new(providers);
    f.app = router(f.state.clone());
    f.json("invalid", "GET", "", Value::Null, 401).await;
    let response = f.call(&f.reader, "GET", "", Value::Null, None).await;
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    let list = f.admin("GET", "", Value::Null, 200).await;
    assert_eq!(list[0]["access"], "off");
    assert_eq!(list[1]["configured"], false);
    assert_eq!(list[2]["provider"], "ytmusic");
    assert_eq!(list[2]["configured"], false);
    f.admin("PUT", "/ytmusic", json!({"enabled":true}), 409)
        .await;
    f.admin("PUT", "/tidal", json!({"enabled":true}), 409).await;
    f.admin("POST", "/tidal/login", Value::Null, 409).await;
    f.admin("DELETE", "/tidal/account", Value::Null, 204).await;
}

#[tokio::test]
async fn radio_queues_live_audio_and_reuses_authenticated_cover_thumbnails() {
    let mut f = Fixture::new().await;
    let cdn = cdn(
        &mut f,
        vec![
            (
                "/cover",
                "200 OK\r\nContent-Type: image/png",
                tonearm_library::testing::png(384, 384, [123, 4, 5]),
            ),
            (
                "/radio",
                "200 OK\r\nContent-Type: audio/mpeg",
                vec![4, 5, 6],
            ),
            (
                "/radio",
                "200 OK\r\nContent-Type: audio/mpeg",
                vec![4, 5, 6],
            ),
        ],
    );
    f.admin("PUT", "/tunein", json!({"enabled":true}), 204)
        .await;
    let rows = f
        .admin("GET", "/search?q=indie%26rock", Value::Null, 200)
        .await;
    let t = &rows[0]["items"][0]["track"];
    let id = t["id"].as_i64().unwrap();
    let art = t["artworkId"].as_i64().unwrap();
    assert_eq!(t["provider"]["live"], true);
    assert_eq!(t["durationMs"], 0);
    assert_eq!(t["genre"], "Jazz");
    assert_eq!(t["format"]["bitrateKbps"], 128);
    sqlx::query("UPDATE provider_artwork SET url='https://cdn.test/cover' WHERE id=?")
        .bind(art)
        .execute(&f.state.db)
        .await
        .unwrap();
    for size in [64, 128] {
        let path = format!("/api/v1/artwork/{art}?size={size}");
        f.json(&f.other, "GET", &path, Value::Null, 404).await;
        let res = f.call(&f.admin, "GET", &path, Value::Null, None).await;
        assert_eq!(res.headers()[header::CONTENT_TYPE], "image/jpeg");
        let jpg = to_bytes(res.into_body(), 65536).await.unwrap();
        assert_eq!(tonearm_library::artwork::inspect(&jpg).unwrap().width, size);
    }
    f.admin(
        "GET",
        &format!("/api/v1/tracks/{id}/lyrics"),
        Value::Null,
        404,
    )
    .await;
    let desc = f
        .admin(
            "GET",
            &format!("/api/v1/cast/tracks/{id}"),
            Value::Null,
            200,
        )
        .await;
    assert_eq!(desc["live"], true);
    let audio = f
        .call(
            &f.admin,
            "GET",
            t["streamUrl"].as_str().unwrap(),
            Value::Null,
            Some("bytes=1-2"),
        )
        .await;
    assert_eq!(audio.headers()["accept-ranges"], "none");
    assert_eq!(
        to_bytes(audio.into_body(), 128).await.unwrap().as_ref(),
        [4, 5, 6]
    );
    cdn.join().unwrap();
}
