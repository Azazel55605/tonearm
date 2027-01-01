use super::*;

struct Browser<'a> {
    server: &'a Server,
    cookie: String,
    context: String,
    audio: Value,
}
impl<'a> Browser<'a> {
    async fn sign_in(server: &'a Server, name: &str) -> Self {
        let reply = server
            .call(
                "POST",
                "/api/v1/player/login",
                None,
                Some(json!({"username":name,"password":"connect fixture"})),
                &[
                    ("x-tonearm-player", "1"),
                    ("origin", "https://example.test"),
                ],
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK);
        let cookie = reply.headers[header::SET_COOKIE].to_str().unwrap();
        for attr in [
            "HttpOnly",
            "SameSite=Strict",
            "Secure",
            "Path=/api/v1/player",
        ] {
            assert!(cookie.contains(attr));
        }
        let cookie = cookie.split(';').next().unwrap().to_string();
        let data = reply.json();
        assert_eq!(data["user"]["username"], name);
        assert!(data.get("token").is_none());
        assert!(!data.to_string().contains("tap_"));
        Self {
            server,
            cookie,
            context: data["context"].as_str().unwrap().to_string(),
            audio: data["audio"].clone(),
        }
    }
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Res {
        self.server
            .call(
                method,
                &format!("/api/v1/player/{path}"),
                None,
                body,
                &[
                    ("cookie", &self.cookie),
                    ("x-tonearm-player", &self.context),
                ],
            )
            .await
    }
    async fn get(&self, path: &str) -> Value {
        let r = self.call("GET", path, None).await;
        assert_eq!(
            r.status,
            StatusCode::OK,
            "{path} {}",
            String::from_utf8_lossy(&r.body)
        );
        r.json()
    }
}

