use super::*;
use tonearm_listening::now_ms;

async fn send(
    s: &Server,
    token: &str,
    method: &str,
    path: &str,
    data: Value,
    status: u16,
) -> Value {
    let response = s
        .call(
            method,
            &format!("/api/v1/{path}"),
            Some(token),
            (!data.is_null()).then_some(data),
            &[],
        )
        .await;
    assert_eq!(
        response.status,
        status,
        "{method} {path}: {}",
        String::from_utf8_lossy(&response.body)
            .chars()
            .take(400)
            .collect::<String>()
    );
    if status == 204 {
        Value::Null
    } else {
        response.json()
    }
}
async fn fixture() -> (Server, String, Value) {
    let s = Server::new().await;
    let token = connect::login(&s, true, "admin").await;
    for n in 1..=3 {
        testing::write_wav(
            &s.music.join(format!("{n}.wav")),
            &tags(&format!("Song {n}"), "Lena Osk", "Quiet Machinery", n),
            44100,
            16,
            44100 * n,
            None,
        );
    }
    std::fs::write(
        s.music.join("cover.png"),
        testing::png(400, 400, [79, 111, 125]),
    )
    .unwrap();
    let result = s
        .call(
            "POST",
            "/api/v1/library/roots",
            Some(&token),
            Some(json!({"path":s.music})),
            &[],
        )
        .await;
    assert!(result.status.is_success());
    s.scan(&token).await;
    let song = &s.get("/api/v1/tracks/random?limit=1", &token).await.json()[0];
    let card = send(
        &s,
        &token,
        "POST",
        "jukebox/cards",
        json!({"selection":{"type":"album","id":song["album"]["id"]}}),
        201,
    )
    .await;
    assert_eq!(card["info"]["title"], "Quiet Machinery");
    assert!(card["info"]["artworkId"].is_number());
    (s, token, card)
}
async fn other(s: &Server, token: &str) -> String {
    let res = s
        .call(
            "POST",
            "/api/v1/users",
            Some(token),
            Some(json!({"username":"other","password":"connect fixture","role":"user"})),
            &[],
        )
        .await;
    assert!(res.status.is_success());
    connect::login(s, false, "other").await
}
#[tokio::test]
async fn private_by_default_share_reassign_and_revoke() {
    let (s, user, card) = fixture().await;
    let guest = other(&s, &user).await;
    let path = format!("jukebox/cards/{}", card["id"].as_str().unwrap());
    assert_eq!(
        card["uri"],
        format!("tonearm://card/{}", card["id"].as_str().unwrap())
    );
    send(&s, &guest, "GET", &path, Value::Null, 404).await;
    send(
        &s,
        &guest,
        "POST",
        "jukebox/pairings",
        json!({"name":"Kitchen","type":"homeAssistant","outputs":[]}),
        403,
    )
    .await;
    let play = format!("{path}/play");
    let queue = send(&s, &user, "POST", &play, json!({"revision":1}), 200).await;
    assert_eq!(queue["ids"].as_array().unwrap().len(), 3);
    let list = send(
        &s,
        &user,
        "POST",
        "playlists",
        json!({"name":"A private list","trackIds":[queue["ids"][1],queue["ids"][0]]}),
        201,
    )
    .await;
    let change =
        json!({"revision":1,"shared":true,"selection":{"type":"playlist","id":list["id"]}});
    let replace = send(&s, &user, "PUT", &path, change.clone(), 200).await;
    assert_eq!(replace["uri"], card["uri"]);
    send(&s, &user, "PUT", &path, change, 409).await;
    send(&s, &user, "POST", &play, json!({"revision":1}), 409).await;
    assert_eq!(
        send(&s, &guest, "GET", "jukebox/cards", Value::Null, 200).await,
        json!([])
    );
    let shared = send(&s, &guest, "GET", &path, Value::Null, 200).await;
    assert_eq!(shared["mine"], false);
    assert!(shared.get("selection").is_none());
    assert_eq!(
        send(&s, &guest, "POST", &play, json!({"revision":2}), 200).await["ids"],
        json!([queue["ids"][1], queue["ids"][0]])
    );
    send(
        &s,
        &guest,
        "POST",
        "jukebox/print",
        json!({"cards":[card["id"]]}),
        403,
    )
    .await;
    send(&s, &guest, "DELETE", &path, Value::Null, 404).await;
    let station=send(&s,&user,"POST","radio/stations",json!({"name":"Private","station":{"library":"server","seed":{"kind":"album","id":card["selection"]["id"]}}}),201).await;
    send(
        &s,
        &user,
        "PUT",
        &path,
        json!({"revision":2,"shared":true,"selection":{"type":"station","id":station["id"]}}),
        200,
    )
    .await;
    assert_eq!(
        send(&s, &user, "POST", &play, json!({"revision":3}), 200).await["type"],
        "radio"
    );
    let batch = send(&s, &guest, "POST", &play, json!({"revision":3}), 200).await;
    assert_eq!(batch["type"], "tracks");
    assert!(batch.get("station").is_none());
    send(&s, &user, "DELETE", &path, Value::Null, 204).await;
    send(&s, &guest, "GET", &path, Value::Null, 404).await;
    send(&s, &user, "POST", &play, json!({"revision":3}), 404).await;
}

