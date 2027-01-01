mod scale;

use super::*;
use std::fs;

async fn request(s: &Server, admin: &str, method: &str, route: &str, body: Option<Value>) -> Value {
    let res = s
        .call(method, &format!("/api/v1/{route}"), Some(admin), body, &[])
        .await;
    assert!(
        res.status.is_success(),
        "{route}: {} {}",
        res.status,
        String::from_utf8_lossy(&res.body)
    );
    if res.body.is_empty() {
        Value::Null
    } else {
        res.json()
    }
}
async fn setup(s: &Server) -> String {
    let admin = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username":"admin","password":"management tests"})),
            &[],
        )
        .await
        .json()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    request(
        s,
        &admin,
        "POST",
        "library/roots",
        Some(json!({"path":s.music})),
    )
    .await;
    s.scan(&admin).await;
    admin
}
async fn wait(s: &Server, admin: &str, id: &Value) {
    for _ in 0..300 {
        let job = request(s, admin, "GET", &format!("scans/{id}"), None).await;
        if job["status"] != "running" {
            assert_eq!(job["status"], "completed", "{job}");
            assert_eq!(job["errors"], 0, "{job}");
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("scan took too long")
}

#[tokio::test]
async fn health_folder_drilldown_matches_each_group_even_at_the_root() {
    let s = Server::new().await;
    for folder in ["", "Artist", "Artist/Album"] {
        let dir = s.music.join(folder);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("broken.flac"), b"broken").unwrap();
    }
    let admin = setup(&s).await;
    let report = async |query: String| {
        request(
            &s,
            &admin,
            "GET",
            &format!("library/health?kind=unreadable&{query}"),
            None,
        )
        .await
    };
    let groups = report("groupBy=folder".into()).await;
    assert_eq!(groups["total"], 3, "{groups}");
    for group in groups["items"].as_array().unwrap() {
        let filter = &group["filter"];
        assert_eq!(filter["exactFolder"], true);
        let folder = filter["path"].as_str().unwrap();
        let page = report(format!(
            "root={}&path={folder}&exactFolder=true",
            filter["root"]
        ))
        .await;
        assert_eq!(page["total"], group["count"]);
        assert_eq!(page["items"][0]["folder"], folder);
    }
    assert_eq!(report("path=Artist".into()).await["total"], 2);
}

#[tokio::test]
async fn cue_moves_check_bytes_and_offsets_preserve_references_and_survive_mount_loss() {
    let s = Server::new().await;
    build_library(&s.music);
    let admin = setup(&s).await;
    let get = |route: &'static str| request(&s, &admin, "GET", route, None);
    let songs = get("tracks/random").await;
    let song = songs
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["title"] == "Café Carrier")
        .unwrap();
    let track = &song["id"];
    let root = &song["folder"]["rootId"];
    request(
        &s,
        &admin,
        "PUT",
        &format!("favourites/track/{track}"),
        None,
    )
    .await;
    let playlist = request(
        &s,
        &admin,
        "POST",
        "playlists",
        Some(json!({"name":"Cues","trackIds":[track]})),
    )
    .await;
    let path = format!("playlists/{}", playlist["id"].as_str().unwrap());
    request(&s,&admin,"POST","plays",Some(json!({"plays":[{"id":"test","trackId":track,"startedAt":tonearm_server::db::now()*1000-61000,"playedMs":60000,"counted":true}]}))).await;
    let personal =
        async |action: Value| request(&s, &admin, "POST", "personal", Some(action)).await;
    let item = json!({"kind":"track","id":track});
    let tag = personal(json!({"type":"saveTag","name":"Cue"})).await;
    personal(json!({"type":"tagItem","item":item,"tag":tag["id"],"on":true})).await;
    personal(json!({"type":"saveNote","item":item,"text":"First take"})).await;
    personal(json!({"type":"saveBookmark","track":track,"positionMs":1000,"name":"Intro"})).await;
    let verify = async |current: &Value| {
        let version = personal(json!({"type":"playlistVersion","playlist":playlist["id"],"version":playlist["updatedAt"]})).await;
        assert_eq!(version["entries"][0]["trackId"], *current);
        assert_eq!(
            personal(json!({"type":"bookmarks","track":current})).await[0]["name"],
            "Intro"
        );
        assert_eq!(
            personal(json!({"type":"notes","item":{"kind":"track","id":current}})).await[0]["text"],
            "First take"
        );
        assert_eq!(
            personal(json!({"type":"tagged","tag":tag["id"]})).await["tracks"],
            json!([current])
        );
    };
    let folder = "Kito & Rhee/Slow Signal";
    for seed in [
        json!({"kind":"folder","rootId":root,"path":folder}),
        json!({"kind":"track","id":track}),
    ] {
        request(
            &s,
            &admin,
            "POST",
            "radio/stations",
            Some(json!({"name":"Cue station","station":{"seed":seed}})),
        )
        .await;
    }
    request(
        &s,
        &admin,
        "POST",
        "discovery/recipes",
        Some(json!({"name":"Cues","recipe":{"sources":[
            {"kind":"folder","rootId":root,"path":folder},{"kind":"track","id":track}
        ]}})),
    )
    .await;
    let broadcast=request(&s,&admin,"POST","broadcasts",Some(json!({"name":"Cue station","timeZone":"UTC",
        "programmes":[{"days":[1],"minute":0,"name":"Cues","source":{"kind":"tracks","trackIds":[track]}}]}))).await;
    let live = format!("broadcasts/{}/live", broadcast["id"].as_str().unwrap());
    let settings = json!({"rootId":root,"path":folder,"description":"From the server","artworkId":null,"playOrder":"filename","recursive":false,"shuffle":true,"excludedFromDiscovery":true});
    request(
        &s,
        &admin,
        "PUT",
        "library/folders/settings",
        Some(settings),
    )
    .await;
    assert_eq!(get("tracks/random").await.as_array().unwrap().len(), 3);
    let offline = s.dir.path().join("unmounted");
    fs::rename(&s.music, &offline).unwrap();
    assert_eq!(s.scan(&admin).await["removed"], 0);
    assert_eq!(track_count(&s, &admin).await, 6);
    assert_eq!(get("library/health?kind=unavailableRoot").await["total"], 1);
    fs::create_dir(&s.music).unwrap();
    assert_eq!(s.scan(&admin).await["removed"], 0);
    fs::remove_dir(&s.music).unwrap();
    fs::rename(&offline, &s.music).unwrap();
    let new = s.music.join("Moved");
    fs::rename(s.music.join(folder), &new).unwrap();
    assert_eq!(s.scan(&admin).await["removed"], 0);
    let pending = get("library/moves").await;
    let m = &pending["moves"][0];
    assert_eq!(m["offsets"], json!([0, 262_000, 420_000]), "{m}");
    let confirm = json!({"ids":[m["id"]],"action":"relink"});
    let cue = new.join("Slow Signal.cue");
    let original = fs::read_to_string(&cue).unwrap();
    fs::write(&cue, original.replace("04:22:00", "04:23:00")).unwrap();
    assert_eq!(
        s.call(
            "POST",
            "/api/v1/library/moves",
            Some(&admin),
            Some(confirm.clone()),
            &[]
        )
        .await
        .status,
        StatusCode::CONFLICT
    );
    fs::write(&cue, original).unwrap();
    let done = request(&s, &admin, "POST", "library/moves", Some(confirm)).await;
    wait(&s, &admin, &done["scanId"]).await;
    assert_eq!(track_count(&s, &admin).await, 6);
    assert_eq!(get("library/moves").await["moves"], json!([]));
    assert_eq!(
        get("library/changes?since=0").await["folderMoves"][0]["toPath"],
        "Moved"
    );
    let listing = request(
        &s,
        &admin,
        "GET",
        &format!("library/folders?root={root}&path=Moved"),
        None,
    )
    .await;
    assert_eq!(
        listing["folder"]["settings"]["description"],
        "From the server"
    );
    let updated = request(&s, &admin, "GET", &path, None).await;
    assert_eq!(updated["entries"][0]["track"]["id"], *track);
    assert_eq!(updated["entries"][0]["track"]["folder"]["path"], "Moved");
    verify(&updated["entries"][0]["trackId"]).await;
    let stations = get("radio/stations").await;
    assert!(
        stations
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["available"] == true),
        "{stations}"
    );
    assert!(
        stations
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["station"]["seed"]["path"] == "Moved"),
        "{stations}"
    );
    // Delete and restore at the new location to exercise durable keys, not just IDs.
    fs::rename(&new, &offline).unwrap();
    s.scan(&admin).await;
    fs::rename(&offline, &new).unwrap();
    s.scan(&admin).await;
    let restored = request(&s, &admin, "GET", &path, None).await;
    verify(&restored["entries"][0]["trackId"]).await;
    let recipes = get("discovery/recipes").await;
    assert_eq!(recipes[0]["available"], true);
    assert_eq!(recipes[0]["recipe"]["sources"][0]["path"], "Moved");
    assert_eq!(
        request(&s, &admin, "GET", &live, None).await["queue"][0]["track"]["title"],
        "Café Carrier"
    );
    assert_eq!(
        get("favourites?kind=track").await["items"][0]["item"]["title"],
        "Café Carrier"
    );
    assert_eq!(
        get("plays").await["plays"][0]["track"]["title"],
        "Café Carrier"
    );
    assert_eq!(
        request(&s, &admin, "GET", &path, None).await["entries"][0]["track"]["title"],
        "Café Carrier"
    );
}

