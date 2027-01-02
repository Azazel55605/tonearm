use super::*;

const TARGETS: &str = "/api/v1/cast/devices";

pub(super) async fn setup() -> (Server, String, i64) {
    let s = Server::new().await;
    testing::write_wav(
        &s.music.join("Upnp.wav"),
        &tags("Track", "Keys & Strings", "Album", 1),
        96000,
        24,
        96000 * 4,
        Some(&testing::png(32, 32, [24, 43, 65])),
    );
    let token = s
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
        Some(&token),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&token).await;
    let id = s.get("/api/v1/search?q=Track", &token).await.json()["tracks"][0]["id"]
        .as_i64()
        .unwrap();
    (s, token, id)
}

pub(super) async fn register(s: &Server, token: &str, receiver: &Renderer) -> (String, Value) {
    let saved = s
        .call(
            "POST",
            TARGETS,
            Some(token),
            Some(json!({"address":receiver.device.address,"protocol":"upnp"})),
            &[],
        )
        .await
        .json();
    let path = format!("{TARGETS}/{}", saved["id"].as_i64().unwrap());
    let checked = s
        .call("POST", &format!("{path}/check"), Some(token), None, &[])
        .await
        .json();
    (path, checked)
}

pub(super) async fn send(s: &Server, token: &str, path: &str, action: Value) -> Value {
    let result = s
        .call(
            if path.ends_with("display") {
                "PUT"
            } else {
                "POST"
            },
            path,
            Some(token),
            Some(action),
            &[],
        )
        .await;
    assert_eq!(result.status, StatusCode::OK, "{path}: {}", result.json());
    result.json()
}