#[tokio::test]
async fn print_is_self_contained_and_escapes_text() {
    let (s, token, card) = fixture().await;
    let path = format!("jukebox/cards/{}", card["id"].as_str().unwrap());
    let malicious = "<script>alert(1)</script>&";
    let special = send(
        &s,
        &token,
        "POST",
        "jukebox/cards",
        json!({"selection":card["selection"],"label":malicious}),
        201,
    )
    .await;
    let preview = send(
        &s,
        &token,
        "POST",
        "jukebox/print",
        json!({"cards":[special["id"]]}),
        200,
    )
    .await;
    let html = preview["html"].as_str().unwrap();
    assert!(html.contains("&lt;script&gt;") && !html.contains(malicious));
    assert!(html.contains("data:image/jpeg;base64,") && !html.contains(&token));
    assert!(html.contains("<svg") && !html.contains("/api/v1/"));
    assert_eq!(preview["perPage"], 8);
    send(
        &s,
        &token,
        "POST",
        "jukebox/print",
        json!({"cards":[]}),
        400,
    )
    .await;
    for (format, paper, style, capacity) in [
        ("wallet", "a4", "paper", 8),
        ("square", "letter", "sleeve", 4),
        ("postcard", "a4", "ink", 2),
        ("square", "single", "paper", 1),
        ("wallet", "single", "sleeve", 1),
        ("postcard", "single", "ink", 1),
        ("square", "a4", "paper", 6),
        ("wallet", "letter", "ink", 8),
        ("postcard", "letter", "paper", 2),
    ] {
        let sheet=send(&s,&token,"POST","jukebox/print",json!({"cards":vec![card["id"].clone();capacity+1],"paper":paper,"style":style,"format":format,"artwork":style!="paper"}),200).await;
        assert_eq!(sheet["perPage"], capacity);
        assert_eq!(sheet["pages"], 2);
        assert_eq!(
            sheet["html"].as_str().unwrap().matches("<section>").count(),
            2
        );
    }
    send(&s, &token, "DELETE", &path, Value::Null, 204).await;
    send(
        &s,
        &token,
        "POST",
        "jukebox/print",
        json!({"cards":[card["id"]]}),
        404,
    )
    .await;
}
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::{connect_async, tungstenite::Message};

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn kiosk(s: &Server, token: &str, url: &str) -> (Socket, Value) {
    let paired = sendspin::browser(s, token).await;
    let (mut socket, _) = connect_async(url).await.unwrap();
    socket
        .send(Message::text(json!({"token":paired["token"]}).to_string()))
        .await
        .unwrap();
    let first = socket.next().await.unwrap().unwrap();
    let group =
        serde_json::from_str::<Value>(first.to_text().unwrap()).unwrap()["payload"]["groupId"]
            .clone();
    (socket, json!({"type":"connect","player":group}))
}

async fn socket_server(s: &Server) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "ws://{}/api/v1/sendspin/browser",
        listener.local_addr().unwrap()
    );
    let app = s.app.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

const READER: &str = "jukebox/reader";
const PAIR: &str = "jukebox/pairings";
const HA: &str = "home-assistant";

async fn edge(s: &Server, token: &str, seq: i64, card: &Value, code: u16) -> Value {
    send(
        s,
        token,
        "POST",
        READER,
        json!({"sequence":seq,"observedAt":now_ms(),"card":card}),
        code,
    )
    .await
}

