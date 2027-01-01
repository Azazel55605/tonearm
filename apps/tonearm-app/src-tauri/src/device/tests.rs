#![cfg(not(any(target_os = "android", target_os = "ios")))]
use super::*;
use std::fs;
use std::time::Duration;
use tonearm_engine::{Command, Event, MemoryOutput, Player, TrackSource, TrackSpec, testing};
use tonearm_library::testing::{FixtureTags, png, write_wav};

fn before_playlists(db: &Connection) {
    db.execute_batch(
        "DROP TRIGGER playlist_relink; DROP VIEW playlist_summaries; DROP VIEW playlist_tracks;
        DROP TABLE playlist_entries; DROP TABLE playlists;",
    )
    .unwrap();
}

#[test]
fn local_details_show_recording_tags_without_copying_fingerprints() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Music");
    fs::create_dir(&root).unwrap();
    let id = "eb75f14a-6248-4ce3-a8c0-661fe20795dc";
    let fp = "AQAAS0kkZUmiJEmkJJCP";
    tonearm_library::testing::write_flac(
        &root.join("track.flac"),
        &FixtureTags {
            title: "One",
            artist: "Ada",
            album: "Home",
            extra: &[
                ("ACOUSTID_ID", id),
                ("ACOUSTID_FINGERPRINT", fp),
                ("ISRC", "GBXYZ2400001"),
                ("MUSICBRAINZ_ALBUMID", id),
            ],
            ..Default::default()
        },
        44100,
        16,
        44100 * 15,
        None,
    );
    let lib = Library::open(&temp.path().join("data"), || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    // A v6 catalogue has the file already, without its recording tags.
    lib.db()
        .execute_batch(
            "UPDATE tracks SET metadata=json_remove(metadata,'$.acoustidId','$.recordingTags');
             PRAGMA user_version=6;",
        )
        .unwrap();
    drop(lib);
    let lib = Library::open(&temp.path().join("data"), || {}).unwrap();
    assert_eq!(lib.index_fixture(&root), root_id);
    let track = lib.get("tracks/-1").unwrap();
    assert_eq!(track["acoustidId"], id);
    assert_eq!(track["musicbrainzReleaseId"], id);
    assert_eq!(track["recordingTags"]["isrc"], "GBXYZ2400001");
    assert_eq!(track["hasAcoustidFingerprint"], true);
    assert!(!track.to_string().contains(fp));
}

#[test]
fn mixed_case_lyrics_are_indexed_and_removed_without_touching_audio() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Music");
    fs::create_dir(&root).unwrap();
    write_wav(
        &root.join("01.song.wav"),
        &FixtureTags::default(),
        48_000,
        16,
        4800,
        None,
    );
    let lib = Library::open(&temp.path().join("data"), || {}).unwrap();
    lib.index_fixture(&root);
    let album = lib.get("albums").unwrap()["items"][0]["id"]
        .as_i64()
        .unwrap();
    let id = lib.get(&format!("albums/{album}")).unwrap()["tracks"][0]["id"]
        .as_i64()
        .unwrap();
    for ext in ["Lrc", "lRC", "LrC", "lrC", "lRc", "LRc", "LRC", "lrc"] {
        let path = root.join(format!("01.song.{ext}"));
        fs::write(&path, format!("[00:01.25]Words {ext}")).unwrap();
        lib.index_fixture(&root);
        let lyrics = lib.get(&format!("tracks/{id}/lyrics")).unwrap();
        assert_eq!(
            lyrics["lines"][0],
            json!({"timeMs":1250,"text":format!("Words {ext}")})
        );
        fs::remove_file(path).unwrap();
    }
    lib.index_fixture(&root);
    assert_eq!(
        lib.get(&format!("tracks/{id}")).unwrap()["hasLyrics"],
        false
    );
}

