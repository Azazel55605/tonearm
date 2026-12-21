use super::fixture::{accept_receiver, frame, reply};
use super::*;
use crate::Grants;
use std::net::TcpListener;

pub(crate) fn answer_status(kind: &'static str) -> (SocketAddr, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = std::thread::spawn(move || {
        let mut stream = accept_receiver(&listener);
        assert_eq!(frame(&mut stream).1["type"], "CONNECT");
        let (f, body) = frame(&mut stream);
        assert_eq!(f.namespace, RECEIVER);
        assert_eq!(body["type"], "GET_STATUS");
        reply(
            &mut stream,
            &f,
            RECEIVER,
            &json!({"type":kind, "requestId":body["requestId"], "status":{}}),
        );
    });
    (addr, handle)
}

#[test]
fn default_receiver_tls_playback_and_finished_event() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let device = std::thread::spawn(move || {
        let mut stream = accept_receiver(&listener);
        let mut loaded = String::new();
        let mut app = false;
        for expected in [
            "CONNECT",
            "GET_STATUS",
            "LAUNCH",
            "CONNECT",
            "LOAD",
            "PAUSE",
            "SEEK",
            "PLAY",
            "SET_VOLUME",
            "SET_VOLUME",
            "GET_STATUS",
        ] {
            let (f, body) = frame(&mut stream);
            assert_eq!(body["type"], expected);
            if expected == "CONNECT" {
                continue;
            }
            if expected == "LAUNCH" {
                app = true;
            }
            let mut answer = if f.namespace == RECEIVER {
                let volume = if expected == "SET_VOLUME" {
                    if body["volume"]["muted"] == true {
                        assert_eq!(body["volume"], json!({"muted":true}));
                        json!({"level":0.4,"muted":true})
                    } else {
                        assert_eq!(body["volume"], json!({"level":0.4}));
                        json!({"level":0.4,"muted":false})
                    }
                } else {
                    json!({"level":0.275,"muted":false})
                };
                json!({"type":"RECEIVER_STATUS","status":{"volume":volume,"applications":if app{json!([{"appId":APP,"transportId":"receiver-app"}])}else{json!([])}}})
            } else {
                assert_eq!(f.destination, "receiver-app");
                if expected == "LOAD" {
                    loaded = body["media"]["contentId"].as_str().unwrap().to_owned();
                    assert_eq!(body["media"]["contentType"], "audio/flac");
                    reply(&mut stream, &f, HEARTBEAT, &json!({"type":"PING"}));
                    assert_eq!(frame(&mut stream).1["type"], "PONG");
                } else if expected == "GET_STATUS" {
                    reply(
                        &mut stream,
                        &f,
                        MEDIA,
                        &json!({"type":"MEDIA_STATUS","requestId":0,"status":[{"mediaSessionId":42,"playerState":"IDLE","idleReason":"FINISHED"}]}),
                    );
                } else {
                    assert_eq!(body["mediaSessionId"], 42);
                }
                if expected == "SEEK" {
                    assert_eq!(body["currentTime"], 2.5);
                }
                json!({"type":"MEDIA_STATUS","status":if expected=="GET_STATUS"{json!([])}else{json!([{"mediaSessionId":42,"media":{"contentId":loaded},"playerState":"PLAYING"}])}})
            };
            answer["requestId"] = body["requestId"].clone();
            reply(&mut stream, &f, &f.namespace, &answer);
        }
    });
    let grant = Arc::new(Grants::default()).issue(7).unwrap();
    let item = Media {
        live: false,
        url: grant.url("http://127.0.0.1"),
        grant,
        title: "Cast test".into(),
        mime: "audio/flac".into(),
        duration_ms: 12000,
    };
    let mut sender = Connection::connect(addr).unwrap();
    sender.load(&item).unwrap();
    assert_eq!(sender.volume, (Some(28), Some(false)));
    sender.control("PAUSE", None).unwrap();
    sender.control("SEEK", Some(2500)).unwrap();
    sender.control("PLAY", None).unwrap();
    sender.set_volume(40).unwrap();
    assert_eq!(sender.volume, (Some(40), Some(false)));
    sender.set_mute(true).unwrap();
    assert_eq!(sender.volume, (Some(40), Some(true)));
    assert!(matches!(
        sender.observe(&item.url).unwrap(),
        Observation::Finished
    ));
    device.join().unwrap();
}

#[test]
fn fixed_or_unknown_cast_volume_has_no_slider() {
    assert_eq!(
        receiver_volume(&json!({"controlType":"fixed","level":1.0,"muted":false})),
        (None, None)
    );
    assert_eq!(receiver_volume(&json!({"level":9.0})), (None, None));
}

