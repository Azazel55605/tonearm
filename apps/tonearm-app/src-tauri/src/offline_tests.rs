//! Exercise the real scanner, HTTP routes, download worker and player together.
use super::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tonearm_engine::{Command, Event, MemoryOutput, Player, TrackSource, TrackSpec};
use tonearm_server::config::{Config, InitialAdmin, Paths, Settings};

fn wait(mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(12);
    while !ready() {
        assert!(Instant::now() < end, "operation timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Library {
    root: tempfile::TempDir,
    server: Server,
    state: tonearm_server::AppState,
    rt: tokio::runtime::Runtime,
    account: String,
}
impl Library {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let music = root.path().join("music");
        fs::create_dir_all(&music).unwrap();
        let dir = root.path().join("config");
        fs::create_dir_all(dir.join("cache")).unwrap();
        let mut config = Config::default();
        config.mdns.enabled = false;
        config.library.roots = vec![music];
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (state, url) = rt.block_on(async {
            let state = tonearm_server::AppState::start(Settings {
                config,
                paths: Paths {
                    database: dir.join("tonearm.db"),
                    cache_dir: dir.join("cache"),
                    config_dir: dir,
                },
                initial_admin: Some(InitialAdmin {
                    username: "listener".into(),
                    password: "testing offline music".into(),
                }),
            })
            .await
            .unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let app = tonearm_server::router(state.clone());
            tokio::spawn(async move { axum::serve(listener, app).await });
            (state, url)
        });
        let server = Server::load(&root.path().join("app"));
        server
            .connect(&url, "listener", "testing offline music", true)
            .unwrap();
        Self {
            root,
            server,
            state,
            rt,
            account: json!([url, "listener"]).to_string(),
        }
    }

    fn scan(&self, file: &str, seed: u32) -> Value {
        let path = self.root.path().join("music").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let audio = tonearm_engine::testing::signal(155_000, 2, 24, seed);
        tonearm_engine::testing::write_flac(&path, 96_000, 24, 2, &audio);
        self.rescan(false);
        self.server
            .get("library/folders/tracks?root=1")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["fileName"] == path.file_name().unwrap().to_str().unwrap())
            .unwrap()
            .clone()
    }
    fn rescan(&self, full: bool) {
        self.rt
            .block_on(self.state.scanner.start(full, None))
            .unwrap();
        wait(|| self.server.get("library/changes").unwrap()["scanning"] == false);
    }
    fn downloads(&self) -> Arc<Downloads> {
        self.server.downloads().unwrap()
    }
    fn act(&self, a: Value) {
        self.downloads()
            .apply(&self.account, serde_json::from_value(a).unwrap())
            .unwrap();
    }
    fn save(&self, key: &str, tracks: Value) {
        self.act(json!({"kind":"add","info":{"key":key,"kind":key.split(':').next().unwrap(),"title":key,"subtitle":"","seed":key,"artworkId":null},"tracks":tracks}));
    }
    fn reopen(&mut self) {
        let dir = self.root.path().join("app");
        self.server = Server::load(&self.root.path().join("unused"));
        self.server = Server::load(&dir);
    }
}

