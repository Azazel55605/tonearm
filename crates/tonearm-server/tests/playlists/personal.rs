use super::*;
use StatusCode as Code;

impl Account<'_> {
    async fn personal(&self, action: Value, status: Code) -> Value {
        let res = self
            .server
            .call(
                "POST",
                "/api/v1/personal",
                Some(&self.token),
                Some(action.clone()),
                &[],
            )
            .await;
        assert_eq!(
            res.status,
            status,
            "{action}: {}",
            String::from_utf8_lossy(&res.body)
        );
        if res.status == Code::NO_CONTENT {
            Value::Null
        } else {
            res.json()
        }
    }
    async fn read(&self, action: Value) -> Value {
        self.personal(action, Code::OK).await
    }
    async fn write(&self, action: Value) {
        self.personal(action, Code::NO_CONTENT).await;
    }
}

#[tokio::test]
async fn personal_tools_survive_scan_and_enforce_account_and_editor_boundaries() {
    let s = Server::new().await;
    let a = session(&s, "/api/v1/setup", "admin").await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&a.token),
        Some(json!({"username":"guest","password":"playlist fixture","role":"user"})),
        &[],
    )
    .await;
    let b = session(&s, "/api/v1/auth/login", "guest").await;
    let audio = s.music.join("part & one.flac");
    let write = || {
        testing::write_flac(
            &audio,
            &FixtureTags {
                genre: Some("Jazz"),
                year: Some(1975),
                extra: &[("CHAPTER001", "00:00:02.30"), ("CHAPTER001NAME", "Start")],
                ..tags("Part", "Artist", "Record", 1)
            },
            48000,
            16,
            480_000,
            None,
        );
    };
    write();
    std::fs::write(
        audio.with_extension("lrc"),
        "[00:02.43]sample search phrase",
    )
    .unwrap();
    index(&s, &a).await;
    let songs = s
        .get("/api/v1/tracks/random?limit=1", &a.token)
        .await
        .json();
    let track = &songs[0]["id"];
    let item = json!({"kind":"track","id":track});
    let chapters = s
        .get(&format!("/api/v1/tracks/{track}/chapters"), &a.token)
        .await
        .json();
    assert_eq!(chapters[0]["positionMs"], 2300);
    let list = a
        .call(
            "POST",
            "",
            Some(json!({"name":"My list","trackIds":[track]})),
            Code::CREATED,
        )
        .await;
    let id = list["id"].as_str().unwrap();
    let original = &list["updatedAt"];
    let history = json!({"type":"playlistHistory","playlist":id});
    b.personal(history.clone(), Code::NOT_FOUND).await;
    let share = |role: &str| json!({"username":"guest","role":role});
    a.call(
        "PUT",
        &format!("/{id}/members"),
        Some(share("viewer")),
        Code::OK,
    )
    .await;
    let folder = a.read(json!({"type":"saveFolder","name":"Travel"})).await;
    let place = json!({"type":"movePlaylist","playlist":id,"folder":folder["id"]});
    b.personal(place.clone(), Code::NOT_FOUND).await;
    a.write(place).await;
    assert_eq!(
        a.read(json!({"type":"folders"})).await[0]["playlists"],
        json!([id])
    );
    let restore = |v: &Value| json!({"type":"restorePlaylist","playlist":id,"version":original,"expectedUpdatedAt":v});
    b.personal(restore(original), Code::FORBIDDEN).await;
    for format in ["m3u", "m3u8", "xspf"] {
        let file = b
            .read(json!({"type":"exportPlaylist","playlist":id,"format":format}))
            .await;
        assert!(
            !file["text"]
                .as_str()
                .unwrap()
                .contains(s.music.to_str().unwrap())
        );
        let review = b
            .read(json!({"type":"reviewImport","format":format,"text":file["text"]}))
            .await;
        assert_eq!(review["entries"][0]["candidates"], json!([track]), "{file}");
    }
    let tag = a.read(json!({"type":"saveTag","name":"Bass test"})).await;
    let attach =
        json!({"type":"tagItem","item":{"kind":"playlist","id":id},"tag":tag["id"],"on":true});
    b.personal(attach.clone(), Code::NOT_FOUND).await;
    a.write(attach).await;
    assert_eq!(
        a.read(json!({"type":"tagged","tag":tag["id"]})).await["playlists"],
        json!([id])
    );
    let search = json!({"type":"search","query":"tag:\"Bass test\" genre:jazz year:1970-1980 lyrics:\"search phrase\""});
    assert_eq!(
        a.read(search.clone()).await["items"][0]["lyric"]["positionMs"],
        2430
    );
    assert_eq!(b.read(search.clone()).await["items"], json!([]));
    std::fs::write(audio.with_extension("lrc"), "").unwrap();
    s.scan(&a.token).await;
    assert_eq!(a.read(search).await["items"], json!([]));
    let smart=s.call("POST","/api/v1/smart-playlists",Some(&a.token),
        Some(json!({"name":"Test","rules":{"match":"all","sort":"title","rules":[{"field":"tag","op":"is","value":tag["id"]}]}})),&[]).await;
    assert_eq!(smart.status, Code::CREATED, "{}", smart.json());
    let new = a.read(json!({"type":"saveTag","name":"Favorites"})).await;
    a.personal(
        json!({"type":"deleteTag","id":tag["id"]}),
        Code::UNPROCESSABLE_ENTITY,
    )
    .await;
    a.write(json!({"type":"mergeTags","from":tag["id"],"into":new["id"]}))
        .await;
    let mix = s
        .get(
            &format!(
                "/api/v1/mixes/smart-{}",
                smart.json()["id"].as_str().unwrap()
            ),
            &a.token,
        )
        .await
        .json();
    assert_eq!(mix["tracks"][0]["id"], *track, "{mix}");
    let notes = json!({"type":"notes","item":item});
    for published in [false, true, false] {
        a.write(
            json!({"type":"saveNote","item":item,"text":"First impression","published":published}),
        )
        .await;
        assert_eq!(
            b.read(notes.clone()).await[0]["text"].is_string(),
            published
        );
    }
    a.read(json!({"type":"saveBookmark","track":track,"name":"Solo","positionMs":7250}))
        .await;
    assert_eq!(
        b.read(json!({"type":"bookmarks","track":track})).await,
        json!([])
    );
    let inbox = json!({"type":"inbox"});
    let news = a.read(inbox.clone()).await;
    assert_eq!(news["unread"], 1);
    let digest = json!({"type":"digest","after":0});
    assert_eq!(a.read(digest.clone()).await["count"], 1);
    a.write(json!({"type":"markRead","through":news["entries"][0]["last"]}))
        .await;
    assert_eq!(a.read(digest).await["count"], 0);
    b.write(json!({"type":"setSources","roots":[]})).await;
    assert_eq!(b.read(inbox.clone()).await["entries"], json!([]));
    a.call(
        "PUT",
        &format!("/{id}/members"),
        Some(share("editor")),
        Code::OK,
    )
    .await;
    b.call(
        "POST",
        &format!("/{id}/tracks/remove"),
        Some(json!({"entryIds":[list["entries"][0]["entryId"]]})),
        Code::OK,
    )
    .await;
    a.call(
        "PATCH",
        &format!("/{id}"),
        Some(json!({"expectedUpdatedAt":original,"name":"Stale"})),
        Code::CONFLICT,
    )
    .await;
    let log = a.read(history.clone()).await;
    assert_eq!(log["versions"][0]["author"], "guest");
    a.personal(restore(original), Code::CONFLICT).await;
    std::fs::remove_file(&audio).unwrap();
    s.scan(&a.token).await;
    let preview = a
        .read(json!({"type":"playlistVersion","playlist":id,"version":original}))
        .await;
    assert!(preview["entries"][0]["trackId"].is_null());
    assert_eq!(preview["entries"][0]["title"], "Part");
    b.read(restore(&log["updatedAt"])).await;
    assert_eq!(a.read(history).await["versions"][0]["operation"], "restore");
    a.write(json!({"type":"deleteFolder","id":folder["id"]}))
        .await;
    assert!(
        b.call("GET", &format!("/{id}"), None, Code::OK).await["entries"][0]["track"].is_null()
    );
    write();
    s.scan(&a.token).await;
    let back = b.call("GET", &format!("/{id}"), None, Code::OK).await;
    assert_eq!(back["entries"][0]["track"]["title"], "Part");
    assert_eq!(back["entries"][0]["entryId"], list["entries"][0]["entryId"]);
    assert_eq!(
        a.read(json!({"type":"bookmarks","track":back["entries"][0]["trackId"]}))
            .await[0]["name"],
        "Solo"
    );
    assert_eq!(a.read(inbox).await["unread"], 0);
}
