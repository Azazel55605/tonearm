use super::*;
use tonearm_cast::testing::Renderer;
use tonearm_cast::{Snapshot, connect::Details};

const ROOMS: &str = "/api/v1/rooms";
const REPORT: &str = "/api/v1/connect/report";

async fn post(s: &Server, token: &str, path: &str, body: Value) -> Value {
    let r = s
        .call("POST", path, Some(token), Some(body.clone()), &[])
        .await;
    assert!(
        r.status.is_success(),
        "{path} {body} {:?}",
        String::from_utf8_lossy(&r.body)
    );
    r.json()
}

async fn fixture() -> (Server, String, Renderer, Value, Vec<i64>) {
    library(false).await
}

async fn library(separate_albums: bool) -> (Server, String, Renderer, Value, Vec<i64>) {
    let s = Server::new().await;
    for n in 1..=4 {
        let album = if separate_albums {
            format!("Album {n}")
        } else {
            "Album".into()
        };
        testing::write_wav(
            &s.music.join(format!("{n}.wav")),
            &tags(&format!("Song {n}"), "Artist", &album, n),
            44100,
            16,
            44100 * 12,
            None,
        );
    }
    let login = json!({"username":"conductor","password":"music rooms"});
    let token = s
        .call("POST", "/api/v1/setup", None, Some(login), &[])
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    post(&s, &token, "/api/v1/library/roots", json!({"path":s.music})).await;
    s.scan(&token).await;
    let ids = s.get("/api/v1/search?q=Song", &token).await.json()["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 4);
    let receiver = Renderer::start().await;
    let saved = post(
        &s,
        &token,
        "/api/v1/cast/devices",
        json!({"name":"Kitchen","address":receiver.device.address,"protocol":"upnp"}),
    )
    .await;
    let target = json!({"type":"cast","device":saved["id"]});
    (s, token, receiver, target, ids)
}

async fn wait(s: &Server, host: &str, path: &str, mut ready: impl FnMut(&Value) -> bool) -> Value {
    let mut last = Value::Null;
    for _ in 0..100 {
        last = s.get(path, host).await.json();
        if ready(&last) {
            return last;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("Timed out waiting for {path}: {last}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn guests_vote_and_the_winner_plays_without_a_controller() {
    let (s, host, receiver, target, ids) = fixture().await;
    let new = json!({"name":"Kitchen","leader":target,"guests":true});
    let room = post(&s, &host, ROOMS, new.clone()).await;
    let path = format!("{ROOMS}/{}", room["id"].as_str().unwrap());
    assert_eq!(
        s.call("POST", ROOMS, Some(&host), Some(new), &[])
            .await
            .status,
        StatusCode::CONFLICT
    );
    assert_eq!(
        s.get(ROOMS, &host).await.json()["rooms"][0]["id"],
        room["id"]
    );
    let snapshot = s.get(&path, &host).await.json();
    assert!(snapshot.get("invite").is_none() && snapshot.get("invitePath").is_none());
    assert_eq!(
        room["invitePath"],
        format!(
            "listen#room={}&invite={}",
            room["id"].as_str().unwrap(),
            room["invite"].as_str().unwrap()
        )
    );
    let join = format!("{path}/join");
    let guest = format!("{path}/guest");
    let invite = |name: &str| json!({"invite":room["invite"],"name":name});
    let visitor = post(&s, "", &join, invite("One")).await;
    let other = post(&s, "", &join, invite("Two")).await;
    let one = visitor["token"].as_str().unwrap();
    let two = other["token"].as_str().unwrap();
    assert_eq!(
        s.get("/api/v1/tracks/random", one).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(s.get(&path, one).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(s.get(&guest, &host).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        s.call(
            "POST",
            &guest,
            Some(one),
            Some(json!({"type":"pause"})),
            &[]
        )
        .await
        .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let search = post(&s, one, &guest, json!({"type":"search","query":"Song"})).await;
    assert_eq!(search["tracks"].as_array().unwrap().len(), 4);
    assert!(!search.to_string().contains(".wav"));
    let request = |i: usize| json!({"type":"request","trackId":ids[i]});
    let first = post(&s, one, &guest, request(0)).await;
    assert!(first.get("guests").is_none() && first.get("leader").is_none());
    let list = post(&s, one, &guest, request(1)).await;
    assert_eq!(list["requests"][0]["track"]["id"], ids[0]);
    let second = &list["requests"][1]["id"];
    let vote = |up| json!({"type":"vote","requestId":second,"up":up});
    for _ in 0..2 {
        let voted = post(&s, two, &guest, vote(true)).await;
        assert_eq!(voted["requests"][0]["id"], *second);
        assert_eq!(voted["requests"][0]["votes"], 2);
    }
    let undone = post(&s, two, &guest, vote(false)).await;
    assert_eq!(undone["requests"][0]["track"]["id"], ids[0]);
    let voted = post(&s, two, &guest, request(1)).await;
    assert_eq!(voted["requests"][0]["votes"], 2);
    // No browser has to be left open to advance the room.
    let session = format!("/api/v1/cast/devices/{}/session", target["device"]);
    wait(&s, &host, &session, |v| {
        v["state"] == "playing" && v["queue"] == json!([ids[1]])
    })
    .await;
    assert_eq!(receiver.loads(), 1);
    post(&s, &host, &path, json!({"type":"seek","positionMs":10000})).await;
    wait(&s, &host, &path, |v| v["queued"]["id"] == ids[0]).await;
    assert_eq!(
        s.get(&session, &host).await.json()["queue"],
        json!([ids[1], ids[0]])
    );
    receiver.finish();
    wait(&s, &host, &path, |v| {
        v["playback"]["current"]["id"] == ids[0] && v["queued"].is_null()
    })
    .await;
    assert_eq!(receiver.loads(), 2);
    post(&s, &host, &path, json!({"type":"stop"})).await;
    post(&s, two, &guest, request(3)).await;
    let held = s.get(&path, &host).await.json();
    assert_eq!(held["held"], true);
    post(
        &s,
        &host,
        &path,
        json!({"type":"kick","guestId":other["guestId"]}),
    )
    .await;
    assert_eq!(s.get(&guest, two).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(s.get(&guest, one).await.json()["requests"], json!([]));
    let rotated = post(&s, &host, &path, json!({"type":"invite","enabled":true})).await;
    assert_ne!(rotated["invite"], room["invite"]);
    assert_ne!(rotated["invitePath"], room["invitePath"]);
    assert_eq!(s.get(&guest, one).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        s.call("POST", &join, None, Some(invite("New")), &[])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        s.call("DELETE", &path, Some(&host), None, &[]).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(s.get(&path, &host).await.status, StatusCode::NOT_FOUND);
}

fn report(snap: &Snapshot, ack: Option<u64>) -> Value {
    json!({"snapshot":snap,"name":"Desk","shared":false,"positionMs":snap.position_ms,
        "ack":ack.map(|id|json!({"id":id,"error":null}))})
}
async fn publish(s: &Server, token: &str, snap: &Snapshot) -> Value {
    let result = post(s, token, REPORT, report(snap, None)).await;
    assert!(result["job"].is_null());
    let directory = s.get("/api/v1/connect", token).await.json();
    let player = &directory["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["here"] == true)
        .unwrap()["id"];
    json!({"type":"connect","player":player})
}
fn player() -> Snapshot {
    Snapshot {
        session_id: "speaker".into(),
        connect: Some(Box::new(Details {
            timed_play: true,
            ..Details::default()
        })),
        ..Snapshot::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn two_connect_players_follow_the_same_clock_and_account_across_logins() {
    let (s, host, _receiver, _, ids) = fixture().await;
    let login = post(
        &s,
        "",
        "/api/v1/auth/login",
        json!({"username":"conductor","password":"music rooms"}),
    )
    .await;
    let second = login["token"].as_str().unwrap();
    let mut source = player();
    source.queue = vec![ids[0]];
    source.state = tonearm_cast::State::Paused;
    source.position_ms = 4800;
    let mut sink = player();
    sink.session_id = "headphones".into();
    let (leader, follower) = tokio::join!(publish(&s, &host, &source), publish(&s, second, &sink));
    assert_ne!(leader, follower);
    let room = post(&s, &host, ROOMS, json!({"name":"Home","leader":leader})).await;
    assert_eq!(room["leader"]["timed"], true);
    assert!(room["invitePath"].is_null());
    let path = format!("{ROOMS}/{}", room["id"].as_str().unwrap());
    post(
        &s,
        second,
        &path,
        json!({"type":"attach","target":follower,"offsetMs":300}),
    )
    .await;
    let prepare = post(&s, second, REPORT, report(&sink, None)).await;
    let job = &prepare["job"];
    let action = &job["request"]["action"];
    assert_eq!(action["type"], "transfer");
    assert_eq!(action["queue"]["positionMs"], 4500);
    assert_eq!(action["play"], false);
    sink.state = tonearm_cast::State::Paused;
    sink.queue = source.queue.clone();
    sink.position_ms = 4500;
    sink.revision += 1;
    let reply = post(&s, second, REPORT, report(&sink, job["id"].as_u64())).await;
    assert!(reply["job"].is_null());
    assert_eq!(
        s.get(&path, &host).await.json()["followers"][0]["driftMs"],
        0
    );

    // Resume from the leader's own controls. The cue must project a playing
    // position to the deadline, then subtract the follower's 300 ms delay.
    source.state = tonearm_cast::State::Playing;
    source.revision += 1;
    let (_, cue) = tokio::join!(
        post(&s, &host, REPORT, report(&source, None)),
        post(&s, second, REPORT, report(&sink, None))
    );
    let action = &cue["job"]["request"]["action"];
    assert_eq!(action["type"], "align", "{cue}");
    let latest = s.get(&path, second).await.json();
    let playback = &latest["playback"];
    let expected = playback["positionMs"].as_i64().unwrap() + action["atMs"].as_i64().unwrap()
        - playback["observedAt"].as_i64().unwrap()
        - 300;
    assert!(action["positionMs"].as_i64().unwrap().abs_diff(expected) < 75);
    sink.state = tonearm_cast::State::Playing;
    sink.position_ms = action["positionMs"].as_u64().unwrap();
    sink.revision += 1;
    post(&s, second, REPORT, report(&sink, cue["job"]["id"].as_u64())).await;
    // Returning this output to local music releases it from room control.
    sink.queue = vec![ids[1]];
    sink.revision += 1;
    post(&s, second, REPORT, report(&sink, None)).await;
    assert_eq!(
        s.call("DELETE", &path, Some(second), None, &[])
            .await
            .status,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn connect_follower_is_prepared_and_receives_a_server_clock_cue() {
    let (s, host, _receiver, leader, ids) = fixture().await;
    let mut snap = player();
    let target = publish(&s, &host, &snap).await;
    let room = post(&s, &host, ROOMS, json!({"name":"House","leader":leader})).await;
    let path = format!("{ROOMS}/{}", room["id"].as_str().unwrap());
    let attach = |output: &Value| json!({"type":"attach","target":output,"offsetMs":50});
    assert_eq!(
        s.call("POST", &path, Some(&host), Some(attach(&leader)), &[])
            .await
            .status,
        StatusCode::CONFLICT
    );
    post(&s, &host, &path, json!({"type":"request","trackId":ids[1]})).await;
    post(&s, &host, &path, json!({"type":"play"})).await;
    let view = post(&s, &host, &path, attach(&target)).await;
    assert_eq!(view["followers"][0]["output"]["timed"], true);
    let next = post(&s, &host, REPORT, report(&snap, None)).await;
    let job = &next["job"];
    let action = &job["request"]["action"];
    assert_eq!(job["mirror"], true);
    assert_eq!(action["type"], "transfer", "{next}");
    assert_eq!(action["play"], false);
    assert_eq!(action["queue"]["ids"], json!([ids[1]]));
    snap.state = tonearm_cast::State::Paused;
    snap.queue = vec![ids[1]];
    snap.revision += 1;
    let next = post(&s, &host, REPORT, report(&snap, job["id"].as_u64())).await;
    let job = &next["job"];
    let action = &job["request"]["action"];
    assert_eq!(job["mirror"], true);
    assert_eq!(action["type"], "align", "{next}");
    let clock = s.get("/api/v1/rooms/clock", &host).await.json()["serverMs"]
        .as_i64()
        .unwrap();
    assert!(action["atMs"].as_i64().unwrap().abs_diff(clock) < 2000);
    assert_eq!(job["request"]["revision"], 1);
    snap.state = tonearm_cast::State::Playing;
    snap.position_ms = action["positionMs"].as_u64().unwrap();
    snap.revision += 1;
    let _ = post(&s, &host, REPORT, report(&snap, job["id"].as_u64())).await;
    assert!(s.get(&path, &host).await.json()["followers"][0]["measuredAt"].is_number());
    // A replacement queue belongs to the local player. Ending the room must leave it alone.
    snap.queue = vec![ids[2]];
    snap.revision += 1;
    assert!(post(&s, &host, REPORT, report(&snap, None)).await["job"].is_null());
    assert_eq!(
        s.call("DELETE", &path, Some(&host), None, &[]).await.status,
        StatusCode::NO_CONTENT
    );
    let session = format!("/api/v1/cast/devices/{}/session", leader["device"]);
    assert_eq!(s.get(&session, &host).await.json()["state"], "playing");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn receiver_follows_connect_and_stops_when_the_host_signs_out() {
    let (s, host, receiver, target, ids) = fixture().await;
    let mut snap = player();
    snap.queue = vec![ids[0]];
    snap.state = tonearm_cast::State::Playing;
    snap.position_ms = 1200;
    let leader = publish(&s, &host, &snap).await;
    let room = post(
        &s,
        &host,
        ROOMS,
        json!({"name":"Dinner","leader":leader,"guests":true}),
    )
    .await;
    let path = format!("{ROOMS}/{}", room["id"].as_str().unwrap());
    let guest = post(
        &s,
        "",
        &format!("{path}/join"),
        json!({"invite":room["invite"],"name":"Guest"}),
    )
    .await;
    let token = guest["token"].as_str().unwrap();
    let location = format!("/api/v1/cast/devices/{}/session", target["device"]);
    let view = post(&s, &host, &path, json!({"type":"attach","target":target})).await;
    assert_eq!(view["followers"][0]["output"]["timed"], false);
    wait(&s, &host, &location, |v| {
        v["state"] == "playing" && v["queue"] == json!([ids[0]])
    })
    .await;
    assert_eq!(receiver.loads(), 1);
    let response = s
        .call(
            "POST",
            &path,
            Some(&host),
            Some(json!({"type":"offset","target":target,"offsetMs":6000})),
            &[],
        )
        .await;
    assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
    let offset = post(
        &s,
        &host,
        &path,
        json!({"type":"offset","target":target,"offsetMs":-150}),
    )
    .await;
    assert_eq!(offset["followers"][0]["offsetMs"], -150);
    snap.state = tonearm_cast::State::Paused;
    snap.position_ms = 5000;
    snap.revision += 1;
    post(&s, &host, REPORT, report(&snap, None)).await;
    wait(&s, &host, &location, |v| {
        v["state"] == "paused" && v["positionMs"].as_u64().unwrap_or_default() >= 5000
    })
    .await;
    assert_eq!(
        s.call("POST", "/api/v1/auth/logout", Some(&host), None, &[])
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        s.get(&format!("{path}/guest"), token).await.status,
        StatusCode::NOT_FOUND
    );
    let second = s
        .call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username":"conductor","password":"music rooms"})),
            &[],
        )
        .await
        .json();
    let second = second["token"].as_str().unwrap();
    wait(&s, second, &location, |v| v["state"] == "stopped").await;
    assert_eq!(s.get(ROOMS, second).await.json()["rooms"], json!([]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn cast_follower_preloads_the_winner_instead_of_the_previous_next_track() {
    let (s, host, _speaker, leader, ids) = library(true).await;
    let (addr, loads) = tonearm_cast::testing::television();
    let tv = post(
        &s,
        &host,
        "/api/v1/cast/devices",
        json!({"protocol":"chromecast","address":addr.to_string()}),
    )
    .await;
    let target = json!({"type":"cast","device":tv["id"]});
    let leader_path = format!("/api/v1/cast/devices/{}/session", leader["device"]);
    let follower_path = format!("/api/v1/cast/devices/{}/session", tv["id"]);
    let fades = format!("/api/v1/cast/devices/{}/crossfade", tv["id"]);
    assert!(
        s.call(
            "PUT",
            &fades,
            Some(&host),
            Some(json!({"enabled":true,"smart":true,"seconds":5})),
            &[]
        )
        .await
        .status
        .is_success()
    );
    post(
        &s,
        &host,
        &leader_path,
        json!({"command":{"type":"load","ids":[ids[0],ids[1]],"index":0}}),
    )
    .await;
    let room = post(
        &s,
        &host,
        ROOMS,
        json!({"name":"Two rooms","leader":leader}),
    )
    .await;
    let path = format!("{ROOMS}/{}", room["id"].as_str().unwrap());
    post(&s, &host, &path, json!({"type":"attach","target":target})).await;
    let follower = wait(&s, &host, &follower_path, |v| {
        v["queue"] == json!([ids[0], ids[1]])
    })
    .await;
    assert!(follower.get("transition").is_none());
    assert!(
        loads.try_recv().unwrap()["contentId"]
            .as_str()
            .unwrap()
            .contains("/cast/media/")
    );
    post(&s, &host, &path, json!({"type":"request","trackId":ids[2]})).await;
    post(&s, &host, &path, json!({"type":"seek","positionMs":10000})).await;
    wait(&s, &host, &follower_path, |v| {
        v["queue"] == json!([ids[0], ids[2]]) && v["positionMs"].as_u64().unwrap_or_default() > 9000
    })
    .await;
    assert_eq!(
        s.get(&leader_path, &host).await.json()["queue"],
        json!([ids[0], ids[2], ids[1]])
    );
    assert!(loads.try_recv().is_err());
    post(&s, &host, &path, json!({"type":"detach","target":target})).await;
    assert_eq!(
        s.get(&follower_path, &host).await.json()["state"],
        "stopped"
    );
    assert_eq!(s.get(&leader_path, &host).await.json()["state"], "playing");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn scene_transport_guards_and_holds_the_room_queue() {
    let (s, host, _device, target, ids) = fixture().await;
    let path = format!("/api/v1/cast/devices/{}/session", target["device"]);
    post(
        &s,
        &host,
        &path,
        json!({"command":{"type":"load","ids":[ids[0]],"index":0}}),
    )
    .await;
    let room = post(
        &s,
        &host,
        ROOMS,
        json!({"name":"Kitchen","leader":target,"guests":false}),
    )
    .await;
    let room_path = format!("{ROOMS}/{}", room["id"].as_str().unwrap());
    let transport = |snap: &Value, play: bool| {
        json!({
            "type":"sceneTransport","play":play,"sessionId":snap["sessionId"],"revision":snap["revision"]
        })
    };
    let snap = s.get(&path, &host).await.json();
    let pause = transport(&snap, false);
    let held = post(&s, &host, &room_path, pause.clone()).await;
    assert_eq!(held["held"], true);
    assert_eq!(held["playback"]["state"], "paused");
    assert_eq!(
        s.call("POST", &room_path, Some(&host), Some(pause), &[])
            .await
            .status,
        StatusCode::CONFLICT
    );
    let current = s.get(&path, &host).await.json();
    let resumed = post(&s, &host, &room_path, transport(&current, true)).await;
    assert_eq!(resumed["held"], false);
    assert_eq!(resumed["playback"]["state"], "playing");
    assert_eq!(s.get(&path, &host).await.json()["queue"], snap["queue"]);
}