#[tokio::test]
async fn two_readers_require_removal_and_never_redirect_or_retry() {
    let (s, user, card) = fixture().await;
    let url = socket_server(&s).await;
    let (_kitchen, first) = kiosk(&s, &user, &url).await;
    let (study, second) = kiosk(&s, &user, &url).await;
    let a = send(
        &s,
        &user,
        "POST",
        PAIR,
        json!({"name":"Kitchen","type":"reader","output":first}),
        201,
    )
    .await;
    let b = send(
        &s,
        &user,
        "POST",
        PAIR,
        json!({"name":"Study","type":"reader","output":second}),
        201,
    )
    .await;
    let (one, two) = (a["token"].as_str().unwrap(), b["token"].as_str().unwrap());
    assert!(
        !send(&s, &user, "GET", PAIR, Value::Null, 200)
            .await
            .to_string()
            .contains(one)
    );
    send(&s, one, "GET", "jukebox/cards", Value::Null, 401).await;
    send(&s, one, "GET", HA, Value::Null, 401).await;
    let start = send(&s, one, "GET", READER, Value::Null, 200).await;
    assert_eq!(start["sequence"], 0);
    send(
        &s,
        one,
        "POST",
        READER,
        json!({"sequence":1,"observedAt":1,"card":card["id"]}),
        409,
    )
    .await;
    assert_eq!(
        edge(&s, one, 1, &card["uri"], 200).await["action"],
        "started"
    );
    edge(&s, one, 1, &card["id"], 409).await;
    assert_eq!(edge(&s, one, 2, &card["id"], 200).await["action"], "held");
    let queue = |out: &Value| format!("connect/players/{}", out["player"].as_str().unwrap());
    let astate = send(&s, &user, "GET", &queue(&first), Value::Null, 200).await;
    assert_eq!(astate["queue"].as_array().unwrap().len(), 3);
    assert_eq!(
        send(&s, &user, "GET", &queue(&second), Value::Null, 200).await["queue"],
        json!([])
    );
    let path = format!("{PAIR}/{}", a["id"].as_str().unwrap());
    let policy = json!({"name":"Portable","type":"reader","output":second,"pauseHistory":true});
    send(&s, one, "PUT", &path, policy.clone(), 401).await;
    let edited = send(&s, &user, "PUT", &path, policy.clone(), 200).await;
    assert_eq!(edited["policy"], policy);
    assert!(edited.get("token").is_none());
    edge(&s, one, 3, &card["id"], 409).await;
    assert_eq!(edge(&s, one, 4, &card["id"], 200).await["action"], "held");
    edge(&s, one, 5, &Value::Null, 200).await;
    assert_eq!(
        edge(&s, one, 6, &card["id"], 200).await["action"],
        "started"
    );
    assert_eq!(
        send(&s, &user, "GET", &queue(&second), Value::Null, 200).await["queue"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        edge(&s, two, 1, &card["id"], 200).await["action"],
        "started"
    );
    assert_eq!(
        edge(&s, two, 2, &Value::Null, 200).await["action"],
        "removed"
    );
    drop(study);
    for _ in 0..50 {
        if s.get(&format!("/api/v1/{}", queue(&second)), &user)
            .await
            .status
            == 404
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    edge(&s, two, 3, &card["id"], 404).await;
    assert_eq!(edge(&s, two, 4, &card["id"], 200).await["action"], "held");
    assert_eq!(
        send(&s, &user, "GET", &queue(&first), Value::Null, 200).await["revision"],
        astate["revision"]
    );
    send(
        &s,
        &user,
        "DELETE",
        &format!("{PAIR}/{}", a["id"].as_str().unwrap()),
        Value::Null,
        204,
    )
    .await;
    send(&s, one, "GET", READER, Value::Null, 401).await;
}

#[tokio::test]
async fn home_assistant_scopes_controls_metadata_and_scene_buttons_to_a_group() {
    let (s, user, card) = fixture().await;
    let url = socket_server(&s).await;
    let (_kitchen, output) = kiosk(&s, &user, &url).await;
    send(&s,&user,"PUT","scenes",json!({"revision":0,"scenes":[{"id":"quiet","name":"Reading","volume":19},{"id":"other","name":"Other","volume":50}]}),200).await;
    let scene = send(
        &s,
        &user,
        "POST",
        "jukebox/cards",
        json!({"selection":{"type":"scene","id":"quiet"}}),
        201,
    )
    .await;
    let path = |c: &Value| format!("jukebox/cards/{}/play", c["id"].as_str().unwrap());
    assert_eq!(
        send(&s, &user, "POST", &path(&scene), json!({"revision":1}), 200).await["type"],
        "scene"
    );
    send(
        &s,
        &user,
        "POST",
        &path(&card),
        json!({"revision":1,"output":output}),
        200,
    )
    .await;
    let directory = send(&s, &user, "GET", "jukebox/outputs", Value::Null, 200).await;
    assert_eq!(directory[0]["output"], output);
    assert_eq!(directory[0]["kind"], "group");
    assert_eq!(directory[0]["scenes"][0]["id"], "quiet");
    let ha=send(&s,&user,"POST",PAIR,json!({"type":"homeAssistant","name":"House","outputs":[{"output":output,"transport":true,"metadata":true,"scenes":["quiet"],"cards":[{"id":card["id"],"revision":1}]}]}),201).await;
    let key = ha["token"].as_str().unwrap();
    send(
        &s,
        &user,
        "PUT",
        &format!("{PAIR}/{}", ha["id"].as_str().unwrap()),
        json!({"type":"reader","name":"Wrong key","output":output}),
        404,
    )
    .await;
    send(&s, key, "GET", READER, Value::Null, 401).await;
    send(&s, key, "GET", "connect", Value::Null, 401).await;
    let data = send(&s, key, "GET", HA, Value::Null, 200).await;
    let player = &data["outputs"][0];
    assert_eq!(player["track"]["title"], "Song 1");
    assert!(player["positionMs"].is_number());
    assert!(player["shuffle"].is_boolean());
    assert!(player.get("volume").is_none());
    assert_eq!(player["scenes"], json!([{"id":"quiet","name":"Reading"}]));
    let command = |current: &Value, action: Value| json!({"output":current["id"],"sessionId":current["sessionId"],"revision":current["revision"],"action":action});
    send(
        &s,
        key,
        "POST",
        HA,
        command(player, json!({"type":"volume","level":80})),
        403,
    )
    .await;
    send(
        &s,
        key,
        "POST",
        HA,
        command(player, json!({"type":"scene","id":"other"})),
        403,
    )
    .await;
    let mut wrong = command(player, json!({"type":"pause"}));
    wrong["output"] = json!("cast-1");
    send(&s, key, "POST", HA, wrong, 403).await;
    let pause = command(player, json!({"type":"pause"}));
    send(&s, key, "POST", HA, pause.clone(), 204).await;
    send(&s, key, "POST", HA, pause, 409).await;
    let latest = send(&s, key, "GET", HA, Value::Null, 200).await;
    assert_eq!(latest["outputs"][0]["state"], "paused");
    send(
        &s,
        key,
        "POST",
        HA,
        command(&latest["outputs"][0], json!({"type":"scene","id":"quiet"})),
        204,
    )
    .await;
    // The scene may change volume. Inspect it as the owner, since this
    // particular Home Assistant pairing cannot read or set the level.
    let endpoint = format!("connect/players/{}", output["player"].as_str().unwrap());
    assert_eq!(
        send(&s, &user, "GET", &endpoint, Value::Null, 200).await["volume"],
        19
    );
    let latest = send(&s, key, "GET", HA, Value::Null, 200).await;
    assert_eq!(latest["outputs"][0]["cards"][0]["id"], card["id"]);
    let start = json!({"type":"card","id":card["id"]});
    send(
        &s,
        key,
        "POST",
        HA,
        command(&latest["outputs"][0], start.clone()),
        204,
    )
    .await;
    let card_path = format!("jukebox/cards/{}", card["id"].as_str().unwrap());
    send(
        &s,
        &user,
        "PUT",
        &card_path,
        json!({"revision":1,"selection":scene["selection"]}),
        200,
    )
    .await;
    let latest = send(&s, key, "GET", HA, Value::Null, 200).await;
    assert_eq!(latest["outputs"][0]["cards"], json!([]));
    send(
        &s,
        key,
        "POST",
        HA,
        command(&latest["outputs"][0], start),
        403,
    )
    .await;
    let limited = send(
        &s,
        &user,
        "POST",
        PAIR,
        json!({"type":"homeAssistant","name":"Read only","outputs":[{"output":output}]}),
        201,
    )
    .await;
    let view = send(
        &s,
        limited["token"].as_str().unwrap(),
        "GET",
        HA,
        Value::Null,
        200,
    )
    .await;
    for field in [
        "track",
        "positionMs",
        "shuffle",
        "repeat",
        "volume",
        "muted",
    ] {
        assert!(view["outputs"][0].get(field).is_none(), "{field}");
    }
    assert_eq!(view["outputs"][0]["controls"], json!([]));
    send(
        &s,
        &user,
        "DELETE",
        &format!("{PAIR}/{}", ha["id"].as_str().unwrap()),
        Value::Null,
        204,
    )
    .await;
    send(&s, key, "GET", HA, Value::Null, 401).await;
}
#[tokio::test]
async fn connect_receives_only_its_own_synced_scene_and_stale_players_drop_out() {
    use tonearm_cast::{Snapshot, connect::Details};
    let s = Server::new().await;
    let host = connect::login(&s, true, "admin").await;
    let guest = other(&s, &host).await;
    let snap = Snapshot {
        session_id: "engine".into(),
        revision: 2,
        connect: Some(Box::new(Details {
            scenes: true,
            ..Details::default()
        })),
        ..Snapshot::default()
    };
    let report = json!({"snapshot":snap,"name":"Desk","shared":true,"positionMs":0});
    let publish = |data| send(&s, &host, "POST", "connect/report", data, 200);
    assert!(
        tokio::time::timeout(Duration::from_millis(150), publish(report.clone()))
            .await
            .is_err()
    );
    let opts = send(&s, &host, "GET", "jukebox/outputs", Value::Null, 200).await;
    let output = opts[0]["output"].clone();
    assert_eq!(opts[0]["kind"], "connect");
    assert_eq!(opts[0]["here"], true);
    for login in [&host, &guest] {
        send(&s,login,"PUT","scenes",json!({"revision":0,"scenes":[{"id":"desk","name":"Reading","target":"local","volume":20}]}),200).await;
    }
    let scene = json!({"selection":{"type":"scene","id":"desk"}});
    let guest_card = send(&s, &guest, "POST", "jukebox/cards", scene, 201).await;
    let path = format!("jukebox/cards/{}/play", guest_card["id"].as_str().unwrap());
    send(
        &s,
        &guest,
        "POST",
        &path,
        json!({"revision":1,"output":output}),
        409,
    )
    .await;
    let pair=send(&s,&host,"POST",PAIR,json!({"type":"homeAssistant","name":"Desk","outputs":[{"output":output,"scenes":["desk"]}]}),201).await;
    let key = pair["token"].as_str().unwrap();
    let data = send(&s, key, "GET", HA, Value::Null, 200).await;
    let command = json!({"output":data["outputs"][0]["id"],"sessionId":"engine","revision":2,"action":{"type":"scene","id":"desk"}});
    let player = async {
        let got = publish(report.clone()).await;
        let action = &got["job"]["request"]["action"];
        assert_eq!(action["type"], "scene");
        let sc: Value = serde_json::from_str(action["definition"].as_str().unwrap()).unwrap();
        assert_eq!(sc["id"], "desk");
        let mut reply = report.clone();
        reply["ack"] = json!({"id":got["job"]["id"],"error":null});
        publish(reply).await;
    };
    tokio::join!(player, send(&s, key, "POST", HA, command, 204));
    send(&s, &host, "DELETE", "connect/report", Value::Null, 204).await;
    let offline = send(&s, key, "GET", HA, Value::Null, 200).await;
    assert_eq!(offline["outputs"][0]["id"], data["outputs"][0]["id"]);
    assert_eq!(offline["outputs"][0]["available"], false);
}
#[tokio::test]
async fn administrators_can_manage_other_cards_without_implicit_playback_grants() {
    let (s, admin, album) = fixture().await;
    let owner = other(&s, &admin).await;
    let mine = send(
        &s,
        &owner,
        "POST",
        "jukebox/cards",
        json!({"selection":album["selection"],"label":"Drive"}),
        201,
    )
    .await;
    let id = mine["id"].as_str().unwrap();
    let user_path = format!("jukebox/cards/{id}");
    let list = "jukebox/admin/cards";
    let path = format!("{list}/{id}");
    let print = "jukebox/admin/print";
    let sheet = json!({"cards":[id],"paper":"single","format":"square"});
    let edit = json!({"label":"Library mix","revision":1,"shared":true});
    for (method, page, body) in [
        ("GET", list.to_owned(), Value::Null),
        ("GET", format!("{path}/choices?kind=album"), Value::Null),
        ("PUT", path.clone(), edit.clone()),
        ("DELETE", format!("{path}?revision=1"), Value::Null),
        ("POST", print.to_owned(), sheet.clone()),
    ] {
        send(&s, &owner, method, &page, body, 403).await;
    }
    send(&s, &admin, "GET", &user_path, Value::Null, 404).await;
    send(
        &s,
        &admin,
        "POST",
        &format!("{user_path}/play"),
        json!({"revision":1}),
        404,
    )
    .await;
    send(&s, &admin, "POST", "jukebox/print", sheet.clone(), 404).await;
    for query in ["OTHER", "drive", id] {
        let page = send(
            &s,
            &admin,
            "GET",
            &format!("{list}?q={query}&offset=0"),
            Value::Null,
            200,
        )
        .await;
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["username"], "other");
        assert_eq!(page["items"][0]["info"]["title"], album["info"]["title"]);
        assert_eq!(page["items"][0]["shared"], false);
    }
    let proof = send(&s, &admin, "POST", print, sheet, 200).await;
    assert!(proof["html"].as_str().unwrap().contains("Drive"));
    assert_eq!(proof["pageWidthMm"], 88.0);
    send(&s, &admin, "PUT", &path, edit.clone(), 204).await;
    send(&s, &admin, "PUT", &path, edit, 409).await;
    send(
        &s,
        &admin,
        "DELETE",
        &format!("{path}?revision=1"),
        Value::Null,
        409,
    )
    .await;
    let shared = send(&s, &admin, "GET", &user_path, Value::Null, 200).await;
    assert_eq!(shared["mine"], false);
    assert_eq!(shared["label"], "Library mix");
    assert!(shared.get("selection").is_none());
    send(
        &s,
        &admin,
        "PUT",
        "scenes",
        json!({"revision":0,"scenes":[{"id":"admin","name":"Admin only","volume":20}]}),
        200,
    )
    .await;
    send(
        &s,
        &owner,
        "PUT",
        "scenes",
        json!({"revision":0,"scenes":[{"id":"late","name":"After hours","volume":15}]}),
        200,
    )
    .await;
    let choices = |kind: &str| format!("{path}/choices?kind={kind}&q=&offset=0");
    let scenes = send(&s, &admin, "GET", &choices("scene"), Value::Null, 200).await;
    assert_eq!(
        scenes["items"],
        json!([{"selection":{"type":"scene","id":"late"},"title":"After hours"}])
    );
    let albums = send(&s, &admin, "GET", &choices("album"), Value::Null, 200).await;
    assert_eq!(albums["items"][0]["selection"], mine["selection"]);
    for kind in ["station", "playlist"] {
        assert_eq!(
            send(&s, &admin, "GET", &choices(kind), Value::Null, 200).await["items"],
            json!([])
        );
    }
    for (scene, status) in [("admin", 404), ("late", 204)] {
        send(&s,&admin,"PUT",&path,json!({"label":"After hours","revision":2,"selection":{"type":"scene","id":scene},"shared":false}),status).await;
    }
    send(&s, &admin, "GET", &user_path, Value::Null, 404).await;
    let changed = send(&s, &owner, "GET", &user_path, Value::Null, 200).await;
    assert_eq!(changed["revision"], 3);
    assert_eq!(changed["uri"], mine["uri"]);
    assert_eq!(changed["selection"]["id"], "late");
    send(
        &s,
        &owner,
        "PUT",
        "scenes",
        json!({"revision":1,"scenes":[]}),
        200,
    )
    .await;
    let orphaned = send(
        &s,
        &admin,
        "GET",
        &format!("{list}?q=other"),
        Value::Null,
        200,
    )
    .await;
    assert!(orphaned["items"][0]["info"].is_null());
    send(
        &s,
        &admin,
        "DELETE",
        &format!("{path}?revision=3"),
        Value::Null,
        204,
    )
    .await;
    send(&s, &owner, "GET", &user_path, Value::Null, 404).await;
}