#[tokio::test]
async fn grouped_health_scoped_scan_duplicate_review_and_editions() {
    let s = Server::new().await;
    let a = s.music.join("First");
    let b = s.music.join("Second");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    for (folder, title) in [(&a, "First"), (&b, "Second")] {
        testing::write_flac(
            &folder.join("03.flac"),
            &tags("Echo", "Test", title, 3),
            44100,
            16,
            44100,
            None,
        );
    }
    fs::copy(a.join("03.flac"), a.join("04.flac")).unwrap();
    fs::write(a.join("broken.flac"), b"broken").unwrap();
    let admin = setup(&s).await;
    let get = |route: &'static str| request(&s, &admin, "GET", route, None);
    let health = get("library/health?groupBy=severity").await;
    assert_eq!(health["total"], 3, "{health}");
    let dup = get("library/health?kind=duplicateFile").await;
    assert_eq!(dup["total"], 1, "{dup}");
    let id = &dup["items"][0]["id"];
    request(
        &s,
        &admin,
        "PUT",
        "library/health/dismiss",
        Some(json!({"id":id,"dismissed":true})),
    )
    .await;
    assert_eq!(get("library/health?kind=duplicateFile").await["total"], 0);
    assert_eq!(
        get("library/health?kind=duplicateFile&dismissed=true").await["total"],
        1
    );
    let albums = get("library/health?kind=trackGap&groupBy=album").await;
    assert_eq!(albums["total"], 2, "{albums}");
    let ids: Vec<_> = albums["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["filter"]["album"])
        .collect();
    let compare = request(
        &s,
        &admin,
        "POST",
        "library/editions/compare",
        Some(json!({"albumIds":ids})),
    )
    .await;
    assert_eq!(
        compare["albums"][0]["tracks"][0]["matches"][0]["kind"], "candidateRecording",
        "{compare}"
    );
    let group = request(
        &s,
        &admin,
        "PUT",
        "library/editions",
        Some(json!({"name":"Echo","albumIds":ids,"preferredAlbumId":ids[1]})),
    )
    .await;
    assert_eq!(
        get("library/editions").await["groups"][0]["preferredAlbumId"],
        *ids[1]
    );
    request(
        &s,
        &admin,
        "DELETE",
        &format!("library/editions/{}", group["id"]),
        None,
    )
    .await;
    let root = &get("library/folders").await["folders"][0]["rootId"];
    fs::write(a.join("03.lrc"), "[00:00.01] Test").unwrap();
    fs::write(b.join("extra.flac"), b"broken again").unwrap();
    let job = request(
        &s,
        &admin,
        "POST",
        "scans",
        Some(json!({"root":root,"path":"First","full":true})),
    )
    .await;
    let mut scoped = job.clone();
    for _ in 0..300 {
        scoped = request(&s, &admin, "GET", &format!("scans/{}", job["id"]), None).await;
        if scoped["status"] != "running" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    assert_eq!(scoped["status"], "completed", "{scoped}");
    let missing = get("library/health?kind=missingLyrics&path=First").await;
    assert_eq!(missing["total"], 1, "{scoped} {missing}");
    assert_eq!(
        get("library/health?kind=unreadable&path=Second").await["total"],
        0
    );
    fs::rename(a.join("03.flac"), b.join("new.flac")).unwrap();
    fs::rename(a.join("04.flac"), b.join("new2.flac")).unwrap();
    s.scan(&admin).await;
    let moves = get("library/moves").await;
    let ms = moves["moves"].as_array().unwrap();
    assert_eq!(ms.len(), 4);
    assert!(ms.iter().all(|m| m["ambiguous"] == true));
    let ids: Vec<_> = ms.iter().map(|m| &m["id"]).collect();
    let invalid = json!({"ids":ids,"action":"relink"});
    assert_eq!(
        s.call(
            "POST",
            "/api/v1/library/moves",
            Some(&admin),
            Some(invalid),
            &[]
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    let done = request(
        &s,
        &admin,
        "POST",
        "library/moves",
        Some(json!({"ids":ids,"action":"separate"})),
    )
    .await;
    assert_eq!(done["reviewed"], 4);
}

#[tokio::test]
async fn backup_retention_preview_restore_and_bad_checksum() {
    let s = Server::new().await;
    build_library(&s.music);
    let admin = setup(&s).await;
    let get = |route: &'static str| request(&s, &admin, "GET", route, None);
    request(
        &s,
        &admin,
        "POST",
        "users",
        Some(json!({"username":"other","password":"management tests","role":"user"})),
    )
    .await;
    let listener = s
        .call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username":"other","password":"management tests"})),
            &[],
        )
        .await
        .json();
    for suffix in ["health", "moves", "backups", "folders/activity"] {
        assert_eq!(
            s.get(
                &format!("/api/v1/library/{suffix}"),
                listener["token"].as_str().unwrap()
            )
            .await
            .status,
            StatusCode::FORBIDDEN
        );
    }
    let track = &get("tracks/random").await[0]["id"];
    request(
        &s,
        &admin,
        "POST",
        "playlists",
        Some(json!({"name":"Recover","trackIds":[track]})),
    )
    .await;
    request(
        &s,
        &admin,
        "PUT",
        &format!("favourites/track/{track}"),
        None,
    )
    .await;
    request(
        &s,
        &admin,
        "PUT",
        "library/backups",
        Some(json!({"enabled":true,"intervalHours":24,"retain":1})),
    )
    .await;
    let mut filename = String::new();
    for _ in 0..2 {
        request(&s, &admin, "POST", "library/backups", None).await;
        let mut status = get("library/backups").await;
        for _ in 0..300 {
            if status["running"] == false {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
            status = get("library/backups").await;
        }
        assert!(status["schedule"]["lastError"].is_null(), "{status}");
        assert_eq!(status["snapshots"].as_array().unwrap().len(), 1, "{status}");
        let latest = status["snapshots"][0]["id"].as_str().unwrap();
        assert_ne!(latest, filename);
        latest.clone_into(&mut filename);
    }
    let preview = request(
        &s,
        &admin,
        "GET",
        &format!("library/backups/{filename}/preview"),
        None,
    )
    .await;
    assert_eq!(preview["mounts"][0]["available"], true);
    assert_eq!(preview["counts"]["favourites"], 1);
    assert_eq!(preview["counts"]["playlists"], 1);
    let hash = preview["sha256"].as_str().unwrap();
    let config_dir = s.dir.path().join("fresh");
    let paths = Paths {
        database: config_dir.join("tonearm.db"),
        cache_dir: config_dir.join("cache"),
        config_dir: config_dir.clone(),
    };
    fs::create_dir_all(config_dir.join("backups")).unwrap();
    let snapshot = config_dir.join("backups").join(&filename);
    fs::copy(
        s.dir.path().join("config/backups").join(&filename),
        &snapshot,
    )
    .unwrap();
    let cli = |op: &str, extra: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_tonearm-server"))
            .env("TONEARM_CONFIG_DIR", &config_dir)
            .env_remove("TONEARM_CACHE_DIR")
            .env_remove("TONEARM_BACKUP_DIR")
            .arg(op)
            .arg(&filename)
            .args(extra)
            .output()
            .unwrap()
    };
    fs::write(config_dir.join("tonearm.toml"), "this file is damaged").unwrap();
    assert!(cli("backup-preview", &[]).status.success());
    assert!(!cli("restore", &["wrong"]).status.success());
    assert!(!paths.database.exists());
    let restored = cli("restore", &[hash]);
    assert!(
        restored.status.success(),
        "{}",
        String::from_utf8_lossy(&restored.stdout)
    );
    let db = tonearm_server::db::open(&paths.database).await.unwrap();
    let counts:(i64,i64,i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM tracks),(SELECT count(*) FROM sessions),
        (SELECT count(*) FROM favourites),(SELECT count(*) FROM playlist_entries),(SELECT count(*) FROM sqlite_master WHERE name='backup_resources'),(SELECT enabled FROM backup_schedule)")
        .fetch_one(&db).await.unwrap();
    assert_eq!(counts, (6, 0, 1, 1, 0, 0));
    let cover: String = sqlx::query_scalar("SELECT hash FROM artwork LIMIT 1")
        .fetch_one(&db)
        .await
        .unwrap();
    assert!(paths.cache_dir.join("artwork").join(cover).is_file());
    db.close().await;
    assert!(cli("restore", &[hash]).status.success());
    let original = fs::read(&paths.database).unwrap();
    fs::write(&snapshot, "damaged").unwrap();
    assert!(!cli("restore", &[hash]).status.success());
    assert_eq!(original, fs::read(&paths.database).unwrap());
}

#[tokio::test]
async fn multidisc_move_then_manual_split_survives_rescan_and_undo() {
    let s = Server::new().await;
    let album = s.music.join("Release");
    for n in 1..=2 {
        let disc = album.join(format!("CD{n}"));
        fs::create_dir_all(&disc).unwrap();
        let mut metadata = tags("Example", "Test", "Release", 1);
        metadata.disc = Some((n, 2));
        testing::write_flac(
            &disc.join("song.flac"),
            &metadata,
            44100,
            16,
            44100 * u64::from(n),
            None,
        );
    }
    let admin = setup(&s).await;
    let get = |route: &'static str| request(&s, &admin, "GET", route, None);
    let tracks = get("tracks/random").await;
    let album_id = &tracks[0]["album"]["id"];
    let track_id = &tracks[0]["id"];
    assert_eq!(album_id, &tracks[1]["album"]["id"]);
    let root = &tracks[0]["folder"]["rootId"];
    let dest = s.music.join("Renamed");
    fs::rename(&album, &dest).unwrap();
    fs::rename(dest.join("CD1/song.flac"), dest.join("CD1/new name.flac")).unwrap();
    s.scan(&admin).await;
    let pairs = get("library/moves").await;
    let ids: Vec<_> = pairs["moves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| &m["id"])
        .collect();
    assert_eq!(ids.len(), 2, "{pairs}");
    let scan = request(
        &s,
        &admin,
        "POST",
        "library/moves",
        Some(json!({"action":"relink","ids":ids})),
    )
    .await;
    wait(&s, &admin, &scan["scanId"]).await;
    let deltas = get("library/changes?since=0").await;
    assert_eq!(
        deltas["folderMoves"].as_array().unwrap().len(),
        1,
        "{deltas}"
    );
    assert_eq!(deltas["folderMoves"][0]["fromPath"], "Release");
    assert_eq!(
        deltas["fileMoves"][0]["toFile"],
        "Renamed/CD1/new name.flac"
    );
    assert_eq!(deltas["fileMoves"][1]["toFile"], "Renamed/CD2/song.flac");
    let stored = get("library/folders/activity?path=Renamed").await;
    assert_eq!(stored["changes"][0]["kind"], "moved");
    let split = request(
        &s,
        &admin,
        "POST",
        "library/editions/split",
        Some(json!({"albumId":album_id,"trackIds":[track_id]})),
    )
    .await;
    let job = request(
        &s,
        &admin,
        "POST",
        "scans",
        Some(json!({"root":root,"path":"Renamed","full":true})),
    )
    .await;
    wait(&s, &admin, &job["id"]).await;
    let suggestions = get("library/editions").await;
    assert_eq!(
        suggestions["suggestions"][0]["reason"], "artistTitle",
        "{suggestions}"
    );
    let updated = request(&s, &admin, "GET", &format!("tracks/{track_id}"), None).await;
    assert_eq!(updated["album"]["id"], split["albumId"]);
    request(
        &s,
        &admin,
        "DELETE",
        &format!("library/editions/split/{}", split["albumId"]),
        None,
    )
    .await;
    let reverted = request(&s, &admin, "GET", &format!("tracks/{track_id}"), None).await;
    assert_eq!(reverted["album"]["id"], *album_id);
}

#[tokio::test]
async fn scenes_are_private_portable_and_compare_revisions_even_on_delete() {
    let s = Server::new().await;
    fs::create_dir_all(&s.music).unwrap();
    let admin = setup(&s).await;
    let empty = json!({"revision":0,"scenes":[]});
    assert_eq!(request(&s, &admin, "GET", "scenes", None).await, empty);
    request(
        &s,
        &admin,
        "POST",
        "users",
        Some(json!({"username":"other","password":"management tests","role":"user"})),
    )
    .await;
    let listener = s
        .call(
            "POST",
            "/api/v1/auth/login",
            None,
            Some(json!({"username":"other","password":"management tests"})),
            &[],
        )
        .await
        .json();
    let user = listener["token"].as_str().unwrap();
    let payload = json!({"revision":0,"scenes":[{"id":"desk","name":"Rain","target":"output","volume":23,"ceiling":40,"ambient":{"mode":"overlay","level":15,"mix":{"rain":36}}}]});
    let put = async |body: Value| {
        s.call("PUT", "/api/v1/scenes", Some(user), Some(body), &[])
            .await
    };
    let saved = put(payload.clone()).await;
    assert_eq!(saved.status, StatusCode::OK);
    let saved = saved.json();
    assert_eq!(saved["revision"], 1);
    assert_eq!(request(&s, user, "GET", "scenes", None).await, saved);
    assert_eq!(request(&s, &admin, "GET", "scenes", None).await, empty);
    assert_eq!(put(payload).await.status, StatusCode::CONFLICT);
    let mut invalid = saved.clone();
    invalid["scenes"][0]["volume"] = json!(95);
    assert_eq!(put(invalid).await.status, StatusCode::BAD_REQUEST);
    let mut private = saved.clone();
    private["scenes"][0]["outputId"] = json!("port");
    assert!(put(private).await.status.is_client_error());
    let deleted = put(json!({"revision":1,"scenes":[]})).await.json();
    assert_eq!(deleted, json!({"revision":2,"scenes":[]}));
    assert_eq!(put(saved).await.status, StatusCode::CONFLICT);
    assert_eq!(request(&s, user, "GET", "scenes", None).await, deleted);
}

#[tokio::test]
async fn album_material_and_people_obey_library_and_admin_boundaries() {
    let s = Server::new().await;
    let art = s.music.join("Scans");
    fs::create_dir(&art).unwrap();
    let pixel = testing::png(32, 32, [44, 55, 66]);
    fs::write(s.music.join("back.png"), &pixel).unwrap();
    fs::write(art.join("Booklet 10.png"), &pixel).unwrap();
    fs::write(art.join("Booklet 2.png"), &pixel).unwrap();
    fs::write(s.music.join("liner notes.txt"), "Test notes").unwrap();
    fs::write(s.music.join("booklet.pdf"), b"%PDF-1.6 test").unwrap();
    fs::write(s.music.join("private.txt"), "private").unwrap();
    fs::write(s.music.join("bank.pdf"), b"%PDF-1.5").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(s.music.join("private.txt"), art.join("credits.txt")).unwrap();
    let write = |n: i32| {
        testing::write_flac(
            &s.music.join(format!("t{n}.flac")),
            &FixtureTags {
                album: "Music",
                artist: "Ada",
                title: &format!("Test {n}"),
                extra: &[("PRODUCER", "Lynn"), ("ENGINEER", "Lynn")],
                ..Default::default()
            },
            44100,
            16,
            44100,
            None,
        );
    };
    write(1);
    write(2);
    let admin = setup(&s).await;
    let token = request(
        &s,
        &admin,
        "POST",
        "auth/tokens",
        Some(json!({"name":"Read","scopes":["read"]})),
    )
    .await;
    let read = token["secret"].as_str().unwrap();
    let list = request(&s, read, "GET", "albums/1/materials?archive=true", None).await;
    assert_eq!(list["archiveStatus"], "disabled");
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 5, "{list}");
    assert_eq!(items[1]["label"], "Booklet 2");
    assert_eq!(items[2]["label"], "Booklet 10");
    assert!(!list.to_string().contains(s.music.to_str().unwrap()));
    for item in items {
        let uri = format!(
            "/api/v1/albums/1/materials/{}",
            item["id"].as_str().unwrap()
        );
        let res = s.get(&uri, read).await;
        assert_eq!(res.status, StatusCode::OK, "{item}");
        assert_eq!(res.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(res.body.len() as u64, item["bytes"].as_u64().unwrap());
        if item["kind"] == "back" {
            assert_eq!(res.body, pixel);
            fs::remove_file(s.music.join("back.png")).unwrap();
            assert_eq!(s.get(&uri, read).await.status, StatusCode::NOT_FOUND);
        }
    }
    let people = request(&s, &admin, "GET", "library/people?q=lynn", None).await;
    assert_eq!(people["total"], 1, "{people}");
    let person = &people["items"][0];
    assert_eq!(person["trackCount"], 2);
    let id = person["id"].as_str().unwrap();
    let path = format!("people/{id}");
    let recordings = request(&s, read, "GET", &format!("{path}?limit=1"), None).await;
    assert_eq!(recordings["total"], 2);
    assert_eq!(recordings["items"].as_array().unwrap().len(), 1);
    assert!(recordings.get("candidates").is_none());
    assert_eq!(
        recordings["items"][0]["credits"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["personId"] == id)
            .count(),
        2
    );
    for route in ["library/people", &format!("{path}/match")] {
        assert_eq!(
            s.get(&format!("/api/v1/{route}"), read).await.status,
            StatusCode::FORBIDDEN
        );
    }
    let ignore = json!({"action":"ignore"});
    assert_eq!(
        s.call(
            "PUT",
            &format!("/api/v1/{path}/match"),
            Some(read),
            Some(ignore.clone()),
            &[]
        )
        .await
        .status,
        StatusCode::FORBIDDEN
    );
    let updated = request(&s, &admin, "PUT", &format!("{path}/match"), Some(ignore)).await;
    assert_eq!(updated["status"], "ignored");
    fs::remove_file(s.music.join("t2.flac")).unwrap();
    s.scan(&admin).await;
    let details = request(&s, read, "GET", &path, None).await;
    assert_eq!(details["total"], 1);
    assert_eq!(details["status"], "ignored");
}

#[tokio::test]
async fn album_material_avoids_generic_documents_in_a_mixed_music_folder() {
    let s = Server::new().await;
    for name in ["Album One", "Album Two"] {
        testing::write_flac(
            &s.music.join(format!("{name}.flac")),
            &FixtureTags {
                title: "Track",
                artist: "Artist",
                album: name,
                ..Default::default()
            },
            44100,
            16,
            44100,
            None,
        );
    }
    fs::write(s.music.join("booklet.pdf"), b"%PDF-1.6").unwrap();
    let admin = setup(&s).await;
    for album in 1..=2 {
        let list = request(
            &s,
            &admin,
            "GET",
            &format!("albums/{album}/materials"),
            None,
        )
        .await;
        assert_eq!(list["items"], json!([]));
    }
}

#[tokio::test]
async fn health_pages_match_overview_and_folder_exclusions_respect_boundaries() {
    let s = Server::new().await;
    for (i, path) in ["Jazz", "Jazz/Live", "Jazz0", "Jazz 🎷"].iter().enumerate() {
        let dir = s.music.join(path);
        fs::create_dir_all(&dir).unwrap();
        testing::write_flac(
            &dir.join("one.flac"),
            &tags("Same title", "Artist", path, 1),
            44_100,
            16,
            44_100,
            None,
        );
        if i == 0 {
            fs::write(dir.join("broken.flac"), b"broken").unwrap();
        }
    }
    let admin = setup(&s).await;
    let get = async |query: &str| {
        request(&s, &admin, "GET", &format!("library/health?{query}"), None).await
    };
    let all = get("").await;
    let info = get("groupBy=severity").await;
    assert_eq!(all["total"], info["findings"]);
    for group in info["items"].as_array().unwrap() {
        let severity = group["filter"]["severity"].as_str().unwrap();
        let page = get(&format!("severity={severity}")).await;
        assert_eq!(page["total"], group["count"]);
        assert!(page["items"].as_array().unwrap().iter().any(|f| f["kind"]
            == group["example"]["kind"]
            && f["path"] == group["example"]["path"]));
    }
    let missing = get("kind=missingArtwork&limit=2").await;
    assert_eq!(missing["total"], 4);
    let next = get("kind=missingArtwork&limit=2&offset=2").await;
    let id = &missing["items"][0]["id"];
    assert_eq!(next["total"], 4);
    assert!(missing["items"][1]["id"].as_str().unwrap() < next["items"][0]["id"].as_str().unwrap());
    assert_eq!(
        get("kind=missingArtwork&groupBy=severity&path=Jazz").await["findings"],
        2
    );
    request(
        &s,
        &admin,
        "PUT",
        "library/health/dismiss",
        Some(json!({"id":id,"dismissed":true})),
    )
    .await;
    assert_eq!(
        get("kind=missingArtwork&groupBy=severity").await["findings"],
        3
    );
    assert_eq!(
        get("kind=missingArtwork&dismissed=true").await["items"][0]["id"],
        *id
    );
    let root = &missing["items"][0]["rootId"];
    for (path, expected) in [("Jazz", 2), ("", 0)] {
        let settings = json!({"rootId":root,"path":path,"description":"","artworkId":null,"playOrder":"album","recursive":true,"shuffle":false,"excludedFromDiscovery":true});
        request(
            &s,
            &admin,
            "PUT",
            "library/folders/settings",
            Some(settings),
        )
        .await;
        let page = request(&s, &admin, "POST", "discovery/map", Some(json!({}))).await;
        let universe = request(&s, &admin, "POST", "discovery/universe", Some(json!({}))).await;
        assert_eq!(universe["coverage"]["total"], expected);
        if expected > 0 {
            assert_eq!(page["items"][0]["trackCount"], expected);
        } else {
            assert_eq!(page["total"], 0);
        }
    }
}