fn tv(grants: &Arc<Grants>, audio_only: bool) -> Media {
    let device = crate::Device {
        id: "cast:tv".into(),
        name: "TV".into(),
        protocol: crate::Protocol::Chromecast,
        address: "127.0.0.1:8009".into(),
        audio_only,
    };
    let grant = grants
        .for_device(
            7,
            &device,
            "audio/flac",
            crate::CastMetadata {
                artist: "Artist".into(),
                album: "Album".into(),
                artwork_id: Some(12),
            },
            Some(Arc::new(Room { dash: false })),
        )
        .unwrap();
    Media {
        live: false,
        url: format!("{}?chromecast=true", grant.url("http://nas/music")),
        grant,
        title: "Cast test".into(),
        mime: "audio/flac".into(),
        duration_ms: 12500,
    }
}

#[derive(Debug)]
struct Room {
    dash: bool,
}

impl crate::Video for Room {
    fn output(&self) -> crate::VideoOutput {
        crate::VideoOutput {
            delivery: None,
            dash: self.dash,
            hls_fmp4: false,
            width: if self.dash { 3840 } else { 1920 },
            height: if self.dash { 2160 } else { 1080 },
            fps: 60,
            encoder: crate::VideoEncoder::Nvenc,
        }
    }
    fn mode(&self) -> crate::VideoMode {
        crate::VideoMode::ListeningRoom
    }
    fn fallback(&self) -> Option<Arc<dyn crate::Video>> {
        self.dash
            .then(|| Arc::new(Room { dash: false }) as Arc<dyn crate::Video>)
    }
    fn segments(&self) -> u64 {
        1
    }
    fn playlist(&self) -> String {
        unreachable!()
    }
    fn fragment(
        &self,
        _: u64,
        _: crate::SegmentKind,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + '_>> {
        unreachable!()
    }
}

#[tokio::test]
async fn stalled_or_rejected_uhd_retries_hls_without_replacing_the_queue() {
    for rejected in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let receiver = crate::Device {
            id: "cast:tv".into(),
            name: "TV".into(),
            protocol: crate::Protocol::Chromecast,
            address: listener.local_addr().unwrap().to_string(),
            audio_only: false,
        };
        let fixture = std::thread::spawn(move || {
            let mut socket = accept_receiver(&listener);
            let mut loads = 0;
            let mut polls = 0;
            let mut url = Value::Null;
            loop {
                let (frame, body) = frame(&mut socket);
                let mut answer = match body["type"].as_str().unwrap() {
                    "CONNECT" => continue,
                    "GET_STATUS" if frame.namespace == RECEIVER => {
                        json!({"type":"RECEIVER_STATUS","status":{"applications":[{"appId":APP,"transportId":"tv"}]}})
                    }
                    "LOAD" | "GET_STATUS" => {
                        if body["type"] == "LOAD" {
                            loads += 1;
                            let m = &body["media"];
                            if loads == 1 {
                                assert_eq!(m["contentType"], "application/dash+xml");
                                assert!(m.get("hlsSegmentFormat").is_none());
                                if rejected {
                                    reply(
                                        &mut socket,
                                        &frame,
                                        MEDIA,
                                        &json!({"type":"LOAD_FAILED","requestId":body["requestId"]}),
                                    );
                                    continue;
                                }
                            } else {
                                assert_eq!(loads, 2);
                                assert_eq!(m["contentType"], "application/x-mpegURL");
                                assert_eq!(m["hlsVideoSegmentFormat"], "mpeg2_ts");
                            }
                            url = m["contentId"].clone();
                        } else {
                            polls += 1;
                        }
                        let state = if loads == 1 && polls < 2 {
                            "BUFFERING"
                        } else {
                            "PLAYING"
                        };
                        let time = if loads == 1 { 0 } else { 2 };
                        json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":loads,"media":{"contentId":url},"playerState":state,"currentTime":time}]})
                    }
                    _ => panic!("unexpected message {body}"),
                };
                answer["requestId"] = body["requestId"].clone();
                reply(&mut socket, &frame, &frame.namespace, &answer);
                if frame.namespace == MEDIA && loads == 2 && body["type"] == "GET_STATUS" {
                    break;
                }
            }
        });
        let grants = Arc::new(Grants::default());
        let host = crate::Host::new(
            receiver,
            Arc::new(move |_, _, _, _| {
                let item = tv(&grants, false);
                *item.grant.video() = Some(Arc::new(Room { dash: true }));
                Ok(item)
            }),
        )
        .unwrap();
        let loaded = host
            .control(crate::Control {
                session_id: None,
                revision: None,
                pause_history: false,
                command: crate::Command::Load {
                    ids: vec![7, 8],
                    index: 0,
                },
            })
            .await
            .unwrap();
        assert_eq!(loaded.video_output.unwrap().dash, !rejected);
        let deadline = Instant::now() + Duration::from_secs(22);
        while host.snapshot().position_ms != 2000 {
            assert!(Instant::now() < deadline, "{:?}", host.snapshot());
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_recovered(&host.snapshot(), &loaded, rejected);
        fixture.join().unwrap();
    }
}