#[tokio::test]
async fn separate_cookies_and_restricted_session_even_for_admin() {
    let s = Server::new().await;
    let admin = connect::login(&s, true, "admin").await;
    let browser = Browser::sign_in(&s, "admin").await;
    let admin_cookie = format!("tonearm_session={admin}");
    let cookie = &browser.cookie;
    let token = cookie.split_once('=').unwrap().1;
    assert_eq!(
        s.get("/api/v1/auth/me", token).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        s.call(
            "GET",
            "/api/v1/player/session",
            Some(&admin),
            None,
            &[("cookie", &admin_cookie)]
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        s.call("GET", "/api/v1/users", None, None, &[("cookie", cookie)])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(browser.get("session").await["context"], browser.context);
    assert_eq!(
        s.call(
            "GET",
            "/api/v1/player/session",
            None,
            None,
            &[("cookie", cookie), ("sec-fetch-site", "cross-site"),]
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    // Presence of a separate valid admin login never authenticates a stale player.
    assert_eq!(
        s.call(
            "GET",
            "/api/v1/player/tracks",
            Some(&admin),
            None,
            &[
                ("cookie", &admin_cookie),
                ("x-tonearm-player", &browser.context),
            ]
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        browser.call("GET", "users", None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        s.call(
            "POST",
            "/api/v1/player/logout",
            None,
            None,
            &[("cookie", cookie)]
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        browser.call("POST", "logout", None).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        browser.call("GET", "session", None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        s.get("/api/v1/auth/me", &admin).await.status,
        StatusCode::OK
    );
}

async fn check_discovery(browser: &Browser<'_>, id: i64) {
    let page = browser.call("POST", "discovery/map", Some(json!({}))).await;
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(page.json()["items"][0]["trackId"], id);
    let graph = browser
        .call("POST", "discovery/universe", Some(json!({})))
        .await;
    assert_eq!(graph.status, StatusCode::OK);
    assert_eq!(graph.json()["coverage"]["total"], 1);
    let write = browser
        .call("PUT", "discovery/origin", Some(json!({})))
        .await;
    assert!(!write.status.is_success());
}

#[tokio::test]
async fn browser_library_playlists_permissions_and_seekable_audio() {
    let s = Server::new().await;
    let admin = connect::login(&s, true, "admin").await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username":"alex","role":"user","password":"connect fixture"})),
        &[],
    )
    .await;
    let a = Browser::sign_in(&s, "admin").await;
    let b = Browser::sign_in(&s, "alex").await;
    testing::write_wav(
        &s.music.join("part.wav"),
        &tags("Needle", "Lena", "Gallery", 1),
        44_100,
        16,
        44_100 * 2,
        Some(&testing::png(32, 32, [4, 6, 9])),
    );
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&admin),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let track = &a.get("tracks?limit=1").await["items"][0];
    assert!(track.get("path").is_none());
    let id = track["id"].as_i64().unwrap();
    check_discovery(&b, id).await;
    let art = track["artworkId"].as_i64().unwrap();
    let img = s
        .call(
            "GET",
            &format!("/api/v1/player/artwork/{art}?size=64&context={}", a.context),
            None,
            None,
            &[("cookie", &a.cookie)],
        )
        .await;
    assert_eq!(img.status, StatusCode::OK);
    assert_eq!(img.headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(b.get("search?q=Need").await["tracks"][0]["id"], id);
    assert_eq!(
        b.get("library/folders").await["folders"][0]["trackCount"],
        1
    );
    let list = a
        .call(
            "POST",
            "playlists",
            Some(json!({"name":"Private","description":"","trackIds":[id]})),
        )
        .await;
    assert_eq!(list.status, StatusCode::CREATED);
    let data = list.json();
    assert_eq!(data["entries"][0]["track"]["title"], "Needle");
    assert_eq!(b.get("playlists").await, json!([]));
    let stale = s
        .call(
            "POST",
            "/api/v1/player/playlists",
            None,
            Some(json!({"name":"Oops"})),
            &[("cookie", &b.cookie), ("x-tonearm-player", &a.context)],
        )
        .await;
    assert_eq!(stale.status, StatusCode::UNAUTHORIZED);
    let path = format!("playlists/{}", data["id"].as_str().unwrap());
    assert_eq!(
        b.call("GET", &path, None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        a.call("DELETE", &path, None).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(a.get("outputs").await["players"], json!([]));
    assert_ne!(
        b.call("GET", "connect/players/unknown", None).await.status,
        StatusCode::OK
    );
    for (format, kind) in [
        ("flac", "transcoded"),
        ("mp3", "transcoded"),
        ("original", "original"),
    ] {
        let reply = a.call("POST", "playback", Some(json!({
            "trackId":id, "device":"Web tab", "positionMs":100, "state":"playing", "format":format,
        }))).await;
        assert_eq!(reply.status, StatusCode::OK);
        let stream = &s.get("/api/v1/streams", &admin).await.json()[0];
        assert_eq!(stream["delivery"]["kind"], kind);
        if kind == "transcoded" {
            assert_eq!(stream["delivery"]["to"], format.to_uppercase());
            assert_eq!(stream["transport"], "modified");
        }
    }
    for (name, mime) in [
        ("original", "audio/wav"),
        ("flac", "audio/flac"),
        ("mp3", "audio/mpeg"),
    ] {
        if name != "original" && a.audio[name] != true {
            continue;
        }
        let path = format!(
            "/api/v1/player/tracks/{id}/audio?format={name}&context={}",
            a.context
        );
        let range = [("cookie", a.cookie.as_str()), ("range", "bytes=0-63")];
        let media = s.call("GET", &path, None, None, &range).await;
        assert_eq!(
            media.status,
            StatusCode::PARTIAL_CONTENT,
            "{name} {}",
            String::from_utf8_lossy(&media.body)
        );
        assert_eq!(media.headers[header::CONTENT_TYPE], mime);
        assert_eq!(media.body.len(), 64);
        assert_eq!(media.headers[header::CACHE_CONTROL], "private, no-store");
        let all = s.call("GET", &path, None, None, &range[..1]).await;
        assert_eq!(all.body[..64], media.body);
        if name == "flac" {
            assert_eq!(&all.body[..4], b"fLaC");
        }
        assert_eq!(
            s.call("GET", &path, None, None, &[("cookie", &b.cookie)])
                .await
                .status,
            StatusCode::UNAUTHORIZED
        );
    }
}
#[tokio::test]
async fn only_permitted_players_can_be_controlled_from_a_current_snapshot() {
    let s = Server::new().await;
    let host = connect::login(&s, true, "admin").await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&host),
        Some(json!({"username":"alex","role":"user","password":"connect fixture"})),
        &[],
    )
    .await;
    let owner = Browser::sign_in(&s, "admin").await;
    let other = Browser::sign_in(&s, "alex").await;
    let report = |body| {
        s.call(
            "POST",
            "/api/v1/connect/report",
            Some(&host),
            Some(body),
            &[],
        )
    };
    assert!(
        tokio::time::timeout(Duration::from_millis(150), report(connect::state(false, 1)))
            .await
            .is_err()
    );
    let mine = owner.get("outputs").await;
    let id = mine["players"][0]["id"].as_str().unwrap();
    let path = format!("connect/players/{id}");
    assert_eq!(owner.get(&path).await["revision"], 1);
    assert_eq!(other.get("outputs").await["players"], json!([]));
    let pause = |revision| {
        Some(json!({"revision":revision,"sessionId":"engine","command":{"type":"pause"}}))
    };
    assert_eq!(
        other.call("POST", &path, pause(1)).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        owner.call("POST", &path, pause(2)).await.status,
        StatusCode::CONFLICT
    );
    assert_eq!(
        owner
            .call("POST", &path, Some(json!({"command":{"type":"pause"}})))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    let agent = async {
        let job = report(connect::state(false, 1)).await.json();
        assert_eq!(
            job["job"]["request"]["action"]["control"]["command"]["type"],
            "pause"
        );
        let mut reply = connect::state(false, 2);
        reply["ack"] = json!({"id":job["job"]["id"],"error":null});
        report(reply).await
    };
    let (_, reply) = tokio::join!(agent, owner.call("POST", &path, pause(1)));
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json()["revision"], 2);
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn browser_controls_a_shared_receiver_without_exposing_its_address() {
    let s = Server::new().await;
    let host = connect::login(&s, true, "admin").await;
    testing::write_wav(
        &s.music.join("player.wav"),
        &tags("Needle", "Lena", "Gallery", 1),
        44100,
        16,
        44100 * 12,
        None,
    );
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&host),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&host).await;
    let renderer = tonearm_cast::testing::Renderer::start().await;
    let saved = s
        .call(
            "POST",
            "/api/v1/cast/devices",
            Some(&host),
            Some(json!({"name":"Kitchen","address":renderer.device.address,"protocol":"upnp"})),
            &[],
        )
        .await
        .json();
    let tab = Browser::sign_in(&s, "admin").await;
    let output = &tab.get("outputs").await["receivers"][0];
    assert_eq!(output["id"], saved["id"]);
    assert_eq!(output["name"], "Kitchen");
    assert!(!output.to_string().contains(&renderer.device.address));
    let path = format!("cast/devices/{}/session", output["id"]);
    let state = tab.get(&path).await;
    let track = tab.get("tracks").await["items"][0]["id"].clone();
    let load = json!({
        "sessionId":state["sessionId"],"revision":state["revision"],
        "command":{"type":"load","ids":[track],"index":0}
    });
    let started = tab.call("POST", &path, Some(load.clone())).await.json();
    assert_eq!(started["state"], "playing", "{started}");
    assert_eq!(
        tab.get(&format!("cast/queue/tracks?ids={track}")).await[0]["id"],
        track
    );
    assert_eq!(
        tab.call("POST", &path, Some(load)).await.status,
        StatusCode::CONFLICT
    );
    assert_eq!(renderer.loads(), 1);
    let stopped = tab
        .call(
            "POST",
            &path,
            Some(json!({
                "sessionId":started["sessionId"], "revision":started["revision"],
                "command":{"type":"stop"}
            })),
        )
        .await
        .json();
    assert_eq!(stopped["state"], "stopped");
}
#[tokio::test]
async fn tab_targets_are_private_independent_and_accept_native_commands() {
    let s = Server::new().await;
    let owner = connect::login(&s, true, "admin").await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&owner),
        Some(json!({
            "username":"other","password":"connect fixture","role":"user"
        })),
        &[],
    )
    .await;
    let other = connect::login(&s, false, "other").await;
    let browser = Browser::sign_in(&s, "admin").await;
    let tab = "a".repeat(32);
    let path = format!("connect/tabs/{tab}");
    let other_tab = format!("connect/tabs/{}", "b".repeat(32));
    let body = json!({"name":"Browser A","shared":true,"positionMs":2300,
        "snapshot":{"queue":[8,9],"index":0,"state":"playing","repeat":"off",
        "shuffle":false,"revision":7,"volume":40,"muted":false}});
    let publish = async |url: &str| {
        assert!(
            tokio::time::timeout(
                Duration::from_millis(150),
                browser.call("POST", url, Some(body.clone()))
            )
            .await
            .is_err()
        );
    };
    publish(&path).await;
    publish(&other_tab).await;
    let mine = browser.get(&format!("outputs?tab={tab}")).await;
    let players = mine["players"].as_array().unwrap();
    assert_eq!(players.len(), 2);
    assert_eq!(players.iter().filter(|p| p["here"] == true).count(), 1);
    let id = players.iter().find(|p| p["here"] == true).unwrap()["id"]
        .as_str()
        .unwrap();
    assert!(tonearm_cast::connect::is_browser(id));
    let endpoint = format!("/api/v1/connect/players/{id}");
    assert_eq!(s.get(&endpoint, &other).await.status, StatusCode::NOT_FOUND);
    assert_eq!(
        s.get(&endpoint, &owner).await.json()["queue"],
        json!([8, 9])
    );
    let command = json!({"sessionId":tab,"revision":7,"action":{"type":"transport",
        "control":{"command":{"type":"volume","level":25}}}});
    let agent = async {
        let job = browser.call("POST", &path, Some(body.clone())).await.json();
        assert_eq!(
            job["job"]["request"],
            json!({"sessionId":tab,"revision":7,"action":{"type":"transport",
            "control":{"sessionId":null,"revision":null,"command":{"type":"volume","level":25}}}})
        );
        let mut reply = body.clone();
        reply["snapshot"]["volume"] = json!(25);
        reply["ack"] = json!({"id":job["job"]["id"]});
        browser.call("POST", &path, Some(reply)).await
    };
    let (_, response) = tokio::join!(
        agent,
        s.call("POST", &endpoint, Some(&owner), Some(command), &[])
    );
    assert_eq!(response.json()["volume"], 25);
    assert_eq!(
        browser.call("DELETE", &other_tab, None).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        browser.get("outputs").await["players"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        browser.call("POST", "logout", None).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(s.get(&endpoint, &owner).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn browser_pages_follow_enriched_titles_and_search_limits_each_kind() {
    let s = Server::new().await;
    let host = connect::login(&s, true, "admin").await;
    for (number, name) in [(1, "Echo East"), (2, "Echo West"), (3, "Echo North")] {
        testing::write_flac(
            &s.music.join(format!("{number}.flac")),
            &tags(name, name, name, number),
            44_100,
            16,
            44_100,
            None,
        );
    }
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&host),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&host).await;
    let tab = Browser::sign_in(&s, "admin").await;
    let results = tab.get("search?q=echo&limit=2").await;
    for kind in ["artists", "albums", "tracks"] {
        let hits = results[kind].as_array().unwrap();
        assert_eq!(hits.len(), 2, "{results}");
        assert_ne!(hits[0]["id"], hits[1]["id"]);
    }
    let db = tonearm_server::db::open(&s.dir.path().join("config/tonearm.db"))
        .await
        .unwrap();
    sqlx::raw_sql(
        "UPDATE recording_tags SET missing_title=1 WHERE track_id IN (SELECT id FROM tracks WHERE title='Echo West');
         INSERT OR REPLACE INTO recording_matches(track_id,status,title)
         SELECT id,'selected','echo east' FROM tracks WHERE title='Echo West';"
    ).execute(&db).await.unwrap();
    let expected: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM track_details ORDER BY title COLLATE NOCASE,id")
            .fetch_all(&db)
            .await
            .unwrap();
    let first = tab.get("tracks?offset=0&limit=2").await;
    let last = tab.get("tracks?offset=2&limit=2").await;
    assert_eq!(first["total"], 3);
    assert_eq!(last["items"].as_array().unwrap().len(), 1);
    assert_eq!(last["items"][0]["title"], "Echo North");
    assert_eq!(
        json!([
            first["items"][0]["id"],
            first["items"][1]["id"],
            last["items"][0]["id"]
        ]),
        json!(expected)
    );
}