#[test]
fn replacement_never_inherits_a_checkpoint_download_or_offline_listen() {
    let lib = Library::new();
    let original = lib.scan("Home/one.flac", 4);
    let id = original["id"].as_i64().unwrap();
    let client = lib.server.client().unwrap();
    lib.save(&format!("track:{id}"), json!([original]));
    wait(|| lib.downloads().file(id).is_some());
    let saved = fs::read(lib.downloads().file(id).unwrap()).unwrap();
    let queue = json!({"ids":[id],"index":0,"positionMs":10600,"shuffle":false,"repeat":"off"});
    client.post_json("connect/resume", &queue).unwrap();
    let listen = |key| {
        client.post_json("plays", &json!({"plays":[{
            "id":key,"trackId":id,"startedAt":1000,"playedMs":1600,"counted":true,
            "title":original["title"],"artist":original["artist"]["name"],"album":original["album"]["name"]
        }]})).unwrap();
    };
    listen("before");

    fs::remove_file(lib.root.path().join("music/Home/one.flac")).unwrap();
    lib.rescan(true);
    let replacement = lib.scan("Now/new.flac", 93);
    let new_id = replacement["id"].as_i64().unwrap();
    assert!(new_id > id);
    lib.rescan(true);
    assert_eq!(
        lib.server.get(&format!("tracks/{new_id}")).unwrap()["fileName"],
        "new.flac"
    );
    let resume = &client.get_json("connect").unwrap()["resume"]["queue"];
    assert_eq!(resume["ids"], json!([id]));
    assert_eq!(
        client
            .get_json(&format!("cast/queue/tracks?ids={id}"))
            .unwrap(),
        json!([])
    );

    listen("offline");
    let history = client.get_json("plays").unwrap();
    let plays = history["plays"].as_array().unwrap();
    assert_eq!(plays.len(), 2);
    for play in plays {
        assert!(play["trackId"].is_null());
        assert_eq!(play["title"], original["title"]);
    }

    lib.downloads().sync(&lib.account, true).unwrap();
    assert_eq!(lib.downloads().metadata(id).unwrap().file_name, "one.flac");
    assert_eq!(fs::read(lib.downloads().file(id).unwrap()).unwrap(), saved);
    assert!(lib.downloads().file(new_id).is_none());
    let mut audio = vec![];
    lib.server
        .track(new_id, "new.flac")
        .unwrap()
        .open()
        .unwrap()
        .read_to_end(&mut audio)
        .unwrap();
    assert_ne!(audio, saved);
    assert_eq!(
        audio,
        fs::read(lib.root.path().join("music/Now/new.flac")).unwrap()
    );
}

fn wav(lib: &Library, seed: u32) -> (Value, Vec<u8>) {
    let path = lib.root.path().join("music/Disc/test.wav");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let samples = tonearm_engine::testing::signal(144_000, 2, 16, seed);
    tonearm_engine::testing::write_wav(&path, 48_000, 16, 2, &samples);
    // Simulate a copy that preserved the exact original timestamp.
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000))
        .unwrap();
    lib.rescan(true);
    let track = lib.server.get("library/folders/tracks?root=1").unwrap()[0].clone();
    (track, fs::read(path).unwrap())
}

#[test]
fn same_size_replacement_survives_failure_then_updates_online_and_offline() {
    let mut lib = Library::new();
    let (first, original) = wav(&lib, 11);
    let id = first["id"].as_i64().unwrap();
    let version = || {
        lib.server
            .client()
            .unwrap()
            .audio(id, tonearm_client::Quality::Original)
            .unwrap()
            .version
    };
    let old_version = version();
    lib.save("folder:1:Disc", json!([first]));
    wait(|| lib.downloads().file(id).is_some());
    let old_path = lib.downloads().file(id).unwrap();
    let (second, changed) = wav(&lib, 21);
    assert_eq!(second["id"], id);
    assert_eq!(original.len(), changed.len());
    assert_ne!(original, changed);
    assert_ne!(second["fileDigest"], first["fileDigest"]);
    assert_ne!(version(), old_version);

    lib.act(json!({"kind":"setLimit","bytes":changed.len() - 1}));
    lib.downloads().sync(&lib.account, true).unwrap();
    wait(|| lib.downloads().snapshot(&lib.account).unwrap()["entries"][0]["state"] == "failed");
    assert_eq!(
        fs::read(lib.downloads().file(id).unwrap()).unwrap(),
        original
    );
    lib.act(json!({"kind":"setOffline","value":true}));
    lib.reopen();
    assert_eq!(
        fs::read(lib.downloads().file(id).unwrap()).unwrap(),
        original
    );

    // An exact-fit limit must not count the replaced track twice.
    lib.act(json!({"kind":"setLimit","bytes":changed.len()}));
    lib.act(json!({"kind":"setOffline","value":false}));
    lib.downloads().sync(&lib.account, true).unwrap();
    wait(|| !old_path.exists());
    let mut played = vec![];
    lib.server
        .track(id, "test.wav")
        .unwrap()
        .open()
        .unwrap()
        .read_to_end(&mut played)
        .unwrap();
    assert_eq!(played, changed);
    lib.act(json!({"kind":"setOffline","value":true}));
    lib.reopen();
    assert_eq!(
        fs::read(lib.downloads().file(id).unwrap()).unwrap(),
        changed
    );
}

