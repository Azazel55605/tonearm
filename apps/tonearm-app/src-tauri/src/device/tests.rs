#![cfg(not(any(target_os = "android", target_os = "ios")))]
use super::*;
use std::fs;
use std::time::Duration;
use tonearm_engine::{Command, Event, MemoryOutput, Player, TrackSource, TrackSpec, testing};
use tonearm_library::testing::{FixtureTags, png, write_wav};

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
    lib.db()
        .execute_batch(
            "DROP TABLE dirty_dirs;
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
