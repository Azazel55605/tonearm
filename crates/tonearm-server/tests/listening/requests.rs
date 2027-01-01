use super::*;

async fn login(s: &Server, path: &str, name: &str) -> String {
    let reply = s
        .call(
            "POST",
            path,
            None,
            Some(json!({"username":name,"password":"listening fixture"})),
            &[],
        )
        .await;
    reply.json()["token"].as_str().unwrap().into()
}

async fn api(
    s: &Server,
    token: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    status: StatusCode,
) -> Value {
    let res = s
        .call(method, &format!("/api/v1/{path}"), Some(token), body, &[])
        .await;
    assert_eq!(
        res.status,
        status,
        "{method} {path}: {}",
        String::from_utf8_lossy(&res.body)
    );
    if status == StatusCode::NO_CONTENT {
        Value::Null
    } else {
        res.json()
    }
}

fn now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

#[tokio::test]
async fn favourites_plays_stats_and_mixes_are_per_account() {
    let s = Server::new().await;
    let admin = login(&s, "/api/v1/setup", "admin").await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username":"listener","password":"listening fixture","role":"user"})),
        &[],
    )
    .await;
    let listener = login(&s, "/api/v1/auth/login", "listener").await;
    for n in 1..=3_u32 {
        testing::write_wav(
            &s.music.join(format!("{n}.wav")),
            &tags(&format!("Song {n}"), "Artist", "Album", n),
            44_100,
            16,
            44_100 * n,
            None,
        );
    }
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&admin),
        Some(json!({"path": s.music})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let songs = s.get("/api/v1/tracks/random?limit=3", &admin).await.json();
    let id = |n: u32| -> i64 {
        songs
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == format!("Song {n}"))
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };

    assert_eq!(
        s.call("GET", "/api/v1/favourites/ids", None, None, &[])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    api(
        &s,
        &admin,
        "PUT",
        &format!("favourites/track/{}", id(1)),
        None,
        StatusCode::NO_CONTENT,
    )
    .await;
    api(
        &s,
        &admin,
        "PUT",
        "favourites/track/999999",
        None,
        StatusCode::NOT_FOUND,
    )
    .await;
    api(
        &s,
        &admin,
        "PUT",
        "favourites/song/1",
        None,
        StatusCode::BAD_REQUEST,
    )
    .await;
    assert_eq!(
        api(&s, &admin, "GET", "favourites/ids", None, StatusCode::OK).await["tracks"],
        json!([id(1)])
    );
    assert_eq!(
        api(&s, &listener, "GET", "favourites/ids", None, StatusCode::OK).await["tracks"],
        json!([])
    );
    let favs = api(
        &s,
        &admin,
        "GET",
        "favourites?kind=track",
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(favs["items"][0]["item"]["title"], "Song 1");

    let t = now();
    let batch = json!({"plays":[
        {"id":"play-1","trackId":id(2),"startedAt":t - 60_000,"playedMs":100_000,"counted":true},
        {"id":"play-2","trackId":-5,"startedAt":t - 50_000,"playedMs":100_000,"counted":true,
         "title":"Phone song","artist":"Someone","album":"Elsewhere"}
    ]});
    assert_eq!(
        api(
            &s,
            &admin,
            "POST",
            "plays",
            Some(batch.clone()),
            StatusCode::OK
        )
        .await["recorded"],
        2
    );
    assert_eq!(
        api(&s, &admin, "POST", "plays", Some(batch), StatusCode::OK).await["recorded"],
        0
    );
    let page = api(&s, &admin, "GET", "plays?limit=10", None, StatusCode::OK).await;
    for (source, expected) in [("favourites", id(1)), ("frequent", id(2))] {
        let path = format!("library/download-candidates?source={source}");
        let ranked = api(&s, &admin, "GET", &path, None, StatusCode::OK).await;
        assert_eq!(ranked.as_array().unwrap().len(), 1);
        assert_eq!(ranked[0]["id"], expected);
        assert!(ranked[0]["fileSize"].as_i64().unwrap() > 0);
        assert!(ranked[0].get("path").is_none());
        assert_eq!(
            api(&s, &listener, "GET", &path, None, StatusCode::OK).await,
            json!([])
        );
    }
    let recent = api(
        &s,
        &listener,
        "GET",
        "library/download-candidates?source=recent",
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(recent.as_array().unwrap().len(), 3);
    assert_eq!(
        s.get("/api/v1/library/download-candidates?source=unknown", &admin)
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(page["plays"][0]["title"], "Phone song");
    assert_eq!(page["plays"][0]["trackId"], Value::Null);
    assert_eq!(page["plays"][1]["track"]["title"], "Song 2");
    let later = json!({"plays":[{"id":"later","trackId":id(2),"startedAt":t + 3_600_000,"playedMs":1,"counted":true}]});
    api(
        &s,
        &admin,
        "POST",
        "plays",
        Some(later),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    let stats = api(&s, &admin, "GET", "stats?period=week", None, StatusCode::OK).await;
    assert_eq!(stats["plays"], 2);
    assert_eq!(stats["tracks"][0]["track"]["title"], "Song 2");
    api(
        &s,
        &admin,
        "GET",
        "stats?period=decade",
        None,
        StatusCode::BAD_REQUEST,
    )
    .await;

    let rules = json!({"match":"all","rules":[{"field":"favourite","op":"is","value":true}],"sort":"title","limit":null});
    let empty = api(
        &s,
        &admin,
        "POST",
        "smart-playlists",
        Some(json!({"name":" ","rules":rules})),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert_eq!(
        empty["error"]["message"],
        "Enter a name for this smart playlist."
    );
    let smart = api(
        &s,
        &admin,
        "POST",
        "smart-playlists",
        Some(json!({"name":"Hearts","rules":rules})),
        StatusCode::CREATED,
    )
    .await;
    let sid = smart["id"].as_str().unwrap().to_owned();
    let preview = api(
        &s,
        &admin,
        "POST",
        "smart-playlists/preview",
        Some(json!({"rules":rules})),
        StatusCode::OK,
    )
    .await;
    assert_eq!(preview["trackCount"], 1);
    api(
        &s,
        &listener,
        "GET",
        &format!("smart-playlists/{sid}"),
        None,
        StatusCode::NOT_FOUND,
    )
    .await;
    let mixes = api(&s, &admin, "GET", "mixes", None, StatusCode::OK).await;
    let mix_ids: Vec<String> = mixes
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_owned())
        .collect();
    assert!(mix_ids.contains(&"favourites".to_owned()));
    assert!(mix_ids.contains(&format!("smart-{sid}")));
    let mix = api(
        &s,
        &admin,
        "GET",
        &format!("mixes/smart-{sid}"),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(mix["tracks"][0]["title"], "Song 1");
    assert_eq!(mix["mix"]["kind"], "smart");

    // A read-only token can browse but can't change anything or send plays.
    let token = api(
        &s,
        &admin,
        "POST",
        "auth/tokens",
        Some(json!({"name":"Browse","scopes":["read"]})),
        StatusCode::CREATED,
    )
    .await;
    let secret = token["secret"].as_str().unwrap();
    api(&s, secret, "GET", "favourites/ids", None, StatusCode::OK).await;
    api(
        &s,
        secret,
        "PUT",
        &format!("favourites/track/{}", id(2)),
        None,
        StatusCode::FORBIDDEN,
    )
    .await;
    api(
        &s,
        secret,
        "POST",
        "plays",
        Some(json!({"plays":[]})),
        StatusCode::FORBIDDEN,
    )
    .await;

    api(
        &s,
        &admin,
        "DELETE",
        "plays/play-1",
        None,
        StatusCode::NO_CONTENT,
    )
    .await;
    api(&s, &admin, "DELETE", "plays", None, StatusCode::NO_CONTENT).await;
    assert_eq!(
        api(&s, &admin, "GET", "plays", None, StatusCode::OK).await["plays"],
        json!([])
    );
    api(
        &s,
        &admin,
        "DELETE",
        &format!("smart-playlists/{sid}"),
        None,
        StatusCode::NO_CONTENT,
    )
    .await;
}

#[tokio::test]
async fn cue_plays_and_hearts_relink_to_the_right_cut() {
    let s = Server::new().await;
    let admin = login(&s, "/api/v1/setup", "admin").await;
    let audio = s.music.join("Disc.wav");
    let cue = s.music.join("Disc.cue");
    let write = || {
        testing::write_wav(
            &audio,
            &tags("Disc", "Artist", "Album", 1),
            44_100,
            16,
            44_100 * 4,
            None,
        );
        std::fs::write(
            &cue,
            r#"PERFORMER "Artist"
TITLE "Disc"
FILE "Disc.wav" WAVE
  TRACK 01 AUDIO
    TITLE "First"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Second"
    INDEX 01 00:02:00
"#,
        )
        .unwrap();
    };
    write();
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&admin),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let track = s.get("/api/v1/search?q=Second", &admin).await.json()["tracks"][0].clone();
    for (kind, id) in [
        ("track", &track["id"]),
        ("artist", &track["artist"]["id"]),
        ("album", &track["album"]["id"]),
    ] {
        api(
            &s,
            &admin,
            "PUT",
            &format!("favourites/{kind}/{id}"),
            None,
            StatusCode::NO_CONTENT,
        )
        .await;
    }
    let body = json!({"plays":[{"id":"second","trackId":track["id"],"startedAt":1,"playedMs":1000,"counted":true}]});
    api(&s, &admin, "POST", "plays", Some(body), StatusCode::OK).await;
    std::fs::remove_file(&audio).unwrap();
    std::fs::remove_file(&cue).unwrap();
    s.scan(&admin).await;
    let page = s.get("/api/v1/plays", &admin).await.json();
    assert_eq!(page["plays"][0]["title"], "Second");
    assert!(page["plays"][0]["track"].is_null());
    assert!(page["plays"][0]["trackId"].is_null());
    assert_eq!(
        s.get("/api/v1/favourites/ids", &admin).await.json()["tracks"],
        json!([])
    );
    write();
    s.scan(&admin).await;
    let page = s.get("/api/v1/plays", &admin).await.json();
    let track = &page["plays"][0]["track"];
    assert_eq!(track["title"], "Second");
    assert_eq!(track["startMs"], 2000);
    let ids = s.get("/api/v1/favourites/ids", &admin).await.json();
    assert_eq!(ids["tracks"], json!([track["id"]]));
    assert_eq!(ids["artists"], json!([track["artist"]["id"]]));
    assert_eq!(ids["albums"], json!([track["album"]["id"]]));
}

#[tokio::test]
async fn offline_batches_accept_five_thousand_plays_and_reject_an_extra_one_atomically() {
    let s = Server::new().await;
    let admin = login(&s, "/api/v1/setup", "admin").await;
    let title = "A".repeat(350);
    let mut batch: Vec<_> = (0..=5000)
        .map(|i| {
            json!({
                "id":format!("offline-{i}"), "trackId":1, "startedAt":1, "playedMs":1000,
                "counted":true, "title":title
            })
        })
        .collect();
    api(
        &s,
        &admin,
        "POST",
        "plays",
        Some(json!({"plays":batch})),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    batch.pop();
    let reply = api(
        &s,
        &admin,
        "POST",
        "plays",
        Some(json!({"plays":batch})),
        StatusCode::OK,
    )
    .await;
    assert_eq!(reply["recorded"], 5000);
    assert_eq!(
        s.get("/api/v1/stats?period=all", &admin).await.json()["plays"],
        5000
    );
}

#[tokio::test]
async fn private_annual_recap_follows_counted_history_and_utc_boundaries() {
    let s = Server::new().await;
    let admin = login(&s, "/api/v1/setup", "admin").await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username":"other","password":"listening fixture","role":"user"})),
        &[],
    )
    .await;
    let other = login(&s, "/api/v1/auth/login", "other").await;
    let batch = json!({"plays":[
        {"id":"old","trackId":-2,"startedAt":1_704_067_199_999_i64,"playedMs":40000,"counted":true,"title":"December"},
        {"id":"one","trackId":-2,"startedAt":1_704_067_200_000_i64,"playedMs":50000,"counted":true,"title":"January","artist":"Duo"},
        {"id":"two","trackId":-3,"startedAt":1_704_153_600_000_i64,"playedMs":70000,"counted":true,"title":"Another","artist":"Duo"},
        {"id":"skip","trackId":-2,"startedAt":1_704_153_601_111_i64,"playedMs":1000,"counted":false,"title":"Skipped"}
    ]});
    api(&s, &admin, "POST", "plays", Some(batch), StatusCode::OK).await;
    let data = api(&s, &admin, "GET", "recap", None, StatusCode::OK).await;
    assert_eq!(data["years"], json!([2024, 2023]));
    assert_eq!(data["plays"], 2);
    assert_eq!(data["months"][0], 120_000);
    assert_eq!(data["days"], 2);
    assert_eq!(data["tracks"].as_array().unwrap().len(), 2);
    assert_eq!(data["artists"][0]["plays"], 2);
    assert_eq!(
        api(&s, &admin, "GET", "recap?year=2023", None, StatusCode::OK).await["tracks"][0]["name"],
        "December"
    );
    assert_eq!(
        api(&s, &other, "GET", "recap", None, StatusCode::OK).await["years"],
        json!([])
    );
    api(&s, &admin, "DELETE", "plays", None, StatusCode::NO_CONTENT).await;
    assert_eq!(
        api(&s, &admin, "GET", "recap", None, StatusCode::OK).await["year"],
        Value::Null
    );
}

#[tokio::test]
async fn analysis_is_async_and_streaming_stays_available() {
    let s = Server::new().await;
    let admin = login(&s, "/api/v1/setup", "admin").await;
    let file = s.music.join("song.wav");
    let tags = tags("Song", "Artist", "Album", 1);
    testing::write_wav(&file, &tags, 44_100, 16, 44_100, None);
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&admin),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let songs = s.get("/api/v1/tracks/random", &admin).await.json();
    let id = &songs[0]["id"];
    let path = format!("/api/v1/tracks/{id}/analysis");
    assert_eq!(
        s.call("GET", &path, None, None, &[]).await.status,
        StatusCode::UNAUTHORIZED
    );
    for changed in [false, true] {
        if changed {
            testing::write_wav(&file, &tags, 44_100, 16, 88_200, None);
            let mut wav = std::fs::read(&file).unwrap();
            // The data chunk may be preceded by metadata.
            let offset = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
            for (i, sample) in wav[offset..offset + 88_200 * 4]
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .enumerate()
            {
                let v = if (i / 2) % 100 < 50 {
                    16384_i16
                } else {
                    -16384
                };
                sample.copy_from_slice(&v.to_le_bytes());
            }
            std::fs::write(&file, wav).unwrap();
            s.scan(&admin).await;
        }
        let mut result = s.get(&path, &admin).await.json();
        assert_eq!(
            s.get(&format!("/api/v1/tracks/{id}/stream"), &admin)
                .await
                .status,
            StatusCode::OK
        );
        for _ in 0..100 {
            if result["status"] != "pending" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            result = s.get(&path, &admin).await.json();
        }
        assert_eq!(result["status"], "ready");
        assert_eq!(result["waveform"].as_array().unwrap().len(), 512);
        assert_eq!(result["waveform"][0], if changed { 128 } else { 0 });
        assert_eq!(result["loudnessLufs"].is_number(), changed);
        assert_eq!(result["truePeakDb"].is_number(), changed);
    }
    check_loudness(&s, &admin, id).await;
}

async fn check_loudness(s: &Server, admin: &str, id: &Value) {
    let path = format!("/api/v1/tracks/{id}");
    let mut track = s.get(&path, admin).await.json();
    for _ in 0..100 {
        if track["loudness"]["albumLufs"].is_number() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        track = s.get(&path, admin).await.json();
    }
    let levels = &track["loudness"];
    let lufs = levels["trackLufs"].as_f64().unwrap();
    assert!(
        (lufs - levels["albumLufs"].as_f64().unwrap()).abs() < 0.1,
        "{levels}"
    );
    assert_eq!(levels["trackPeakDb"], levels["albumPeakDb"]);
    let path = format!("/api/v1/cast/tracks/{id}");
    let desc = s
        .get(
            &format!("{path}?mode=album&target=-18&protect=true&accepts=audio%2Fwav"),
            admin,
        )
        .await
        .json();
    let applied = &desc["audio"]["normalization"];
    assert_eq!(applied["mode"], "album", "{desc}");
    assert!(applied["gainMilliDb"].as_i64().unwrap() < 0);
    let bytes = |wav: &[u8]| wav.windows(4).position(|w| w == b"data").unwrap() + 8;
    let audio =
        format!("{path}/audio?mode=track&source=measured&accepts=audio%2Fwav&gainMilliDb=-6021");
    let full = s.get(&audio, admin).await;
    assert_eq!(full.status, StatusCode::OK);
    let offset = bytes(&full.body);
    let sample = i16::from_le_bytes(full.body[offset..offset + 2].try_into().unwrap());
    assert!((sample - 8192).abs() <= 2, "{sample}");
    let range = s
        .call(
            "GET",
            &audio,
            Some(admin),
            None,
            &[("Range", "bytes=100-199")],
        )
        .await;
    assert_eq!(range.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(range.body, full.body[100..200]);
    let raw = s
        .get(&format!("{path}/audio?accepts=audio%2Fwav"), admin)
        .await;
    let start = bytes(&raw.body);
    assert_eq!(&raw.body[start..start + 2], 16384_i16.to_le_bytes());
    assert_eq!(
        s.get(
            &format!("{path}/audio?mode=track&gainMilliDb=100000"),
            admin
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn radio_uses_real_folders_and_private_playlists() {
    use StatusCode as Code;
    let s = Server::new().await;
    let admin = login(&s, "/api/v1/setup", "admin").await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username":"other","password":"listening fixture","role":"user"})),
        &[],
    )
    .await;
    let other = login(&s, "/api/v1/auth/login", "other").await;
    for (n, dir) in [(1, "100%/A"), (2, "1000/A")] {
        std::fs::create_dir_all(s.music.join(dir)).unwrap();
        testing::write_wav(
            &s.music.join(dir).join("song.wav"),
            &tags(&format!("Song {n}"), "Artist", "Album", n),
            44100,
            16,
            44100,
            None,
        );
    }
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&admin),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let songs = s.get("/api/v1/tracks/random?limit=2", &admin).await.json();
    let song = songs
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "Song 1")
        .unwrap();
    let playlist = api(
        &s,
        &admin,
        "POST",
        "playlists",
        Some(json!({"name":"Private","trackIds":[song["id"]]})),
        Code::CREATED,
    )
    .await;
    let seed = json!({"kind":"playlist","id":playlist["id"]});
    let station = json!({"library":"server","seed":seed,"discovery":60});
    let input = json!({"name":"Favourite music","station":station});
    let path = "radio/stations";
    let saved = api(&s, &admin, "POST", path, Some(input.clone()), Code::CREATED).await;
    assert_eq!(saved["available"], true);
    let at = format!("{path}/{}", saved["id"].as_str().unwrap());
    assert_eq!(
        api(&s, &other, "GET", path, None, Code::OK).await,
        json!([])
    );
    api(&s, &other, "GET", &at, None, Code::NOT_FOUND).await;
    api(
        &s,
        &other,
        "POST",
        "radio/next",
        Some(json!({"station":station})),
        Code::NOT_FOUND,
    )
    .await;
    for source in [
        seed,
        json!({"kind":"folder","rootId":song["folder"]["rootId"],"path":"100%"}),
        json!({"kind":"artist","id":song["artist"]["id"]}),
        json!({"kind":"album","id":song["album"]["id"]}),
        json!({"kind":"track","id":song["id"]}),
    ] {
        let response = api(
            &s,
            &admin,
            "POST",
            "radio/next",
            Some(json!({"station":{"seed":source}})),
            Code::OK,
        )
        .await;
        assert_eq!(response["tracks"].as_array().unwrap().len(), 2);
        if matches!(
            source["kind"].as_str(),
            Some("playlist" | "track" | "folder")
        ) {
            assert_eq!(response["tracks"][0]["id"], song["id"]);
        }
    }
    api(&s, &admin, "PUT", &at, Some(input), Code::OK).await;
    api(
        &s,
        &admin,
        "DELETE",
        &format!("playlists/{}", playlist["id"].as_str().unwrap()),
        None,
        Code::NO_CONTENT,
    )
    .await;
    let missing = api(&s, &admin, "GET", &at, None, Code::OK).await;
    assert_eq!(missing["available"], false);
    api(&s, &admin, "DELETE", &at, None, Code::NO_CONTENT).await;
}

#[tokio::test]
async fn discovery_broadcasts_freeze_draws_share_by_invite_and_survive_restart() {
    use StatusCode as Code;
    let mut s = Server::new().await;
    let admin = login(&s, "/api/v1/setup", "host").await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&admin),
        Some(json!({"username":"guest","password":"listening fixture","role":"user"})),
        &[],
    )
    .await;
    let guest = login(&s, "/api/v1/auth/login", "guest").await;
    for n in 1..=3 {
        testing::write_wav(
            &s.music.join(format!("{n}.wav")),
            &tags(&format!("Song {n}"), "Artist", "Album", n),
            44100,
            16,
            44100 * 20,
            None,
        );
    }
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(&admin),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(&admin).await;
    let picks = api(
        &s,
        &admin,
        "POST",
        "discovery/picks",
        Some(json!({})),
        Code::OK,
    )
    .await;
    assert_eq!(picks["coverage"]["total"], 3);
    check_exploration(&s, &admin, &guest).await;
    let id = |n: usize| picks["entries"][n]["track"]["id"].as_i64().unwrap();
    let preview = api(
        &s,
        &admin,
        "POST",
        "discovery/preview",
        Some(json!({"trackIds":[id(1),id(0)]})),
        Code::OK,
    )
    .await;
    assert_eq!(preview["transitions"][0]["reason"], "album");
    let recipe = api(
        &s,
        &admin,
        "POST",
        "discovery/recipes",
        Some(json!({"name":"Private mix","recipe":{}})),
        Code::OK,
    )
    .await;
    assert_eq!(
        api(&s, &guest, "GET", "discovery/recipes", None, Code::OK).await,
        json!([])
    );
    let playlist = api(
        &s,
        &admin,
        "POST",
        "playlists",
        Some(json!({"name":"My order","trackIds":[id(0),id(1)]})),
        Code::CREATED,
    )
    .await;
    let station=api(&s,&admin,"POST","radio/stations",Some(json!({"name":"Local tracks","station":{"library":"server","seed":{"kind":"track","id":id(0)},"discovery":30}})),Code::CREATED).await;
    let mut draft = json!({"name":"All week","timeZone":"Europe/Vienna","programmes":[
        {"name":"My order","days":[1],"minute":0,"source":{"kind":"playlist","id":playlist["id"]}},
        {"name":"Recipe","days":[2],"minute":0,"source":{"kind":"recipe","id":recipe["id"]}},
        {"name":"Radio","days":[3],"minute":0,"source":{"kind":"station","id":station["id"]}}
    ]});
    let created = api(
        &s,
        &admin,
        "POST",
        "broadcasts",
        Some(draft.clone()),
        Code::CREATED,
    )
    .await;
    let path = format!("broadcasts/{}", created["id"].as_str().unwrap());
    let live = format!("{path}/live");
    let members = format!("{path}/members");
    let requests = format!("{path}/requests");
    assert_eq!(
        api(&s, &guest, "GET", "broadcasts", None, Code::OK).await,
        json!([])
    );
    api(&s, &guest, "GET", &live, None, Code::NOT_FOUND).await;
    api(
        &s,
        &admin,
        "PUT",
        &members,
        Some(json!({"username":"guest"})),
        Code::NO_CONTENT,
    )
    .await;
    let detail = api(&s, &guest, "GET", &path, None, Code::OK).await;
    assert!(detail.get("members").is_none());
    assert!(detail["programmes"][0].get("source").is_none());
    let request = Some(json!({"trackId":id(2)}));
    api(
        &s,
        &guest,
        "POST",
        &requests,
        request.clone(),
        Code::FORBIDDEN,
    )
    .await;
    draft["revision"] = created["revision"].clone();
    draft["requests"] = json!(true);
    api(
        &s,
        &guest,
        "PUT",
        &path,
        Some(draft.clone()),
        Code::FORBIDDEN,
    )
    .await;
    let updated = api(&s, &admin, "PUT", &path, Some(draft.clone()), Code::OK).await;
    assert_eq!(updated["publishedMs"], created["publishedMs"]);
    api(&s, &admin, "PUT", &path, Some(draft), Code::CONFLICT).await;
    let first = api(&s, &admin, "GET", &live, None, Code::OK).await;
    let queued = api(&s, &guest, "POST", &requests, request.clone(), Code::OK).await;
    assert_eq!(queued["startMs"], first["queue"][0]["endMs"]);
    api(&s, &guest, "POST", &requests, request, Code::CONFLICT).await;
    // A new server process needs no in-memory timer, listener or previous snapshot.
    let config_dir = s.dir.path().join("config");
    let mut config = Config::default();
    config.mdns.enabled = false;
    s.app = router(
        AppState::start(Settings {
            config,
            paths: Paths {
                database: config_dir.join("tonearm.db"),
                cache_dir: config_dir.join("cache"),
                config_dir,
            },
            initial_admin: None,
        })
        .await
        .unwrap(),
    );
    let second = api(&s, &guest, "GET", &live, None, Code::OK).await;
    assert_eq!(
        second["queue"][0]["track"]["id"],
        first["queue"][0]["track"]["id"]
    );
    assert_eq!(second["queue"][0]["startMs"], first["queue"][0]["startMs"]);
    assert_eq!(second["queue"][1]["track"]["id"], id(2));
    assert_eq!(second["queue"][1]["requested"], true);
    assert_eq!(
        second["positionMs"].as_i64().unwrap(),
        second["serverTimeMs"].as_i64().unwrap() - first["queue"][0]["startMs"].as_i64().unwrap()
    );
    let user = updated["members"][0]["userId"].as_i64().unwrap();
    api(
        &s,
        &admin,
        "DELETE",
        &format!("{members}/{user}"),
        None,
        Code::NO_CONTENT,
    )
    .await;
    api(&s, &guest, "GET", &live, None, Code::NOT_FOUND).await;
    api(&s, &admin, "DELETE", &path, None, Code::NO_CONTENT).await;
}
async fn check_exploration(s: &Server, admin: &str, guest: &str) {
    use StatusCode as Code;
    let page = api(s, guest, "POST", "discovery/map", Some(json!({})), Code::OK).await;
    assert_eq!(page["unknown"], 1);
    let id = &page["items"][0]["artistId"];
    let pin = json!({"latitude":48.2,"longitude":16.4,"label":"Vienna","source":"Liner notes"});
    let input = json!({"artistId":id,"artist":"Artist","origin":pin});
    api(
        s,
        guest,
        "PUT",
        "discovery/origin",
        Some(input.clone()),
        Code::FORBIDDEN,
    )
    .await;
    api(
        s,
        admin,
        "PUT",
        "discovery/origin",
        Some(input),
        Code::NO_CONTENT,
    )
    .await;
    let page = api(
        s,
        guest,
        "POST",
        "discovery/map",
        Some(json!({"artistId":id})),
        Code::OK,
    )
    .await;
    assert_eq!(page["items"][0]["origin"], pin);
    assert_eq!(page["trackIds"].as_array().unwrap().len(), 3);
    let placement = "discovery/origin/placement";
    let start = json!({"action":"start"});
    api(s, guest, "GET", placement, None, Code::FORBIDDEN).await;
    api(
        s,
        guest,
        "POST",
        placement,
        Some(start.clone()),
        Code::FORBIDDEN,
    )
    .await;
    let status = api(s, admin, "GET", placement, None, Code::OK).await;
    assert_eq!(status["state"], "idle");
    assert_eq!(status["afterScans"], false);
    api(s, admin, "POST", placement, Some(start), Code::BAD_REQUEST).await;
    let lookup = json!({"artistId":id,"online":true});
    api(
        s,
        guest,
        "POST",
        "discovery/origin/lookup",
        Some(lookup.clone()),
        Code::FORBIDDEN,
    )
    .await;
    api(
        s,
        admin,
        "POST",
        "discovery/origin/lookup",
        Some(lookup),
        Code::BAD_REQUEST,
    )
    .await;
    let sky = api(
        s,
        guest,
        "POST",
        "discovery/universe",
        Some(json!({})),
        Code::OK,
    )
    .await;
    assert_eq!(sky["coverage"]["total"], 3);
}