#[test]
fn incremental_catalog_matches_the_library_routes_and_forgets_only_its_index() {
    let temp = tempfile::tempdir().unwrap();
    let data = temp.path().join("data");
    let root = temp.path().join("Music");
    let album = root.join("Artist A").join("Album & stuff");
    fs::create_dir_all(&album).unwrap();
    let tags = FixtureTags {
        title: "First",
        artist: "Artist A",
        album: "Record",
        year: Some(2004),
        ..FixtureTags::default()
    };
    write_wav(&album.join("song.wav"), &tags, 48_000, 16, 4800, None);
    fs::write(album.join("song.LRC"), "[00:01.25]Words").unwrap();
    let cover = png(12, 8, [0, 90, 120]);
    fs::write(album.join("folder.png"), &cover).unwrap();
    let lib = Library::open(&data, || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    let list = lib.get("albums?sort=added&limit=1").unwrap();
    let a = &list["items"][0];
    assert_eq!(list["total"], 1);
    let album_id = a["id"].as_i64().unwrap();
    let artist = a["artist"]["id"].as_i64().unwrap();
    let art = a["artwork"]["id"].as_i64().unwrap();
    let detail = lib.get(&format!("albums/{album_id}")).unwrap();
    let t = &detail["tracks"][0];
    let track = t["id"].as_i64().unwrap();
    assert!(
        [root_id, album_id, artist, art, track]
            .iter()
            .all(|i| *i < 0)
    );
    assert_eq!(t["albumArtist"]["id"], artist);
    assert_eq!(t["format"]["sampleRate"], 48_000);
    assert_eq!(t["artworkId"], art);
    assert_eq!(lib.artwork(art, None).unwrap().0, cover);
    let thumb = lib.artwork(art, Some(8)).unwrap().0;
    assert_eq!(tonearm_library::artwork::inspect(&thumb).unwrap().width, 8);
    assert_eq!(
        lib.get(&format!("tracks/{track}/lyrics")).unwrap()["lines"][0],
        json!({"timeMs":1250,"text":"Words"})
    );
    assert_eq!(lib.get("search?q=First").unwrap()["tracks"][0]["id"], track);
    assert_eq!(lib.get("artists").unwrap()["items"][0]["artworkId"], art);
    assert_eq!(
        lib.get(&format!("artists/{artist}")).unwrap()["albums"][0]["id"],
        album_id
    );
    assert_eq!(
        lib.get(&format!("artists/{artist}/tracks")).unwrap()[0]["id"],
        track
    );
    check_folders(&lib, root_id, track);
    assert!(lib.get("tracks/1").is_err());
    assert_eq!(lib.state().unwrap()["folders"][0]["trackCount"], 1);
    // The first native index didn't journal interrupted metadata updates.
    // Upgrade its views and rescan its existing files without changing their IDs.
    before_playlists(&lib.db());
    lib.db()
        .execute_batch(
            "DROP TABLE dirty_dirs; DROP TABLE file_issues; DROP TABLE cover_thumbnails;
         DROP VIEW track_rows;
         CREATE VIEW track_rows AS SELECT id, '{}' AS data FROM tracks;
         UPDATE tracks SET title = 'Old metadata';
         PRAGMA user_version=1;",
        )
        .unwrap();
    drop(lib);
    let lib = Library::open(&data, || {}).unwrap();
    assert_eq!(lib.index_fixture(&root), root_id);
    assert_eq!(
        lib.get(&format!("tracks/{track}")).unwrap()["title"],
        "First"
    );
    fs::remove_file(album.join("song.LRC")).unwrap();
    fs::remove_file(album.join("folder.png")).unwrap();
    write_wav(
        &album.join("song.wav"),
        &FixtureTags {
            title: "Retagged",
            ..tags
        },
        96_000,
        24,
        9600,
        None,
    );
    lib.index_fixture(&root);
    let updated = lib.get(&format!("tracks/{track}")).unwrap();
    assert_eq!(updated["title"], "Retagged");
    assert_eq!(updated["artworkId"], Value::Null);
    assert_eq!(updated["hasLyrics"], false);
    assert!(lib.artwork(art, None).is_err());
    lib.remove(-root_id).unwrap();
    assert_eq!(lib.get("albums").unwrap()["total"], 0);
    assert!(album.join("song.wav").is_file());
    assert!(lib.open_file(track).is_err());
    assert_ne!(lib.index_fixture(&root), root_id);
    assert!(lib.get(&format!("tracks/{track}")).is_err());
}

#[test]
fn cue_segments_play_bit_perfect_and_report_local_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Album");
    fs::create_dir(&root).unwrap();
    let samples = testing::signal(96_000, 2, 24, 9);
    testing::write_flac(&root.join("disc.flac"), 48_000, 24, 2, &samples);
    fs::write(root.join("disc.cue"),"TITLE \"Disc\"\nFILE \"disc.wav\" WAVE\nTRACK 01 AUDIO\n TITLE \"One\"\n INDEX 01 00:00:00\nTRACK 02 AUDIO\n TITLE \"Two\"\n INDEX 01 00:01:00\n").unwrap();
    let lib = Library::open(&temp.path().join("db"), || {}).unwrap();
    let root = lib.index_fixture(&root);
    let tracks = lib
        .get(&format!("library/folders/tracks?root={root}"))
        .unwrap();
    let t = &tracks[1];
    let id = t["id"].as_i64().unwrap();
    assert_eq!(t["startMs"], 1000);
    let out = MemoryOutput::new();
    let (p, events) = Player::spawn(Box::new(out.clone()));
    p.send(Command::Load {
        queue: vec![TrackSpec {
            id: id.to_string(),
            source: TrackSource::Stream(lib.track(id, "disc.flac")),
            start_ms: 1000,
            album_id: None,
            loudness: tonearm_core::loudness::Loudness::default(),
            replay_gain: tonearm_core::loudness::ReplayGain::default(),
            end_ms: None,
        }],
        start: 0,
        play: true,
    });
    let mut transport = None;
    loop {
        match events.recv_timeout(Duration::from_secs(8)).unwrap() {
            Event::SignalPath(path) => {
                transport = path
                    .stages
                    .into_iter()
                    .find(|s| s.kind == tonearm_core::signal_path::StageKind::Transport);
            }
            Event::Error { message, .. } => panic!("{message}"),
            Event::QueueEnded => break,
            _ => {}
        }
    }
    assert_eq!(transport.unwrap().summary, "Local file");
    assert_eq!(out.log().int.as_slice(), &samples[96_000..]);
}

