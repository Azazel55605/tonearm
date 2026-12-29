//! Exercise the private app relay and public, revocable receiver grants.
use super::{
    upnp::{register, send, url_path},
    *,
};

const PREPARE: &str = "/api/v1/cast/mixes";
const RATE: usize = 48_000;
const LEN: usize = 44 + 7 * RATE * 4;
const MIDPOINT: usize = 44 + 7 * RATE * 2;

struct Library {
    server: Server,
    admin: String,
    listener: String,
    read_only: String,
    ids: [i64; 3],
    incompatible: i64,
}

// Two distinguishable channels let an HTTP range probe prove that each
// decoder seeks to the right part and both contribute during the overlap.
fn write_channel(path: &Path, title: &str, album: &str, channel: usize) {
    testing::write_wav(
        path,
        &tags(title, "Fades", album, 1),
        48_000,
        16,
        48_000 * 4,
        None,
    );
    let mut wav = std::fs::read(path).unwrap();
    let data = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
    // Both markers land 17 frames after the physical midpoint. A decoder
    // seeking a single frame early or late changes the returned range.
    let marker = if channel == 0 { 7 * RATE / 2 } else { RATE / 2 } + 17;
    for (i, frame) in wav[data..data + RATE * 4 * 4]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let value: i16 = if i == marker { -8192 } else { 8192 };
        frame[channel * 2..channel * 2 + 2].copy_from_slice(&value.to_le_bytes());
    }
    std::fs::write(path, wav).unwrap();
}

async fn library() -> Library {
    // The existing fixture includes a 96 kHz / 24-bit file.
    let (server, admin, incompatible) = upnp::setup().await;
    let tracks = [
        ("Outgoing", "First", 0),
        ("Incoming", "Second", 1),
        ("Adjacent", "Second", 0),
    ];
    for (title, album, channel) in tracks {
        write_channel(
            &server.music.join(format!("{title}.wav")),
            title,
            album,
            channel,
        );
    }
    server.scan(&admin).await;
    let mut ids = [0; 3];
    for (id, (title, _, _)) in ids.iter_mut().zip(tracks) {
        let response = server
            .get(&format!("/api/v1/search?q={title}"), &admin)
            .await;
        *id = response.json()["tracks"][0]["id"].as_i64().unwrap();
    }

    let credentials = json!({"username":"listener","password":"another password"});
    let mut create = credentials.clone();
    create["role"] = json!("user");
    server
        .call("POST", "/api/v1/users", Some(&admin), Some(create), &[])
        .await;
    let login = server
        .call("POST", "/api/v1/auth/login", None, Some(credentials), &[])
        .await;
    let listener = login.json()["token"].as_str().unwrap().to_string();
    let key = server
        .call(
            "POST",
            "/api/v1/auth/tokens",
            Some(&listener),
            Some(json!({"name":"Read only","scopes":["read"]})),
            &[],
        )
        .await;
    let read_only = key.json()["secret"].as_str().unwrap().to_string();
    Library {
        server,
        admin,
        listener,
        read_only,
        ids,
        incompatible,
    }
}

fn settings() -> Value {
    json!({"enabled":true,"seconds":1,"smart":true})
}

fn prepare(ids: &[i64]) -> Value {
    json!({
        "ids":ids, "shuffled":false, "rate":48000, "crossfade":settings(),
        "normalization":{"mode":"off","source":"measured","targetLufs":-18,"peakProtection":true}
    })
}

