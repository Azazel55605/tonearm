//! End-to-end API test against a temporary database and generated music:
//! setup → login → scan → browse → search → Range streaming, then incremental
//! rescans (no change, a changed file, a deleted file) and permissions.

// The end-to-end test reads best as one story from setup to logout.
#![allow(clippy::too_many_lines)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tonearm_library::testing::{self, FixtureTags};
use tonearm_server::config::{Config, Paths, Settings};
use tonearm_server::{AppState, router};
use tower::ServiceExt;

#[path = "casting/hosted.rs"]
mod casting;
#[path = "connect/requests.rs"]
mod connect;
mod jukebox;
#[path = "listening/requests.rs"]
mod listening;
mod management;
#[path = "player/requests.rs"]
mod player;
#[path = "playlists/requests.rs"]
mod playlists;
#[path = "rooms/requests.rs"]
mod rooms;
#[path = "connect/sendspin.rs"]
mod sendspin;

struct Server {
    app: Router,
    dir: tempfile::TempDir,
    music: PathBuf,
}

struct Res {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

impl Res {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| {
            panic!(
                "not JSON ({}): {}",
                self.status,
                String::from_utf8_lossy(&self.body)
            )
        })
    }
}

impl Server {
    async fn new() -> Self {
        Self::at_port(tonearm_server::config::DEFAULT_PORT).await
    }

