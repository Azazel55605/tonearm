//! The client against a real server on a local port: sign in, browse, and
//! stream a track byte for byte, including seeks across chunk boundaries.

use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::Duration;

use tonearm_client::{Client, ClientError};
use tonearm_server::config::{Config, InitialAdmin, Paths, Settings};
use tonearm_server::{AppState, router};

struct Running {
    url: String,
    music: PathBuf,
    _dir: tempfile::TempDir,
    _rt: tokio::runtime::Runtime,
}

fn start() -> Running {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music/Artist/Album");
    std::fs::create_dir_all(&music).unwrap();
    // Big enough to need several Range chunks.
    let samples = tonearm_engine::testing::signal(400_000, 2, 24, 1);
    tonearm_engine::testing::write_flac(&music.join("01.flac"), 96_000, 24, 2, &samples);

    let config_dir = dir.path().join("config");
    let cache_dir = config_dir.join("cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    let mut config = Config::default();
    config.mdns.enabled = false;
    let settings = Settings {
        config,
        paths: Paths {
            database: config_dir.join("tonearm.db"),
            config_dir,
            cache_dir,
        },
        initial_admin: Some(InitialAdmin {
            username: "admin".into(),
            password: "correct horse".into(),
        }),
    };
    let rt = tokio::runtime::Runtime::new().unwrap();
    let url = rt.block_on(async {
        let state = AppState::start(settings).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum_serve(listener, router(state)).await });
        format!("http://{addr}")
    });
    Running {
        url,
        music: dir.path().join("music"),
        _dir: dir,
        _rt: rt,
    }
}

async fn axum_serve(listener: tokio::net::TcpListener, app: axum::Router) {
    axum::serve(listener, app).await.unwrap();
}

fn post(client: &Client, path: &str, body: &serde_json::Value) {
    let res = ureq::post(format!("{}/api/v1/{path}", client.base_url()))
        .header(
            "Authorization",
            format!("Bearer {}", client.token().unwrap()),
        )
        .send_json(body)
        .unwrap();
    assert!(res.status().is_success(), "{path}: {}", res.status());
}

#[test]
fn signs_in_browses_and_streams_exactly() {
    let server = start();
    let mut client = Client::new(server.url.trim_start_matches("http://")).unwrap();
    assert_eq!(client.health().unwrap().status, "ok");

    match client.login("admin", "wrong") {
        Err(ClientError::Server {
            status: 401,
            message,
        }) => {
            assert!(message.contains("don't match"), "{message}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    let user = client.login("admin", "correct horse").unwrap();
    assert_eq!(user.role, "admin");

    post(
        &client,
        "library/roots",
        &serde_json::json!({"path": server.music}),
    );
    post(&client, "scans", &serde_json::json!({}));
    let mut tracks = 0;
    for _ in 0..200 {
        tracks = client.get_json("library/stats").unwrap()["tracks"]
            .as_i64()
            .unwrap();
        if tracks > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(tracks, 1);

    let albums = client.get_json("albums?sort=title").unwrap();
    let album_id = albums["items"][0]["id"].as_i64().unwrap();
    let album = client.get_json(&format!("albums/{album_id}")).unwrap();
    let track_id = album["tracks"][0]["id"].as_i64().unwrap();

    let file = std::fs::read(server.music.join("Artist/Album/01.flac")).unwrap();
    let mut stream = client.stream(track_id).unwrap();
    assert_eq!(stream.len(), file.len() as u64);
    // The read-ahead thread fetches while we wait.
    std::thread::sleep(Duration::from_millis(200));
    assert!(stream.buffered_ahead() > 256 * 1024, "nothing read ahead");
    let mut all = Vec::new();
    stream.read_to_end(&mut all).unwrap();
    assert!(all == file, "streamed bytes differ from the file");
    // Jump back to the start after reading to the end.
    stream.seek(SeekFrom::Start(3)).unwrap();
    let mut head = [0u8; 8];
    stream.read_exact(&mut head).unwrap();
    assert_eq!(head, file[3..11]);

    // Seek across a chunk boundary and read a short run.
    let at: usize = 256 * 1024 - 10;
    stream.seek(SeekFrom::Start(at as u64)).unwrap();
    let mut part = [0u8; 40];
    stream.read_exact(&mut part).unwrap();
    assert_eq!(part, file[at..at + 40]);
    stream.seek(SeekFrom::End(-4)).unwrap();
    let mut tail = Vec::new();
    stream.read_to_end(&mut tail).unwrap();
    assert_eq!(tail, file[file.len() - 4..]);

    // A missing track is the server's error, not a crash.
    assert!(matches!(
        client.stream(999_999),
        Err(ClientError::Server { status: 404, .. })
    ));

    client.logout();
    assert!(matches!(
        client.get_json("albums"),
        Err(ClientError::Server { .. } | ClientError::Unauthorized)
    ));
}
