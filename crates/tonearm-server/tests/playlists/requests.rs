use super::*;

struct Account<'a> {
    server: &'a Server,
    token: String,
}

impl Account<'_> {
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        status: StatusCode,
    ) -> Value {
        let res = self
            .server
            .call(
                method,
                &format!("/api/v1/playlists{path}"),
                Some(&self.token),
                body,
                &[],
            )
            .await;
        assert_eq!(
            res.status,
            status,
            "{method} {path}: {}",
            String::from_utf8_lossy(&res.body)
        );
        if status == StatusCode::NO_CONTENT {
            assert_eq!(res.body.as_slice(), b"");
            Value::Null
        } else {
            res.json()
        }
    }
}

async fn session<'a>(s: &'a Server, path: &str, name: &str) -> Account<'a> {
    let reply = s
        .call(
            "POST",
            path,
            None,
            Some(json!({"username":name,"password":"playlist fixture"})),
            &[],
        )
        .await;
    Account {
        server: s,
        token: reply.json()["token"].as_str().unwrap().into(),
    }
}

async fn index(s: &Server, admin: &Account<'_>) {
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&admin.token),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&admin.token).await;
}

async fn database(s: &Server) -> sqlx::SqlitePool {
    tonearm_server::db::open(&s.dir.path().join("config/tonearm.db"))
        .await
        .unwrap()
}

