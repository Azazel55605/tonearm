//! The native queue reader against an authenticated loopback stream. No
//! provider account or bundled media fixtures are necessary.
use super::*;
use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post, put},
};
use std::sync::atomic::AtomicUsize;
use tonearm_engine::Decoder;

const FIRST: i64 = 1 << 50;

const FORMATS: [(&str, &str, bool); 7] = [
    ("m4a", "audio/mp4", false),
    ("mp3", "audio/mpeg", true),
    ("aac", "audio/aac", true),
    ("mp3", "audio/mpeg", false),
    ("flac", "audio/flac", false),
    ("wav", "audio/wav", false),
    ("caf", "audio/x-caf", false),
];

fn provider_routes(dir: &Path, opens: &Arc<AtomicUsize>) -> Option<Router> {
    let routes = Router::new().route(
        "/api/v1/providers/ytmusic/account",
        put(|| async { StatusCode::NO_CONTENT }),
    );
    let mut routes = routes.route(
        "/api/v1/providers/ambient/mix",
        post(|body: axum::Json<serde_json::Value>| async move { body }),
    );

    for (offset, (ext, mime, live)) in FORMATS.iter().copied().enumerate() {
        let path = dir.join(format!("{offset}.{ext}"));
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
        } else if ext == "caf" {
            cmd.args(["-c:a", "pcm_s24le"]);
        }
        let Ok(result) = cmd.arg(&path).status() else {
            assert!(std::env::var_os("CI").is_none(), "ffmpeg is required in CI");
            return None;
        };
        assert!(result.success());
        let bytes = fs::read(path).unwrap();
        let id = FIRST + i64::try_from(offset).unwrap();
        let count = opens.clone();
        routes = routes.route(
            &format!("/api/v1/tracks/{id}/stream"),
            get(move |headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], "Bearer local-test");
                // WAV and CAF readers can jump to the end to look for metadata.
                if let Some(range) = headers.get("range") {
                    assert!(matches!(ext, "wav" | "caf"));
                    let len = bytes.len();
                    let bounds = range.to_str().unwrap().strip_prefix("bytes=").unwrap();
                    let (first, last) = bounds.split_once('-').unwrap();
                    let (first, last) = (
                        first.parse::<usize>().unwrap(),
                        last.parse::<usize>().unwrap(),
                    );
                    return (
                        StatusCode::PARTIAL_CONTENT,
                        [
                            ("content-type", mime.to_owned()),
                            ("content-range", format!("bytes {first}-{last}/{len}")),
                        ],
                        bytes[first..=last].to_vec(),
                    )
                        .into_response();
                }
                count.fetch_add(1, Ordering::Relaxed);
                (
                    [
                        ("content-type", mime),
                        ("accept-ranges", if live { "none" } else { "bytes" }),
                        ("x-tonearm-bitrate", "256"),
                    ],
                    bytes,
                )
                    .into_response()
            }),
        );
    }
    Some(routes)
}

#[test]
fn provider_audio_decodes_through_the_native_queue() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let opens = Arc::new(AtomicUsize::new(0));
    let Some(routes) = provider_routes(dir.path(), &opens) else {
        return;
    };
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
    let mix = serde_json::json!({"name":"Calm","mix":{"ocean":50}});
    assert_eq!(
        server
            .send("POST", "providers/ambient/mix", Some(&mix))
            .unwrap(),
        mix
    );
    assert!(
        server
            .send("POST", "providers/ambient/mix/other", None)
            .is_err()
    );
    for (n, (ext, _, live)) in FORMATS.into_iter().enumerate() {
        let name = if live {
            "test.radio".into()
        } else {
            format!("test.{ext}")
        };
        let opener = server
            .track(FIRST + i64::try_from(n).unwrap(), &name)
            .unwrap();
        assert_eq!(opener.live(), live);
        let reader = opener.open().unwrap();
        assert_eq!(reader.is_seekable(), !live);
        assert_eq!(reader.byte_len().is_some(), !live);
        let mut decoder = Decoder::open_stream(reader, opener.extension().as_deref()).unwrap();
        assert!(decoder.next_block().unwrap().is_some());
        if !live {
            assert!(opener.describe().contains("256 kbps"));
            decoder.seek(44_100).unwrap();
        }
        while decoder.next_block().unwrap().is_some() {}
        assert!(decoder.position() >= 85_000);
    }
    assert_eq!(opens.load(Ordering::Relaxed), FORMATS.len());
}
