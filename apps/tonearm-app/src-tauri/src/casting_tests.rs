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
    let instance = Instance::new(r.device.clone(), client).await.unwrap();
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
