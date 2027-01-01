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
            get(|uri: axum::http::Uri| async move {
                assert_eq!(uri.query(), Some("chromecast=false&accepts=audio%2Fflac"));
                Json(json!({"title":"Direct test","mime":"audio/flac","durationMs":10000}))
            }),
        )
        .route(
            "/api/v1/cast/tracks/1/audio",
            get(
                |method: Method, headers: HeaderMap, uri: axum::http::Uri| async move {
                    assert_eq!(uri.query(), Some("chromecast=false&accepts=audio%2Fflac"));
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
                },
            ),
        );
    tokio::spawn(async move {
        let _ = axum::serve(server, app).await;
    });
    let client = Client::new(&format!("http://{addr}"))
        .unwrap()
        .with_token("test-credential");
    let r = Renderer::with_formats("http-get:*:audio/flac:*").await;
    let instance = Instance::new(
        std::sync::Weak::new(),
        r.device.clone(),
        Some(client),
        None,
        None,
    )
    .await
    .unwrap();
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
    let retried = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let gate = (retried.clone(), release.clone());
    let router = Router::new().route(
        "/api/v1/tracks/1/stream",
        get(move |headers: HeaderMap| {
            let incomplete = first.swap(false, Ordering::Relaxed);
            let (second, finish) = gate.clone();
            async move {
                if !incomplete {
                    second.notify_one();
                    finish.notified().await;
                }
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
    tokio::time::timeout(std::time::Duration::from_secs(5), retried.notified())
        .await
        .unwrap();
    // A truncated response retries on its own. Nothing is published until
    // the complete replacement passes verification.
    assert!(downloads.file(1).is_none());
    assert_eq!(
        downloads.snapshot(&account).unwrap()["entries"][0]["state"],
        "downloading"
    );
    release.notify_one();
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
    let instance = Instance::new(
        std::sync::Weak::new(),
        r.device.clone(),
        Some(client),
        Some(downloads),
        None,
    )
    .await
    .unwrap();
    assert_receiver_audio(&instance, &r, addr).await;
    // A server station can still draw from completed downloads without
    // contacting the now disconnected upstream.
    let radio = instance
        .host
        .control(Control {
            pause_history: false,
            session_id: None,
            revision: None,
            command: Command::Radio {
                station: tonearm_core::radio::Station::from_track(1, 50).unwrap(),
            },
        })
        .await
        .unwrap();
    assert_eq!(radio.queue, [1]);
    assert!(radio.radio.is_some());
}

async fn assert_receiver_audio(instance: &Instance, r: &Renderer, addr: SocketAddr) {
    let snap = instance
        .host
        .control(Control {
            pause_history: false,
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
    assert_eq!(url.rsplit('.').next(), Some("flac"));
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
            pause_history: false,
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

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn direct_sonos_rejection_retries_with_a_local_pcm_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("music");
    std::fs::create_dir(&root).unwrap();
    let samples = tonearm_engine::testing::signal(96_000, 2, 16, 10);
    tonearm_engine::testing::write_flac(&root.join("song.flac"), 48_000, 16, 2, &samples);
    let lib = crate::device::Library::open(&dir.path().join("index"), || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    let id = lib
        .get(&format!("library/folders/tracks?root={root_id}"))
        .unwrap()[0]["id"]
        .as_i64()
        .unwrap();
    let r = Renderer::sonos("RINCON_SHELF", "").await;
    r.reject_metadata();
    let instance = Instance::new(
        std::sync::Weak::new(),
        r.device.clone(),
        None,
        None,
        Some(lib),
    )
    .await
    .unwrap();
    let snapshot = instance
        .host
        .control(Control {
            pause_history: false,
            session_id: None,
            revision: None,
            command: Command::Load {
                ids: vec![id],
                index: 0,
            },
        })
        .await
        .unwrap();
    let output = snapshot.audio_output.unwrap();
    assert_eq!(output.codec, "PCM");
    assert_eq!(output.bit_depth, Some(16));
    assert_eq!(snapshot.load_id, Some(1));
    let url = r.url();
    assert_eq!(url.rsplit('.').next(), Some("wav"));
    assert_eq!(r.metadata(), "");
    tokio::task::spawn_blocking(move || {
        let mut res = ureq::get(&url).header("Range", "bytes=0-3").call().unwrap();
        assert_eq!(res.status(), 206);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "audio/wav");
        assert_eq!(res.body_mut().read_to_vec().unwrap(), b"RIFF");
    })
    .await
    .unwrap();
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn direct_receiver_pulls_a_picked_file_and_a_cue_segment_without_a_server() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("music");
    std::fs::create_dir(&root).unwrap();
    let samples = tonearm_engine::testing::signal(96_000, 2, 16, 10);
    let file = root.join("disc.flac");
    tonearm_engine::testing::write_flac(&file, 48_000, 16, 2, &samples);
    let lib = crate::device::Library::open(&dir.path().join("index"), || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    let renderer = Renderer::start().await;
    let instance = Instance::new(
        std::sync::Weak::new(),
        renderer.device.clone(),
        None,
        None,
        Some(lib.clone()),
    )
    .await
    .unwrap();
    for cut in [false, true] {
        if cut {
            std::fs::write(root.join("disc.cue"),"FILE \"disc.flac\" WAVE\nTRACK 01 AUDIO\n INDEX 01 00:00:00\nTRACK 02 AUDIO\n INDEX 01 00:01:00\n").unwrap();
            lib.index_fixture(&root);
        }
        let tracks = lib
            .get(&format!("library/folders/tracks?root={root_id}"))
            .unwrap();
        let id = tracks[usize::from(cut)]["id"].as_i64().unwrap();
        instance
            .host
            .control(Control {
                pause_history: false,
                session_id: None,
                revision: None,
                command: Command::Load {
                    ids: vec![id],
                    index: 0,
                },
            })
            .await
            .unwrap();
        let url = renderer.url();
        let original = std::fs::read(&file).unwrap();
        tokio::task::spawn_blocking(move || {
            let head = ureq::head(&url).call().unwrap();
            let len = head.headers()[header::CONTENT_LENGTH]
                .to_str()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            assert_eq!(
                len,
                if cut {
                    44 + 48_000 * 2 * 2
                } else {
                    original.len()
                }
            );
            let mut response = ureq::get(&url)
                .header("Range", "bytes=0-15")
                .call()
                .unwrap();
            assert_eq!(response.status(), 206);
            assert_eq!(
                response.headers()[header::CONTENT_RANGE],
                format!("bytes 0-15/{len}")
            );
            let bytes = response.body_mut().read_to_vec().unwrap();
            if cut {
                assert_eq!(&bytes[..4], b"RIFF");
            } else {
                assert_eq!(bytes, &original[..16]);
            }
            assert!(matches!(
                ureq::get(&url)
                    .header("Range", &format!("bytes={len}-"))
                    .call(),
                Err(ureq::Error::StatusCode(416))
            ));
        })
        .await
        .unwrap();
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[tokio::test]
async fn device_cast_serves_only_the_granted_cover_without_a_server() {
    use tonearm_library::testing::{FixtureTags, png, write_wav};
    let temp = tempfile::tempdir().unwrap();
    let music = temp.path().join("music");
    std::fs::create_dir(&music).unwrap();
    let tags = FixtureTags {
        title: "First",
        artist: "Singer",
        album: "Album",
        ..FixtureTags::default()
    };
    write_wav(&music.join("song.wav"), &tags, 48000, 16, 48000, None);
    std::fs::write(music.join("cover.png"), png(12, 12, [11, 22, 33])).unwrap();
    let library = crate::device::Library::open(&temp.path().join("index"), || {}).unwrap();
    let root = library.index_fixture(&music);
    let id = library
        .get(&format!("library/folders/tracks?root={root}"))
        .unwrap()[0]["id"]
        .as_i64()
        .unwrap();
    let local = Arc::new(local_media::Source::new(library));
    let (desc, asset) = local
        .prepare(
            id,
            true,
            &Policy::default(),
            Normalization::default(),
            GainContext::Queue([None, None]),
            None,
        )
        .unwrap();
    assert_eq!(desc.metadata.artist, "Singer");
    assert_eq!(desc.metadata.album, "Album");
    let device = Device {
        id: "tv".into(),
        name: "TV".into(),
        address: "127.0.0.1:8009".into(),
        protocol: Protocol::Chromecast,
        audio_only: false,
    };
    let grants = Arc::new(Grants::default());
    let grant = grants
        .for_device(id, &device, &desc.mime, desc.metadata, None)
        .unwrap();
    local.attach(&grant, asset);
    let key = grant.url("").rsplit('/').next().unwrap().to_string();
    let relay = Relay {
        chromecast: true,
        local: Some(local),
        downloads: None,
        grants,
        client: None,
        readers: Arc::new(Semaphore::new(0)),
        displays: Arc::new(Semaphore::new(1)),
    };
    let get = || cover(State(relay.clone()), Path(key.clone()));
    let response = get().await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/jpeg");
    drop(grant);
    assert_eq!(get().await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn direct_receiver_pulls_generated_ranges_offline_without_music_files() {
    use std::io::{Read, Seek, SeekFrom};
    use tonearm_core::ambient::{Mix, Wave};
    let temp = tempfile::tempdir().unwrap();
    let lib = crate::device::Library::open(temp.path(), || {}).unwrap();
    let mut mix = Mix {
        rain: 45,
        pink: 25,
        minutes: 360,
        ..Mix::default()
    };
    mix.settings.quality = tonearm_core::ambient::Quality::Ultra;
    mix.settings.rain.drips = 75;
    mix.settings.layers.river = Some(tonearm_core::ambient::catalogue::River::default());
    let id = lib
        .remember_ambient(&tonearm_core::ambient::Preset {
            name: "Rainfall".into(),
            mix: mix.clone(),
        })
        .unwrap();
    let metadata = lib.get(&format!("tracks/{id}")).unwrap();
    assert_eq!(metadata["ambient"]["rain"], 45);
    let renderer = Renderer::with_formats("http-get:*:audio/wav:*").await;
    let instance = Instance::new(
        std::sync::Weak::new(),
        renderer.device.clone(),
        None,
        None,
        Some(lib),
    )
    .await
    .unwrap();
    let status = instance
        .host
        .control(Control {
            pause_history: false,
            session_id: None,
            revision: None,
            command: Command::Load {
                ids: vec![id],
                index: 0,
            },
        })
        .await
        .unwrap();
    let audio = status.audio_output.unwrap();
    assert_eq!(audio.codec, "PCM");
    assert_eq!(
        (audio.sample_rate, audio.bit_depth),
        (Some(48_000), Some(16))
    );
    let url = renderer.url();
    tokio::task::spawn_blocking(move || {
        let mut wave = Wave::new(mix).unwrap();
        let head = ureq::head(&url).call().unwrap();
        assert_eq!(
            head.headers()[header::CONTENT_LENGTH],
            wave.byte_len().to_string()
        );
        wave.seek(SeekFrom::Start(4_000_000_001)).unwrap();
        let mut expected = [0; 1024];
        wave.read_exact(&mut expected).unwrap();
        let mut res = ureq::get(&url)
            .header("Range", "bytes=4000000001-4000001024")
            .call()
            .unwrap();
        assert_eq!(res.status(), 206);
        assert_eq!(res.body_mut().read_to_vec().unwrap(), expected);
    })
    .await
    .unwrap();
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[tokio::test]
async fn direct_device_cast_normalizes_once_and_keeps_seek_ranges_stable() {
    use tonearm_core::loudness::NormalizationMode;
    use tonearm_core::sound::SoundStore;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("music");
    std::fs::create_dir(&root).unwrap();
    let samples: Vec<_> = (0..96_000)
        .map(|i| if i % 96 < 48 { 12000 } else { -12000 })
        .collect();
    tonearm_engine::testing::write_wav(&root.join("tone.wav"), 48000, 16, 2, &samples);
    let lib = crate::device::Library::open(&dir.path().join("index"), || {}).unwrap();
    lib.index_fixture(&root);
    lib.set_measurement(true);
    for _ in 0..250 {
        if lib.get("tracks/-1").unwrap()["loudness"]["trackLufs"].is_number() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let renderer = Renderer::start().await;
    let instance = Instance::new(
        std::sync::Weak::new(),
        renderer.device.clone(),
        None,
        None,
        Some(lib),
    )
    .await
    .unwrap();
    instance.apply_sound(&SoundStore {
        normalization: Normalization {
            mode: NormalizationMode::Track,
            ..Normalization::default()
        },
        ..SoundStore::default()
    });
    let state = instance
        .host
        .control(Control {
            pause_history: false,
            session_id: None,
            revision: None,
            command: Command::Load {
                ids: vec![-1],
                index: 0,
            },
        })
        .await
        .unwrap();
    let gain = state.audio_output.unwrap().normalization.unwrap();
    assert!(gain.gain_milli_db < 0);
    let url = renderer.url();
    instance.apply_sound(&SoundStore::default());
    tokio::task::spawn_blocking(move || {
        let mut res = ureq::get(&url)
            .header("Range", "bytes=44-47")
            .call()
            .unwrap();
        assert_eq!(res.status().as_u16(), 206);
        let bytes = res.body_mut().read_to_vec().unwrap();
        let sample = i16::from_le_bytes([bytes[0], bytes[1]]);
        assert!((f64::from(sample) - 12000.0 * gain.linear()).abs() < 2.0);
    })
    .await
    .unwrap();
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn direct_device_radio_without_server_uses_native_library_and_renderer() {
    use tonearm_core::radio::Station;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("music");
    std::fs::create_dir(&root).unwrap();
    let signal = tonearm_engine::testing::signal(48_000, 2, 16, 10);
    for n in 1..=4 {
        tonearm_engine::testing::write_flac(
            &root.join(format!("{n}.flac")),
            48_000,
            16,
            2,
            &signal,
        );
    }
    let lib = crate::device::Library::open(&dir.path().join("index"), || {}).unwrap();
    lib.index_fixture(&root);
    let id = lib.get("tracks/random").unwrap()[0]["id"].as_i64().unwrap();
    let r = Renderer::with_formats("http-get:*:audio/flac:*").await;
    let instance = Instance::new(
        std::sync::Weak::new(),
        r.device.clone(),
        None,
        None,
        Some(lib),
    )
    .await
    .unwrap();
    let run = |command| {
        instance.host.control(Control {
            pause_history: false,
            session_id: None,
            revision: None,
            command,
        })
    };
    let status = run(Command::Radio {
        station: Station::from_track(id, 85).unwrap(),
    })
    .await
    .unwrap();
    assert_eq!(status.queue.len(), 4);
    assert_eq!(status.queue[0], id);
    assert!(status.queue.iter().all(|i| *i < 0));
    assert_eq!(status.radio.unwrap().discovery, 85);
    assert_eq!(r.loads(), 1);
    let url = r.url();
    tokio::task::spawn_blocking(move || {
        let mut res = ureq::get(&url).header("Range", "bytes=0-3").call().unwrap();
        assert_eq!(res.body_mut().read_to_vec().unwrap(), b"fLaC");
    })
    .await
    .unwrap();
    assert!(run(Command::Stop).await.unwrap().radio.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn direct_cast_hides_the_authenticated_mix_and_forwards_pcm_ranges() {
    const KEY: &str = "abcdefghijklmnopqrstuv0123456789";
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = server.local_addr().unwrap();
    let app = Router::new()
        .route(
            "/api/v1/cast/mixes",
            axum::routing::post(
                |headers: HeaderMap, Json(req): Json<blend::Request>| async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer test-credential");
                    assert!(req.crossfade.smart);
                    assert_eq!(req.ids, [1, 2]);
                    assert_eq!(req.next, None);
                    Json(json!({"key":KEY,"parts":[
                        {"id":1,"durationMs":32000,"overlapMs":0,"smart":false},
                        {"id":2,"durationMs":58000,"overlapMs":5150,"smart":true}
                    ]}))
                },
            ),
        )
        .route(
            "/api/v1/cast/tracks/1/audio",
            get(|headers: HeaderMap, uri: axum::http::Uri| async move {
                assert_eq!(headers[header::AUTHORIZATION], "Bearer test-credential");
                assert_eq!(uri.query().unwrap(), format!("mix={KEY}"));
                assert_eq!(headers[header::RANGE], "bytes=0-3");
                Response::builder()
                    .status(206)
                    .header(header::CONTENT_TYPE, "audio/wav")
                    .header(header::CONTENT_RANGE, "bytes 0-3/16291244")
                    .body(Body::from("RIFF"))
                    .unwrap()
            }),
        );
    tokio::spawn(async move {
        let _ = axum::serve(server, app).await;
    });
    let client = Client::new(&format!("http://{addr}"))
        .unwrap()
        .with_token("test-credential");
    let r = Renderer::with_formats("http-get:*:audio/wav:*").await;
    let instance = Instance::new(
        std::sync::Weak::new(),
        r.device.clone(),
        Some(client),
        None,
        None,
    )
    .await
    .unwrap();
    instance.apply_sound(&tonearm_core::sound::SoundStore {
        crossfade: Crossfade {
            enabled: true,
            seconds: 6,
            smart: true,
        },
        ..Default::default()
    });
    let snap = instance
        .host
        .control(Control {
            pause_history: false,
            session_id: None,
            revision: None,
            command: Command::Load {
                ids: vec![1, 2, -3],
                index: 0,
            },
        })
        .await
        .unwrap();
    let part = snap.transition.unwrap();
    assert!(part.smart);
    assert_eq!((part.id, part.overlap_ms), (2, 5150));
    let url = r.url();
    assert_eq!(url.rsplit('.').next(), Some("wav"));
    assert!(!url.contains(KEY));
    assert!(!url.contains("test-credential"));
    instance.apply_sound(&tonearm_core::sound::SoundStore::default());
    tokio::task::spawn_blocking(move || {
        let mut res = ureq::get(&url).header("Range", "bytes=0-3").call().unwrap();
        assert_eq!(res.status(), 206);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "audio/wav");
        assert_eq!(res.body_mut().read_to_string().unwrap(), "RIFF");
    })
    .await
    .unwrap();
}