#[test]
fn dynamic_mp3_tracks_a_changed_source_even_with_the_same_size_and_mtime() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        assert!(std::env::var_os("CI").is_none());
        return;
    }
    let mut lib = Library::new();
    let (first, _) = wav(&lib, 11);
    let id = first["id"].as_i64().unwrap();
    lib.act(json!({"kind":"setDynamic","policy":{
        "budgetBytes":10_000_000, "sources":{"recent":"192"}, "network":"any", "chargingOnly":false
    }}));
    wait(|| lib.downloads().file(id).is_some());
    let path = lib.downloads().file(id).unwrap();
    let original = fs::read(&path).unwrap();
    let (second, _) = wav(&lib, 31);
    assert_eq!(second["id"], id);
    lib.downloads().sync(&lib.account, true).unwrap();
    wait(|| !path.exists());
    let updated = fs::read(lib.downloads().file(id).unwrap()).unwrap();
    assert_ne!(original, updated);
    lib.act(json!({"kind":"setOffline","value":true}));
    lib.reopen();
    let (path, quality) = lib.downloads().saved(id).unwrap();
    assert_eq!(quality, tonearm_client::Quality::Medium);
    assert_eq!(fs::read(path).unwrap(), updated);
}

#[test]
fn legacy_pin_is_verified_locally_and_follows_source_revisions() {
    let lib = Library::new();
    let (mut track, original) = wav(&lib, 11);
    let id = track["id"].as_i64().unwrap();
    track.as_object_mut().unwrap().remove("fileDigest");
    lib.save(&format!("track:{id}"), json!([track]));
    wait(|| lib.downloads().file(id).is_some());
    let legacy = lib.downloads().file(id).unwrap();
    let modified = fs::metadata(&legacy).unwrap().modified().unwrap();
    lib.downloads().sync(&lib.account, false).unwrap();
    wait(|| !legacy.exists());
    let adopted = lib.downloads().file(id).unwrap();
    assert_eq!(
        fs::metadata(&adopted).unwrap().modified().unwrap(),
        modified
    );
    assert_eq!(fs::read(&adopted).unwrap(), original);
    let (_, changed) = wav(&lib, 41);
    lib.downloads().sync(&lib.account, false).unwrap();
    wait(|| !adopted.exists());
    assert_eq!(
        fs::read(lib.downloads().file(id).unwrap()).unwrap(),
        changed
    );
}

#[test]
fn smart_fade_analysis_works_online_and_for_downloads_in_offline_mode() {
    let lib = Library::new();
    let file = lib.scan("test.flac", 7);
    let id = file["id"].as_i64().unwrap();
    let source = lib.server.track(id, "test.flac").unwrap();
    let online = source.smart_fade_analysis(0, None, &|| true).unwrap();
    let key = format!("track:{id}");
    lib.save(&key, json!([file]));
    wait(|| lib.downloads().file(id).is_some());
    lib.act(json!({"kind":"setOffline","value":true}));
    let offline = source.smart_fade_analysis(0, None, &|| true).unwrap();
    let details = lib.server.get(&format!("tracks/{id}/analysis")).unwrap();
    assert_eq!(details["smartFade"], json!(offline));
    assert!(online.duration_ms.abs_diff(offline.duration_ms) <= 1);
    assert_eq!(online.intro.energy, offline.intro.energy);
    let sidecar = lib
        .downloads()
        .file(id)
        .unwrap()
        .with_file_name(format!("fade-{id}.json"));
    assert!(sidecar.is_file());
    assert_eq!(
        source.smart_fade_analysis(0, None, &|| true).unwrap(),
        offline
    );
    lib.act(json!({"kind":"remove","key":key}));
    assert!(!sidecar.exists());
    assert!(source.smart_fade_analysis(0, None, &|| true).is_none());
}