    async fn at_port(port: u16) -> Self {
        let _ = tracing_subscriber::fmt()
            .with_test_writer()
            .with_max_level(tracing::Level::WARN)
            .try_init();
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir_all(&music).unwrap();
        let config_dir = dir.path().join("config");
        let cache_dir = config_dir.join("cache");
        std::fs::create_dir_all(&cache_dir).unwrap();
        let mut config = Config::default();
        config.mdns.enabled = false;
        config.server.port = port;
        let settings = Settings {
            config,
            paths: Paths {
                database: config_dir.join("tonearm.db"),
                config_dir,
                cache_dir,
            },
            initial_admin: None,
        };
        let mut state = AppState::start(settings).await.unwrap();
        // Check the actual 4K streams, even when a shared runner encodes slower than real time.
        state.cast_segment_timeout = Duration::from_secs(90);
        Self {
            app: router(state),
            dir,
            music,
        }
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
        extra: &[(&str, &str)],
    ) -> Res {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        for (k, v) in extra {
            req = req.header(*k, *v);
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        Res {
            status,
            headers,
            body,
        }
    }

    async fn get(&self, uri: &str, token: &str) -> Res {
        self.call("GET", uri, Some(token), None, &[]).await
    }

    /// Starts a scan and waits for it to finish.
    async fn scan(&self, token: &str) -> Value {
        let res = self
            .call("POST", "/api/v1/scans", Some(token), None, &[])
            .await;
        assert_eq!(
            res.status,
            StatusCode::ACCEPTED,
            "{}",
            String::from_utf8_lossy(&res.body)
        );
        let id = res.json()["id"].as_i64().unwrap();
        for _ in 0..200 {
            let job = self.get(&format!("/api/v1/scans/{id}"), token).await.json();
            if job["status"] != "running" {
                assert_eq!(job["status"], "completed", "{job}");
                return job;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("scan did not finish");
    }
}

fn tags<'a>(title: &'a str, artist: &'a str, album: &'a str, track: u32) -> FixtureTags<'a> {
    FixtureTags {
        title,
        artist,
        album,
        album_artist: Some(artist),
        track: Some((track, 0)),
        year: Some(2024),
        ..FixtureTags::default()
    }
}

/// Builds the sample library:
/// - Lena Osk / Quiet Machinery: two FLAC tracks and a cover.png
/// - Marta Vell / Field Recordings: one WAV with an embedded cover
/// - Kito & Rhee / Slow Signal: one FLAC split by a CUE sheet into 3 tracks
fn build_library(music: &Path) {
    let a = music.join("Lena Osk/Quiet Machinery");
    std::fs::create_dir_all(&a).unwrap();
    testing::write_flac(
        &a.join("01.flac"),
        &tags("Before the Needle Drops", "Lena Osk", "Quiet Machinery", 1),
        96_000,
        24,
        96_000 * 194,
        None,
    );
    testing::write_flac(
        &a.join("02.flac"),
        &tags("Copper Wire", "Lena Osk", "Quiet Machinery", 2),
        96_000,
        24,
        96_000 * 287,
        None,
    );
    std::fs::write(a.join("cover.png"), testing::png(400, 400, [50, 78, 112])).unwrap();

    let b = music.join("Marta Vell/Field Recordings");
    std::fs::create_dir_all(&b).unwrap();
    testing::write_wav(
        &b.join("tide.wav"),
        &tags("Tide Tables", "Marta Vell", "Field Recordings", 1),
        44_100,
        16,
        44_100 * 2,
        Some(&testing::png(64, 64, [240, 169, 48])),
    );

    let c = music.join("Kito & Rhee/Slow Signal");
    std::fs::create_dir_all(&c).unwrap();
    testing::write_flac(
        &c.join("Slow Signal.flac"),
        &FixtureTags {
            title: "",
            artist: "Kito & Rhee",
            album: "",
            ..FixtureTags::default()
        },
        44_100,
        16,
        44_100 * 600,
        None,
    );
    std::fs::write(
        c.join("Slow Signal.cue"),
        "PERFORMER \"Kito & Rhee\"\nTITLE \"Slow Signal\"\nREM DATE 2021\nFILE \"Slow Signal.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Sidebands\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \"Café Carrier\"\n    INDEX 00 04:20:00\n    INDEX 01 04:22:00\n  TRACK 03 AUDIO\n    TITLE \"Low Orbit\"\n    INDEX 01 07:00:00\n",
    )
    .unwrap();
}

#[tokio::test]
async fn library_end_to_end() {
    let s = Server::new().await;
    build_library(&s.music);

    // --- Setup and login -----------------------------------------------------
    assert_eq!(
        s.call("GET", "/healthz", None, None, &[]).await.json()["status"],
        "ok"
    );
    assert_eq!(
        s.call("GET", "/api/v1/setup", None, None, &[]).await.json()["needed"],
        true
    );
    assert_eq!(
        s.call("GET", "/api/v1/albums", None, None, &[])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    let short = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username": "admin", "password": "short"})),
            &[],
        )
        .await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST);
    let setup = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username": "admin", "password": "correct horse"})),
            &[],
        )
        .await;
    assert_eq!(setup.status, StatusCode::CREATED);
    let cookie = setup.headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    let again = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username": "x", "password": "another one"})),
            &[],
        )
        .await;
    assert_eq!(again.status, StatusCode::CONFLICT, "setup only works once");

    let bad = s
        .call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username": "admin", "password": "wrong password"})),
            &[],
        )
        .await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
    assert_eq!(bad.json()["error"]["code"], "invalid_credentials");
    let login = s
        .call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username": "ADMIN", "password": "correct horse"})),
            &[],
        )
        .await;
    assert_eq!(login.status, StatusCode::OK);
    let admin = login.json()["token"].as_str().unwrap().to_owned();
    assert!(admin.starts_with("tas_"));

    // The cookie works too (how the admin UI authenticates).
    let session_cookie = cookie.split(';').next().unwrap().to_owned();
    let me = s
        .call(
            "GET",
            "/api/v1/auth/me",
            None,
            None,
            &[("cookie", &session_cookie)],
        )
        .await
        .json();
    assert_eq!(me["username"], "admin");
    assert_eq!(me["role"], "admin");

    // --- Library folder and first scan --------------------------------------
    let root = s
        .call(
            "POST",
            "/api/v1/library/roots",
            Some(&admin),
            Some(json!({"path": s.music.to_str().unwrap()})),
            &[],
        )
        .await;
    assert_eq!(
        root.status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&root.body)
    );
    let nested = s
        .call(
            "POST",
            "/api/v1/library/roots",
            Some(&admin),
            Some(json!({"path": s.music.join("Lena Osk").to_str().unwrap()})),
            &[],
        )
        .await;
    assert_eq!(
        nested.status,
        StatusCode::CONFLICT,
        "overlapping folders are refused"
    );
    let missing = s
        .call(
            "POST",
            "/api/v1/library/roots",
            Some(&admin),
            Some(json!({"path": "/no/such/folder"})),
            &[],
        )
        .await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);

    let first = s.scan(&admin).await;
    assert_eq!(
        (
            first["added"].as_i64(),
            first["updated"].as_i64(),
            first["removed"].as_i64(),
            first["errors"].as_i64()
        ),
        (Some(4), Some(0), Some(0), Some(0)),
        "{first}"
    );

    // --- Browse ---------------------------------------------------------------
    let stats = s.get("/api/v1/library/stats", &admin).await.json();
    assert_eq!(
        (
            stats["artists"].as_i64(),
            stats["albums"].as_i64(),
            stats["tracks"].as_i64()
        ),
        (Some(3), Some(3), Some(6)),
        "{stats}"
    );

    let albums = s.get("/api/v1/albums?sort=title", &admin).await.json();
    let titles: Vec<&str> = albums["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        ["Field Recordings", "Quiet Machinery", "Slow Signal"]
    );
    assert_eq!(
        s.get("/api/v1/albums?sort=bogus", &admin).await.status,
        StatusCode::BAD_REQUEST
    );

    let quiet = &albums["items"][1];
    assert_eq!(quiet["artist"]["name"], "Lena Osk");
    assert_eq!(quiet["trackCount"], 2);
    assert_eq!(quiet["format"]["codec"], "FLAC");
    assert_eq!(quiet["format"]["sampleRate"], 96_000);
    assert_eq!(quiet["format"]["bitDepth"], 24);
    assert_eq!(
        quiet["artwork"]["dominant"], "#324e70",
        "folder cover.png is used"
    );
    assert_eq!(
        albums["items"][0]["artwork"]["dominant"], "#f0a930",
        "embedded cover is used"
    );

    let detail = s
        .get(&format!("/api/v1/albums/{}", quiet["id"]), &admin)
        .await
        .json();
    let tracks = detail["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0]["title"], "Before the Needle Drops");
    assert_eq!(tracks[1]["title"], "Copper Wire");
    assert_eq!(tracks[1]["durationMs"], 287_000);
    assert!(
        tracks[1]["path"].as_str().unwrap().ends_with("02.flac"),
        "admins see the path"
    );
    let copper_id = tracks[1]["id"].as_i64().unwrap();

    // CUE sheet: one file, three tracks; pregap belongs to the previous track.
    let slow = albums["items"][2]["id"].as_i64().unwrap();
    let cue = s
        .get(&format!("/api/v1/albums/{slow}"), &admin)
        .await
        .json();
    let ct = cue["tracks"].as_array().unwrap();
    let cue_view: Vec<(&str, i64, Option<i64>)> = ct
        .iter()
        .map(|t| {
            (
                t["title"].as_str().unwrap(),
                t["startMs"].as_i64().unwrap(),
                t["endMs"].as_i64(),
            )
        })
        .collect();
    assert_eq!(
        cue_view,
        [
            ("Sidebands", 0, Some(260_000)),
            ("Café Carrier", 262_000, Some(420_000)),
            ("Low Orbit", 420_000, None)
        ]
    );
    assert_eq!(ct[2]["durationMs"], 180_000);
    assert_eq!(cue["year"], 2021);

    let artists = s.get("/api/v1/artists", &admin).await.json();
    assert_eq!(artists["total"], 3);
    let lena = artists["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "Lena Osk")
        .unwrap();
    // Artists borrow a cover from their albums.
    assert!(lena["artworkId"].is_i64(), "{lena}");
    let lena_detail = s
        .get(&format!("/api/v1/artists/{}", lena["id"]), &admin)
        .await
        .json();
    assert_eq!(lena_detail["albums"][0]["title"], "Quiet Machinery");

    // Shuffling the library: every track, each once, in some order.
    let random = s.get("/api/v1/tracks/random?limit=50", &admin).await.json();
    let mut ids: Vec<i64> = random
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 6);
    assert_eq!(
        s.get("/api/v1/tracks/random?limit=2", &admin)
            .await
            .json()
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // --- Search ---------------------------------------------------------------
    let r = s.get("/api/v1/search?q=copper%20wi", &admin).await.json();
    assert_eq!(r["tracks"][0]["title"], "Copper Wire");
    let r = s.get("/api/v1/search?q=cafe", &admin).await.json();
    assert_eq!(
        r["tracks"][0]["title"], "Café Carrier",
        "accents are ignored"
    );
    let r = s.get("/api/v1/search?q=kito", &admin).await.json();
    assert_eq!(r["artists"][0]["name"], "Kito & Rhee");
    assert_eq!(r["albums"][0]["title"], "Slow Signal");
    assert_eq!(
        r["tracks"].as_array().unwrap().len(),
        3,
        "tracks match on their artist"
    );
    let r = s.get("/api/v1/search?q=%22)%20OR", &admin).await;
    assert_eq!(r.status, StatusCode::OK, "FTS syntax in input is harmless");

    // --- Streaming --------------------------------------------------------------
    let file = std::fs::read(s.music.join("Lena Osk/Quiet Machinery/02.flac")).unwrap();
    let whole = s
        .get(&format!("/api/v1/tracks/{copper_id}/stream"), &admin)
        .await;
    assert_eq!(whole.status, StatusCode::OK);
    assert_eq!(whole.body, file, "the whole file, untouched");
    assert_eq!(whole.headers[header::ACCEPT_RANGES], "bytes");

    let part = s
        .call(
            "GET",
            &format!("/api/v1/tracks/{copper_id}/stream"),
            Some(&admin),
            None,
            &[("range", "bytes=100-1099")],
        )
        .await;
    assert_eq!(part.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.body, file[100..1100], "byte-exact range");
    assert_eq!(
        part.headers[header::CONTENT_RANGE],
        format!("bytes 100-1099/{}", file.len())
    );

    let tail = s
        .call(
            "GET",
            &format!("/api/v1/tracks/{copper_id}/stream"),
            Some(&admin),
            None,
            &[("range", "bytes=-500")],
        )
        .await;
    assert_eq!(tail.body, file[file.len() - 500..]);
    let beyond = s
        .call(
            "GET",
            &format!("/api/v1/tracks/{copper_id}/stream"),
            Some(&admin),
            None,
            &[("range", &format!("bytes={}-", file.len() + 10))],
        )
        .await;
    assert_eq!(beyond.status, StatusCode::RANGE_NOT_SATISFIABLE);

    // --- Artwork ----------------------------------------------------------------
    let art_id = quiet["artwork"]["id"].as_i64().unwrap();
    let original = s.get(&format!("/api/v1/artwork/{art_id}"), &admin).await;
    assert_eq!(original.headers[header::CONTENT_TYPE], "image/png");
    let thumb = s
        .get(&format!("/api/v1/artwork/{art_id}?size=100"), &admin)
        .await;
    assert_eq!(thumb.headers[header::CONTENT_TYPE], "image/jpeg");
    let etag = thumb.headers[header::ETAG].to_str().unwrap().to_owned();
    let cached = s
        .call(
            "GET",
            &format!("/api/v1/artwork/{art_id}?size=100"),
            Some(&admin),
            None,
            &[("if-none-match", &etag)],
        )
        .await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);

    // --- Incremental rescans ----------------------------------------------------
    let noop = s.scan(&admin).await;
    assert_eq!(
        (
            noop["added"].as_i64(),
            noop["updated"].as_i64(),
            noop["removed"].as_i64()
        ),
        (Some(0), Some(0), Some(0)),
        "{noop}"
    );

    // Change: retag 02.flac (the size changes too).
    testing::write_flac(
        &s.music.join("Lena Osk/Quiet Machinery/02.flac"),
        &tags("Copper Wire (2025 mix)", "Lena Osk", "Quiet Machinery", 2),
        96_000,
        24,
        96_000 * 290,
        None,
    );
    let changed = s.scan(&admin).await;
    assert_eq!(
        (
            changed["added"].as_i64(),
            changed["updated"].as_i64(),
            changed["removed"].as_i64()
        ),
        (Some(0), Some(1), Some(0)),
        "{changed}"
    );
    let t = s
        .get(&format!("/api/v1/tracks/{copper_id}"), &admin)
        .await
        .json();
    assert_eq!(
        t["title"], "Copper Wire (2025 mix)",
        "same id after the change"
    );
    assert_eq!(t["durationMs"], 290_000);

    // Delete: Marta Vell's only file goes; album, artist and artwork go with it.
    std::fs::remove_file(s.music.join("Marta Vell/Field Recordings/tide.wav")).unwrap();
    let deleted = s.scan(&admin).await;
    assert_eq!(
        (
            deleted["added"].as_i64(),
            deleted["updated"].as_i64(),
            deleted["removed"].as_i64()
        ),
        (Some(0), Some(0), Some(1)),
        "{deleted}"
    );
    let stats = s.get("/api/v1/library/stats", &admin).await.json();
    assert_eq!(
        (
            stats["artists"].as_i64(),
            stats["albums"].as_i64(),
            stats["tracks"].as_i64()
        ),
        (Some(2), Some(2), Some(5)),
        "{stats}"
    );
    assert_eq!(
        s.get("/api/v1/search?q=tide", &admin).await.json()["tracks"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // A full rescan re-reads everything but changes nothing.
    let full = s
        .call(
            "POST",
            "/api/v1/scans",
            Some(&admin),
            Some(json!({"full": true})),
            &[],
        )
        .await;
    assert_eq!(full.status, StatusCode::ACCEPTED);
    tokio::time::sleep(Duration::from_millis(50)).await;
    for _ in 0..200 {
        if s.get(&format!("/api/v1/scans/{}", full.json()["id"]), &admin)
            .await
            .json()["status"]
            != "running"
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(
        s.get(&format!("/api/v1/tracks/{copper_id}"), &admin)
            .await
            .status,
        StatusCode::OK
    );

    // --- Users and permissions --------------------------------------------------
    let created = s
        .call(
            "POST",
            "/api/v1/users",
            Some(&admin),
            Some(json!({"username": "sam", "password": "listening room", "role": "user"})),
            &[],
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let sam_id = created.json()["id"].as_i64().unwrap();
    let dup = s
        .call(
            "POST",
            "/api/v1/users",
            Some(&admin),
            Some(json!({"username": "SAM", "password": "listening room", "role": "user"})),
            &[],
        )
        .await;
    assert_eq!(dup.status, StatusCode::CONFLICT);

    let sam = s
        .call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username": "sam", "password": "listening room"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        s.get("/api/v1/users", &sam).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        s.call("POST", "/api/v1/scans", Some(&sam), None, &[])
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let sam_track = s
        .get(&format!("/api/v1/tracks/{copper_id}"), &sam)
        .await
        .json();
    assert!(
        sam_track.get("path").is_none(),
        "paths are hidden from non-admins"
    );
    assert_eq!(
        s.get(&format!("/api/v1/tracks/{copper_id}/stream"), &sam)
            .await
            .status,
        StatusCode::OK
    );

    // A read-only API token can browse but not stream, and can't exceed its owner's role.
    let tok = s
        .call(
            "POST",
            "/api/v1/auth/tokens",
            Some(&sam),
            Some(json!({"name": "Kitchen display", "scopes": ["read"]})),
            &[],
        )
        .await;
    assert_eq!(tok.status, StatusCode::CREATED);
    let read_only = tok.json()["secret"].as_str().unwrap().to_owned();
    assert!(read_only.starts_with("tak_"));
    assert_eq!(
        s.get("/api/v1/albums", &read_only).await.status,
        StatusCode::OK
    );
    assert_eq!(
        s.get(&format!("/api/v1/tracks/{copper_id}/stream"), &read_only)
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let enrichment = "/api/v1/library/enrichment";
    let acoustid = "/api/v1/library/acoustid";
    let recording = format!("/api/v1/tracks/{copper_id}/acoustid");
    let keys = json!({"enabled":false,"mode":"missing","applicationKey":"private-app","userKey":"private-user"});
    let lookup = json!({"action":"lookup"});
    for (route, body) in [(acoustid, &keys), (recording.as_str(), &lookup)] {
        assert_eq!(s.get(route, &read_only).await.status, StatusCode::FORBIDDEN);
        assert_eq!(
            s.call("PUT", route, Some(&sam), Some(body.clone()), &[])
                .await
                .status,
            StatusCode::FORBIDDEN
        );
    }
    let acoustic_defaults = s.get(acoustid, &admin).await.json();
    assert_eq!(acoustic_defaults["enabled"], false);
    assert_eq!(acoustic_defaults["mode"], "missing");
    let saved = s
        .call("PUT", acoustid, Some(&admin), Some(keys), &[])
        .await
        .json();
    assert_eq!(saved["hasUserKey"], true);
    assert!(!saved.to_string().contains("private-"));
    assert_eq!(
        s.call("PUT", &recording, Some(&admin), Some(lookup), &[])
            .await
            .status,
        StatusCode::CONFLICT
    );
    let forgotten = s
        .call(
            "PUT",
            acoustid,
            Some(&admin),
            Some(json!({"enabled":false,"mode":"missing","forgetKeys":true})),
            &[],
        )
        .await
        .json();
    assert_eq!(forgotten["hasApplicationKey"], false);
    let defaults = json!({"musicBrainz":false,"coverArt":false,"lrclib":false});
    let settings = json!({"musicBrainz":false,"coverArt":false,"lrclib":true});
    assert_eq!(s.get(enrichment, &admin).await.json()["settings"], defaults);
    assert_eq!(
        s.get(enrichment, &read_only).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        s.call("PUT", enrichment, Some(&sam), Some(settings.clone()), &[])
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        s.call("PUT", enrichment, Some(&admin), Some(settings.clone()), &[])
            .await
            .json()["settings"],
        settings
    );
    assert_eq!(s.get(enrichment, &admin).await.json()["settings"], settings);
    assert_eq!(
        s.call("PUT", enrichment, Some(&admin), Some(defaults), &[])
            .await
            .status,
        StatusCode::OK
    );
    let lookup = format!("/api/v1/albums/{}/enrichment", quiet["id"]);
    let ignore = json!({"action":"ignore"});
    assert_eq!(
        s.call("PUT", &lookup, Some(&sam), Some(ignore.clone()), &[])
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        s.call("PUT", &lookup, Some(&admin), Some(ignore), &[])
            .await
            .json()["status"],
        "ignored"
    );
    assert_eq!(s.get(&lookup, &admin).await.json()["status"], "ignored");
    let too_much = s
        .call(
            "POST",
            "/api/v1/auth/tokens",
            Some(&sam),
            Some(json!({"name": "x", "scopes": ["admin"]})),
            &[],
        )
        .await;
    assert_eq!(too_much.status, StatusCode::BAD_REQUEST);
    let minted = s
        .call(
            "POST",
            "/api/v1/auth/tokens",
            Some(&read_only),
            Some(json!({"name": "y", "scopes": ["read"]})),
            &[],
        )
        .await;
    assert_eq!(
        minted.status,
        StatusCode::FORBIDDEN,
        "tokens can't create tokens"
    );

    // Revoking the token and changing the password sign things out.
    let tokens = s.get("/api/v1/auth/tokens", &sam).await.json();
    let tid = tokens[0]["id"].as_i64().unwrap();
    assert_eq!(
        s.call(
            "DELETE",
            &format!("/api/v1/auth/tokens/{tid}"),
            Some(&sam),
            None,
            &[]
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.get("/api/v1/albums", &read_only).await.status,
        StatusCode::UNAUTHORIZED
    );

    let reset = s
        .call(
            "PATCH",
            &format!("/api/v1/users/{sam_id}"),
            Some(&admin),
            Some(json!({"password": "a new password"})),
            &[],
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK);
    assert_eq!(
        s.get("/api/v1/albums", &sam).await.status,
        StatusCode::UNAUTHORIZED,
        "sessions end on reset"
    );

    // The last admin can't be demoted or deleted; admins can't delete themselves.
    let me_id = me["id"].as_i64().unwrap();
    let demote = s
        .call(
            "PATCH",
            &format!("/api/v1/users/{me_id}"),
            Some(&admin),
            Some(json!({"role": "user"})),
            &[],
        )
        .await;
    assert_eq!(demote.status, StatusCode::CONFLICT);
    assert_eq!(
        s.call(
            "DELETE",
            &format!("/api/v1/users/{me_id}"),
            Some(&admin),
            None,
            &[]
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
    assert_eq!(
        s.call(
            "DELETE",
            &format!("/api/v1/users/{sam_id}"),
            Some(&admin),
            None,
            &[]
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );

    // Logout ends the session.
    assert_eq!(
        s.call("POST", "/api/v1/auth/logout", Some(&admin), None, &[])
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.get("/api/v1/albums", &admin).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn openapi_document_lists_the_api() {
    let s = Server::new().await;
    let doc = s
        .call("GET", "/api/v1/openapi.json", None, None, &[])
        .await
        .json();
    assert_eq!(doc["info"]["title"], "Tonearm API");
    let paths = doc["paths"].as_object().unwrap();
    for p in [
        "/healthz",
        "/api/v1/auth/login",
        "/api/v1/albums/{id}",
        "/api/v1/library/enrichment",
        "/api/v1/library/acoustid",
        "/api/v1/tracks/{id}/acoustid",
        "/api/v1/albums/{id}/enrichment",
        "/api/v1/tracks/{id}/stream",
        "/api/v1/providers/ytmusic/login",
        "/api/v1/search",
        "/api/v1/scans/events",
        "/api/v1/playlists/{id}/members",
        "/api/v1/rooms/{id}/guest",
    ] {
        assert!(paths.contains_key(p), "missing {p}");
    }
    assert!(doc["components"]["securitySchemes"]["bearer"].is_object());
    // Audio preferences must not inherit the cast video resolution enum.
    let schemas = &doc["components"]["schemas"];
    assert_eq!(
        schemas["ProviderQuality"]["enum"],
        json!(["normal", "high", "lossless", "max"])
    );
    assert_eq!(schemas["Quality"]["enum"][0], "720p30");
}

#[tokio::test]
async fn removing_a_library_folder_removes_its_music() {
    let s = Server::new().await;
    build_library(&s.music);
    let admin = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username": "admin", "password": "correct horse"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let root = s
        .call(
            "POST",
            "/api/v1/library/roots",
            Some(&admin),
            Some(json!({"path": s.music.to_str().unwrap()})),
            &[],
        )
        .await
        .json();
    s.scan(&admin).await;
    assert_eq!(
        s.get("/api/v1/library/stats", &admin).await.json()["tracks"],
        6
    );
    let del = s
        .call(
            "DELETE",
            &format!("/api/v1/library/roots/{}", root["id"]),
            Some(&admin),
            None,
            &[],
        )
        .await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    let stats = s.get("/api/v1/library/stats", &admin).await.json();
    assert_eq!(
        (
            stats["tracks"].as_i64(),
            stats["albums"].as_i64(),
            stats["artists"].as_i64()
        ),
        (Some(0), Some(0), Some(0))
    );
    assert!(
        s.music.join("Lena Osk/Quiet Machinery/01.flac").exists(),
        "files on disk are untouched"
    );
}

async fn track_count(s: &Server, token: &str) -> i64 {
    s.get("/api/v1/library/stats", token).await.json()["tracks"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn folders_can_be_browsed_and_excluded() {
    let s = Server::new().await;
    build_library(&s.music);
    // A second library folder next to the first.
    let more = s.music.with_file_name("more");
    let extra = more.join("Singles");
    std::fs::create_dir_all(&extra).unwrap();
    testing::write_flac(
        &extra.join("one.flac"),
        &tags("Single", "Lena Osk", "Singles", 1),
        44_100,
        16,
        44_100,
        None,
    );
    let admin = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username": "admin", "password": "correct horse"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut root_ids = Vec::new();
    for dir in [&s.music, &more] {
        let res = s
            .call(
                "POST",
                "/api/v1/library/roots",
                Some(&admin),
                Some(json!({"path": dir.to_str().unwrap()})),
                &[],
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED);
        root_ids.push(res.json()["id"].as_i64().unwrap());
    }
    let music_id = root_ids[0];
    s.scan(&admin).await;
    assert_eq!(track_count(&s, &admin).await, 7);

    // The server's folders can be listed to choose from.
    let parent = s.music.parent().unwrap().canonicalize().unwrap();
    let listing = s
        .get(
            &format!("/api/v1/server/folders?path={}", parent.display()),
            &admin,
        )
        .await
        .json();
    let names: Vec<_> = listing["dirs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"music") && names.contains(&"more"),
        "{listing}"
    );

    // Top level: one entry per library folder.
    let top = s.get("/api/v1/library/folders", &admin).await.json();
    let top: Vec<_> = top["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["name"].as_str().unwrap(),
                f["trackCount"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(top, [("more", 1), ("music", 6)]);

    let root = s
        .get(&format!("/api/v1/library/folders?root={music_id}"), &admin)
        .await
        .json();
    let subfolders: Vec<_> = root["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["path"].as_str().unwrap(),
                f["trackCount"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        subfolders,
        [("Kito & Rhee", 3), ("Lena Osk", 2), ("Marta Vell", 1)]
    );
    // Covers come from the music inside: Lena Osk's album has a cover.png,
    // Marta Vell's WAV an embedded one, Kito & Rhee none.
    let covers: Vec<_> = root["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["artworkId"].is_i64())
        .collect();
    assert_eq!(covers, [false, true, true]);
    assert_eq!(root["tracks"].as_array().unwrap().len(), 0);

    let album = s
        .get(
            &format!(
                "/api/v1/library/folders?root={music_id}&path=Kito%20%26%20Rhee/Slow%20Signal"
            ),
            &admin,
        )
        .await
        .json();
    let titles: Vec<_> = album["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Sidebands", "Café Carrier", "Low Orbit"]);
    let crumbs: Vec<_> = album["parents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(crumbs, ["music", "Kito & Rhee"]);
    assert_eq!(album["folder"]["name"], "Slow Signal");

    // Everything under a folder, subfolders included, for "Play folder".
    let all = s
        .get(
            &format!("/api/v1/library/folders/tracks?root={music_id}"),
            &admin,
        )
        .await
        .json();
    assert_eq!(all.as_array().unwrap().len(), 6, "{all}");
    let later = s
        .get(
            &format!("/api/v1/library/folders/tracks?root={music_id}&offset=4"),
            &admin,
        )
        .await
        .json();
    assert_eq!(later.as_array().unwrap(), &all.as_array().unwrap()[4..]);
    let artist = s
        .get(
            &format!("/api/v1/library/folders/tracks?root={music_id}&path=Kito%20%26%20Rhee"),
            &admin,
        )
        .await
        .json();
    let titles: Vec<_> = artist
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Sidebands", "Café Carrier", "Low Orbit"]);

    // The folder a track is in, relative to its library folder.
    let first = &album["tracks"][0];
    let place = s
        .get(&format!("/api/v1/tracks/{}/folder", first["id"]), &admin)
        .await
        .json();
    assert_eq!(place["rootId"], music_id);
    assert_eq!(place["path"], "Kito & Rhee/Slow Signal");
    assert_eq!(place["name"], "Slow Signal");
    // Every track says which folder it's in, so downloads can keep the folder tree.
    assert_eq!(
        first["folder"],
        json!({"rootId": music_id, "rootName": "music", "path": "Kito & Rhee/Slow Signal"})
    );

    // An artist's tracks, for playing all of them.
    let by_artist = s
        .get(
            &format!("/api/v1/artists/{}/tracks", first["albumArtist"]["id"]),
            &admin,
        )
        .await
        .json();
    assert_eq!(by_artist.as_array().unwrap().len(), 3, "{by_artist}");

    let bad = s
        .get(
            &format!("/api/v1/library/folders?root={music_id}&path=../more"),
            &admin,
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    // Excluding a subfolder removes its music now and keeps it out of scans.
    let ex = s
        .call(
            "POST",
            &format!("/api/v1/library/roots/{music_id}/excludes"),
            Some(&admin),
            Some(json!({"path": "Lena Osk"})),
            &[],
        )
        .await;
    assert_eq!(
        ex.status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&ex.body)
    );
    let ex = ex.json();
    assert_eq!(track_count(&s, &admin).await, 5);
    s.scan(&admin).await;
    assert_eq!(track_count(&s, &admin).await, 5);
    let inner = s
        .call(
            "POST",
            &format!("/api/v1/library/roots/{music_id}/excludes"),
            Some(&admin),
            Some(json!({"path": "Lena Osk/Quiet Machinery"})),
            &[],
        )
        .await;
    assert_eq!(inner.status, StatusCode::CONFLICT);
    let outside = s
        .call(
            "POST",
            &format!("/api/v1/library/roots/{music_id}/excludes"),
            Some(&admin),
            Some(json!({"path": more.to_str().unwrap()})),
            &[],
        )
        .await;
    assert_eq!(outside.status, StatusCode::BAD_REQUEST);
    let roots = s.get("/api/v1/library/roots", &admin).await.json();
    let music_root = roots
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == music_id)
        .unwrap();
    assert_eq!(music_root["excludes"].as_array().unwrap().len(), 1);

    // Including it again brings the music back on the next scan.
    let del = s
        .call(
            "DELETE",
            &format!("/api/v1/library/excludes/{}", ex["id"]),
            Some(&admin),
            None,
            &[],
        )
        .await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    s.scan(&admin).await;
    assert_eq!(track_count(&s, &admin).await, 7);

    // Listeners can browse folders but don't see server paths or choose folders.
    s.call(
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username": "listener", "password": "listen closely", "role": "user"})),
        &[],
    )
    .await;
    let listener = s
        .call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username": "listener", "password": "listen closely"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let album = s
        .get(
            &format!(
                "/api/v1/library/folders?root={music_id}&path=Marta%20Vell/Field%20Recordings"
            ),
            &listener,
        )
        .await
        .json();
    assert!(album["tracks"][0]["path"].is_null(), "{album}");
    assert_eq!(
        album["tracks"][0]["folder"]["path"], "Marta Vell/Field Recordings",
        "{album}"
    );
    let browse = s.get("/api/v1/server/folders", &listener).await;
    assert_eq!(browse.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn admin_commands_follow_the_reporting_instance_and_expire_on_stop() {
    let s = Server::new().await;
    build_library(&s.music);
    let owner = connect::login(&s, true, "owner").await;
    let other_login = connect::login(&s, false, "owner").await;
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&owner),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&owner).await;
    let id = s.get("/api/v1/search?q=copper", &owner).await.json()["tracks"][0]["id"].clone();
    let report = |login, trace: &str, state: &str| {
        s.call(
            "POST",
            "/api/v1/playback",
            Some(login),
            Some(json!({
                "trackId":id, "positionMs":10, "device":"Desk", "traceId":trace, "state":state
            })),
            &[],
        )
    };
    let first_trace = "aaaaaaaaaaaaaaaa";
    let second_trace = "bbbbbbbbbbbbbbbb";
    report(&owner, first_trace, "playing").await;
    let first = s.get("/api/v1/streams", &owner).await.json();
    let handle = first[0]["id"].as_str().unwrap();
    let path = format!("/api/v1/streams/{handle}/command");
    // Both the login and the app instance can differ independently.
    report(&other_login, first_trace, "playing").await;
    report(&owner, second_trace, "playing").await;
    assert_eq!(
        s.get("/api/v1/streams", &owner)
            .await
            .json()
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let pause = || {
        s.call(
            "POST",
            &path,
            Some(&owner),
            Some(json!({"command":"pause"})),
            &[],
        )
    };
    assert_eq!(pause().await.status, StatusCode::ACCEPTED);
    for (token, trace) in [(&other_login, first_trace), (&owner, second_trace)] {
        assert_eq!(
            report(token, trace, "playing").await.json(),
            json!({"command":null})
        );
    }
    assert_eq!(
        report(&owner, first_trace, "playing").await.json()["command"],
        "pause"
    );
    report(&owner, first_trace, "stopped").await;
    assert_eq!(
        s.get("/api/v1/streams", &owner)
            .await
            .json()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    report(&owner, first_trace, "playing").await;
    assert_eq!(pause().await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn apps_report_playback_and_admins_see_streams() {
    let s = Server::new().await;
    build_library(&s.music);
    let admin = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username": "admin", "password": "correct horse"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&admin),
        Some(json!({"path": s.music.to_str().unwrap()})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let tracks = s.get("/api/v1/search?q=copper", &admin).await.json();
    let track_id = tracks["tracks"][0]["id"].as_i64().unwrap();

    assert_eq!(s.get("/api/v1/streams", &admin).await.json(), json!([]));
    let report = |state: &str, position: u64| {
        json!({
            "trackId": track_id,
            "positionMs": position,
            "traceId":"1234567890abcdef",
            "state": state,
            "app": "Tonearm for Linux",
            "device": "desk",
            "output": "USB DAC (direct)",
            "signalPath": "bitPerfect",
        })
    };
    let res = s
        .call(
            "POST",
            "/api/v1/playback",
            Some(&admin),
            Some(report("playing", 30_000)),
            &[],
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.json()["command"], Value::Null);
    let streams = s.get("/api/v1/streams", &admin).await.json();
    let st = &streams[0];
    assert_eq!(st["user"], "admin");
    assert_eq!(st["traceId"], "1234567890abcdef");
    assert_eq!(st["client"]["device"], "desk");
    assert_eq!(st["track"]["title"], "Copper Wire");
    assert_eq!(st["delivery"]["kind"], "original");
    assert_eq!(st["delivery"]["format"], "FLAC 24/96");
    assert_eq!(st["state"], "playing");
    assert_eq!(st["output"], "USB DAC (direct)");
    assert!(st["positionSec"].as_f64().unwrap() >= 30.0);

    // Unknown tracks are refused; listeners can't see others' streams.
    let bad = s
        .call(
            "POST",
            "/api/v1/playback",
            Some(&admin),
            Some(json!({"trackId": 999_999, "positionMs": 0, "state": "playing"})),
            &[],
        )
        .await;
    assert_eq!(bad.status, StatusCode::NOT_FOUND);
    s.call(
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username": "listener", "password": "listen closely", "role": "user"})),
        &[],
    )
    .await;
    let listener = s
        .call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username": "listener", "password": "listen closely"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        s.get("/api/v1/streams", &listener).await.status,
        StatusCode::FORBIDDEN
    );

    check_timeline(&s, &admin, &listener).await;
    // An admin pauses it: the app hears about it with its next report.
    let id = st["id"].as_str().unwrap().to_owned();
    let paused = s
        .call(
            "POST",
            &format!("/api/v1/streams/{}/command", id.replace(':', "%3A")),
            Some(&admin),
            Some(json!({"command": "pause"})),
            &[],
        )
        .await;
    assert_eq!(paused.status, StatusCode::ACCEPTED);
    let reply = s
        .call(
            "POST",
            "/api/v1/playback",
            Some(&admin),
            Some(report("playing", 31_000)),
            &[],
        )
        .await
        .json();
    assert_eq!(reply["command"], "pause");
    // Delivered once.
    let reply = s
        .call(
            "POST",
            "/api/v1/playback",
            Some(&admin),
            Some(report("paused", 31_000)),
            &[],
        )
        .await
        .json();
    assert_eq!(reply["command"], Value::Null);

    // Stopping removes the stream.
    s.call(
        "POST",
        "/api/v1/playback",
        Some(&admin),
        Some(report("stopped", 0)),
        &[],
    )
    .await;
    assert_eq!(s.get("/api/v1/streams", &admin).await.json(), json!([]));
}

#[tokio::test]
async fn lyrics_come_from_a_sidecar_lrc_file() {
    let s = Server::new().await;
    build_library(&s.music);
    std::fs::write(
        s.music.join("Lena Osk/Quiet Machinery/01.lrc"),
        "[00:01.00]Needle down\n[00:03.50]Groove\n",
    )
    .unwrap();
    let admin = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username": "admin", "password": "correct horse"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&admin),
        Some(json!({"path": s.music.to_str().unwrap()})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let found = s.get("/api/v1/search?q=needle", &admin).await.json();
    let with = found["tracks"][0]["id"].as_i64().unwrap();
    let lyrics = s
        .get(&format!("/api/v1/tracks/{with}/lyrics"), &admin)
        .await
        .json();
    assert_eq!(lyrics["source"], "01.lrc");
    assert_eq!(lyrics["synced"], true);
    assert_eq!(lyrics["lines"][1]["timeMs"], 3500);
    assert_eq!(lyrics["lines"][1]["text"], "Groove");

    let file = s.music.join("Lena Osk/Quiet Machinery/01.lrc");
    let track = format!("/api/v1/tracks/{with}");
    let mut revision = found["tracks"][0]["lyricsRevision"].clone();
    assert!(revision.is_string());
    std::fs::remove_file(&file).unwrap();
    // The endpoint also sees a new sidecar before the next library scan.
    for ext in ["Lrc", "lRC", "LrC", "lrC", "lRc", "LRc", "LRC", "lrc"] {
        let path = file.with_extension(ext);
        std::fs::write(&path, format!("[00:02.30]Variant {ext}")).unwrap();
        let reply = s.get(&format!("{track}/lyrics"), &admin).await;
        assert_eq!(reply.status, StatusCode::OK, "{ext}");
        let lyrics = reply.json();
        assert_eq!(lyrics["lines"][0]["text"], format!("Variant {ext}"));
        #[cfg(target_os = "linux")]
        assert_eq!(lyrics["source"], format!("01.{ext}"));
        s.scan(&admin).await;
        let item = s.get(&track, &admin).await.json();
        assert_eq!(item["hasLyrics"], true);
        assert!(item["lyricsRevision"].is_string());
        assert_ne!(item["lyricsRevision"], revision);
        revision = item["lyricsRevision"].clone();
        std::fs::remove_file(path).unwrap();
    }
    s.scan(&admin).await;
    assert_eq!(s.get(&track, &admin).await.json()["hasLyrics"], false);
    assert_eq!(
        s.get(&format!("{track}/lyrics"), &admin).await.status,
        StatusCode::NOT_FOUND
    );
    std::fs::write(file.with_extension("LrC"), "[00:00.01]Added").unwrap();
    s.scan(&admin).await;
    assert_eq!(s.get(&track, &admin).await.json()["hasLyrics"], true);

    let other = s.get("/api/v1/search?q=copper", &admin).await.json()["tracks"][0]["id"]
        .as_i64()
        .unwrap();
    let none = s
        .get(&format!("/api/v1/tracks/{other}/lyrics"), &admin)
        .await;
    assert_eq!(none.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn admins_see_and_edit_profiles() {
    let s = Server::new().await;
    let admin = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username": "admin", "password": "correct horse"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let created = s
        .call(
            "POST",
            "/api/v1/users",
            Some(&admin),
            Some(json!({"username": "lena", "password": "listen closely", "role": "user"})),
            &[],
        )
        .await
        .json();
    let id = created["id"].as_i64().unwrap();
    let login = |name: &'static str| {
        s.call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username": name, "password": "listen closely"})),
            &[],
        )
    };
    let lena = login("lena").await.json()["token"]
        .as_str()
        .unwrap()
        .to_owned();

    // The list shows activity and sign-ins.
    let users = s.get("/api/v1/users", &admin).await.json();
    let row = users
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["id"] == id)
        .unwrap()
        .clone();
    assert_eq!(row["sessions"], 1);
    assert!(row["lastSeenAt"].is_i64(), "{row}");

    // Users set their own display name.
    let me = s
        .call(
            "PATCH",
            "/api/v1/auth/me",
            Some(&lena),
            Some(json!({"displayName": "  Lena O.  "})),
            &[],
        )
        .await
        .json();
    assert_eq!(me["displayName"], "Lena O.");

    // Admins rename; the old name no longer signs in.
    let renamed = s
        .call(
            "PATCH",
            &format!("/api/v1/users/{id}"),
            Some(&admin),
            Some(json!({"username": "lena.osk", "displayName": ""})),
            &[],
        )
        .await;
    assert_eq!(renamed.status, StatusCode::OK);
    let renamed = renamed.json();
    assert_eq!(renamed["username"], "lena.osk");
    assert!(renamed["displayName"].is_null());
    assert_eq!(login("lena").await.status, StatusCode::UNAUTHORIZED);
    let taken = s
        .call(
            "PATCH",
            &format!("/api/v1/users/{id}"),
            Some(&admin),
            Some(json!({"username": "admin"})),
            &[],
        )
        .await;
    assert_eq!(taken.status, StatusCode::CONFLICT);

    // Sign out everywhere ends the session.
    let out = s
        .call(
            "POST",
            &format!("/api/v1/users/{id}/sign-out"),
            Some(&admin),
            None,
            &[],
        )
        .await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert_eq!(
        s.get("/api/v1/auth/me", &lena).await.status,
        StatusCode::UNAUTHORIZED
    );
}

async fn check_timeline(s: &Server, admin: &str, listener: &str) {
    let path = "/api/v1/diagnostics";
    assert_eq!(s.get(path, listener).await.status, StatusCode::FORBIDDEN);
    let logged = s.get(path, admin).await.json();
    assert_eq!(logged[0]["metric"], "playing");
    assert_eq!(logged[0]["session"], "1234567890abcdef");
    assert_eq!(logged[1]["metric"], "positionMs");
    assert_eq!(logged[1]["value"], 30_000);
    assert_eq!(logged[1]["session"], logged[0]["session"]);
    assert!(!logged.to_string().contains("desk"));
    let mark = "/api/v1/diagnostics/mark";
    let body = json!({"session":"1234567890abcdef"});
    assert_eq!(
        s.call("POST", mark, Some(listener), Some(body.clone()), &[])
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        s.call("POST", mark, Some(admin), Some(body), &[])
            .await
            .json()["metric"],
        "mark"
    );
    assert_eq!(
        s.call(
            "POST",
            mark,
            Some(admin),
            Some(json!({"session":"arbitrary text"})),
            &[]
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn incremental_edits_refresh_album_tags_and_local_cover_ownership() {
    let s = Server::new().await;
    let token = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username":"admin","password":"correct horse"})),
            &[],
        )
        .await
        .json();
    let admin = token["token"].as_str().unwrap();
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(admin),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    let file = s.music.join("first.flac");
    let write = |year, genre, ms| {
        let mut t = tags("One", "Group", "Disc", 1);
        t.year = year;
        t.genre = genre;
        testing::write_flac(&file, &t, 44_100, 16, 44_100, None);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(
                std::time::UNIX_EPOCH
                    + Duration::from_secs(1_700_000_000)
                    + Duration::from_millis(ms),
            )
            .unwrap();
    };
    write(Some(1999), Some("Folk"), 100);
    let len = file.metadata().unwrap().len();
    let cover = s.music.join("cover.png");
    let png = testing::png(32, 32, [33, 56, 78]);
    std::fs::write(&cover, &png).unwrap();
    let other = s.music.join("elsewhere");
    std::fs::create_dir(&other).unwrap();
    testing::write_flac(
        &other.join("other.flac"),
        &tags("Two", "Group", "Other", 1),
        44_100,
        16,
        44_100,
        Some(&png),
    );
    s.scan(admin).await;
    let albums = s.get("/api/v1/albums?sort=title", admin).await.json();
    let art = &albums["items"][0]["artwork"]["id"];
    assert!(art.is_number(), "{albums}");
    assert_eq!(art, &albums["items"][1]["artwork"]["id"]);
    write(Some(2025), Some("Rock"), 700);
    assert_eq!(file.metadata().unwrap().len(), len);
    assert_eq!(s.scan(admin).await["updated"], 1);
    let albums = s.get("/api/v1/albums?sort=title", admin).await.json();
    assert_eq!(albums["items"][0]["year"], 2025);
    assert_eq!(albums["items"][0]["genre"], "Rock");
    std::fs::remove_file(cover).unwrap();
    s.scan(admin).await;
    let albums = s.get("/api/v1/albums?sort=title", admin).await.json();
    assert!(albums["items"][0]["artwork"].is_null());
    assert_eq!(&albums["items"][1]["artwork"]["id"], art);
    write(None, None, 900);
    s.scan(admin).await;
    let albums = s.get("/api/v1/albums?sort=title", admin).await.json();
    assert!(albums["items"][0]["year"].is_null());
    assert!(albums["items"][0]["genre"].is_null());
    assert_eq!(s.scan(admin).await["updated"], 0);
}
