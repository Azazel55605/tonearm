use super::*;
use tonearm_cast::testing::Renderer;

// Exercise all admin routes against an idle receiver. Discovery is deliberately
// tested only as a listener so these tests never multicast onto the LAN.
async fn normalization_settings(s: &Server, admin: &str, listener: &str, id: i64) {
    let path = format!("/api/v1/cast/devices/{id}/normalization");
    let defaults = json!({"mode":"off","source":"measured","targetLufs":-18,"peakProtection":true});
    assert_eq!(s.get(&path, listener).await.json(), defaults);
    let mut desired =
        json!({"mode":"auto","source":"replayGain","targetLufs":-14,"peakProtection":false});
    for (token, status) in [(listener, StatusCode::FORBIDDEN), (admin, StatusCode::OK)] {
        assert_eq!(
            s.call("PUT", &path, Some(token), Some(desired.clone()), &[])
                .await
                .status,
            status
        );
    }
    assert_eq!(s.get(&path, listener).await.json(), desired);
    desired["targetLufs"] = json!(-9);
    assert_eq!(
        s.call("PUT", &path, Some(admin), Some(desired), &[])
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(s.get(&path, listener).await.json()["targetLufs"], -14);
    assert_eq!(
        s.call("PUT", &path, Some(admin), Some(defaults.clone()), &[])
            .await
            .json(),
        defaults
    );
}

async fn lighting_settings(s: &Server, admin: &str, listener: &str, id: i64) {
    let path = "/api/v1/lighting";
    assert_eq!(s.get(path, listener).await.status, StatusCode::FORBIDDEN);
    assert_eq!(
        s.call(
            "POST",
            "/api/v1/lighting/discover",
            Some(listener),
            None,
            &[]
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    let put = |token, body| s.call("PUT", path, Some(token), Some(body), &[]);
    let mut entry = json!({"address":"192.168.10.32","name":"Reading lamp","target":format!("receiver:{id}"),"mode":"reactive","delayMs":125,"brightness":60,"smoothing":45});
    let lights = json!([entry]);
    assert_eq!(
        put(listener, lights.clone()).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(put(admin, lights.clone()).await.json()["lights"], lights);
    entry["target"] = json!("receiver:424242");
    assert_eq!(
        put(admin, json!([entry])).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(s.get(path, admin).await.json()["lights"], lights);
    assert_eq!(put(admin, json!([])).await.json()["lights"], json!([]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn listeners_share_one_receiver_and_it_advances_after_the_starter_leaves() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let s = Server::at_port(port).await;
    let app = s.app.clone();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    for n in 1..=2 {
        testing::write_wav(
            &s.music.join(format!("{n}.wav")),
            &tags(&format!("Cast track {n}"), "Artist", "Album", n),
            44100,
            16,
            44100 * 4,
            None,
        );
    }
    let admin = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username":"admin","password":"correct horse"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    s.call(
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username":"listener","password":"another password","role":"user"})),
        &[],
    )
    .await;
    let listener = s
        .call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username":"listener","password":"another password"})),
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
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let ids = s.get("/api/v1/search?q=Cast", &admin).await.json()["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    let receiver = Renderer::start().await;
    let register = json!({"name":"Kitchen","address":receiver.device.address,"protocol":"upnp"});
    let devices = "/api/v1/cast/devices";
    assert_eq!(
        s.call(
            "POST",
            devices,
            Some(&listener),
            Some(register.clone()),
            &[]
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    let saved = s
        .call("POST", devices, Some(&admin), Some(register.clone()), &[])
        .await
        .json();
    assert_eq!(saved["device"]["name"], "Kitchen");
    assert_eq!(
        s.call("POST", devices, Some(&admin), Some(register), &[])
            .await
            .json()["id"],
        saved["id"]
    );
    let list = s.get(devices, &listener).await.json();
    assert_eq!(list.as_array().unwrap().len(), 1);
    let id = saved["id"].as_i64().unwrap();
    lighting_settings(&s, &admin, &listener, id).await;
    normalization_settings(&s, &admin, &listener, id).await;
    for (token, status) in [
        (&listener, StatusCode::FORBIDDEN),
        (&admin, StatusCode::BAD_REQUEST),
    ] {
        assert_eq!(
            s.call(
                "PUT",
                &format!("{devices}/{id}/display"),
                Some(token),
                Some(json!({"mode":"visualizer"})),
                &[]
            )
            .await
            .status,
            status
        );
    }
    let checked = s
        .call(
            "POST",
            &format!("{devices}/{id}/check"),
            Some(&listener),
            None,
            &[],
        )
        .await
        .json();
    assert_eq!(checked["status"], "available", "{checked}");
    assert!(checked["lastSeen"].is_i64() && checked["checkedAt"].is_i64());
    let session = format!("{devices}/{id}/session");
    assert_eq!(
        s.call("GET", &session, None, None, &[]).await.status,
        StatusCode::UNAUTHORIZED
    );
    let initial = s.get(&session, &listener).await.json();
    assert_eq!(initial["state"], "stopped");
    let load = s
        .call(
            "POST",
            &session,
            Some(&admin),
            Some(json!({"revision":0,"command":{"type":"load","ids":ids,"index":0}})),
            &[],
        )
        .await
        .json();
    assert_eq!(load["state"], "playing", "{load}");
    assert_eq!(
        s.get(devices, &listener).await.json()[0]["status"],
        "playing"
    );
    assert_eq!(s.get(&session, &listener).await.json()["queue"], json!(ids));
    assert_eq!(receiver.loads(), 1);
    let first = receiver.url();
    assert!(first.starts_with(&format!("http://127.0.0.1:{port}/cast/media/")));
    let url = first.clone();
    tokio::task::spawn_blocking(move || {
        let res = ureq::head(&url).call().unwrap();
        assert_eq!(res.status().as_u16(), 200);
        let mut res = ureq::get(&url).header("Range", "bytes=0-3").call().unwrap();
        assert_eq!(res.status().as_u16(), 206);
        assert_eq!(res.headers()["access-control-allow-origin"], "*");
        assert_eq!(res.body_mut().read_to_vec().unwrap(), b"RIFF");
    })
    .await
    .unwrap();
    assert_eq!(
        s.call(
            "POST",
            &session,
            Some(&listener),
            Some(json!({"revision":0,"command":{"type":"remove","index":0}})),
            &[]
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
    // Sign out the starting controller. The receiver and the other listener stay connected.
    s.call("POST", "/api/v1/auth/logout", Some(&admin), None, &[])
        .await;
    for command in [
        json!({"type":"pause"}),
        json!({"type":"seek","positionMs":1500}),
        json!({"type":"play"}),
        json!({"type":"volume","level":28}),
    ] {
        let reply = s
            .call(
                "POST",
                &session,
                Some(&listener),
                Some(json!({"command":command})),
                &[],
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.json());
    }
    // Manual controls, including seek, leave the sleep timer armed.
    assert_eq!(s.get(&session, &listener).await.json()["trackEnds"], 0);
    receiver.finish();
    tokio::time::timeout(Duration::from_secs(8), async {
        while receiver.loads() < 2 {
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while s.get(&session, &listener).await.json()["index"] != 1 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(s.get(&session, &listener).await.json()["trackEnds"], 1);
    let first = url::Url::parse(&first).unwrap();
    assert_eq!(
        s.call("GET", first.path(), None, None, &[]).await.status,
        StatusCode::NOT_FOUND
    );
    let active = url::Url::parse(&receiver.url()).unwrap();
    assert_eq!(
        s.call(
            "POST",
            &session,
            Some(&listener),
            Some(json!({"command":{"type":"stop"}})),
            &[]
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(s.get(&session, &listener).await.json()["trackEnds"], 1);
    assert_eq!(
        s.call("GET", active.path(), None, None, &[]).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn cue_track_is_a_seekable_standalone_file() {
    let s = Server::new().await;
    testing::write_wav(
        &s.music.join("Disc.wav"),
        &tags("Disc", "Artist", "Album", 1),
        44100,
        16,
        44100 * 4,
        None,
    );
    std::fs::write(s.music.join("Disc.cue"),"PERFORMER \"Artist\"\nTITLE \"Disc\"\nFILE \"Disc.wav\" WAVE\n TRACK 01 AUDIO\n  TITLE \"First cut\"\n  INDEX 01 00:00:00\n TRACK 02 AUDIO\n  TITLE \"Second cut\"\n  INDEX 01 00:02:00\n").unwrap();
    let admin = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username":"admin","password":"correct horse"})),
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
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let id = s.get("/api/v1/search?q=Second", &admin).await.json()["tracks"][0]["id"]
        .as_i64()
        .unwrap();
    let path = format!("/api/v1/cast/tracks/{id}/audio");
    let res = s.get(&path, &admin).await;
    assert_eq!(
        res.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&res.body)
    );
    assert_eq!(&res.body[..4], b"fLaC");
    // FLAC STREAMINFO contains the 36-bit total sample count.
    let samples = (u64::from(res.body[21] & 15) << 32)
        | u64::from(u32::from_be_bytes(res.body[22..26].try_into().unwrap()));
    assert_eq!(samples, 2 * 44100);
    let range = s
        .call("GET", &path, Some(&admin), None, &[("Range", "bytes=4-11")])
        .await;
    assert_eq!(range.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(range.body, res.body[4..12]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_a_successful_new_queue_changes_which_listener_gets_credit() {
    use std::sync::Arc;
    use tonearm_cast::{Command, Control, Grants, Host, Media};

    let renderer = Renderer::start().await;
    let grants = Arc::new(Grants::default());
    let host = Host::new(
        renderer.device.clone(),
        Arc::new(move |id, _, _, _| {
            let grant = grants.issue(id)?;
            Ok(Media {
                live: false,
                title: "Test".into(),
                mime: "audio/flac".into(),
                duration_ms: 60_000,
                url: grant.url("http://127.0.0.1:8000"),
                grant,
            })
        }),
    )
    .unwrap();
    let command = |command, pause_history| Control {
        session_id: None,
        revision: None,
        command,
        pause_history,
    };
    let load = || Command::Load {
        ids: vec![1, 1],
        index: 0,
    };
    let snapshot = host
        .control_for(command(load(), false), Some(42))
        .await
        .unwrap();
    let first = host.playback().unwrap();
    assert_eq!(first.user, Some(42));
    assert!(
        serde_json::to_value(snapshot)
            .unwrap()
            .get("user")
            .is_none()
    );
    host.control_for(command(Command::Next, true), Some(98))
        .await
        .unwrap();
    let second = host.playback().unwrap();
    assert_eq!(second.user, Some(42));
    assert_ne!(second.load, first.load);
    let mut stale = command(load(), false);
    stale.revision = Some(0);
    assert!(host.control_for(stale, Some(98)).await.is_err());
    assert_eq!(host.playback().unwrap().user, Some(42));
    host.control_for(command(load(), true), Some(98))
        .await
        .unwrap();
    host.control_for(command(Command::Next, false), Some(42))
        .await
        .unwrap();
    assert_eq!(host.playback().unwrap().user, None);
    host.control_for(command(load(), false), Some(98))
        .await
        .unwrap();
    assert_eq!(host.playback().unwrap().user, Some(98));
}

async fn cast_tv() -> (Server, String, i64, i64, std::sync::mpsc::Receiver<Value>) {
    use tonearm_cast::CastMetadata;
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let s = Server::at_port(socket.local_addr().unwrap().port()).await;
    let app = s.app.clone();
    tokio::spawn(async move {
        axum::serve(socket, app).await.unwrap();
    });
    testing::write_wav(
        &s.music.join("One.wav"),
        &tags("One", "Artist", "Album", 1),
        44100,
        16,
        44100 * 4,
        Some(&testing::png(32, 32, [24, 43, 65])),
    );
    let file = s.music.join("One.wav");
    let mut wav = std::fs::read(&file).unwrap();
    let data = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
    for (i, sample) in wav[data..data + 44100 * 4 * 4]
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .enumerate()
    {
        let v = if i % 200 < 100 { 16384_i16 } else { -16384 };
        sample.copy_from_slice(&v.to_le_bytes());
    }
    std::fs::write(file, wav).unwrap();
    std::fs::write(s.music.join("One.lrc"), "[00:01.25]Words").unwrap();
    let setup = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username":"admin","password":"correct horse"})),
            &[],
        )
        .await
        .json();
    let token = setup["token"].as_str().unwrap();
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(token),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(token).await;
    let id = s.get("/api/v1/search?q=One", token).await.json()["tracks"][0]["id"]
        .as_i64()
        .unwrap();
    let desc = s
        .get(&format!("/api/v1/cast/tracks/{id}?chromecast=true"), token)
        .await
        .json();
    let info: CastMetadata = serde_json::from_value(desc).unwrap();
    assert_eq!(info.album, "Album");
    assert_eq!(info.artist, "Artist");
    assert!(info.artwork_id.is_some());
    let (addr, loads) = tonearm_cast::testing::television();
    let devices = "/api/v1/cast/devices";
    let saved = s
        .call(
            "POST",
            devices,
            Some(token),
            Some(json!({"name":"TV","protocol":"chromecast","address":addr.to_string()})),
            &[],
        )
        .await
        .json();
    assert_eq!(saved["display"]["mode"], "audioOnly", "{saved}");
    let target = saved["id"].as_i64().unwrap();
    (s, token.to_owned(), id, target, loads)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn saved_cast_tv_plays_video_then_switches_to_audio_and_revokes_old_segments() {
    let (s, token, id, target, loads) = cast_tv().await;
    let token = token.as_str();
    let devices = "/api/v1/cast/devices";
    for _ in 0..100 {
        let result = s
            .get(&format!("/api/v1/tracks/{id}/analysis"), token)
            .await
            .json();
        if result["loudnessLufs"].is_number() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let normalization = format!("{devices}/{target}/normalization");
    assert_eq!(
        s.call(
            "PUT",
            &normalization,
            Some(token),
            Some(json!({"mode":"track"})),
            &[]
        )
        .await
        .status,
        StatusCode::OK
    );
    let display = format!("{devices}/{target}/display");
    let session = format!("{devices}/{target}/session");
    let settings = json!({"mode":"listeningRoom","quality":"720p30","encoder":"software","bitrate":"standard","glow":"lively","visualizer":"needles","ambient":"screen"});
    assert_eq!(
        s.call("PUT", &display, Some(token), Some(settings.clone()), &[])
            .await
            .json()["display"],
        settings
    );
    let load = json!({"command":{"type":"load","ids":[id,id],"index":0}});
    let playing = s
        .call("POST", &session, Some(token), Some(load), &[])
        .await
        .json();
    assert_eq!(playing["videoMode"], "listeningRoom", "{playing}");
    let applied = &playing["audioOutput"]["normalization"];
    assert_eq!(applied["mode"], "track", "{playing}");
    assert!(applied["gainMilliDb"].as_i64().unwrap() < 0);
    assert_eq!(
        s.call(
            "PUT",
            &normalization,
            Some(token),
            Some(json!({"mode":"off"})),
            &[]
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(
        &s.get(&session, token).await.json()["audioOutput"]["normalization"],
        applied
    );
    let saved = s.get(devices, token).await.json();
    assert_eq!(saved[0]["display"], settings);
    assert_eq!(
        playing["videoOutput"],
        json!({"width":1280,"height":720,"fps":30,"encoder":"software"})
    );
    assert_eq!(saved[0]["activeVideo"], playing["videoOutput"]);
    let media = loads.try_recv().unwrap();
    assert_eq!(media["contentType"], "application/x-mpegURL");
    let path = |url: &Value| {
        url::Url::parse(url.as_str().unwrap())
            .unwrap()
            .path()
            .to_owned()
    };
    let cover = path(&media["metadata"]["images"][0]["url"]);
    let playlist = path(&media["contentId"]);
    let base = playlist.strip_suffix("index.m3u8").unwrap();
    let art = s.call("GET", &cover, None, None, &[]).await;
    assert_eq!(art.status, StatusCode::OK);
    assert_eq!(art.headers[header::CONTENT_TYPE], "image/jpeg");
    assert!(art.body.starts_with(&[0xff, 0xd8]));
    let manifest = s.call("GET", &playlist, None, None, &[]).await;
    assert_eq!(manifest.status, StatusCode::OK);
    assert_eq!(manifest.headers[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(manifest.headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    let text = String::from_utf8(manifest.body).unwrap();
    assert!(text.contains("#EXTINF:3.200,\n0.ts"));
    assert!(text.ends_with("1.ts\n#EXT-X-ENDLIST\n"));
    // Give an independent HLS client exactly the URL sent over Cast. Decode
    // both streams, including the last segment, without an API token.
    let output = tokio::time::timeout(
        Duration::from_secs(15),
        tokio::process::Command::new("ffmpeg")
            .kill_on_drop(true)
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-xerror",
                "-i",
                media["contentId"].as_str().unwrap(),
                "-map",
                "0:v:0",
                "-map",
                "0:a:0",
                "-f",
                "null",
                "-",
            ])
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let first = format!("{base}0.ts");
    let chunk = s.call("GET", &first, None, None, &[]).await;
    assert_eq!(chunk.headers[header::CONTENT_TYPE], "video/mp2t");
    assert_eq!(chunk.body[0], 0x47);
    assert_eq!(chunk.body.len() % 188, 0);
    for file in ["2.ts", "bad.ts", "room.ass", "-1.ts", "00.ts"] {
        assert_eq!(
            s.call("GET", &format!("{base}{file}"), None, None, &[])
                .await
                .status,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        s.call(
            "PUT",
            &display,
            Some(token),
            Some(json!({"mode":"audioOnly"})),
            &[]
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(
        s.get(&session, token).await.json()["videoMode"],
        "listeningRoom"
    );
    let next = s
        .call(
            "POST",
            &session,
            Some(token),
            Some(json!({"command":{"type":"next"}})),
            &[],
        )
        .await
        .json();
    assert_eq!(next["state"], "playing", "{next}");
    assert!(next.get("videoMode").is_none());
    assert!(next.get("videoOutput").is_none());
    assert!(
        s.get(devices, token).await.json()[0]
            .get("activeVideo")
            .is_none()
    );
    let audio = loads.try_recv().unwrap();
    assert!(audio["contentType"].as_str().unwrap().starts_with("audio/"));
    for path in [cover, playlist, first] {
        assert_eq!(
            s.call("GET", &path, None, None, &[]).await.status,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        s.call(
            "POST",
            &session,
            Some(token),
            Some(json!({"command":{"type":"stop"}})),
            &[]
        )
        .await
        .status,
        StatusCode::OK
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn chromecast_4k_load_delivers_seekable_dash_and_restricts_fragment_urls() {
    check_4k_stream(true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn chromecast_4k_defaults_to_fragmented_hls_with_audio() {
    check_4k_stream(false).await;
}

async fn check_4k_stream(dash: bool) {
    let (s, token, id, target, loads) = cast_tv().await;
    let device = format!("/api/v1/cast/devices/{target}");
    let session = format!("{device}/session");
    let mut settings = json!({"mode":"listeningRoom","quality":"2160p60","encoder":"software"});
    if dash {
        settings["chromecast4k"] = json!("dash");
    } else {
        settings["bitrate"] = json!("maximum");
    }
    let saved = s
        .call(
            "PUT",
            &format!("{device}/display"),
            Some(&token),
            Some(settings),
            &[],
        )
        .await;
    assert_eq!(saved.status, StatusCode::OK);
    let load = json!({"command":{"type":"load","ids":[id],"index":0}});
    let playing = s
        .call("POST", &session, Some(&token), Some(load), &[])
        .await
        .json();
    let media = loads.try_recv().unwrap();
    let (entry, content_type) = if dash {
        assert_eq!(playing["videoOutput"]["dash"], true, "{playing}");
        assert_eq!(media["contentType"], "application/dash+xml");
        assert!(media.get("hlsSegmentFormat").is_none());
        assert!(media.get("hlsVideoSegmentFormat").is_none());
        ("manifest.mpd", "application/dash+xml")
    } else {
        assert_eq!(playing["videoOutput"]["hlsFmp4"], true, "{playing}");
        assert_eq!(media["contentType"], "application/x-mpegURL");
        assert_eq!(media["hlsSegmentFormat"], "fmp4");
        assert_eq!(media["hlsVideoSegmentFormat"], "fmp4");
        ("master.m3u8", "application/vnd.apple.mpegurl")
    };
    let url = media["contentId"].as_str().unwrap();
    let parsed = url::Url::parse(url).unwrap();
    let base = parsed.path().strip_suffix(entry).unwrap();
    let manifest = s.call("GET", parsed.path(), None, None, &[]).await;
    assert_eq!(manifest.headers[header::CONTENT_TYPE], content_type);
    assert_eq!(manifest.headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    let text = std::str::from_utf8(&manifest.body).unwrap();
    assert!(text.contains("hev1.1."));
    assert!(text.contains("mp4a.40.2"));
    if !dash {
        assert!(text.contains("BANDWIDTH=40256000"));
        assert!(text.contains("RESOLUTION=3840x2160,FRAME-RATE=60.000"));
    }
    let probe = s
        .call(
            "GET",
            &format!("{base}video.mp4"),
            None,
            None,
            &[("range", "bytes=4-7")],
        )
        .await;
    assert_eq!(probe.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(probe.body, b"ftyp");
    assert_eq!(probe.headers[header::ACCEPT_RANGES], "bytes");
    assert_eq!(
        s.call(
            "GET",
            &format!("{base}audio-1.m4s"),
            None,
            None,
            &[("range", "bytes=99999999-")]
        )
        .await
        .status,
        StatusCode::RANGE_NOT_SATISFIABLE
    );
    for file in [
        if dash { "master.m3u8" } else { "manifest.mpd" },
        "index.m3u8",
        "0.ts",
        "init-0.mp4",
        "video-0.m4s",
        "audio-01.m4s",
        "video-4.m4s",
    ] {
        assert_eq!(
            s.call("GET", &format!("{base}{file}"), None, None, &[])
                .await
                .status,
            StatusCode::NOT_FOUND
        );
    }

    // Let an independent client follow the exact LOAD URL, initialization
    // files and numbered fragments, including the short last fragment.
    let output = tokio::time::timeout(
        Duration::from_secs(90),
        tokio::process::Command::new("ffmpeg")
            .kill_on_drop(true)
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-xerror",
                "-i",
                url,
                "-map",
                "0:v:0",
                "-map",
                "0:a:0",
                "-progress",
                "pipe:1",
                "-f",
                "null",
                "-",
            ])
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let progress = String::from_utf8_lossy(&output.stdout);
    assert!(
        progress.lines().any(|line| line.trim() == "frame=240"),
        "{progress}"
    );
    let stopped = s
        .call(
            "POST",
            &session,
            Some(&token),
            Some(json!({"command":{"type":"stop"}})),
            &[],
        )
        .await;
    assert_eq!(stopped.status, StatusCode::OK);
    for file in [
        entry,
        "video.m3u8",
        "audio.m3u8",
        "audio.mp4",
        "video.mp4",
        "audio-1.m4s",
        "video-1.m4s",
    ] {
        assert_eq!(
            s.call("GET", &format!("{base}{file}"), None, None, &[])
                .await
                .status,
            StatusCode::NOT_FOUND
        );
    }
}

#[path = "mixes.rs"]
mod mixes;
#[path = "source_aac.rs"]
mod source_aac;
#[path = "upnp.rs"]
mod upnp;

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn radio_receiver_refills_without_a_controller() {
    let s = Server::new().await;
    for n in 1..=16 {
        testing::write_wav(
            &s.music.join(format!("{n}.wav")),
            &tags(&format!("Song {n}"), "Artist", "Album", n),
            44100,
            16,
            44100,
            None,
        );
    }
    let login = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username":"admin","password":"correct horse"})),
            &[],
        )
        .await
        .json();
    let token = login["token"].as_str().unwrap();
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(token),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(token).await;
    let seed = s.get("/api/v1/tracks/random?limit=1", token).await.json()[0]["id"].clone();
    let receiver = Renderer::start().await;
    let devices = "/api/v1/cast/devices";
    let saved = s
        .call(
            "POST",
            devices,
            Some(token),
            Some(json!({"name":"Kitchen","address":receiver.device.address,"protocol":"upnp"})),
            &[],
        )
        .await
        .json();
    let session = format!("{devices}/{}/session", saved["id"]);
    let control = |command| {
        s.call(
            "POST",
            &session,
            Some(token),
            Some(json!({"command":command})),
            &[],
        )
    };
    let start = control(json!({"type":"radio","station":{"seed":{"kind":"track","id":seed}}}))
        .await
        .json();
    assert_eq!(start["state"], "playing", "{start}");
    assert_eq!(start["queue"][0], seed);
    assert_eq!(start["queue"].as_array().unwrap().len(), 10);
    assert_eq!(start["radio"]["discovery"], 50);
    assert!(start["radio"].get("seed").is_none());
    let jump = control(json!({"type":"jump","index":7})).await.json();
    assert_eq!(jump["index"], 7, "{jump}");
    let more = tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let now = s.get(&session, token).await.json();
            if now["queue"].as_array().unwrap().len() > 10 {
                break now;
            }
        }
    })
    .await
    .unwrap();
    let queue = more["queue"].as_array().unwrap();
    assert_eq!(queue.len(), 16);
    assert_eq!(
        queue
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        16
    );
    let stopped = control(json!({"type":"stopRadio"})).await.json();
    assert!(stopped.get("radio").is_none());
    assert_eq!(stopped["state"], "playing");
    let again = control(json!({"type":"continueRadio","discovery":80}))
        .await
        .json();
    assert_eq!(again["radio"]["continuing"], true);
    let cleared = control(json!({"type":"clearUpcoming"})).await.json();
    assert!(cleared.get("radio").is_none());
    assert_eq!(cleared["queue"].as_array().unwrap().len(), 8);
    control(json!({"type":"stop"})).await;
}
