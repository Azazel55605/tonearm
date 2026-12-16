//! The native queue reader against an authenticated loopback stream. No
//! provider account or bundled media fixtures are necessary.
use super::*;
use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    routing::{get, put},
};
use std::sync::atomic::AtomicUsize;
use tonearm_engine::Decoder;

const FIRST: i64 = 1 << 50;

#[test]
fn provider_audio_decodes_through_the_native_queue() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut routes = Router::new().route(
        "/api/v1/providers/ytmusic/account",
        put(|| async { StatusCode::NO_CONTENT }),
    );
    let opens = Arc::new(AtomicUsize::new(0));
    let formats = [
        ("m4a", "audio/mp4"),
        ("mp3", "audio/mpeg"),
        ("aac", "audio/aac"),
    ];
    for (offset, (ext, mime)) in formats.iter().copied().enumerate() {
        let path = dir.path().join(format!("test.{ext}"));
        let mut cmd = std::process::Command::new("ffmpeg");
        cmd.args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=880:sample_rate=44100:duration=2",
            "-ac",
            "2",
        ]);
        if ext == "m4a" {
            cmd.args(["-movflags", "+faststart"]);
        }
        let Ok(result) = cmd.arg(&path).status() else {
            assert!(std::env::var_os("CI").is_none(), "ffmpeg is required in CI");
            return;
        };
        assert!(result.success());
        let bytes = fs::read(path).unwrap();
        let id = FIRST + i64::try_from(offset).unwrap();
        let count = opens.clone();
        routes = routes.route(
            &format!("/api/v1/tracks/{id}/stream"),
            get(move |headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], "Bearer local-test");
                assert!(!headers.contains_key("range"));
                count.fetch_add(1, Ordering::Relaxed);
                (
                    [
                        ("content-type", mime),
                        ("accept-ranges", if ext == "m4a" { "bytes" } else { "none" }),
                        ("x-tonearm-bitrate", "256"),
                    ],
                    bytes,
                )
            }),
        );
    }
    let url = rt.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, routes).await });
        format!("http://{addr}")
    });
    let config = serde_json::json!({"url":url,"token":"local-test","user":{"id":1,"username":"fixture","role":"user"}});
    fs::write(dir.path().join("server.json"), config.to_string()).unwrap();
    let server = Server::load(dir.path());
    assert!(
        server
            .send(
                "PUT",
                "providers/ytmusic/account",
                Some(&serde_json::json!({"quality":"high"}))
            )
            .unwrap()
            .is_null()
    );
    for path in [
        "providers/ytmusic/login",
        "providers/ytmusic",
        "providers/ytmusic/account?unused=1",
    ] {
        assert!(server.send("PUT", path, None).is_err());
    }
    for n in 0..3 {
        let opener = server
            .track(FIRST + n, if n == 0 { "test.m4a" } else { "test.radio" })
            .unwrap();
        let reader = opener.open().unwrap();
        assert_eq!(reader.is_seekable(), n == 0);
        assert_eq!(reader.byte_len().is_some(), n == 0);
        let mut decoder = Decoder::open_stream(reader, opener.extension().as_deref()).unwrap();
        assert!(decoder.next_block().unwrap().is_some());
        if n == 0 {
            assert!(opener.describe().contains("256 kbps"));
            decoder.seek(44_100).unwrap();
        } else {
            assert!(opener.live());
        }
        while decoder.next_block().unwrap().is_some() {}
        assert!(decoder.position() >= 85_000);
    }
    assert_eq!(opens.load(Ordering::Relaxed), 3);
}