fn assert_recovered(recovered: &crate::Snapshot, loaded: &crate::Snapshot, rejected: bool) {
    let note = recovered.playback_note.as_deref().unwrap();
    assert!(note.contains("2160p60 DASH"));
    assert!(note.contains(if rejected {
        "failed to load"
    } else {
        "stalled during startup"
    }));
    assert!(note.contains("No video request"));
    assert_eq!(recovered.queue, loaded.queue);
    assert_eq!(recovered.load_id, loaded.load_id);
    assert_eq!(recovered.video_output.unwrap().width, 1920);
    assert_eq!(recovered.video_mode, loaded.video_mode);
}

#[test]
fn video_failure_reports_the_http_stage_without_the_grant_url() {
    let grants = Arc::new(Grants::default());
    for (parts, expected) in [
        (vec![crate::Fetch::Playlist], "only the playlist"),
        (vec![crate::Fetch::Initialization], "MP4 initialization"),
        (
            vec![crate::Fetch::Audio, crate::Fetch::Video],
            "both video and audio",
        ),
    ] {
        let item = tv(&grants, false);
        for part in parts {
            grants.fetched(item.grant.key(), part);
        }
        item.grant.video_failure("failed to load");
        let note = item.grant.failure.get().unwrap();
        assert!(note.contains(expected));
        assert!(!note.contains(item.grant.key()));
    }
}

#[test]
fn display_assets_are_revoked_with_audio_and_speakers_skip_video() {
    let grants = Arc::new(Grants::default());
    let item = tv(&grants, false);
    let key = item.grant.key.clone();
    assert_eq!(grants.cover(&key), Some(12));
    assert!(grants.video(&key).is_some());
    drop(item);
    assert_eq!(grants.cover(&key), None);
    assert!(grants.video(&key).is_none());
    let speaker = tv(&grants, true);
    assert!(grants.video(&speaker.grant.key).is_none());
    assert_eq!(grants.cover(&speaker.grant.key), Some(12));
    assert_eq!(load_message(&speaker)["media"]["contentType"], "audio/flac");
    let upnp = grants.issue(7).unwrap();
    assert!(grants.cover(&upnp.key).is_none());
    assert!(grants.video(&upnp.key).is_none());
}

#[test]
fn default_receiver_video_reconnect_and_audio_fallback() {
    for rejected in [false, true] {
        let grants = Arc::new(Grants::default());
        let item = tv(&grants, false);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let url = item.url.clone();
        let base = item.grant.url("http://nas/music");
        let device = std::thread::spawn(move || {
            let video_url = format!("{base}/video/index.m3u8");
            let mut active = false;
            let mut audio = false;
            for step in 0..2 {
                let mut stream = accept_receiver(&listener);
                loop {
                    let (f, body) = frame(&mut stream);
                    let mut answer = match body["type"].as_str().unwrap() {
                        "CONNECT" => continue,
                        "GET_STATUS" | "LAUNCH" if f.namespace == RECEIVER => {
                            if body["type"] == "LAUNCH" {
                                assert_eq!(step, 0);
                                assert_eq!(body["appId"], APP);
                                active = true;
                            }
                            let apps = if active {
                                json!([{"appId":APP,"transportId":"tv"}])
                            } else {
                                json!([])
                            };
                            json!({"type":"RECEIVER_STATUS","status":{"applications":apps}})
                        }
                        "LOAD" | "GET_STATUS" if f.namespace == MEDIA => {
                            assert_eq!(f.destination, "tv");
                            let expected = if audio { &url } else { &video_url };
                            if step == 0 {
                                assert_eq!(body["type"], "LOAD");
                                let m = &body["media"];
                                assert_eq!(m["contentId"], *expected);
                                assert_eq!(m["duration"], 12.5);
                                assert_eq!(m["metadata"]["artist"], "Artist");
                                assert_eq!(
                                    m["metadata"]["images"][0]["url"],
                                    format!("{base}/cover")
                                );
                                assert!(m.get("customData").is_none());
                                if !audio && rejected {
                                    reply(
                                        &mut stream,
                                        &f,
                                        MEDIA,
                                        &json!({"type":"LOAD_FAILED","requestId":body["requestId"]}),
                                    );
                                    audio = true;
                                    continue;
                                }
                            } else {
                                assert_eq!(body["type"], "GET_STATUS");
                            }
                            json!({"type":"MEDIA_STATUS","status":[{"mediaSessionId":71,"media":{"contentId":expected},"playerState":"PLAYING","currentTime":4.5}]})
                        }
                        _ => panic!("unexpected message {body}"),
                    };
                    answer["requestId"] = body["requestId"].clone();
                    reply(&mut stream, &f, &f.namespace, &answer);
                    if f.namespace == MEDIA {
                        break;
                    }
                }
            }
        });
        Connection::connect(addr).unwrap().load(&item).unwrap();
        let mut reconnected = Connection::connect(addr).unwrap();
        assert!(matches!(
            reconnected.observe(&item.cast_url()).unwrap(),
            Observation::Playing(4500)
        ));
        assert_eq!(grants.video(&item.grant.key).is_none(), rejected);
        device.join().unwrap();
    }
}
