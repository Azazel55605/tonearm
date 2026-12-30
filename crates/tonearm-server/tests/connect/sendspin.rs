use super::*;
use futures_util::{SinkExt, StreamExt};
use syncspin_client::{self as client, AudioFormat, AudioFrame, ClientConfig, Event, Identity};
use tokio_tungstenite::{connect_async, tungstenite::Message};

async fn post(s: &Server, token: &str, body: Value) -> Value {
    let res = s
        .call("POST", "/api/v1/sendspin", Some(token), Some(body), &[])
        .await;
    assert_eq!(res.status, 200, "{}", res.json());
    res.json()
}
async fn grant(s: &Server, token: &str) -> String {
    post(s, token, json!({"type":"code"})).await["code"]
        .as_str()
        .unwrap()
        .into()
}
pub(super) async fn browser(s: &Server, token: &str) -> Value {
    let code = grant(s, token).await;
    let pair = || {
        s.call(
            "POST",
            "/api/v1/sendspin/pair",
            None,
            Some(json!({"code":code,"name":"Kitchen"})),
            &[],
        )
    };
    let paired = pair().await;
    assert_eq!(paired.status, 200);
    assert_eq!(pair().await.status, 400);
    paired.json()
}

async fn serve() -> (Server, String, String) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let s = Server::at_port(addr.port()).await;
    let token = connect::login(&s, true, "admin").await;
    let app = s.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (s, token, format!("ws://{addr}"))
}
#[tokio::test]
async fn kiosk_codes_are_single_use_and_membership_is_private() {
    let (s, token, url) = serve().await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&token),
        Some(json!({"username":"other","password":"connect fixture","role":"user"})),
        &[],
    )
    .await;
    let other = connect::login(&s, false, "other").await;
    let paired = browser(&s, &token).await;
    assert_eq!(
        s.get("/api/v1/sendspin", paired["token"].as_str().unwrap())
            .await
            .status,
        401
    );
    let id = &paired["id"];
    let (mut socket, _) = connect_async(format!("{url}/api/v1/sendspin/browser"))
        .await
        .unwrap();
    socket
        .send(Message::text(json!({"token":paired["token"]}).to_string()))
        .await
        .unwrap();
    let first = socket.next().await.unwrap().unwrap();
    let group =
        serde_json::from_str::<Value>(first.to_text().unwrap()).unwrap()["payload"]["groupId"]
            .clone();
    assert_eq!(
        s.get("/api/v1/connect", &other).await.json()["players"],
        json!([])
    );
    assert_eq!(
        s.get("/api/v1/connect", &token).await.json()["players"][0]["id"],
        group
    );
    post(&s, &token, json!({"type":"rename","id":id,"name":"Studio"})).await;
    assert_eq!(
        s.get("/api/v1/connect", &token).await.json()["players"][0]["name"],
        "Studio"
    );
    post(
        &s,
        &token,
        json!({"type":"renameGroup","groupId":group,"name":"Downstairs"}),
    )
    .await;
    post(
        &s,
        &token,
        json!({"type":"rename","id":id,"name":"Kitchen"}),
    )
    .await;
    assert_eq!(
        s.get("/api/v1/sendspin", &token).await.json()["players"][0]["groupName"],
        "Downstairs"
    );
    let level = json!({"type":"level","id":id,"volume":40,"muted":true,"delayMs":90});
    assert_eq!(
        s.call(
            "POST",
            "/api/v1/sendspin",
            Some(&other),
            Some(level.clone()),
            &[]
        )
        .await
        .status,
        404
    );
    post(&s, &token, level).await;
    let res = s.get("/api/v1/sendspin", &token).await.json();
    assert_eq!(res["players"][0]["delayMs"], 90);
    let b = browser(&s, &other).await;
    let join = json!({"type":"join","id":b["id"],"groupId":group});
    assert_eq!(
        s.call("POST", "/api/v1/sendspin", Some(&other), Some(join), &[])
            .await
            .status,
        404
    );
    post(&s, &token, json!({"type":"forget","id":id})).await;
    assert_eq!(
        s.get("/api/v1/connect", &token).await.json()["players"],
        json!([])
    );
}