#[test]
fn parent_follows_nested_files_and_refreshes_metadata_even_when_ids_overlap() {
    let mut lib = Library::new();
    let track = lib.scan("R&B + Rock/first.flac", 1);
    let id = track["id"].as_i64().unwrap();
    let key = "folder:1:R&B + Rock";
    let mut legacy = track.clone();
    legacy.as_object_mut().unwrap().remove("folder");
    lib.save(key, json!([legacy]));
    lib.save(&format!("track:{id}"), json!([legacy]));
    wait(|| lib.downloads().file(id).is_some());
    let child = lib.scan("R&B + Rock/Live/second.flac", 2);
    let new_id = child["id"].as_i64().unwrap();
    let _ = lib.scan("R&B + Rock extended/other.flac", 3);
    lib.downloads().sync(&lib.account, false).unwrap();
    wait(|| lib.downloads().file(new_id).is_some());
    assert_eq!(
        lib.downloads().metadata(id).unwrap().metadata["folder"]["path"],
        "R&B + Rock"
    );
    let before = lib.downloads().snapshot(&lib.account).unwrap();
    lib.downloads().sync(&lib.account, false).unwrap();
    assert_eq!(
        lib.downloads().snapshot(&lib.account).unwrap()["generation"],
        before["generation"]
    );
    lib.act(json!({"kind":"setOffline","value":true}));
    lib.reopen();
    assert!(lib.server.info().unwrap().offline_mode);
    assert!(
        lib.server
            .get("auth/me")
            .unwrap_err()
            .starts_with("Can't reach the server")
    );
    assert!(lib.server.client().unwrap().audio_version(id).is_err());
    let tracks = lib.downloads().tracks(&lib.account, key).unwrap();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[1].metadata["folder"]["path"], "R&B + Rock/Live");
    lib.server
        .track(new_id, "second.flac")
        .unwrap()
        .open()
        .unwrap();
    lib.act(json!({"kind":"setOffline","value":false}));
    lib.server.get("auth/me").unwrap();
    lib.act(json!({"kind":"remove","key":key}));
    assert!(lib.downloads().file(id).is_some());
    assert!(lib.downloads().file(new_id).is_none());
}

#[test]
fn hearts_and_smart_mixes_follow_changes_without_removing_a_separate_copy() {
    let lib = Library::new();
    let t = lib.scan("track.flac", 1);
    let id = t["id"].as_i64().unwrap();
    let body = json!({"name":"Hearts","rules":{"match":"all","rules":[{"field":"favourite","op":"is","value":true}],"sort":"title","limit":null}});
    let made = lib
        .server
        .send("POST", "smart-playlists", Some(&body))
        .unwrap();
    let key = format!("mix:smart-{}", made["id"].as_str().unwrap());
    lib.save("favourites", json!([]));
    lib.save(&key, json!([]));
    let fav = format!("favourites/track/{id}");
    let downloads = lib.downloads();
    downloads.sync(&lib.account, false).unwrap();
    lib.server.send("PUT", &fav, None).unwrap();
    downloads.sync(&lib.account, false).unwrap();
    wait(|| downloads.file(id).is_some());
    for name in [&key[..], "favourites"] {
        assert_eq!(downloads.tracks(&lib.account, name).unwrap()[0].id, id);
    }
    lib.save(&format!("track:{id}"), json!([t]));
    lib.server.send("DELETE", &fav, None).unwrap();
    downloads.sync(&lib.account, false).unwrap();
    for name in [&key[..], "favourites"] {
        assert!(downloads.tracks(&lib.account, name).unwrap().is_empty());
    }
    assert!(downloads.file(id).is_some());
}

fn converted(track: ServerTrack, id: i64, source: &str) {
    let (player, events) = Player::spawn(Box::new(MemoryOutput::new()));
    player.send(Command::Load {
        queue: vec![TrackSpec {
            id: id.to_string(),
            start_ms: 0,
            end_ms: None,
            album_id: None,
            loudness: tonearm_core::loudness::Loudness::default(),
            replay_gain: tonearm_core::loudness::ReplayGain::default(),
            source: TrackSource::Stream(Arc::new(track)),
        }],
        start: 0,
        play: true,
    });
    let mut verified = false;
    loop {
        match events.recv_timeout(Duration::from_secs(10)).unwrap() {
            Event::Error { message, .. } => panic!("{message}"),
            Event::SignalPath(path) => {
                use tonearm_core::signal_path::{StageKind, StageStatus};
                let stage = path
                    .stages
                    .iter()
                    .find(|s| s.kind == StageKind::Transport)
                    .unwrap();
                assert_eq!(stage.status, StageStatus::Modified);
                assert!(stage.summary.starts_with(source), "{}", stage.summary);
                assert!(stage.summary.contains("192 kbps"));
                verified = true;
            }
            Event::QueueEnded => break,
            _ => {}
        }
    }
    assert!(verified);
}

