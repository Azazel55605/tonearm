use super::*;
use tonearm_library::testing::{FixtureTags, write_wav};

fn id(items: &[Item], name: &str) -> String {
    items
        .iter()
        .find(|row| row.title == name)
        .unwrap()
        .id
        .clone()
}

#[test]
fn device_browse_and_voice_find_the_same_indexed_track_without_a_server() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::load(dir.path());
    let device = Library::open(&dir.path().join("device"), || {}).unwrap();
    let folder = dir.path().join("Music");
    std::fs::create_dir(&folder).unwrap();
    write_wav(
        &folder.join("one.wav"),
        &FixtureTags {
            artist: "Test Singer",
            title: "Red Sky",
            album: "Morning",
            ..FixtureTags::default()
        },
        48_000,
        16,
        4800,
        None,
    );
    device.index_fixture(&folder);
    let car = Catalog::new(&server, &device);
    assert!(car.current());
    assert!(!car.hearts().server_writable);
    let browse = |key: &str| car.browse(key, None).unwrap();
    let root = browse("root");
    assert_eq!(root.len(), 4);
    assert!(root.iter().all(|i| !i.playable));
    let library = browse(&id(&root, "Library"));
    let albums = browse(&id(&library, "Albums"));
    let songs = browse(&id(&albums, "Morning"));
    let key = id(&songs, "Red Sky");
    let queue = car.select(&key).unwrap();
    assert_eq!(queue.index, 0);
    assert_eq!(queue.position, 0);
    assert!(queue.tracks[0]["id"].as_i64().unwrap() < 0);
    for voice in [
        json!({"query":"red sky"}),
        json!({"album":"Morning"}),
        json!({"artist":"Test Singer"}),
    ] {
        let v: Voice = serde_json::from_value(voice).unwrap();
        assert_eq!(car.search(&v).unwrap().tracks, queue.tracks);
    }
    let bookmark = Bookmark {
        account: car.account.clone(),
        track: queue.tracks[0].clone(),
        position: 300,
    };
    let recent = car.browse("recent", Some(&bookmark.track)).unwrap();
    assert_eq!(recent[0].id, "resume");
    assert!(recent[0].playable);
    let offline = browse("offline");
    let local = browse(&id(&offline, "This device"));
    let folders = browse(&id(&local, "Folders"));
    assert_eq!(browse(&folders[0].id)[0].title, "Red Sky");
    assert!(browse(&id(&local, "Playlists")).is_empty());
    assert!(browse(&id(&local, "Favourites")).is_empty());
    assert!(browse("streaming").is_empty());
    assert!(
        car.select(&key.replace("local|", "different-account|"))
            .is_err()
    );
    assert!(car.select("../api/v1/users").is_err());
    assert!(car.select(&key.replace("-1]", "-999]")).is_err());
}

#[test]
fn folder_pages_keep_tracks_after_directories_and_limit_binder_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::load(dir.path());
    let device = Library::open(&dir.path().join("device"), || {}).unwrap();
    let car = Catalog::new(&server, &device);
    let mut page = Page {
        source: Source::Device,
        node: Node::History,
        offset: 0,
    };
    let list = || Listing {
        links: (0..41)
            .map(|i| Item::link("dir", &format!("Folder {i}")))
            .collect(),
        tracks: (0..42)
            .map(|i| json!({"id":i,"title":format!("Song {i}")}))
            .collect(),
        more: None,
    };
    let first = car.render(&page, list());
    assert_eq!(first.len(), 41);
    page = car.decode(&id(&first, "More")).unwrap().0;
    let second = car.render(&page, list());
    assert_eq!(second[0].title, "Folder 40");
    assert_eq!(second[1].title, "Song 0");
    page = car.decode(&id(&second, "More")).unwrap().0;
    let final_page = car.render(&page, list());
    assert_eq!(final_page[0].title, "Song 39");
    assert_eq!(final_page.len(), 3);
}
