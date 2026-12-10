use super::*;
use axum::Json;
use serde_json::json;
use tonearm_cast::testing::Renderer;

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn direct_receiver_pulls_ranges_from_the_app_with_private_upstream_auth() {
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = server.local_addr().unwrap();
    let app = Router::new()
        .route(
            "/api/v1/cast/tracks/1",
            get(|| async {
                Json(json!({"title":"Direct test","mime":"audio/flac","durationMs":10000}))
            }),
        )
        .route(
            "/api/v1/cast/tracks/1/audio",
            get(|method: Method, headers: HeaderMap| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer test-credential");
                let res = Response::builder().header(header::CONTENT_TYPE, "audio/flac");
                if method == Method::HEAD {
                    return res
                        .header(header::CONTENT_LENGTH, "8")
                        .body(Body::empty())
                        .unwrap();
                }
                assert_eq!(headers[header::RANGE], "bytes=3-5");
                res.status(206)
                    .header(header::CONTENT_RANGE, "bytes 3-5/8")
                    .body(Body::from("345"))
                    .unwrap()
            }),
        );
    tokio::spawn(async move {
        let _ = axum::serve(server, app).await;
    });
    let client = Client::new(&format!("http://{addr}"))
        .unwrap()
        .with_token("test-credential");
    let r = Renderer::start().await;
    let instance = Instance::new(r.device.clone(), client, None).await.unwrap();
    assert_receiver_audio(&instance, &r, addr).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn incomplete_download_retries_then_casts_ranges_with_the_server_offline() {
    use std::{
        convert::Infallible,
        sync::atomic::{AtomicBool, Ordering},
    };
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = server.local_addr().unwrap();
    let first = Arc::new(AtomicBool::new(true));
    let router = Router::new().route(
        "/api/v1/tracks/1/stream",
        get(move |headers: HeaderMap| {
            let incomplete = first.swap(false, Ordering::Relaxed);
            async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer test-credential");
                let part = if incomplete { "01" } else { "01234567" };
                Body::from_stream(stream::once(async move {
                    Ok::<_, Infallible>(Bytes::from_static(part.as_bytes()))
                }))
            }
        }),
    );
    let source = tokio::spawn(async move { axum::serve(server, router).await });
    let base = format!("http://{addr}");
    let client = Client::new(&base).unwrap().with_token("test-credential");
    let dir = tempfile::tempdir().unwrap();
    let downloads = crate::downloads::Downloads::open(
        dir.path(),
        client.clone(),
        "listener",
        Arc::new(|_, _| {}),
    );
    let account = json!([base, "listener"]).to_string();
    let action = |payload| {
        downloads
            .apply(&account, serde_json::from_value(payload).unwrap())
            .unwrap();
    };
    action(
        json!({"kind":"add","info":{"kind":"track","key":"track:1","title":"Offline cast","subtitle":"","artworkId":null,"seed":"1"},"tracks":[{"id":1,"title":"Offline cast","fileName":"song.flac","fileSize":8,"durationMs":10000,"format":{"codec":"FLAC","sampleRate":96000,"channels":2}}]}),
    );
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while downloads.snapshot(&account).unwrap()["entries"][0]["state"] != "failed" {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(downloads.file(1).is_none());
    action(json!({"kind":"retry","key":"track:1"}));
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while downloads.file(1).is_none() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    source.abort();
    assert!(source.await.unwrap_err().is_cancelled());
    let r = Renderer::start().await;
    let instance = Instance::new(r.device.clone(), client, Some(downloads))
        .await
        .unwrap();
    assert_receiver_audio(&instance, &r, addr).await;
}

async fn assert_receiver_audio(instance: &Instance, r: &Renderer, addr: SocketAddr) {
    let snap = instance
        .host
        .control(Control {
            session_id: None,
            revision: None,
            command: Command::Load {
                ids: vec![1],
                index: 0,
            },
        })
        .await
        .unwrap();
    assert_eq!(snap.state, tonearm_cast::State::Playing);
    let url = r.url();
    assert!(!url.contains(&addr.to_string()));
    assert!(!url.contains("test-credential"));
    let fetch = url.clone();
    tokio::task::spawn_blocking(move || {
        assert_eq!(
            ureq::head(&fetch).call().unwrap().headers()[header::CONTENT_LENGTH],
            "8"
        );
        let mut res = ureq::get(&fetch)
            .header("Range", "bytes=3-5")
            .call()
            .unwrap();
        assert_eq!(res.status(), 206);
        assert_eq!(res.headers()[header::CONTENT_RANGE], "bytes 3-5/8");
        assert_eq!(res.body_mut().read_to_string().unwrap(), "345");
    })
    .await
    .unwrap();
    instance
        .host
        .control(Control {
            session_id: None,
            revision: None,
            command: Command::Stop,
        })
        .await
        .unwrap();
    tokio::task::spawn_blocking(move || {
        assert!(matches!(
            ureq::get(&url).call(),
            Err(ureq::Error::StatusCode(404))
        ));
    })
    .await
    .unwrap();
}