async fn check_wav(server: &Server, path: &str, token: Option<&str>) {
    let head = server.call("HEAD", path, token, None, &[]).await;
    assert_eq!(head.status, StatusCode::OK);
    assert_eq!(head.headers[header::CONTENT_TYPE], "audio/wav");
    assert_eq!(head.headers[header::CONTENT_LENGTH], LEN.to_string());
    assert_eq!(head.headers[header::ACCEPT_RANGES], "bytes");
    assert_eq!(head.body.len(), 0);

    let full = server.call("GET", path, token, None, &[]).await;
    assert_eq!(full.status, StatusCode::OK);
    assert_eq!(full.body.len(), LEN);
    assert_eq!(&full.body[..4], b"RIFF");
    assert_eq!(&full.body[8..12], b"WAVE");
    assert_eq!(&full.body[24..28], &48_000_u32.to_le_bytes());
    let frame = |at: usize| {
        let sample = |i: usize| i16::from_le_bytes([full.body[i], full.body[i + 1]]);
        (sample(at), sample(at + 2))
    };
    assert_eq!(frame(44), (8192, 0));
    assert_eq!(frame(MIDPOINT), (5793, 5793));
    let (left, right) = frame(MIDPOINT + 17 * 4);
    assert!(left < 0 && right < 0);
    assert_eq!(frame(LEN - 4), (0, 8192));

    // The receiver may request unaligned ranges, including inside the fade.
    let start = MIDPOINT - 3;
    let end = MIDPOINT + 354;
    let bytes = format!("bytes={start}-{end}");
    let slice = server
        .call("GET", path, token, None, &[("range", &bytes)])
        .await;
    assert_eq!(slice.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        slice.headers[header::CONTENT_RANGE],
        format!("bytes {start}-{end}/{LEN}")
    );
    assert_eq!(slice.body, full.body[start..=end]);
    let invalid = server
        .call("GET", path, token, None, &[("range", "bytes=9999999-")])
        .await;
    assert_eq!(invalid.status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        invalid.headers[header::CONTENT_RANGE],
        format!("bytes */{LEN}")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn resampled_cast_range_preserves_phase_across_an_overlap() {
    let Library {
        server,
        listener,
        ids,
        ..
    } = library().await;
    let mut req = prepare(&ids);
    req["rate"] = json!(44_100);
    req["crossfade"]["smart"] = json!(false);
    let token = Some(listener.as_str());
    let info = server
        .call("POST", PREPARE, token, Some(req), &[])
        .await
        .json();
    let path = format!(
        "/api/v1/cast/tracks/{}/audio?mix={}",
        ids[0],
        info["key"].as_str().unwrap()
    );
    let full = server.call("GET", &path, token, None, &[]).await;
    assert_eq!(full.status, StatusCode::OK);
    assert_eq!(full.body.len(), 44 + 7 * 44_100 * 4);
    // Start just before the two non-constant markers in the fixture.
    let lo = 44 + 3 * 44_100 * 4 + 22_050 * 4 + 7;
    let hi = lo + 121;
    let range = format!("bytes={lo}-{hi}");
    let slice = server
        .call("GET", &path, token, None, &[("range", &range)])
        .await;
    assert_eq!(slice.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(slice.body, full.body[lo..=hi]);
}

// Replace both analysis generations explicitly so a concurrent background
// measurement cannot overwrite the fixture. The two 120 BPM grids are
// offset by 250 ms, so the only valid overlap in 0.5..=1 s is 750 ms.
async fn cache_beats(server: &Server, a: i64, b: i64) {
    use tonearm_core::smart_fade::{Analysis, Edge};
    let db = tonearm_server::db::open(&server.dir.path().join("config/tonearm.db"))
        .await
        .unwrap();
    for (id, offset) in [(a, 250), (b, 0)] {
        let edge = Edge {
            end_ms: 4000,
            bpm: Some(120),
            beat_confidence: 0.9,
            beats_ms: (0..8).map(|i| offset + i * 500).collect(),
            energy: vec![100; 40],
            ..Edge::default()
        };
        let analysis = Analysis {
            duration_ms: 4000,
            intro: edge.clone(),
            outro: edge,
        };
        sqlx::query(
            "INSERT OR REPLACE INTO track_analysis(track_id,result,blocks,fade_version)
                     VALUES(?,?,'null',1)",
        )
        .bind(id)
        .bind(json!({"smartFade":analysis}).to_string())
        .execute(&db)
        .await
        .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn direct_cast_mix_is_seekable_and_bound_to_the_listener_and_first_track() {
    let Library {
        server,
        admin,
        listener,
        read_only,
        ids,
        incompatible,
    } = library().await;
    let [a, b, c] = ids;
    let plan = |user, value| server.call("POST", PREPARE, Some(user), Some(value), &[]);
    assert_eq!(
        plan(&read_only, prepare(&ids)).await.status,
        StatusCode::FORBIDDEN
    );
    let mut bad_rate = prepare(&ids);
    bad_rate["rate"] = json!(96_000);
    for invalid in [bad_rate, prepare(&[a]), prepare(&[a; 33])] {
        assert_eq!(
            plan(&listener, invalid).await.status,
            StatusCode::BAD_REQUEST
        );
    }

    // Reject a protected join, but retain the valid prefix before one.
    let mut disabled = prepare(&ids);
    disabled["crossfade"]["enabled"] = json!(false);
    let mut too_short = prepare(&ids);
    too_short["crossfade"]["seconds"] = json!(3);
    for skip in [
        disabled,
        too_short,
        prepare(&[a, a]),
        prepare(&[b, c]),
        prepare(&[a, incompatible]),
    ] {
        let result = plan(&listener, skip).await;
        assert_eq!(result.status, StatusCode::OK);
        assert!(result.json().is_null());
    }
    let prepared = plan(&listener, prepare(&ids)).await;
    assert_eq!(prepared.status, StatusCode::OK);
    let mix = prepared.json();
    assert_eq!(
        mix["parts"],
        json!([
            {"id":a,"durationMs":4000,"overlapMs":0,"smart":false},
            {"id":b,"durationMs":4000,"overlapMs":1000,"smart":false}
        ])
    );
    let key = mix["key"].as_str().unwrap();
    let audio = |id| format!("/api/v1/cast/tracks/{id}/audio?mix={key}");
    let path = audio(a);
    assert_eq!(
        server.get(&path, &admin).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        server.get(&path, &read_only).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        server.get(&audio(b), &listener).await.status,
        StatusCode::NOT_FOUND
    );
    cache_beats(&server, a, b).await;
    let updated = plan(&listener, prepare(&ids)).await.json();
    assert_eq!(updated["parts"][1]["smart"], true, "{updated}");
    assert_eq!(updated["parts"][1]["overlapMs"], 750);
    assert_ne!(updated["key"], key);
    let mut fixed = prepare(&ids);
    fixed["crossfade"]["smart"] = json!(false);
    assert_eq!(plan(&listener, fixed).await.json()["parts"], mix["parts"]);
    // The first representation must still deliver its original bytes.
    check_wav(&server, &path, Some(&listener)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn receiver_settings_control_shared_audio_but_preserve_video() {
    let Library {
        server,
        admin,
        listener,
        read_only,
        ids,
        ..
    } = library().await;
    let r = Renderer::with_formats("http-get:*:audio/wav:*,http-get:*:video/mpeg:*").await;
    let (path, _) = register(&server, &admin, &r).await;
    let pref = format!("{path}/crossfade");
    let put = |user, value| server.call("PUT", &pref, Some(user), Some(value), &[]);
    let defaults = json!({"enabled":false,"seconds":6});
    assert_eq!(server.get(&pref, &listener).await.json(), defaults);
    assert_eq!(
        server.get(&pref, &read_only).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        put(&listener, settings()).await.status,
        StatusCode::FORBIDDEN
    );
    for seconds in [0, 16] {
        let invalid = json!({"enabled":true,"seconds":seconds});
        assert_eq!(put(&admin, invalid).await.status, StatusCode::BAD_REQUEST);
    }
    assert_eq!(server.get(&pref, &listener).await.json(), defaults);
    assert_eq!(put(&admin, settings()).await.json(), settings());
    assert_eq!(server.get(&pref, &listener).await.json(), settings());

    let session = format!("{path}/session");
    let load = json!({"command":{"type":"load","ids":ids,"index":0}});
    let playing = send(&server, &listener, &session, load.clone()).await;
    assert_eq!(
        playing["transition"],
        json!({"id":ids[1],"durationMs":4000,"overlapMs":1000,"smart":false}),
        "{playing}"
    );
    assert_eq!(playing["audioOutput"]["codec"], "PCM");
    let uri = url_path(&r.url());
    // Changing the next queue's policy must not change in-flight ranges.
    assert_eq!(put(&admin, defaults).await.status, StatusCode::OK);
    check_wav(&server, &uri, None).await;
    let next = send(
        &server,
        &admin,
        &session,
        json!({"command":{"type":"next"}}),
    )
    .await;
    assert_eq!(next["index"], 1);
    assert!(next.get("transition").is_none());
    assert_eq!(
        server.call("GET", &uri, None, None, &[]).await.status,
        StatusCode::NOT_FOUND
    );

    assert_eq!(put(&admin, settings()).await.status, StatusCode::OK);
    send(
        &server,
        &admin,
        &format!("{path}/display"),
        json!({"mode":"listeningRoom","encoder":"software"}),
    )
    .await;
    let video = send(&server, &listener, &session, load).await;
    assert_eq!(video["videoMode"], "listeningRoom", "{video}");
    assert!(video.get("transition").is_none());
    assert!(r.metadata().contains("object.item.videoItem"));
    send(
        &server,
        &admin,
        &session,
        json!({"command":{"type":"stop"}}),
    )
    .await;
}