#[test]
fn mp3_stream_cache_and_download_have_separate_lifetimes_and_report_conversion() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        assert!(std::env::var_os("CI").is_none());
        return;
    }
    let mut lib = Library::new();
    let track = lib.scan("music.flac", 8);
    let id = track["id"].as_i64().unwrap();
    let size = track["fileSize"].as_u64().unwrap();
    lib.act(json!({"kind":"setQuality","target":"stream","quality":"192"}));
    converted(lib.server.track(id, "music.flac").unwrap(), id, "Streamed");
    assert!(lib.downloads().cache.used() > 0);
    converted(lib.server.track(id, "music.flac").unwrap(), id, "Cached");
    lib.act(json!({"kind":"setQuality","target":"download","quality":"192"}));
    lib.act(json!({"kind":"setLimit","bytes":100_000}));
    lib.save(&format!("track:{id}"), json!([track]));
    wait(|| lib.downloads().file(id).is_some());
    lib.act(json!({"kind":"clearCache"}));
    lib.act(json!({"kind":"setOffline","value":true}));
    lib.reopen();
    assert_eq!(lib.downloads().cache.used(), 0);
    let t = lib.downloads().metadata(id).unwrap();
    assert!(t.file_size < size && t.file_size < 100_000);
    assert_eq!(t.metadata["format"]["codec"], "MP3");
    converted(
        lib.server.track(id, "music.flac").unwrap(),
        id,
        "Downloaded",
    );
}

#[test]
fn device_music_retires_playing_and_paused_streams_immediately() {
    let lib = Library::new();
    let track = lib.scan("stream.flac", 87);
    let streams = || lib.server.get("streams").unwrap();
    let send = |id: i64, state: &str| {
        lib.server
            .report(Some(
                json!({"trackId": id, "positionMs": 120, "state": state}),
            ))
            .unwrap()
    };
    let mut previous = Value::Null;
    for state in ["playing", "paused"] {
        send(track["id"].as_i64().unwrap(), state);
        let live = streams();
        assert_eq!(live[0]["state"], state);
        assert_ne!(live[0]["id"], previous);
        previous = live[0]["id"].clone();
        let path = format!("streams/{}/command", previous.as_str().unwrap());
        lib.server
            .client()
            .unwrap()
            .post_json(&path, &json!({"command":"pause"}))
            .unwrap();
        assert_eq!(send(-34, "playing"), None);
        assert_eq!(streams(), json!([]));
        assert_eq!(send(-35, "paused"), None);
        assert_eq!(streams(), json!([]));
    }
    send(track["id"].as_i64().unwrap(), "playing");
    lib.server.report(None).unwrap();
    assert_eq!(streams(), json!([]));
}

#[test]
fn tv_downloads_survive_offline_restart_and_return_to_the_same_account() {
    let mut lib = Library::new();
    let track = lib.scan("TV/song.flac", 72);
    let id = track["id"].as_i64().unwrap();
    lib.save("folder:1:TV", json!([track]));
    wait(|| lib.downloads().file(id).is_some());
    lib.act(json!({"kind":"setOffline", "value":true}));
    lib.reopen();
    assert!(lib.server.info().unwrap().offline_mode);
    let store = lib.downloads();
    assert!(crate::tv::Rows::downloads(&store, "other-account").is_err());
    let saved = crate::tv::Rows::downloads(&store, &lib.account).unwrap();
    assert_eq!(saved.tracks.len(), 1);
    let (queue, _) = crate::connect::queue_rows(&saved.tracks).unwrap();
    assert_eq!(queue[0].id, id);
    lib.server.track(id, "song.flac").unwrap().open().unwrap();
    lib.act(json!({"kind":"setOffline", "value":false}));
    lib.server.get("auth/me").unwrap();
    assert!(!lib.server.info().unwrap().offline_mode);
    assert!(store.file(id).is_some());
}