#[tokio::test]
async fn playlist_edits_are_ordered_atomic_and_private_between_sessions() {
    let s = Server::new().await;
    let admin = session(&s, "/api/v1/setup", "admin").await;
    let login = "/api/v1/auth/login";
    let second = session(&s, login, "admin").await;
    let user = s
        .call(
            "POST",
            "/api/v1/users",
            Some(&admin.token),
            Some(json!({"username":"listener","password":"playlist fixture","role":"user"})),
            &[],
        )
        .await
        .json();
    let listener = session(&s, login, "listener").await;
    for n in 1..=6 {
        let album = format!("Album {}", n.min(5));
        testing::write_wav(
            &s.music.join(format!("{n}.wav")),
            &tags(&format!("Song {n}"), "Artist", &album, n),
            44_100,
            16,
            44_100 * n,
            Some(&testing::png(
                30,
                30,
                [u8::try_from(n.min(5)).unwrap(), 20, 40],
            )),
        );
    }
    index(&s, &admin).await;
    let songs = s
        .get("/api/v1/tracks/random?limit=6", &admin.token)
        .await
        .json();
    let song = |n: usize| {
        songs
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == format!("Song {n}"))
            .unwrap()
    };
    let id = |n| song(n)["id"].as_i64().unwrap();
    let art = |n| song(n)["artworkId"].as_i64().unwrap();
    assert_eq!(
        s.call("GET", "/api/v1/playlists", None, None, &[])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    let new = admin
        .call(
            "POST",
            "",
            Some(json!({"name":"  Mix  ","trackIds":[id(6),id(5),id(6),id(4),id(3),id(2),id(1)]})),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(new["name"], "Mix");
    assert_eq!(new["description"], "");
    assert_eq!(new["trackCount"], 6);
    assert_eq!(new["durationMs"], 21000);
    assert_eq!(new["artworkIds"], json!([art(5), art(4), art(3), art(2)]));
    assert_eq!(new["entries"][0]["track"], *song(6));
    let path = format!("/{}", new["id"].as_str().unwrap());
    assert_eq!(second.call("GET", &path, None, StatusCode::OK).await, new);
    assert_eq!(
        listener.call("GET", "", None, StatusCode::OK).await,
        json!([])
    );
    let entry = |n: usize| new["entries"][n]["entryId"].as_str().unwrap();
    for (method, tail, body) in [
        ("GET", "", None),
        ("PATCH", "", Some(json!({"name":"intruder"}))),
        ("DELETE", "", None),
        ("POST", "/tracks", Some(json!({"trackIds":[]}))),
        (
            "POST",
            "/tracks/remove",
            Some(json!({"entryIds":[entry(0)]})),
        ),
        ("PUT", "/order", Some(json!({"entryIds":[]}))),
    ] {
        listener
            .call(
                method,
                &format!("{path}{tail}"),
                body,
                StatusCode::NOT_FOUND,
            )
            .await;
    }
    for body in [
        json!({"name":"  "}),
        json!({"name":"é".repeat(201)}),
        json!({"description":"é".repeat(1001)}),
    ] {
        admin
            .call("PATCH", &path, Some(body), StatusCode::UNPROCESSABLE_ENTITY)
            .await;
    }
    let edited = admin
        .call(
            "PATCH",
            &path,
            Some(json!({"name":"é".repeat(200),"description":"é".repeat(1000)})),
            StatusCode::OK,
        )
        .await;
    assert_eq!(
        edited["description"].as_str().unwrap().chars().count(),
        1000
    );
    for invalid in [-1, 0, 9_000_000] {
        let err = admin
            .call(
                "POST",
                "",
                Some(json!({"name":"rollback","trackIds":[id(1),invalid]})),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
        assert_eq!(
            err["error"]["message"],
            "Some of these tracks are no longer in the library."
        );
    }
    assert_eq!(
        admin
            .call("GET", "", None, StatusCode::OK)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let removed = admin
        .call(
            "POST",
            &format!("{path}/tracks/remove"),
            Some(json!({"entryIds":["absent",entry(0),entry(1)]})),
            StatusCode::OK,
        )
        .await;
    assert_eq!(removed["trackCount"], 4);
    let add_path = format!("{path}/tracks");
    admin
        .call(
            "POST",
            &add_path,
            Some(json!({"trackIds":[id(6),-1]})),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    let added = admin
        .call(
            "POST",
            &add_path,
            Some(json!({"trackIds":[id(6),id(1),id(5),id(6)]})),
            StatusCode::OK,
        )
        .await;
    assert_eq!(
        (added["added"].as_u64(), added["skipped"].as_u64()),
        (Some(2), Some(2))
    );
    let playlist = &added["playlist"];
    assert_eq!(playlist["entries"][4]["trackId"], id(6));
    assert_eq!(playlist["entries"][5]["trackId"], id(5));
    let entries: Vec<_> = playlist["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["entryId"].as_str().unwrap())
        .collect();
    let order_url = format!("/api/v1/playlists{path}/order");
    let mut left = entries.clone();
    left.reverse();
    let mut right = entries.clone();
    right.rotate_left(1);
    let change =
        |ids: &[&str]| Some(json!({"entryIds":ids,"expectedUpdatedAt":playlist["updatedAt"]}));
    let (a, b) = tokio::join!(
        s.call("PUT", &order_url, Some(&admin.token), change(&left), &[]),
        s.call("PUT", &order_url, Some(&second.token), change(&right), &[]),
    );
    let (won, lost) = if a.status.is_success() {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(won.status, StatusCode::OK);
    assert_eq!(lost.status, StatusCode::CONFLICT);
    assert_eq!(
        lost.json()["error"]["message"],
        "This playlist changed on another device. Open it again to see the changes."
    );
    assert_eq!(
        admin.call("GET", &path, None, StatusCode::OK).await,
        won.json()
    );
    let mut duplicated = entries.clone();
    duplicated[1] = duplicated[0];
    let mut unknown = entries.clone();
    unknown[0] = "absent";
    for stale in [json!([]), json!(duplicated), json!(unknown)] {
        admin
            .call(
                "PUT",
                &format!("{path}/order"),
                Some(json!({"entryIds":stale})),
                StatusCode::CONFLICT,
            )
            .await;
    }
    let personal = listener
        .call(
            "POST",
            "",
            Some(json!({"name":"Personal","trackIds":[id(3)]})),
            StatusCode::CREATED,
        )
        .await;
    assert!(personal["entries"][0]["track"]["path"].is_null());
    let private = personal["id"].as_str().unwrap();
    assert_eq!(
        s.call(
            "DELETE",
            &format!("/api/v1/users/{}", user["id"]),
            Some(&admin.token),
            None,
            &[]
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    let db = database(&s).await;
    let leftovers:i64=sqlx::query_scalar("SELECT (SELECT count(*) FROM playlists WHERE id=?1)+(SELECT count(*) FROM playlist_entries WHERE playlist_id=?1)")
        .bind(private).fetch_one(&db).await.unwrap();
    assert_eq!(leftovers, 0);
    admin
        .call("DELETE", &path, None, StatusCode::NO_CONTENT)
        .await;
    assert_eq!(admin.call("GET", "", None, StatusCode::OK).await, json!([]));
}

#[tokio::test]
async fn missing_cue_entries_relink_at_the_same_path_and_offset() {
    let s = Server::new().await;
    let admin = session(&s, "/api/v1/setup", "admin").await;
    build_library(&s.music);
    index(&s, &admin).await;
    let tracks = s.get("/api/v1/tracks/random", &admin.token).await.json();
    let song = |name: &str| {
        tracks
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == name)
            .unwrap()
    };
    let original=admin.call("POST","",Some(json!({"name":"Cues","trackIds":[song("Low Orbit")["id"],song("Café Carrier")["id"],song("Tide Tables")["id"]]})),StatusCode::CREATED).await;
    let path = format!("/{}", original["id"].as_str().unwrap());
    let flac = s.music.join("Kito & Rhee/Slow Signal/Slow Signal.flac");
    let save = s.dir.path().join("unindexed.flac");
    std::fs::rename(&flac, &save).unwrap();
    s.scan(&admin.token).await;
    let gone = admin.call("GET", &path, None, StatusCode::OK).await;
    assert_eq!(gone["trackCount"], 3);
    assert_eq!(gone["durationMs"], song("Tide Tables")["durationMs"]);
    assert_eq!(
        gone["artworkIds"],
        json!([song("Tide Tables")["artworkId"]])
    );
    for i in [0, 1] {
        assert!(gone["entries"][i]["track"].is_null());
        assert_eq!(
            gone["entries"][i]["trackId"],
            original["entries"][i]["trackId"]
        );
        assert_eq!(
            gone["entries"][i]["entryId"],
            original["entries"][i]["entryId"]
        );
    }
    std::fs::rename(&save, &flac).unwrap();
    s.scan(&admin.token).await;
    let back = admin.call("GET", &path, None, StatusCode::OK).await;
    for i in [0, 1] {
        let t = &back["entries"][i]["track"];
        assert_eq!(t["title"], original["entries"][i]["track"]["title"]);
        assert_eq!(t["startMs"], original["entries"][i]["track"]["startMs"]);
        assert_eq!(t["id"], back["entries"][i]["trackId"]);
        assert_eq!(
            back["entries"][i]["entryId"],
            original["entries"][i]["entryId"]
        );
    }
    assert_eq!(back["durationMs"], original["durationMs"]);
}

#[tokio::test]
async fn playlist_limit_counts_unique_entries_and_rolls_back_excess_additions() {
    let s = Server::new().await;
    let admin = session(&s, "/api/v1/setup", "admin").await;
    testing::write_wav(
        &s.music.join("source.wav"),
        &tags("Original", "Artist", "Album", 1),
        44_100,
        16,
        441,
        None,
    );
    index(&s, &admin).await;
    let db = database(&s).await;
    // 10,000 extra offsets in an indexed file exercise the whole public limit
    // without generating 10,000 pieces of fixture audio.
    sqlx::query("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<10000)
        INSERT INTO tracks(file_id,album_id,artist_id,title,duration_ms,start_ms,codec,lossless,created_at,updated_at)
        SELECT t.file_id,t.album_id,t.artist_id,'Segment',1,i,'WAV',1,0,0 FROM n CROSS JOIN tracks t WHERE t.start_ms=0")
        .execute(&db).await.unwrap();
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM tracks ORDER BY id")
        .fetch_all(&db)
        .await
        .unwrap();
    assert_eq!(ids.len(), 10001);
    let response = admin
        .call(
            "POST",
            "",
            Some(json!({"name":"Full","trackIds":&ids[..10000]})),
            StatusCode::CREATED,
        )
        .await;
    assert_eq!(response["trackCount"], 10000);
    let path = format!("/{}", response["id"].as_str().unwrap());
    let tracks = format!("{path}/tracks");
    let dup = admin
        .call(
            "POST",
            &tracks,
            Some(json!({"trackIds":[ids[0],ids[0]]})),
            StatusCode::OK,
        )
        .await;
    assert_eq!(
        (dup["added"].as_i64(), dup["skipped"].as_i64()),
        (Some(0), Some(2))
    );
    let denied = admin
        .call(
            "POST",
            &tracks,
            Some(json!({"trackIds":[ids[10000]]})),
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    assert!(
        denied["error"]["message"]
            .as_str()
            .unwrap()
            .contains("10,000")
    );
    let view = admin.call("GET", "", None, StatusCode::OK).await;
    assert_eq!(view[0]["trackCount"], 10000);
    assert_eq!(view[0]["updatedAt"], response["updatedAt"]);
    let reversed: Vec<_> = response["entries"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .map(|e| &e["entryId"])
        .collect();
    let moved = admin
        .call(
            "PUT",
            &format!("{path}/order"),
            Some(json!({"entryIds":reversed,"expectedUpdatedAt":response["updatedAt"]})),
            StatusCode::OK,
        )
        .await;
    assert_eq!(moved["entries"][0]["trackId"], ids[9999]);
    assert_eq!(moved["entries"][9999]["trackId"], ids[0]);
}

#[tokio::test]
async fn sharing_respects_roles_versions_downloads_and_revocation() {
    use StatusCode as Code;
    let s = Server::new().await;
    let owner = session(&s, "/api/v1/setup", "owner").await;
    let listener = s
        .call(
            "POST",
            "/api/v1/users",
            Some(&owner.token),
            Some(json!({"username":"Listener","password":"playlist fixture","role":"user"})),
            &[],
        )
        .await
        .json();
    let member = session(&s, "/api/v1/auth/login", "listener").await;
    let song = tags("Together", "T", "Record", 1);
    testing::write_wav(&s.music.join("t.wav"), &song, 44100, 16, 44100, None);
    index(&s, &owner).await;
    let id = s
        .get("/api/v1/tracks/random?limit=1", &owner.token)
        .await
        .json()[0]["id"]
        .clone();
    let created = owner
        .call("POST", "", Some(json!({"name":"Together"})), Code::CREATED)
        .await;
    assert_eq!(created["role"], "owner");
    let path = format!("/{}", created["id"].as_str().unwrap());
    let acl = format!("{path}/members");
    let remove = format!("{acl}/{}", listener["id"]);
    let add = format!("{path}/tracks");
    let invite = |role: &str| Some(json!({"username":"listener","role":role}));
    member.call("GET", &path, None, Code::NOT_FOUND).await;
    let roster = owner.call("PUT", &acl, invite("viewer"), Code::OK).await;
    assert_eq!(roster[1]["userId"], listener["id"]);
    assert_eq!(
        roster[1]["username"].as_str().unwrap().to_lowercase(),
        "listener"
    );
    assert_eq!(owner.call("GET", &acl, None, Code::OK).await, roster);
    let list = member.call("GET", "", None, Code::OK).await;
    assert_eq!(list[0]["role"], "viewer");
    assert_eq!(list[0]["ownerName"], "owner");
    member
        .call(
            "POST",
            &add,
            Some(json!({"trackIds":[id]})),
            Code::FORBIDDEN,
        )
        .await;
    member
        .call("PUT", &acl, invite("editor"), Code::NOT_FOUND)
        .await;
    owner.call("PUT", &acl, invite("editor"), Code::OK).await;
    let changes = "/api/v1/library/changes";
    let before = s.get(changes, &member.token).await.json();
    let details = member
        .call("POST", &add, Some(json!({"trackIds":[id,id]})), Code::OK)
        .await;
    assert_eq!(details["playlist"]["role"], "editor");
    assert_eq!(details["added"], 1);
    let after = s.get(changes, &member.token).await.json();
    assert!(after["playlists"].as_i64() > before["playlists"].as_i64());
    owner
        .call(
            "PUT",
            &format!("{path}/order"),
            Some(json!({
                "entryIds": [details["playlist"]["entries"][0]["entryId"]],
                "expectedUpdatedAt": created["updatedAt"]
            })),
            Code::CONFLICT,
        )
        .await;
    member.call("DELETE", &path, None, Code::FORBIDDEN).await;
    owner.call("DELETE", &remove, None, Code::NO_CONTENT).await;
    member.call("GET", &path, None, Code::NOT_FOUND).await;
    member
        .call("PATCH", &path, Some(json!({"name":"No"})), Code::NOT_FOUND)
        .await;
    owner.call("PUT", &acl, invite("editor"), Code::OK).await;
    member.call("DELETE", &remove, None, Code::NO_CONTENT).await;
    assert_eq!(member.call("GET", "", None, Code::OK).await, json!([]));
}
#[path = "personal.rs"]
mod personal;