pub(super) fn inspect(bytes: &[u8]) -> Value {
    let temp = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(temp.path(), bytes).unwrap();
    let output = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_streams", "-of", "json"])
        .arg(temp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["streams"].clone()
}

pub(super) fn url_path(url: &str) -> String {
    url::Url::parse(url).unwrap().path().to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn format_limits_metadata_and_receiver_driven_next_track() {
    let (s, token, id) = setup().await;
    let r = Renderer::with_formats(
        "http-get:*:audio/flac:*,http-get:*:audio/flac:*,rtsp-rtp-udp:*:audio/wav:*",
    )
    .await;
    let (path, checked) = register(&s, &token, &r).await;
    let info = &checked["info"];
    assert_eq!(info["audio"], json!(["audio/flac"]));
    assert_eq!(info["nextUri"], true);
    assert_eq!(info["volume"], 37);
    let room = format!("{path}/room");
    let muted = send(&s, &token, &room, json!({"type":"mute","muted":true})).await;
    assert_eq!(muted["info"]["muted"], true);
    let display = format!("{path}/display");
    assert_eq!(
        s.call(
            "PUT",
            &display,
            Some(&token),
            Some(json!({"upnp":{"audio":{"maxRate":1}}})),
            &[]
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    send(
        &s,
        &token,
        &display,
        json!({"upnp":{"audio":{"maxRate":48000,"maxDepth":16},"preload":true}}),
    )
    .await;
    let session = format!("{path}/session");
    let playing = send(
        &s,
        &token,
        &session,
        json!({"command":{"type":"load","ids":[id,id],"index":0}}),
    )
    .await;
    assert_eq!(
        playing["audioOutput"],
        json!({"codec":"FLAC","bitDepth":16,"sampleRate":48000,"channels":2,"converted":true})
    );
    assert_eq!(playing["volume"], 37);
    assert_eq!(playing["muted"], true);
    // A hardware step follows a change another controller made since the last snapshot.
    send(&s, &token, &room, json!({"type":"volume","level":1})).await;
    let down = send(
        &s,
        &token,
        &session,
        json!({"command":{"type":"adjustVolume","delta":-2}}),
    )
    .await;
    assert_eq!(down["volume"], 0);
    let up = send(
        &s,
        &token,
        &session,
        json!({"command":{"type":"volume","level":28}}),
    )
    .await;
    assert_eq!(up["volume"], 28);
    let unmuted = send(
        &s,
        &token,
        &session,
        json!({"command":{"type":"mute","muted":false}}),
    )
    .await;
    assert_eq!(unmuted["muted"], false);
    assert_eq!(unmuted["volume"], 28);
    assert_eq!(unmuted["revision"], playing["revision"]);
    send(
        &s,
        &token,
        &session,
        json!({"command":{"type":"mute","muted":true}}),
    )
    .await;
    for bad in [
        json!({"command":{"type":"volume","level":101}}),
        json!({"sessionId":"old","command":{"type":"adjustVolume","delta":2}}),
    ] {
        assert_eq!(
            s.call("POST", &session, Some(&token), Some(bad), &[])
                .await
                .status,
            StatusCode::CONFLICT
        );
    }
    let tags = r.metadata();
    for tag in [
        "<upnp:artist>Keys &amp; Strings",
        "<upnp:album>Album",
        "<upnp:albumArtURI>",
        r#"sampleFrequency="48000""#,
        r#"bitsPerSample="16""#,
        "audio/flac",
    ] {
        assert!(tags.contains(tag), "{tags}");
    }
    let first = url_path(&r.url());
    let data = s
        .call("GET", &format!("{first}?chromecast=true"), None, None, &[])
        .await;
    assert_eq!(data.headers[header::CONTENT_TYPE], "audio/flac");
    let streams = inspect(&data.body);
    assert_eq!(streams[0]["sample_rate"], "48000");
    assert_eq!(streams[0]["bits_per_raw_sample"], "16");
    assert_eq!(
        s.call("GET", &format!("{first}/cover"), None, None, &[])
            .await
            .status,
        StatusCode::OK
    );
    let direct = format!("/api/v1/cast/tracks/{id}/audio?accepts=audio%2Fmpeg&maxRate=44100");
    let mp3 = inspect(&s.get(&direct, &token).await.body);
    assert_eq!(mp3[0]["codec_name"], "mp3");
    assert_eq!(mp3[0]["sample_rate"], "44100");
    tokio::time::timeout(Duration::from_secs(8), async {
        while r.next_url().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    let second = url_path(&r.next_url());
    assert_ne!(second, first);
    assert_eq!(
        s.call("GET", &second, None, None, &[("range", "bytes=0-3")])
            .await
            .body,
        b"fLaC"
    );
    r.advance();
    let next = tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            let snapshot = s.get(&session, &token).await.json();
            if snapshot["index"] == 1 {
                break snapshot;
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(next["muted"], true);
    assert_eq!(next["trackEnds"], 1);
    assert_eq!(r.loads(), 1);
    assert_eq!(
        s.call("GET", &first, None, None, &[]).await.status,
        StatusCode::NOT_FOUND
    );
    send(&s, &token, &session, json!({"command":{"type":"stop"}})).await;
    assert_eq!(
        s.call("GET", &second, None, None, &[]).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_seek_waits_for_a_receiver_that_is_still_loading() {
    let (s, token, id) = setup().await;
    let r = Renderer::with_formats("http-get:*:audio/wav:*").await;
    let (path, _) = register(&s, &token, &r).await;
    let session = format!("{path}/session");
    let load = json!({"command":{"type":"load","ids":[id],"index":0}});
    send(&s, &token, &session, load).await;
    r.set_state("TRANSITIONING");
    let busy = r.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(600)).await;
        busy.set_state("PLAYING");
    });
    let seek = json!({"command":{"type":"seek","positionMs":2000}});
    let snapshot = send(&s, &token, &session, seek).await;
    assert_eq!(snapshot["positionMs"], 2000, "{snapshot}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn progressive_video_time_seek_and_rejected_video_fallback() {
    let (s, token, id) = setup().await;
    let r = Renderer::with_formats(
        "http-get:*:audio/wav:*,http-get:*:video/mpeg:*,http-get:*:video/mp4:DLNA.ORG_PN=HEVC_MP4",
    )
    .await;
    let (path, checked) = register(&s, &token, &r).await;
    assert_eq!(checked["info"]["hevc"], true);
    let session = format!("{path}/session");
    let load = json!({"command":{"type":"load","ids":[id],"index":0}});
    for (mode, delivery, mime, codec) in [
        ("listeningRoom", "ts", "video/mpeg", "h264"),
        ("visualizer", "hevcMp4", "video/mp4", "hevc"),
    ] {
        let options = if delivery == "ts" {
            json!({})
        } else {
            json!({"delivery":delivery})
        };
        send(
            &s,
            &token,
            &format!("{path}/display"),
            json!({"mode":mode,"upnp":options,"encoder":"software"}),
        )
        .await;
        let playing = send(&s, &token, &session, load.clone()).await;
        assert_eq!(playing["videoOutput"]["delivery"], delivery, "{playing}");
        assert!(r.metadata().contains("object.item.videoItem"));
        let url = url_path(&r.url());
        let meta = s.call("HEAD", &url, None, None, &[]).await;
        assert_eq!(meta.headers[header::CONTENT_TYPE], mime);
        assert_eq!(meta.body.len(), 0);
        let bytes = s
            .call("GET", &url, None, None, &[("range", "bytes=0-")])
            .await;
        // Served like a file, although it is still being encoded.
        assert_eq!(bytes.status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            meta.headers[header::CONTENT_LENGTH],
            bytes.body.len().to_string()
        );
        let streams = inspect(&bytes.body);
        assert_eq!(streams[0]["codec_name"], codec, "{streams}");
        assert_eq!(streams[1]["codec_name"], "aac");
        let seek = s
            .call(
                "GET",
                &url,
                None,
                None,
                &[("timeseekrange.dlna.org", "npt=3.500-")],
            )
            .await;
        assert_eq!(
            seek.headers["timeseekrange.dlna.org"],
            "npt=3.200-4.000/4.000"
        );
        assert_eq!(inspect(&seek.body)[0]["codec_name"], codec);
        assert_eq!(
            s.call("GET", &url, None, None, &[("range", "bytes=100-")])
                .await
                .status,
            StatusCode::PARTIAL_CONTENT
        );
        send(&s, &token, &session, json!({"command":{"type":"stop"}})).await;
        assert_eq!(
            s.call("GET", &url, None, None, &[]).await.status,
            StatusCode::NOT_FOUND
        );
    }
    r.reject_video();
    let audio = send(&s, &token, &session, load).await;
    assert_eq!(audio["state"], "playing");
    assert!(audio["videoOutput"].is_null());
    assert!(r.metadata().contains("object.item.audioItem.musicTrack"));
    assert_eq!(
        s.call("GET", &url_path(&r.url()), None, None, &[])
            .await
            .body,
        std::fs::read(s.music.join("Upnp.wav")).unwrap()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn sonos_rooms_share_one_queue_and_keep_individual_volume() {
    const SEPARATE: &str = r#"<ZoneGroups><ZoneGroup Coordinator="RINCON_A"><ZoneGroupMember UUID="RINCON_A" ZoneName="Kitchen"/></ZoneGroup><ZoneGroup Coordinator="RINCON_B"><ZoneGroupMember UUID="RINCON_B" ZoneName="Study"/></ZoneGroup></ZoneGroups>"#;
    const GROUP: &str = r#"<ZoneGroups><ZoneGroup Coordinator="RINCON_A"><ZoneGroupMember UUID="RINCON_A" ZoneName="Kitchen"/><ZoneGroupMember UUID="RINCON_B" ZoneName="Study"/><ZoneGroupMember UUID="RINCON_C" ZoneName="Sub" Invisible="1"/></ZoneGroup></ZoneGroups>"#;
    let (s, token, id) = setup().await;
    let a = Renderer::sonos("RINCON_A", SEPARATE).await;
    let b = Renderer::sonos("RINCON_B", SEPARATE).await;
    let (study, _) = register(&s, &token, &b).await;
    let join = json!({"type":"join","coordinator":"RINCON_A"});
    let room = format!("{study}/room");
    assert_eq!(
        s.call("POST", &room, Some(&token), Some(join.clone()), &[])
            .await
            .status,
        StatusCode::CONFLICT
    );
    let (kitchen, checked) = register(&s, &token, &a).await;
    assert_eq!(checked["info"]["sonos"]["name"], "Kitchen");
    assert_eq!(
        s.call(
            "PUT",
            &format!("{kitchen}/display"),
            Some(&token),
            Some(json!({"mode":"visualizer","upnp":{"delivery":"ts"}})),
            &[]
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    send(&s, &token, &room, join).await;
    assert_eq!(b.url(), "x-rincon:RINCON_A");
    a.set_topology(GROUP);
    b.set_topology(GROUP);
    let b_room = send(&s, &token, &room, json!({"type":"volume","level":19})).await;
    assert_eq!(b_room["info"]["volume"], 19);
    let group = format!("{kitchen}/room");
    let a_room = send(&s, &token, &group, json!({"type":"groupVolume","level":33})).await;
    assert_eq!(
        a_room["info"]["sonos"]["members"],
        json!(["Kitchen", "Study"])
    );
    assert_eq!(a_room["info"]["sonos"]["groupVolume"], 33);
    assert_eq!(a_room["info"]["volume"], 37);
    let muted = send(&s, &token, &group, json!({"type":"groupMute","muted":true})).await;
    assert_eq!(muted["info"]["sonos"]["groupMuted"], true);
    let p = send(
        &s,
        &token,
        &format!("{study}/session"),
        json!({"command":{"type":"load","ids":[id],"index":0}}),
    )
    .await;
    assert_eq!(p["audioOutput"]["sampleRate"], 48000);
    assert_eq!(p["audioOutput"]["bitDepth"], 24);
    assert_eq!(p["volumeIsGroup"], true);
    assert_eq!(p["volume"], 33);
    assert_eq!(p["muted"], true);
    let path = format!("{study}/session");
    let adjusted = send(
        &s,
        &token,
        &path,
        json!({"command":{"type":"adjustVolume","delta":-2}}),
    )
    .await;
    assert_eq!(adjusted["volume"], 31);
    assert_eq!(adjusted["revision"], p["revision"]);
    assert_eq!(adjusted["loadId"], p["loadId"]);
    let unmuted = send(
        &s,
        &token,
        &path,
        json!({"command":{"type":"mute","muted":false}}),
    )
    .await;
    assert_eq!(unmuted["muted"], false);
    assert_eq!(unmuted["volume"], 31);
    let changed = send(&s, &token, &group, json!({"type":"volume","level":37})).await;
    assert_eq!(changed["info"]["sonos"]["groupVolume"], 31);
    assert_eq!(changed["info"]["sonos"]["groupMuted"], false);
    assert_eq!(
        s.get(&format!("{kitchen}/session"), &token).await.json()["sessionId"],
        p["sessionId"]
    );
    assert_eq!(a.loads(), 1);
    assert_eq!(a.url().rsplit('.').next(), Some("flac"));
    assert!(a.metadata().contains(&a.url()));
    let direct = format!(
        "/api/v1/cast/tracks/{id}?sonos=true&stereo=true&maxRate=48000&maxDepth=24&accepts=audio%2Fwav"
    );
    let pcm = s.get(&direct, &token).await.json();
    assert_eq!(pcm["mime"], "audio/wav");
    assert_eq!(pcm["audio"]["bitDepth"], 16);
    assert_eq!(b.url(), "x-rincon:RINCON_A");
    send(&s, &token, &room, json!({"type":"leave"})).await;
    assert_eq!(b.url(), "");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn silent_sonos_load_retries_once_with_seekable_pcm_and_keeps_queue_ownership() {
    let (s, token, id) = setup().await;
    let r = Renderer::sonos("RINCON_TEST", r#"<ZoneGroups><ZoneGroup Coordinator="RINCON_TEST"><ZoneGroupMember UUID="RINCON_TEST" ZoneName="Shelf"/></ZoneGroup></ZoneGroups>"#).await;
    let (device, _) = register(&s, &token, &r).await;
    let session = format!("{device}/session");
    let load = json!({"command":{"type":"load","ids":[id,id],"index":0}});
    let first = send(&s, &token, &session, load.clone()).await;
    let flac = url_path(&r.url());
    assert_eq!(flac.rsplit('.').next(), Some("flac"));
    assert_eq!(
        s.call("GET", &flac, None, None, &[("range", "bytes=0-3")])
            .await
            .body,
        b"fLaC"
    );
    r.set_state("STOPPED");
    let pcm = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let snap = s.get(&session, &token).await.json();
            if snap["audioOutput"]["codec"] == "PCM" {
                break snap;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(r.loads(), 2);
    assert_eq!(r.metadata(), "");
    assert_eq!(first["loadId"], pcm["loadId"]);
    assert_eq!(first["queue"], pcm["queue"]);
    assert_eq!(pcm["trackEnds"], 0);
    assert_eq!(pcm["audioOutput"]["sampleRate"], 48000);
    assert_eq!(pcm["audioOutput"]["bitDepth"], 16);
    assert_eq!(
        s.call("GET", &flac, None, None, &[]).await.status,
        StatusCode::NOT_FOUND
    );
    let wav = url_path(&r.url());
    assert_eq!(wav.rsplit('.').next(), Some("wav"));
    let head = s.call("HEAD", &wav, None, None, &[]).await;
    assert_eq!(head.headers[header::CONTENT_TYPE], "audio/wav");
    assert_eq!(head.headers[header::ACCEPT_RANGES], "bytes");
    let bytes = s
        .call("GET", &wav, None, None, &[("range", "bytes=0-3")])
        .await;
    assert_eq!(bytes.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes.body, b"RIFF");
    assert_eq!(
        s.call("GET", &wav.replace(".wav", ".mp3"), None, None, &[])
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    r.set_state("STOPPED");
    tokio::time::timeout(Duration::from_secs(8), async {
        while s.get(&session, &token).await.json()["state"] != "stopped" {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(r.loads(), 2);
    let saved = s.get(TARGETS, &token).await.json();
    assert_eq!(saved[0]["active"], false);
    assert!(
        saved[0]["playbackNote"]
            .as_str()
            .unwrap()
            .contains("requested audio")
    );
    assert_eq!(
        s.call("GET", &wav, None, None, &[]).await.status,
        StatusCode::NOT_FOUND
    );

    // Explicit user choices do not trigger the automatic compatibility retry.
    send(
        &s,
        &token,
        &format!("{device}/display"),
        json!({"upnp":{"audio":{"format":"flac"}}}),
    )
    .await;
    r.reject_metadata();
    let failed = s
        .call("POST", &session, Some(&token), Some(load), &[])
        .await;
    assert_eq!(failed.status, StatusCode::CONFLICT);
    assert_eq!(r.loads(), 2);
}