#[tokio::test]
async fn basic_and_timed_browsers_report_their_actual_transport_after_regrouping() {
    let (s, token, url) = serve().await;
    let mut sockets = vec![];
    let mut players = vec![];
    for fallback in [false, true] {
        let player = browser(&s, &token).await;
        let (mut socket, _) = connect_async(format!("{url}/api/v1/sendspin/browser"))
            .await
            .unwrap();
        socket
            .send(Message::text(
                json!({
                    "token":player["token"], "fallback":fallback
                })
                .to_string(),
            ))
            .await
            .unwrap();
        let first = socket.next().await.unwrap().unwrap();
        let response = serde_json::from_str::<Value>(first.to_text().unwrap()).unwrap();
        let group = response["payload"]["groupId"].as_str().unwrap().to_owned();
        let path = format!("/api/v1/connect/players/{group}");
        let snapshot = s.get(&path, &token).await.json();
        let stage = &snapshot["connect"]["signalPath"]["stages"][0];
        assert_eq!(stage["output"].is_null(), fallback);
        assert_eq!(
            stage["status"],
            if fallback { "unknown" } else { "modified" }
        );
        players.push((player["id"].clone(), group));
        sockets.push(socket);
    }
    let id = &players[1].0;
    let group = &players[0].1;
    post(&s, &token, json!({"type":"join","id":id,"groupId":group})).await;
    let path = format!("/api/v1/connect/players/{group}");
    let snapshot = s.get(&path, &token).await.json();
    let signal: tonearm_core::signal_path::SignalPath =
        serde_json::from_value(snapshot["connect"]["signalPath"].clone()).unwrap();
    assert!(signal.is_well_ordered());
    assert!(
        signal.stages[0]
            .notes
            .iter()
            .any(|note| note.contains("basic playback"))
    );
    post(&s, &token, json!({"type":"separate","id":id})).await;
    let snapshot = s.get(&path, &token).await.json();
    assert_eq!(snapshot["connect"]["timedPlay"], true);
    assert_eq!(
        s.get("/api/v1/connect", &token).await.json()["players"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

struct Sink(tokio::sync::mpsc::UnboundedSender<std::time::Instant>);
impl client::Sink for Sink {
    fn open(&mut self, format: AudioFormat) -> anyhow::Result<()> {
        assert_eq!(format, AudioFormat::pcm(48000, 2, 16));
        Ok(())
    }
    fn write(&mut self, frame: AudioFrame<'_>, due: std::time::Instant) -> anyhow::Result<()> {
        assert!(matches!(frame,AudioFrame::Pcm(data) if !data.is_empty()));
        let _ = self.0.send(due);
        Ok(())
    }
    fn flush(&mut self) -> anyhow::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn software_player_receives_encrypted_group_audio_art_and_metadata() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        return;
    }
    let (s, token, url) = serve().await;
    testing::write_wav(
        &s.music.join("tide.wav"),
        &tags("Tide Tables", "Marta Vell", "Field Recordings", 1),
        44_100,
        16,
        44_100 * 6,
        Some(&testing::png(64, 64, [240, 169, 48])),
    );
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&token),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&token).await;
    let track = s.get("/api/v1/tracks/random?limit=1", &token).await.json()[0]["id"].clone();
    assert!(track.is_number());
    let paired = browser(&s, &token).await;
    let (mut socket, _) = connect_async(format!("{url}/api/v1/sendspin/browser"))
        .await
        .unwrap();
    socket
        .send(Message::text(paired.to_string()))
        .await
        .unwrap();
    let first = socket.next().await.unwrap().unwrap();
    let group =
        serde_json::from_str::<Value>(first.to_text().unwrap()).unwrap()["payload"]["groupId"]
            .clone();
    let client = Identity::generate();
    let result = post(
        &s,
        &token,
        json!({"type":"native","clientId":client.public_base64()}),
    )
    .await;
    let code = result["code"].as_str().unwrap();
    let cfg =
        ClientConfig::new(&url, format!("ta-{code} Studio"), client).with_artwork_channels(vec![
            Some(client::ArtworkChannel {
                source: client::ArtworkSource::Album,
                format: client::ImageFormat::Jpeg,
                width: 128,
                height: 128,
            }),
        ]);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let (_handle, mut events) = client::connect(cfg, Box::new(Sink(tx))).await.unwrap();
    let evidence = tokio::spawn(async move {
        let mut encrypted = false;
        let mut title = false;
        let mut art = false;
        while let Some(event) = events.next().await {
            match event {
                Event::Connected { encrypted: on, .. } => encrypted = on,
                Event::Track { title: name, .. } => title = name == "Tide Tables",
                Event::Artwork { image: Some(_), .. } => art = true,
                _ => (),
            }
            if encrypted && title && art {
                return events;
            }
        }
        panic!("ended before delivery")
    });
    let second = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let dir = s.get("/api/v1/sendspin", &token).await.json();
            if let Some(p) = dir["players"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["kind"] == "sendspin" && p["online"] == true)
            {
                break p["id"].clone();
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap();
    post(
        &s,
        &token,
        json!({"type":"join","id":second,"groupId":group}),
    )
    .await;
    let path = format!("/api/v1/connect/players/{}", group.as_str().unwrap());
    let cmd = |command: Value| {
        s.call(
            "POST",
            &path,
            Some(&token),
            Some(json!({"action":{"type":"transport","control":{"command":command}}})),
            &[],
        )
    };
    assert_eq!(
        cmd(json!({"type":"load","ids":[track],"index":0}))
            .await
            .status,
        200
    );
    let view = s.get(&path, &token).await.json();
    let transport = &view["connect"]["signalPath"]["stages"][0];
    assert_eq!(transport["status"], "modified");
    assert_eq!(transport["output"]["sampleRate"], 48_000);
    let mut stamps = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while stamps.len() < 5 {
            let msg = socket.next().await.unwrap().unwrap();
            if let Message::Binary(data) = msg {
                let (header, bytes) =
                    syncspin_core::messages::AudioChunkHeader::parse(&data).unwrap();
                assert_eq!(bytes.len(), 3840);
                stamps.push(header.timestamp_us);
            }
        }
    })
    .await
    .unwrap();
    assert!(stamps.windows(2).all(|p| p[1] - p[0] == 20000));
    let first = tokio::time::timeout(Duration::from_secs(6), rx.recv())
        .await
        .unwrap()
        .unwrap();
    let mut last = first;
    for _ in 0..15 {
        last = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
    }
    assert!(
        last.duration_since(first)
            .abs_diff(Duration::from_millis(300))
            < Duration::from_millis(50)
    );
    let _events = tokio::time::timeout(Duration::from_secs(4), evidence)
        .await
        .unwrap()
        .unwrap();
    // A real socket reconnect must catch up on the same timeline. The
    // calibrated leg should come out exactly 95 ms after an original block.
    socket.close(None).await.unwrap();
    let before = s.get(&path, &token).await.json();
    post(
        &s,
        &token,
        json!({"type":"level","id":paired["id"],"volume":60,"muted":false,"delayMs":95}),
    )
    .await;
    assert_eq!(
        cmd(json!({"type":"volume","level":50})).await.json()["volume"],
        50
    );
    let (mut joined, _) = connect_async(format!("{url}/api/v1/sendspin/browser"))
        .await
        .unwrap();
    joined
        .send(Message::text(paired.to_string()))
        .await
        .unwrap();
    let first = joined.next().await.unwrap().unwrap();
    let update = serde_json::from_str::<Value>(first.to_text().unwrap()).unwrap();
    let playback = &update["payload"];
    assert_eq!(playback["groupId"], group);
    assert_eq!(playback["volume"], 30);
    assert!(playback["positionMs"].as_u64().unwrap() > 0);
    assert_eq!(
        before["sessionId"],
        s.get(&path, &token).await.json()["sessionId"]
    );
    let stamp = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Message::Binary(b) = joined.next().await.unwrap().unwrap() {
                break syncspin_core::messages::AudioChunkHeader::parse(&b)
                    .unwrap()
                    .0
                    .timestamp_us;
            }
        }
    })
    .await
    .unwrap();
    assert!(stamp > stamps[4]);
    assert_eq!((stamp - stamps[0] - 95_000) % 20_000, 0);
    let item = playback["track"]["url"].as_str().unwrap();
    let cover = s
        .call("GET", &format!("{item}/cover"), None, None, &[])
        .await;
    assert_eq!(cover.status, 200);
    assert_eq!(cover.headers["cache-control"], "no-store");
    assert_eq!(
        s.call("GET", &format!("{item}/audio"), None, None, &[])
            .await
            .status,
        403
    );
    assert_eq!(cmd(json!({"type":"pause"})).await.json()["state"], "paused");
    assert_eq!(
        cmd(json!({"type":"seek","positionMs":1000})).await.json()["positionMs"],
        1000
    );
    post(&s, &token, json!({"type":"forget","id":paired["id"]})).await;
    assert_eq!(
        s.call("GET", &format!("{item}/cover"), None, None, &[])
            .await
            .status,
        401
    );
}