fn check_folders(lib: &Library, root_id: i64, track: i64) {
    assert_eq!(lib.get("tracks/random?limit=1").unwrap()[0]["id"], track);
    assert_eq!(
        lib.get("library/folders").unwrap()["folders"][0]["rootId"],
        root_id
    );
    assert_eq!(
        lib.get(&format!("tracks/{track}/folder")).unwrap()["path"],
        "Artist A/Album & stuff"
    );
    let query = format!("root={root_id}&path=Artist+A%2FAlbum+%26+stuff");
    assert_eq!(
        lib.get(&format!("library/folders?{query}")).unwrap()["tracks"][0]["id"],
        track
    );
    assert_eq!(
        lib.get(&format!("library/folders/tracks?{query}&offset=1"))
            .unwrap(),
        json!([])
    );
    assert!(
        lib.get(&format!("library/folders?root={root_id}&path=.."))
            .is_err()
    );
}

#[test]
fn flat_folders_publish_playable_batches_and_resume_an_interrupted_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let root = dir.path().join("flat");
    fs::create_dir(&root).unwrap();
    let file = root.join("0.wav");
    write_wav(
        &file,
        &FixtureTags {
            title: "Track",
            ..FixtureTags::default()
        },
        48_000,
        16,
        480,
        None,
    );
    for n in 1..70 {
        fs::copy(&file, root.join(format!("{n}.wav"))).unwrap();
    }
    let db_path = data.join("library.sqlite3");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let updates = seen.clone();
    let library = Library::open(&data, move || {
        let count: i64 = Connection::open(&db_path)
            .unwrap()
            .query_row("SELECT count(*) FROM tracks", [], |r| r.get(0))
            .unwrap();
        updates.lock().unwrap().push(count);
    })
    .unwrap();
    let root_id = library.index_fixture(&root);
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .any(|&count| (1..70).contains(&count))
    );
    assert_eq!(library.state().unwrap()["folders"][0]["trackCount"], 70);
    let id = library.get("tracks/random?limit=1").unwrap()[0]["id"]
        .as_i64()
        .unwrap();
    library
        .db()
        .execute("INSERT INTO dirty_dirs(root,dir) VALUES(?,'')", [-root_id])
        .unwrap();
    library
        .db()
        .execute("UPDATE tracks SET title='Previous tags' WHERE id=?", [-id])
        .unwrap();
    drop(library);
    let library = Library::open(&data, || {}).unwrap();
    assert_eq!(library.index_fixture(&root), root_id);
    assert_eq!(
        library.get(&format!("tracks/{id}")).unwrap()["title"],
        "Track"
    );
}

#[test]
fn malformed_flac_only_warns_for_that_file_and_a_rescan_recovers_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Music");
    let data = temp.path().join("catalog");
    let album = root.join("Album");
    fs::create_dir_all(&album).unwrap();
    let samples = testing::signal(5000, 2, 16, 5);
    for name in ["01.flac", "03.flac"] {
        testing::write_flac(&album.join(name), 48_000, 16, 2, &samples);
    }
    let bad = album.join("02.flac");
    fs::write(&bad, b"fLaC").unwrap();
    let lib = Library::open(&data, || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    let s = lib.state().unwrap();
    assert!(s["error"].is_null() && s["scan"].is_null());
    let folder = &s["folders"][0];
    assert_eq!(folder["id"], root_id);
    assert_eq!(folder["trackCount"], 2);
    assert!(folder["scannedAt"].is_i64());
    assert_eq!(folder["issueCount"], 1);
    assert_eq!(folder["issues"][0]["path"], "Album/02.flac");
    assert_ne!(folder["issues"][0]["message"].as_str().unwrap(), "");
    drop(lib);
    let lib = Library::open(&data, || {}).unwrap();
    // A retry shouldn't reparse the good siblings of an unchanged bad file.
    lib.db()
        .execute("UPDATE tracks SET title='Already indexed'", [])
        .unwrap();
    lib.index_fixture(&root);
    assert_eq!(
        lib.get("tracks/random").unwrap()[0]["title"],
        "Already indexed"
    );
    assert_eq!(lib.state().unwrap()["folders"][0]["issueCount"], 1);
    testing::write_flac(&bad, 48_000, 16, 2, &samples);
    lib.index_fixture(&root);
    let s = lib.state().unwrap();
    assert_eq!(s["folders"][0]["trackCount"], 3);
    assert_eq!(s["folders"][0]["issueCount"], 0);
    assert_eq!(s["folders"][0]["issues"], json!([]));
}