#[test]
fn car_browses_the_server_and_only_finished_downloads_when_offline() {
    let lib = Library::new();
    let track = lib.scan("Pop & Rock/Live/song.flac", 72);
    let id = track["id"].as_i64().unwrap();
    let device = crate::device::Library::open(&lib.root.path().join("device"), || {}).unwrap();
    let car = || crate::car::Catalog::new(&lib.server, &device);
    let browse = |key: &str| serde_json::to_value(car().browse(key, None).unwrap()).unwrap();
    let find = |items: &Value, title: &str| {
        items
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["title"] == title)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let albums = browse(&find(&browse("library"), "Albums"));
    let songs = browse(albums[0]["id"].as_str().unwrap());
    let key = songs[0]["id"].as_str().unwrap();
    assert_eq!(car().select(key).unwrap().tracks[0]["id"], id);
    lib.save("folder:1:Pop", json!([track]));
    wait(|| lib.downloads().file(id).is_some());
    lib.act(json!({"kind":"setOffline", "value":true}));
    assert!(car().select(key).is_err());
    let downloaded = browse(&find(&browse("offline"), "Downloads"));
    let songs = browse(&find(&downloaded, "folder:1:Pop"));
    let saved = songs[0]["id"].as_str().unwrap();
    assert_eq!(car().select(saved).unwrap().tracks[0]["id"], id);
    lib.server.disconnect();
    assert!(car().select(saved).is_err());
    assert!(car().select(key).is_err());
}