#[tokio::test]
async fn external_sendspin_needs_approval_and_remembers_its_static_key() {
    let (s, token, url) = serve().await;
    let identity = Identity::generate();
    let id = identity.public_base64();
    let secret = identity.secret_base64();
    let cfg = ClientConfig::new(&url, "Desk", identity);
    let (tx, _) = tokio::sync::mpsc::unbounded_channel();
    let (handle, mut events) = client::connect(cfg, Box::new(Sink(tx.clone())))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(4), async {
        loop {
            let dir = s.get("/api/v1/sendspin", &token).await.json();
            if dir["pending"][0]["clientId"] == id {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        s.get("/api/v1/connect", &token).await.json()["players"],
        json!([])
    );
    post(
        &s,
        &token,
        json!({"type":"approve","clientId":id,"name":"Desk player"}),
    )
    .await;
    let first = group_id(&mut events).await;
    drop(handle);
    drop(events);
    let cfg = ClientConfig::new(
        &url,
        "Changed name",
        Identity::from_secret_base64(&secret).unwrap(),
    );
    let (_handle, mut events) = client::connect(cfg, Box::new(Sink(tx))).await.unwrap();
    assert_eq!(first, group_id(&mut events).await);
    let dir = s.get("/api/v1/sendspin", &token).await.json();
    assert_eq!(dir["players"][0]["name"], "Desk player");
    assert_eq!(dir["pending"], json!([]));
}

async fn group_id(events: &mut client::EventStream) -> String {
    tokio::time::timeout(Duration::from_secs(6), async {
        while let Some(event) = events.next().await {
            if let Event::State(state) = event
                && let Some(id) = state.group_id
            {
                return id;
            }
        }
        panic!("no active group")
    })
    .await
    .unwrap()
}