#[test]
fn a_playable_flac_with_leading_junk_keeps_its_audio_properties() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Music");
    fs::create_dir(&root).unwrap();
    let file = root.join("Recovered.flac");
    let samples = testing::signal(5000, 2, 16, 7);
    testing::write_flac(&file, 48_000, 16, 2, &samples);
    let mut bytes = vec![0; 16];
    bytes.extend(fs::read(&file).unwrap());
    fs::write(&file, bytes).unwrap();
    assert!(tonearm_library::tags::read(&file).is_err());
    let mut decoder = tonearm_engine::Decoder::open_file(&file).unwrap();
    let mut output = Vec::new();
    while let Some(block) = decoder.next_block().unwrap() {
        let tonearm_engine::Block::Int(pcm) = block else {
            panic!("expected integer FLAC")
        };
        output.extend(pcm);
    }
    assert_eq!(output, samples);
    let lib = Library::open(&temp.path().join("catalog"), || {}).unwrap();
    lib.index_fixture(&root);
    let song = &lib.get("tracks/random").unwrap()[0];
    assert_eq!(song["title"], "Recovered");
    assert_eq!(song["format"]["sampleRate"], 48_000);
    assert_eq!(song["format"]["bitDepth"], 16);
    assert_eq!(lib.state().unwrap()["folders"][0]["issueCount"], 0);
}