#[test]
fn an_open_stream_switches_to_the_completed_download_at_the_same_sample() {
    let lib = Library::new();
    let track = lib.scan("switch.flac", 24);
    let id = track["id"].as_i64().unwrap();
    let source = Arc::new(lib.server.track(id, "switch.flac").unwrap());
    let out = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(out.clone()));
    let mut spec = TrackSpec::file(id.to_string(), std::path::Path::new("switch.flac"));
    spec.source = TrackSource::Stream(source.clone());
    player.send(Command::Load {
        queue: vec![spec],
        start: 0,
        play: false,
    });
    player.send(Command::Seek(500));
    player.send(Command::Fence(1));
    loop {
        match events.recv_timeout(Duration::from_secs(10)).unwrap() {
            Event::Fence(1) => break,
            Event::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
    assert!(!source.local_original());
    lib.save(&format!("track:{id}"), json!([track]));
    wait(|| lib.downloads().file(id).is_some());
    lib.act(json!({"kind":"setOffline","value":true}));
    player.send(Command::Play);
    loop {
        match events.recv_timeout(Duration::from_secs(10)).unwrap() {
            Event::QueueEnded => break,
            Event::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
    assert!(source.local_original());
    let expected = tonearm_engine::testing::signal(155_000, 2, 24, 24);
    assert!(
        out.log().int == expected[48_000 * 2..],
        "audio skipped or repeated at the download switch"
    );
}

#[test]
fn a_confirmed_external_rename_keeps_the_download_and_the_offline_folder() {
    let mut lib = Library::new();
    let track = lib.scan("Before/CD 1/first.flac", 4);
    let id = track["id"].as_i64().unwrap();
    lib.save("folder:1:Before", json!([track]));
    lib.save(&format!("track:{id}"), json!([track]));
    wait(|| lib.downloads().file(id).is_some());
    let saved = lib.downloads().file(id).unwrap();
    let modified = fs::metadata(&saved).unwrap().modified().unwrap();
    let music = lib.root.path().join("music");
    fs::rename(music.join("Before"), music.join("After")).unwrap();
    fs::rename(
        music.join("After/CD 1/first.flac"),
        music.join("After/CD 1/new name.flac"),
    )
    .unwrap();
    lib.rt
        .block_on(lib.state.scanner.start(false, None))
        .unwrap();
    wait(|| lib.server.get("library/changes").unwrap()["scanning"] == false);
    let pending = lib.server.get("library/moves").unwrap();
    lib.server
        .client()
        .unwrap()
        .send_json(
            "POST",
            "library/moves",
            Some(&json!({"action":"relink","ids":[pending["moves"][0]["id"]]})),
        )
        .unwrap();
    wait(|| lib.server.get("library/changes").unwrap()["scanning"] == false);
    lib.downloads().sync(&lib.account, false).unwrap();
    assert_eq!(lib.downloads().file(id), Some(saved.clone()));
    assert_eq!(fs::metadata(&saved).unwrap().modified().unwrap(), modified);
    lib.act(json!({"kind":"setOffline","value":true}));
    lib.reopen();
    for key in ["folder:1:After".to_owned(), format!("track:{id}")] {
        let tracks = lib.downloads().tracks(&lib.account, &key).unwrap();
        assert_eq!(tracks[0].id, id);
        assert_eq!(tracks[0].metadata["folder"]["path"], "After/CD 1");
        assert_eq!(tracks[0].file_name, "new name.flac");
    }
}

#[test]
fn dynamic_downloads_preview_rotate_and_keep_manual_pins_on_offline_restart() {
    let mut lib = Library::new();
    let first = lib.scan("first.flac", 23);
    let id = first["id"].as_i64().unwrap();
    let size = first["fileSize"].as_u64().unwrap();
    let policy = json!({"budgetBytes":size + size/2,"sources":{"recent":"original"},
        "network":"any","chargingOnly":false});
    let settings = serde_json::from_value(policy.clone()).unwrap();
    let preview = || {
        lib.downloads()
            .preview_dynamic(&lib.account, Some(&settings))
            .unwrap()
    };
    assert!(
        lib.downloads()
            .preview_dynamic("other", Some(&settings))
            .is_err()
    );
    let p = preview();
    assert_eq!(p["add"][0]["id"], id);
    assert_eq!(p["downloadBytes"], size);
    assert!(lib.downloads().library(&lib.account).unwrap().is_empty());
    lib.act(json!({"kind":"setDynamic","policy":policy}));
    wait(|| lib.downloads().file(id).is_some());
    let second = lib.scan("second.flac", 24);
    let id2 = second["id"].as_i64().unwrap();
    let p = preview();
    assert_eq!(p["add"][0]["id"], id2);
    assert_eq!(p["remove"][0]["id"], id);
    assert_eq!(p["reclaimBytes"], size);
    let prev = lib.downloads().file(id).unwrap();
    lib.downloads().sync(&lib.account, false).unwrap();
    wait(|| lib.downloads().file(id2).is_some());
    assert!(!prev.exists());
    let saved = lib.downloads().file(id2).unwrap();
    lib.act(json!({"kind":"pinDynamic","id":id2}));
    wait(|| lib.downloads().file(id).is_some());
    assert_eq!(lib.downloads().file(id2), Some(saved.clone()));
    let p = preview();
    assert_eq!(p["kept"], 1);
    assert_eq!(p["add"], json!([]));
    lib.act(json!({"kind":"setOffline","value":true}));
    lib.reopen();
    let d = lib.downloads();
    let s = d.snapshot(&lib.account).unwrap();
    assert_eq!(s["dynamic"]["blockedBy"], "offline");
    assert_eq!(s["dynamic"]["storedBytes"], size);
    assert_eq!(d.library(&lib.account).unwrap().len(), 2);
    assert_eq!(d.tracks(&lib.account, "dynamic:recent").unwrap()[0].id, id);
    let off = d.preview_dynamic(&lib.account, None).unwrap();
    assert_eq!(off["remove"].as_array().unwrap().len(), 1);
    assert_eq!(off["remove"][0]["id"], id);
    lib.act(json!({"kind":"clearDynamic"}));
    assert!(d.file(id).is_none());
    assert_eq!(d.file(id2), Some(saved.clone()));
    assert!(saved.exists());
    drop(d);
    lib.reopen();
    assert_eq!(lib.downloads().library(&lib.account).unwrap().len(), 1);
    assert!(lib.downloads().snapshot(&lib.account).unwrap()["dynamic"]["policy"].is_null());
}

#[test]
fn dynamic_downloads_follow_favourites_and_discovery_and_change_quality() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        assert!(std::env::var_os("CI").is_none());
        return;
    }
    let lib = Library::new();
    let file = lib.scan("one.flac", 12);
    let id = file["id"].as_i64().unwrap();
    let heart = format!("favourites/track/{id}");
    let d = lib.downloads();
    let settings = |source: &str, quality: &str| {
        json!({"budgetBytes":10_000_000,
        "sources":{source:quality},"network":"any","chargingOnly":false})
    };
    let preview = |policy: Value| {
        d.preview_dynamic(&lib.account, Some(&serde_json::from_value(policy).unwrap()))
            .unwrap()
    };
    assert_eq!(preview(settings("favourites", "192"))["add"], json!([]));
    let picks = preview(settings("discovery", "128"));
    assert_eq!(picks["add"][0]["id"], id);
    lib.server.send("PUT", &heart, None).unwrap();
    lib.act(json!({"kind":"setDynamic","policy":settings("favourites","192")}));
    wait(|| d.file(id).is_some());
    let mp3 = d.file(id).unwrap();
    assert_eq!(d.saved(id).unwrap().1, tonearm_client::Quality::Medium);
    let original = settings("favourites", "original");
    let changes = preview(original.clone());
    assert_eq!(changes["add"][0]["quality"], "original");
    assert_eq!(changes["remove"][0]["quality"], "192");
    lib.act(json!({"kind":"setDynamic","policy":original}));
    wait(|| {
        d.saved(id)
            .is_some_and(|(_, q)| q == tonearm_client::Quality::Original)
    });
    assert!(!mp3.exists());
    lib.server.send("DELETE", &heart, None).unwrap();
    d.sync(&lib.account, true).unwrap();
    assert!(d.file(id).is_none());
    // An empty selection stays subscribed.
    lib.server.send("PUT", &heart, None).unwrap();
    d.sync(&lib.account, false).unwrap();
    wait(|| d.file(id).is_some());
    lib.act(json!({"kind":"removeAll"}));
    assert!(d.snapshot(&lib.account).unwrap()["dynamic"]["policy"].is_null());
}

#[test]
fn dots_are_allowed_in_folder_and_search_queries_only() {
    let lib = Library::new();
    lib.scan("Wait.../one.flac", 4);
    let response = lib
        .server
        .get("library/folders?root=1&path=Wait...")
        .unwrap();
    assert_eq!(response["tracks"].as_array().unwrap().len(), 1);
    lib.server.get("search?q=Wait...").unwrap();
    for path in [
        "../healthz",
        "tracks/%2e%2E/foo?path=Wait...",
        "tracks/../albums",
    ] {
        assert_eq!(
            lib.server.get(path).unwrap_err(),
            "That path isn't allowed."
        );
    }
}

#[test]
fn sidecar_only_edits_and_deletions_follow_downloads_across_restarts() {
    let mut lib = Library::new();
    let dir = lib.root.path().join("music/Disc");
    fs::create_dir_all(&dir).unwrap();
    let lrc = dir.join("one.lrc");
    fs::write(&lrc, "[00:00.01]Original").unwrap();
    let track = lib.scan("Disc/one.flac", 4);
    let id = track["id"].as_i64().unwrap();
    let route = format!("tracks/{id}/lyrics");
    let key = "folder:1:Disc";
    lib.save(key, json!([track]));
    wait(|| lib.downloads().lyrics(id).is_some());
    let saved = lib
        .downloads()
        .file(id)
        .unwrap()
        .metadata()
        .unwrap()
        .modified()
        .unwrap();
    fs::write(&lrc, "[00:00.01]New lyrics online").unwrap();
    assert_eq!(
        lib.server.get(&route).unwrap()["lines"][0]["text"],
        "New lyrics online"
    );
    fs::write(&lrc, "[00:00.01]Revised").unwrap();
    lib.rescan(false);
    lib.downloads().sync(&lib.account, false).unwrap();
    assert_eq!(
        lib.downloads()
            .file(id)
            .unwrap()
            .metadata()
            .unwrap()
            .modified()
            .unwrap(),
        saved
    );
    lib.act(json!({"kind":"setOffline","value":true}));
    lib.reopen();
    assert_eq!(
        lib.server.get(&route).unwrap()["lines"][0]["text"],
        "Revised"
    );
    lib.act(json!({"kind":"setOffline","value":false}));
    fs::remove_file(&lrc).unwrap();
    lib.rescan(false);
    lib.downloads().sync(&lib.account, false).unwrap();
    assert!(lib.server.get(&route).is_err());
    lib.act(json!({"kind":"setOffline","value":true}));
    lib.reopen();
    assert!(lib.downloads().lyrics(id).is_none());
    assert!(lib.server.get(&route).is_err());
}