#[test]
fn scanned_and_on_demand_covers_are_reused_across_restarts_and_upgrades() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Music");
    let data = temp.path().join("catalog");
    fs::create_dir(&root).unwrap();
    let picture = png(480, 320, [25, 50, 75]);
    for file in ["First.wav", "Second.wav"] {
        write_wav(
            &root.join(file),
            &FixtureTags::default(),
            48_000,
            16,
            600,
            Some(&picture),
        );
    }
    let lib = Library::open(&data, || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    let art = lib.get("tracks/random").unwrap()[0]["artworkId"]
        .as_i64()
        .unwrap();
    // The grid preview exists before any art: request.
    let cached = |lib: &Library, size: u32| -> Vec<u8> {
        lib.db()
            .query_row(
                "SELECT jpeg FROM cover_thumbnails WHERE cover=? AND size=?",
                params![-art, size],
                |r| r.get(0),
            )
            .unwrap()
    };
    let preview = cached(&lib, 384);
    assert_eq!(
        tonearm_library::artwork::inspect(&preview).unwrap().width,
        384
    );
    assert_eq!(
        lib.db()
            .query_row("SELECT count(*) FROM covers", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    let small = lib.artwork(art, Some(192)).unwrap().0;
    assert_eq!(small, cached(&lib, 192));
    // A hit must work even when its original cannot be decoded again.
    lib.db()
        .execute("UPDATE covers SET bytes=x'00' WHERE id=?", [-art])
        .unwrap();
    drop(lib);
    let lib = Library::open(&data, || {}).unwrap();
    assert_eq!(lib.artwork(art, Some(192)).unwrap().0, small);
    assert_eq!(lib.artwork(art, Some(384)).unwrap().0, preview);
    lib.db()
        .execute(
            "UPDATE covers SET bytes=? WHERE id=?",
            params![picture, -art],
        )
        .unwrap();
    before_playlists(&lib.db());
    lib.db()
        .execute_batch("DROP TABLE file_issues; DROP TABLE cover_thumbnails; PRAGMA user_version=2")
        .unwrap();
    drop(lib);
    let lib = Library::open(&data, || {}).unwrap();
    lib.index_fixture(&root);
    assert_eq!(cached(&lib, 384), preview);
    lib.remove(-root_id).unwrap();
    assert!(lib.artwork(art, Some(384)).is_err());
    assert_eq!(
        lib.db()
            .query_row("SELECT count(*) FROM cover_thumbnails", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn device_playlists_survive_upgrade_removal_and_reattachment() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("catalog");
    let root = dir.path().join("Music");
    fs::create_dir(&root).unwrap();
    let file = root.join("Song.wav");
    write_wav(
        &file,
        &FixtureTags::default(),
        48_000,
        16,
        48000,
        Some(&png(20, 25, [60, 90, 120])),
    );
    let lib = Library::open(&data, || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    let song = lib.get("tracks/random").unwrap()[0].clone();
    let id = song["id"].as_i64().unwrap();
    before_playlists(&lib.db());
    lib.db().pragma_update(None, "user_version", 3).unwrap();
    drop(lib);

    let lib = Library::open(&data, || {}).unwrap();
    assert_eq!(
        lib.playlist_request("GET", "playlists", None)
            .await
            .unwrap(),
        json!([])
    );
    let made = lib
        .playlist_request(
            "POST",
            "playlists",
            Some(json!({"name":"Local mix","trackIds":[id,id]})),
        )
        .await
        .unwrap();
    let path = format!("playlists/{}", made["id"].as_str().unwrap());
    assert_eq!(made["entries"][0]["track"], song);
    assert_eq!(made["trackCount"], 1);
    assert_eq!(made["artworkIds"], json!([song["artworkId"]]));
    assert!(made["artworkIds"][0].as_i64().unwrap() < 0);
    for invalid in [0, -id, i64::MIN] {
        assert_eq!(
            lib.playlist_request(
                "POST",
                &format!("{path}/tracks"),
                Some(json!({"trackIds":[invalid]}))
            )
            .await
            .unwrap_err()
            .to_string(),
            "Some of these tracks are no longer in the library."
        );
    }
    drop(lib);
    let lib = Library::open(&data, || {}).unwrap();
    assert_eq!(
        lib.playlist_request("GET", &path, None).await.unwrap(),
        made
    );
    lib.remove(-root_id).unwrap();
    let gone = lib.playlist_request("GET", &path, None).await.unwrap();
    assert_eq!(gone["trackCount"], 1);
    assert_eq!(gone["durationMs"], 0);
    assert_eq!(gone["artworkIds"], json!([]));
    assert_eq!(gone["entries"][0]["trackId"], id);
    assert!(gone["entries"][0]["track"].is_null());
    // An identically named file in a different folder must not claim the entry.
    let other = dir.path().join("Second library");
    fs::create_dir(&other).unwrap();
    fs::copy(&file, other.join("Song.wav")).unwrap();
    lib.index_fixture(&other);
    assert!(
        lib.playlist_request("GET", &path, None).await.unwrap()["entries"][0]["track"].is_null()
    );

    lib.index_fixture(&root);
    let back = lib.playlist_request("GET", &path, None).await.unwrap();
    let entry = &back["entries"][0];
    assert_eq!(entry["entryId"], made["entries"][0]["entryId"]);
    assert_ne!(entry["trackId"], id);
    assert_eq!(entry["track"]["id"], entry["trackId"]);
    assert_eq!(back["durationMs"], made["durationMs"]);
    fs::remove_file(file).unwrap();
    lib.index_fixture(&root);
    let unavailable = lib.playlist_request("GET", &path, None).await.unwrap();
    assert!(unavailable["entries"][0]["track"].is_null());
    assert_eq!(
        lib.playlist_request(
            "POST",
            &format!("{path}/tracks/remove"),
            Some(json!({"entryIds":[entry["entryId"]]}))
        )
        .await
        .unwrap()["entries"],
        json!([])
    );
    assert!(
        lib.playlist_request("DELETE", &path, None)
            .await
            .unwrap()
            .is_null()
    );
}

#[tokio::test]
async fn device_listening_uses_negative_ids_and_survives_reattachment() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("catalog");
    let root = dir.path().join("Music");
    fs::create_dir(&root).unwrap();
    write_wav(
        &root.join("Song.wav"),
        &FixtureTags::default(),
        48_000,
        16,
        48_000,
        None,
    );
    let lib = Library::open(&data, || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    let song = lib.get("tracks/random").unwrap()[0].clone();
    let id = song["id"].as_i64().unwrap();
    assert!(id < 0);

    let put = lib
        .listening_request("PUT", &format!("favourites/track/{id}"), None)
        .await
        .unwrap();
    assert_eq!(put, Value::Null);
    let ids = || async {
        lib.listening_request("GET", "favourites/ids", None)
            .await
            .unwrap()["tracks"]
            .clone()
    };
    assert_eq!(ids().await, json!([id]));
    let list = lib
        .listening_request("GET", "favourites?kind=track", None)
        .await
        .unwrap();
    assert_eq!(list["items"][0]["item"], song);
    for kind in ["artist", "album"] {
        let key = song[kind]["id"].as_i64().unwrap();
        assert!(key < 0);
        lib.listening_request("PUT", &format!("favourites/{kind}/{key}"), None)
            .await
            .unwrap();
        let list = lib
            .listening_request("GET", &format!("favourites?kind={kind}"), None)
            .await
            .unwrap();
        assert_eq!(list["items"][0]["item"]["id"], key);
    }
    let plays =
        json!({"plays":[{"id":"d1","trackId":id,"startedAt":1,"playedMs":24_000,"counted":true}]});
    lib.listening_request("POST", "plays", Some(plays))
        .await
        .unwrap();
    let page = lib.listening_request("GET", "plays", None).await.unwrap();
    assert_eq!(page["plays"][0]["trackId"], id);
    let mixes = lib.listening_request("GET", "mixes", None).await.unwrap();
    assert!(
        mixes
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"] == "favourites")
    );
    let rules = json!({"rules":{"match":"all","rules":[{"field":"sampleRate","op":"is","value":48_000}],"sort":"title","limit":null}});
    let preview = lib
        .listening_request("POST", "smart-playlists/preview", Some(rules))
        .await
        .unwrap();
    assert_eq!(preview["trackCount"], 1);

    let stats = lib
        .listening_request("GET", "stats?period=all", None)
        .await
        .unwrap();
    assert_eq!(stats["artists"][0]["artist"]["id"], song["artist"]["id"]);
    assert_eq!(stats["albums"][0]["album"]["id"], song["album"]["id"]);
    let artist_mix = format!("mixes/artist-{}", song["artist"]["id"]);
    assert_eq!(
        lib.listening_request("GET", &artist_mix, None)
            .await
            .unwrap()["tracks"][0],
        song
    );
    // Removing the folder hides the favourite; adding it back finds it by its file.
    lib.remove(-root_id).unwrap();
    assert_eq!(ids().await, json!([]));
    lib.index_fixture(&root);
    let again = lib.get("tracks/random").unwrap()[0]["id"].as_i64().unwrap();
    assert_eq!(ids().await, json!([again]));
    let page = lib.listening_request("GET", "plays", None).await.unwrap();
    assert_eq!(page["plays"][0]["trackId"], again);
}

#[test]
fn smart_fade_cache_migrates_on_demand_and_follows_file_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Music");
    fs::create_dir(&root).unwrap();
    let data = dir.path().join("data");
    let file = root.join("song.wav");
    let record = |frames| write_wav(&file, &FixtureTags::default(), 48_000, 16, frames, None);
    record(96_000);
    let lib = Library::open(&data, || {}).unwrap();
    lib.index_fixture(&root);
    lib.db()
        .execute_batch("DROP TABLE device_fades; PRAGMA user_version=9")
        .unwrap();
    drop(lib);
    let lib = Library::open(&data, || {}).unwrap();
    let count = || {
        lib.db()
            .query_row("SELECT count(*) FROM device_fades", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
    };
    let t = lib.track(-1, "song.wav");
    assert!(t.smart_fade_analysis(0, None, &|| false).is_none());
    assert!(t.smart_fade_analysis(0, Some(500), &|| true).is_none());
    assert_eq!(
        lib.get("tracks/-1/analysis").unwrap()["status"],
        "unavailable"
    );
    assert_eq!(count(), 0);
    let first = t.smart_fade_analysis(0, None, &|| true).unwrap();
    assert_eq!(first.duration_ms, 2000);
    let details = lib.get("tracks/-1/analysis").unwrap();
    assert_eq!(details["status"], "ready");
    assert_eq!(details["smartFade"], json!(first));
    assert_eq!(count(), 1);
    fs::remove_file(&file).unwrap();
    assert_eq!(t.smart_fade_analysis(0, None, &|| true).unwrap(), first);
    record(48_000);
    lib.index_fixture(&root);
    assert_eq!(count(), 0);
    assert_eq!(
        t.smart_fade_analysis(0, None, &|| true)
            .unwrap()
            .duration_ms,
        1000
    );
}

#[test]
fn device_loudness_runs_only_when_enabled_and_invalidates_changed_music() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Music");
    fs::create_dir(&root).unwrap();
    let data = dir.path().join("data");
    let file = root.join("song.wav");
    let record = |frames| {
        write_wav(
            &file,
            &FixtureTags {
                title: "Test",
                album: "Record",
                artist: "Singer",
                ..Default::default()
            },
            48000,
            16,
            frames,
            None,
        );
        let mut wav = fs::read(&file).unwrap();
        let data = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        for (i, sample) in wav[data..data + frames as usize * 4]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .enumerate()
        {
            let value = if i % 96 < 48 { 12000_i16 } else { -12000 };
            sample.copy_from_slice(&value.to_le_bytes());
        }
        fs::write(&file, wav).unwrap();
    };
    record(96000);
    let lib = Library::open(&data, || {}).unwrap();
    lib.index_fixture(&root);
    let status = lib.state().unwrap();
    assert_eq!(
        status["loudness"],
        json!({"running":false, "enabled":false, "pending":1})
    );
    assert!(lib.get("tracks/-1").unwrap()["loudness"]["trackLufs"].is_null());
    let cached = lib.track(-1, "song.wav");
    assert!(cached.cached_loudness().unwrap().track_lufs.is_none());
    assert_eq!(
        status["discovery"],
        json!({"running":false, "enabled":false, "pending":1})
    );
    lib.set_discovery(true).unwrap();
    for _ in 0..250 {
        if lib.state().unwrap()["discovery"]["pending"] == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(lib.state().unwrap()["loudness"]["pending"], 1);
    assert!(lib.get("tracks/-1/analysis").unwrap()["profile"]["energy"].is_number());
    lib.set_measurement(true);
    for _ in 0..250 {
        if lib.state().unwrap()["loudness"]["running"] == false {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        lib.state().unwrap()["loudness"],
        json!({"running":false, "enabled":true, "pending":0})
    );
    let track = lib.get("tracks/-1").unwrap();
    let levels = &track["loudness"];
    let lufs = levels["trackLufs"].as_f64().unwrap();
    assert!((-20.0..-1.0).contains(&lufs));
    assert!((lufs - levels["albumLufs"].as_f64().unwrap()).abs() < 0.1);
    assert_eq!(levels["trackPeakDb"], levels["albumPeakDb"]);
    assert_eq!(json!(cached.cached_loudness().unwrap()), *levels);
    drop(cached);
    drop(lib);
    let lib = Library::open(&data, || {}).unwrap();
    assert_eq!(&lib.get("tracks/-1").unwrap()["loudness"], levels);
    assert_eq!(lib.state().unwrap()["discovery"]["enabled"], true);
    lib.set_discovery(false).unwrap();
    record(48000);
    lib.index_fixture(&root);
    assert_eq!(lib.state().unwrap()["discovery"]["pending"], 1);
    assert!(lib.get("tracks/-1/analysis").unwrap()["profile"].is_null());
    assert_eq!(lib.state().unwrap()["loudness"]["pending"], 1);
    let current = lib.get("tracks/-1").unwrap();
    assert!(current["loudness"]["albumLufs"].is_null());
    assert!(current["loudness"]["trackLufs"].is_null());
}

#[tokio::test]
async fn device_origins_and_playable_tracks_stay_in_the_negative_namespace() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("catalog");
    let root = dir.path().join("Music");
    fs::create_dir_all(root.join("Jazz")).unwrap();
    write_wav(
        &root.join("Jazz/Song.wav"),
        &FixtureTags::default(),
        48000,
        16,
        48000,
        None,
    );
    let lib = Library::open(&data, || {}).unwrap();
    lib.index_fixture(&root);
    let song = lib.get("tracks/random").unwrap()[0].clone();
    let id = song["id"].as_i64().unwrap();
    assert!(id < 0);
    let map = lib
        .listening_request("POST", "discovery/map", Some(json!({})))
        .await
        .unwrap();
    let point = &map["items"][0];
    assert_eq!(point["trackId"], id);
    assert!(point["artistId"].as_i64().unwrap() < 0);
    lib.listening_request(
        "PUT",
        "discovery/origin",
        Some(json!({
            "artistId":point["artistId"],"artist":point["artist"],
            "origin":{"label":"Innsbruck","latitude":47.27,"longitude":11.39,"source":"Booklet"}
        })),
    )
    .await
    .unwrap();
    let map = lib
        .listening_request(
            "POST",
            "discovery/map",
            Some(json!({"artistId":point["artistId"]})),
        )
        .await
        .unwrap();
    assert_eq!(map["items"][0]["origin"]["label"], "Innsbruck");
    assert_eq!(map["trackIds"], json!([id]));
}

#[tokio::test]
async fn radio_device_stations_use_the_negative_namespace_and_survive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("catalog");
    let root = dir.path().join("Music");
    fs::create_dir_all(root.join("Jazz")).unwrap();
    write_wav(
        &root.join("Jazz/Song.wav"),
        &FixtureTags::default(),
        48000,
        16,
        48000,
        None,
    );
    let lib = Library::open(&data, || {}).unwrap();
    let root_id = lib.index_fixture(&root);
    let song = lib.get("tracks/random").unwrap()[0].clone();
    let id = song["id"].as_i64().unwrap();
    assert!(id < 0);
    let preview = lib
        .listening_request(
            "POST",
            "discovery/preview",
            Some(json!({"recipe":{"sources":[{"kind":"track","id":id}]}})),
        )
        .await
        .unwrap();
    assert_eq!(preview["entries"][0]["track"], song);
    assert_eq!(preview["coverage"]["analysed"], 0);
    let made = lib
        .playlist_request(
            "POST",
            "playlists",
            Some(json!({"name":"Source","trackIds":[id]})),
        )
        .await
        .unwrap();
    for seed in [
        json!({"kind":"playlist","id":made["id"]}),
        json!({"kind":"folder","rootId":root_id,"path":"Jazz"}),
        json!({"kind":"artist","id":song["artist"]["id"]}),
        json!({"kind":"album","id":song["album"]["id"]}),
        json!({"kind":"track","id":id}),
    ] {
        let station = json!({"library":"device","seed":seed,"discovery":23});
        let row = lib
            .listening_request(
                "POST",
                "radio/stations",
                Some(json!({"name":"Jazz","station":station})),
            )
            .await
            .unwrap();
        assert_eq!(row["available"], true);
        let batch = lib
            .listening_request(
                "POST",
                "radio/next",
                Some(json!({"station":row["station"]})),
            )
            .await
            .unwrap();
        assert_eq!(batch["tracks"][0], song);
    }
    drop(lib);
    let lib = Library::open(&data, || {}).unwrap();
    let stations = lib
        .listening_request("GET", "radio/stations", None)
        .await
        .unwrap();
    assert_eq!(stations.as_array().unwrap().len(), 5);
    assert!(
        lib.listening_request(
            "POST",
            "radio/next",
            Some(json!({"station":{"seed":{"kind":"track","id":1}}}))
        )
        .await
        .is_err()
    );
}

#[test]
fn album_material_and_people_follow_device_rescans() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Music");
    let folder = root.join("Album");
    let cd = folder.join("CD 1");
    fs::create_dir_all(&cd).unwrap();
    fs::create_dir(folder.join("Booklet")).unwrap();
    let image = png(24, 24, [20, 10, 20]);
    fs::write(folder.join("Booklet/02.png"), &image).unwrap();
    fs::write(folder.join("Booklet.pdf"), b"%PDF-1.4").unwrap();
    fs::write(cd.join("notes.txt"), "session credits").unwrap();
    fs::write(root.join("back.png"), &image).unwrap();
    for n in 1..=2 {
        tonearm_library::testing::write_flac(
            &cd.join(format!("{n}.flac")),
            &FixtureTags {
                title: &format!("Test {n}"),
                artist: "Test",
                album: "Album",
                extra: &[("PRODUCER", "Jay")],
                ..Default::default()
            },
            44100,
            16,
            44100,
            None,
        );
    }
    let lib = Library::open(&temp.path().join("db"), || {}).unwrap();
    lib.index_fixture(&root);
    let album = lib.get("albums/-1/materials").unwrap();
    let items = album["items"].as_array().unwrap();
    assert_eq!(items.len(), 3, "{album}");
    assert_eq!(items[0]["kind"], "booklet");
    assert_eq!(
        lib.material(-1, items[0]["id"].as_str().unwrap()).unwrap(),
        image
    );
    assert!(lib.material(1, items[0]["id"].as_str().unwrap()).is_err());
    let track = lib.get("tracks/-1").unwrap();
    let credit = track["credits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Jay")
        .unwrap();
    let path = format!("people/{}?limit=1", credit["personId"].as_str().unwrap());
    let page = lib.get(&path).unwrap();
    assert_eq!(page["total"], 2);
    assert_eq!(page["items"][0]["album"]["id"], -1);
    fs::remove_file(cd.join("2.flac")).unwrap();
    fs::remove_file(folder.join("Booklet/02.png")).unwrap();
    lib.index_fixture(&root);
    assert_eq!(lib.get(&path).unwrap()["total"], 1);
    assert!(lib.material(-1, items[0]["id"].as_str().unwrap()).is_err());
}
#[tokio::test]
async fn device_personal_tools_use_public_ids_and_no_server() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Album");
    fs::create_dir(&root).unwrap();
    for title in ["Red", "Blue"] {
        write_wav(
            &root.join(format!("{title}.wav")),
            &FixtureTags {
                title,
                album: "Album",
                artist: "Artist",
                ..Default::default()
            },
            48000,
            16,
            48000,
            None,
        );
    }
    let lib = Library::open(&dir.path().join("catalog"), || {}).unwrap();
    lib.index_fixture(&root);
    let send = |body| lib.listening_request("POST", "personal", Some(body));
    let inbox = send(json!({"type":"inbox"})).await.unwrap();
    assert_eq!(inbox["unread"], 2);
    assert!(inbox["sources"][0]["id"].as_i64().unwrap() < 0);
    let tracks=send(json!({"type":"inboxTracks","first":inbox["entries"][0]["first"],"last":inbox["entries"][0]["last"]})).await.unwrap();
    let track = &tracks["tracks"][0];
    let id = track["id"].as_i64().unwrap();
    assert!(id < 0);
    assert_eq!(
        lib.get(&format!("tracks/{id}/chapters")).unwrap(),
        json!([])
    );
    let item = json!({"kind":"album","id":track["album"]["id"]});
    let tag = send(json!({"type":"saveTag","name":"Drive"}))
        .await
        .unwrap();
    send(json!({"type":"tagItem","item":item,"tag":tag["id"],"on":true}))
        .await
        .unwrap();
    assert_eq!(
        send(json!({"type":"search","query":"tag:Drive"}))
            .await
            .unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(
        send(json!({"type":"saveNote","item":item,"text":"test","published":true}))
            .await
            .is_err()
    );
    let list = lib
        .playlist_request(
            "POST",
            "playlists",
            Some(json!({"name":"First","trackIds":[id]})),
        )
        .await
        .unwrap();
    let version =
        send(json!({"type":"playlistVersion","playlist":list["id"],"version":list["updatedAt"]}))
            .await
            .unwrap();
    assert_eq!(version["entries"][0]["trackId"], id);
}

#[test]
fn every_device_artist_is_reachable_across_pages() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(dir.path(), || {}).unwrap();
    lib.db()
        .execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<750)
         INSERT INTO artists(name) SELECT printf('Performer %03d',i) FROM n;
         INSERT INTO albums(artist,title,release_key,added) SELECT id,name,'',1 FROM artists;",
        )
        .unwrap();
    let mut ids = Vec::new();
    for offset in (0..750).step_by(120) {
        let response = lib
            .get(&format!("artists?offset={offset}&limit=120"))
            .unwrap();
        assert_eq!(response["total"], 750);
        ids.extend(
            response["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["id"].as_i64().unwrap()),
        );
    }
    assert_eq!(ids, (1..=750).map(|id| -id).collect::<Vec<_>>());
}

#[test]
fn legacy_device_times_keep_measurements_until_a_subsecond_change() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Music");
    fs::create_dir(&root).unwrap();
    let path = root.join("one.wav");
    let write = |name: &str, ms| {
        write_wav(
            &path,
            &FixtureTags {
                title: name,
                album: "Disc",
                artist: "Artist",
                ..Default::default()
            },
            48000,
            16,
            4800,
            None,
        );
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(
                std::time::UNIX_EPOCH
                    + Duration::from_secs(1_700_000_000)
                    + Duration::from_millis(ms),
            )
            .unwrap();
    };
    write("One", 100);
    let data = dir.path().join("data");
    let lib = Library::open(&data, || {}).unwrap();
    lib.index_fixture(&root);
    lib.db()
        .execute_batch("UPDATE files SET mtime=1700000000; PRAGMA user_version=14;")
        .unwrap();
    let generation = |lib: &Library| {
        lib.db()
            .query_row("SELECT generation FROM device_levels", [], |row| {
                row.get::<_, i64>(0)
            })
            .unwrap()
    };
    let original = generation(&lib);
    drop(lib);
    let lib = Library::open(&data, || {}).unwrap();
    lib.index_fixture(&root);
    assert_eq!(generation(&lib), original);
    write("Two", 700);
    lib.index_fixture(&root);
    assert_ne!(generation(&lib), original);
    assert_eq!(lib.get("tracks/-1").unwrap()["title"], "Two");
}
