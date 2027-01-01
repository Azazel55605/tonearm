use super::*;

pub(super) async fn enable(f: &Fixture, provider: &str) {
    f.admin("PUT", &format!("/{provider}"), json!({"enabled":true}), 204)
        .await;
}

#[tokio::test]
async fn stations_are_private_live_favourites_and_quality_is_stable() {
    let f = Fixture::new().await;
    f.admin("GET", "/sunshine/search?q=techno", Value::Null, 409)
        .await;
    for name in ["sunshine", "orf", "ard"] {
        enable(&f, name).await;
    }
    let providers = f.admin("GET", "", Value::Null, 200).await;
    assert_eq!(providers.as_array().unwrap().len(), 9);
    let list = f
        .admin(
            "GET",
            "/sunshine/browse?kind=quality&id=live",
            Value::Null,
            200,
        )
        .await;
    let aac = &list["items"][2];
    assert_eq!(aac["id"], "live--aac-64");
    assert_eq!(aac["track"]["format"]["bitrateKbps"], 64);
    assert_eq!(aac["track"]["provider"]["live"], true);
    let id = aac["track"]["id"].as_i64().unwrap();
    let favourite = format!("/api/v1/favourites/track/{id}");
    f.json(&f.other, "PUT", &favourite, Value::Null, 404).await;
    f.admin("PUT", &favourite, Value::Null, 204).await;
    let saved = f
        .admin("GET", "/api/v1/favourites?kind=track", Value::Null, 200)
        .await;
    assert_eq!(saved["items"][0]["item"], aac["track"]);
    let groups = f.admin("GET", "/search?q=oe3", Value::Null, 200).await;
    assert_eq!(groups[1]["items"][0]["id"], "oe3");
    let regions = f
        .admin("GET", "/orf/browse?kind=regions", Value::Null, 200)
        .await;
    assert_eq!(regions["items"].as_array().unwrap().len(), 9);
    let group = f
        .admin("GET", "/ard/browse?kind=category&id=wdr", Value::Null, 200)
        .await;
    assert!(group["items"].as_array().unwrap().len() >= 4);
    f.admin("GET", "/orf/stream/not-a-station", Value::Null, 400)
        .await;
    f.admin("GET", "/sunshine/stream/live--oops", Value::Null, 400)
        .await;
    f.admin(
        "GET",
        "/ard/browse?kind=category&id=unknown",
        Value::Null,
        400,
    )
    .await;
}

#[tokio::test]
async fn playlist_fallback_and_metadata_never_leak_into_audio() {
    let mut f = Fixture::new().await;
    let mut wire = b"abc\x02StreamTitle='One - Two';".to_vec();
    wire.resize(36, 0);
    wire.extend_from_slice(b"def");
    let media = cdn(
        &mut f,
        vec![
            (
                "/radio",
                "200 OK\r\nContent-Type: audio/x-mpegurl",
                b"#EXTM3U\n/radio\nhttp://127.0.0.1/forbidden\n/broken\n/next.pls\n".to_vec(),
            ),
            ("/broken", "503 Unavailable", vec![]),
            (
                "/next.pls",
                "200 OK\r\nContent-Type: audio/x-scpls",
                b"[playlist]\nFile1=music\n".to_vec(),
            ),
            (
                "/music",
                "200 OK\r\nContent-Type: audio/mpeg\r\nicy-metaint: 3\r\nicy-name: Test Station\r\nicy-br: 128",
                wire,
            ),
        ],
    );
    enable(&f, "tunein").await;
    let audio = f
        .call(&f.admin, "GET", "/tunein/stream/s42", Value::Null, None)
        .await;
    assert_eq!(audio.status(), 200);
    assert_eq!(to_bytes(audio.into_body(), 128).await.unwrap(), "abcdef");
    media.join().unwrap();
    let now = f
        .admin("GET", "/tunein/now-playing/s42", Value::Null, 200)
        .await;
    assert_eq!(now["station"], "Test Station");
    assert_eq!(now["artist"], "One");
    assert_eq!(now["title"], "Two");
    assert_eq!(now["bitrateKbps"], 128);
}

#[tokio::test]
async fn interrupted_radio_continues_on_a_matching_codec_and_refreshes_metadata() {
    let mut f = Fixture::new().await;
    let media = cdn(
        &mut f,
        vec![
            (
                "/radio",
                "200 OK\r\nContent-Type: audio/x-mpegurl",
                b"#EXTM3U\n/first\n/wrong\n/second\n".to_vec(),
            ),
            (
                "/first",
                "200 OK\r\nContent-Type: audio/mpeg\r\nicy-br: 192",
                b"123".to_vec(),
            ),
            (
                "/wrong",
                "200 OK\r\nContent-Type: audio/aac",
                b"skip".to_vec(),
            ),
            (
                "/second",
                "200 OK\r\nContent-Type: audio/mpeg\r\nicy-br: 128",
                b"456".to_vec(),
            ),
        ],
    );
    enable(&f, "tunein").await;
    let audio = f
        .call(&f.admin, "GET", "/tunein/stream/s42", Value::Null, None)
        .await;
    assert_eq!(audio.status(), 200);
    assert_eq!(to_bytes(audio.into_body(), 128).await.unwrap(), "123456");
    media.join().unwrap();
    let now = f
        .admin("GET", "/tunein/now-playing/s42", Value::Null, 200)
        .await;
    assert_eq!(now["codec"], "MP3");
    assert_eq!(now["bitrateKbps"], 128);
}

#[tokio::test]
async fn public_archive_grouping_rechecks_access_and_supports_ranges() {
    let mut f = Fixture::new().await;
    let mut doc = json!({"metadata":{"identifier":"live.band","mediatype":"etree","title":"Concert","creator":["Band"],"rights":"Personal use"},
        "files":[{"name":"01 song.flac","title":"Song","track":"01","length":"02:05.5"},
        {"name":"01 song.mp3","original":"01 song.flac","length":"125.5","bitrate":"192"},
        {"name":"02.flac","private":"true"},{"name":"02.mp3","original":"02.flac"},
        {"name":"../escape.mp3"},{"name":"sidecar.txt"}]});
    let meta = doc.to_string().into_bytes();
    doc["metadata"]["access-restricted-item"] = json!("true");
    let json_headers = "200 OK\r\nContent-Type: application/json";
    let media = cdn(
        &mut f,
        vec![
            ("/metadata/live.band", json_headers, meta.clone()),
            ("/metadata/live.band", json_headers, meta.clone()),
            ("/metadata/live.band", json_headers, meta.clone()),
            (
                "/download/live.band/01%20song.mp3",
                "206 Partial Content\r\nContent-Range: bytes 1-3/7\r\nContent-Type: audio/mpeg",
                b"123".to_vec(),
            ),
            ("/metadata/live.band", json_headers, meta),
            (
                "/download/live.band/01%20song.mp3",
                "200 OK\r\nContent-Type: audio/mpeg",
                b"0123456".to_vec(),
            ),
            (
                "/metadata/live.band",
                json_headers,
                doc.to_string().into_bytes(),
            ),
        ],
    );
    enable(&f, "archive").await;
    let album = "/archive/browse?kind=album&id=live.band";
    let lossless = f.admin("GET", album, Value::Null, 200).await;
    assert_eq!(lossless["items"].as_array().unwrap().len(), 1);
    let item = &lossless["items"][0];
    assert_eq!(item["track"]["format"]["codec"], "FLAC");
    assert_eq!(item["formats"], json!(["flac", "mp3"]));
    assert_eq!(item["source"]["rights"], "Personal use");
    let mp3 = f
        .admin("GET", &format!("{album}&format=mp3"), Value::Null, 200)
        .await;
    let track = &mp3["items"][0]["track"];
    assert_eq!(track["format"]["codec"], "MP3");
    assert_eq!(track["durationMs"], 125_500);
    assert_ne!(track["id"], item["track"]["id"]);
    let stream = track["streamUrl"].as_str().unwrap();
    let partial = f
        .call(&f.admin, "GET", stream, Value::Null, Some("bytes=1-3"))
        .await;
    assert_eq!(partial.status(), 206);
    assert_eq!(to_bytes(partial.into_body(), 10).await.unwrap(), "123");
    let desc = f
        .admin(
            "GET",
            &format!("/api/v1/cast/tracks/{}", track["id"]),
            Value::Null,
            200,
        )
        .await;
    assert_eq!(desc["mime"], "audio/mpeg");
    assert_eq!(desc["live"], false);
    f.admin("GET", stream, Value::Null, 404).await;
    media.join().unwrap();
}

#[tokio::test]
async fn ambient_works_without_an_encoder_and_ranges_match_direct_cast() {
    let f = Fixture::new().await;
    enable(&f, "ambient").await;
    let body = json!({"name":"Coast","mix":{"ocean":60,"brown":25,"minutes":90}});
    f.json(&f.reader, "POST", "/ambient/mix", body.clone(), 403)
        .await;
    f.admin(
        "POST",
        "/ambient/mix",
        json!({"name":"X","mix":{"white":105}}),
        422,
    )
    .await;
    let item = f.admin("POST", "/ambient/mix", body.clone(), 200).await;
    let mut renamed = body.clone();
    renamed["name"] = json!("Another coast");
    let other = f.admin("POST", "/ambient/mix", renamed, 200).await;
    assert_ne!(item["track"]["id"], other["track"]["id"]);
    assert_eq!(item, f.admin("POST", "/ambient/mix", body, 200).await);
    let track = &item["track"];
    assert_eq!(track["durationMs"], 5_400_000);
    let id = track["id"].as_i64().unwrap();
    let stream = track["streamUrl"].as_str().unwrap();
    f.json(&f.other, "GET", stream, Value::Null, 404).await;
    let desc = f
        .admin(
            "GET",
            &format!("/api/v1/cast/tracks/{id}"),
            Value::Null,
            200,
        )
        .await;
    assert_eq!(desc["mime"], "audio/wav");
    let direct = format!("/api/v1/cast/tracks/{id}/audio");
    let mut data = vec![];
    for path in [stream, &direct] {
        let res = f
            .call(
                &f.admin,
                "GET",
                path,
                Value::Null,
                Some("bytes=1000000000-1000008000"),
            )
            .await;
        assert_eq!(res.status(), 206);
        assert_eq!(res.headers()[header::CONTENT_LENGTH], "8001");
        data.push(to_bytes(res.into_body(), 8200).await.unwrap());
    }
    assert_eq!(data[0], data[1]);
    assert!(data[0].iter().any(|b| *b != 0));
    f.admin("PUT", "/ambient", json!({"enabled":false}), 204)
        .await;
    f.admin("GET", stream, Value::Null, 409).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn shared_ambient_grant_supports_ranges_and_expires_on_stop() {
    let f = Fixture::new().await;
    enable(&f, "ambient").await;
    let item = f
        .admin(
            "POST",
            "/ambient/mix",
            json!({
                "name":"Windy shore","mix":{"ocean":60,"wind":40,"minutes":360,"settings":{"quality":"ultra","wind":{"interval":34}}}
            }),
            200,
        )
        .await;
    let id = item["track"]["id"].as_i64().unwrap();
    let receiver = tonearm_cast::testing::Renderer::with_formats("http-get:*:audio/wav:*").await;
    let saved = f
        .admin(
            "POST",
            "/api/v1/cast/devices",
            json!({"name":"Kitchen","address":receiver.device.address,"protocol":"upnp"}),
            200,
        )
        .await;
    let session = format!("/api/v1/cast/devices/{}/session", saved["id"]);
    let load = json!({"command":{"type":"load","ids":[id],"index":0}});
    f.json(&f.other, "POST", &session, load.clone(), 404).await;
    let playing = f.admin("POST", &session, load, 200).await;
    assert_eq!(playing["state"], "playing");
    let url = url::Url::parse(&receiver.url()).unwrap();
    let fetch = || {
        f.app.clone().oneshot(
            Request::builder()
                .uri(url.path())
                .header(header::RANGE, "bytes=0-11")
                .body(Body::empty())
                .unwrap(),
        )
    };
    let part = fetch().await.unwrap();
    assert_eq!(part.status(), 206);
    assert_eq!(part.headers()[header::CONTENT_TYPE], "audio/wav");
    let audio = to_bytes(part.into_body(), 12).await.unwrap();
    assert_eq!(&audio[..4], b"RIFF");
    assert_eq!(&audio[8..], b"WAVE");
    f.json(
        &f.other,
        "POST",
        &session,
        json!({"command":{"type":"stop"}}),
        200,
    )
    .await;
    assert_eq!(fetch().await.unwrap().status(), 404);
}

#[tokio::test]
#[ignore = "reads the public radio and Internet Archive services from this server location"]
async fn public_sources() {
    use futures_util::StreamExt;
    let f = Fixture::new().await;
    for (name, key) in [
        ("sunshine", "live--mp3-192"),
        ("sunshine", "live--aac-64"),
        ("ard", "bayern3"),
        ("orf", "fm4"),
    ] {
        enable(&f, name).await;
        let res = f
            .call(
                &f.admin,
                "GET",
                &format!("/{name}/stream/{key}"),
                Value::Null,
                None,
            )
            .await;
        assert_eq!(res.status(), 200, "{name}/{key}");
        let mut audio = res.into_body().into_data_stream();
        let mut samples = Vec::new();
        while samples.len() < 70_000 {
            samples.extend_from_slice(&audio.next().await.unwrap().unwrap());
        }
        let count = samples.len();
        let data = symphonia::core::io::ReadOnlySource::new(std::io::Cursor::new(samples));
        let mut decoder = tonearm_decode::Decoder::open(Box::new(data), None).unwrap();
        assert!(decoder.next_block().unwrap().is_some(), "{name}/{key}");
        let info = f
            .admin(
                "GET",
                &format!("/{name}/now-playing/{key}"),
                Value::Null,
                200,
            )
            .await;
        eprintln!(
            "{name}/{key} {count} bytes, {} ({} kbps), decoded as {}, title present = {}",
            info["codec"],
            info["bitrateKbps"],
            decoder.info().codec,
            info["title"].is_string()
        );
    }
    enable(&f, "archive").await;
    for path in [
        "/archive/browse?kind=concerts",
        "/archive/search?q=FlowPoetry",
    ] {
        let page = f.call(&f.admin, "GET", path, Value::Null, None).await;
        assert_eq!(page.status(), 200, "{path}");
        let page: Value =
            serde_json::from_slice(&to_bytes(page.into_body(), 1024 * 1024).await.unwrap())
                .unwrap();
        assert!(page["items"][0]["title"].is_string(), "{page}");
    }
    let album = f
        .call(
            &f.admin,
            "GET",
            "/archive/browse?kind=album&id=flowpoetry2017-04-02.wav",
            Value::Null,
            None,
        )
        .await;
    let album: Value =
        serde_json::from_slice(&to_bytes(album.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    let path = album["items"][0]["track"]["streamUrl"].as_str().unwrap();
    let full = f.call(&f.admin, "GET", path, Value::Null, None).await;
    assert_eq!(full.status(), 200);
    assert!(full.headers().contains_key(header::CONTENT_LENGTH));
    drop(full);
    let part = f
        .call(&f.admin, "GET", path, Value::Null, Some("bytes=0-2047"))
        .await;
    assert_eq!(part.status(), 206);
    assert_eq!(to_bytes(part.into_body(), 2048).await.unwrap().len(), 2048);
}

#[tokio::test]
async fn advanced_ambient_snapshots_are_private_and_seekable_with_receiver_fallbacks() {
    use std::io::{Read, Seek, SeekFrom};
    use tonearm_core::ambient::{Format, Mix, Wave};
    let f = Fixture::new().await;
    enable(&f, "ambient").await;
    let mut body = json!({"name":"Awning","mix":{
        "rain":65, "minutes":360,
        "settings":{"quality":"custom","sampleRate":384_000,"bitDepth":32,"seed":44,
                    "rain":{"surface":"roof","drips":78,"dripInterval":6}}
    }});
    let item = f.admin("POST", "/ambient/mix", body.clone(), 200).await;
    let track = &item["track"];
    let key = item["id"].as_str().unwrap();
    assert!(key.starts_with("mix2-"));
    assert_eq!(track["format"]["sampleRate"], 384_000);
    assert_eq!(track["format"]["bitDepth"], 32);
    assert_eq!(track["format"]["bitrateKbps"], 24576);
    assert_eq!(track["fileSize"], 66_355_200_068u64);
    assert_eq!(track["fileName"], format!("{}.caf", track["id"]));
    let mix: Mix = serde_json::from_value(body["mix"].clone()).unwrap();
    assert_eq!(track["provider"]["ambient"], json!(mix));
    let stream = track["streamUrl"].as_str().unwrap();
    let raw = format!("/ambient/stream/{key}");
    assert_eq!(
        item,
        f.admin("POST", "/ambient/mix", body.clone(), 200).await
    );
    body["mix"]["settings"]["rain"]["drips"] = json!(12);
    let edit = f.admin("POST", "/ambient/mix", body.clone(), 200).await;
    assert_ne!(edit["track"]["id"], track["id"]);
    body["mix"]["settings"]["rain"]["dripInterval"] = json!(0);
    f.admin("POST", "/ambient/mix", body, 422).await;
    let mut wave = Wave::with_format(
        mix,
        Format {
            sample_rate: 384_000,
            bit_depth: 32,
        },
    )
    .unwrap();
    wave.seek(SeekFrom::Start(60_000_000_003)).unwrap();
    let mut expected = [0; 1024];
    wave.read_exact(&mut expected).unwrap();
    for path in [stream, &raw] {
        f.json(&f.other, "GET", path, Value::Null, 404).await;
        let res = f
            .call(
                &f.admin,
                "GET",
                path,
                Value::Null,
                Some("bytes=60000000003-60000001026"),
            )
            .await;
        assert_eq!(res.status(), 206);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "audio/x-caf");
        assert_eq!(
            res.headers()[header::CONTENT_RANGE],
            "bytes 60000000003-60000001026/66355200068"
        );
        assert_eq!(
            &to_bytes(res.into_body(), 1024).await.unwrap()[..],
            &expected
        );
    }
    let id = track["id"].as_i64().unwrap();
    for options in [
        "chromecast=true",
        "maxRate=192000&maxDepth=24",
        "sonos=true",
    ] {
        let path = format!("/api/v1/cast/tracks/{id}/audio?{options}");
        let res = f
            .call(&f.admin, "GET", &path, Value::Null, Some("bytes=0-43"))
            .await;
        assert_eq!(res.status(), 206);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "audio/wav");
        let bytes = to_bytes(res.into_body(), 44).await.unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[24..28], &48_000u32.to_le_bytes());
        assert_eq!(&bytes[34..36], &16u16.to_le_bytes());
    }
}

#[tokio::test]
async fn short_ambient_uses_24_bit_wav_for_capable_receivers() {
    let f = Fixture::new().await;
    enable(&f, "ambient").await;
    let body =
        json!({"name":"Valley","mix":{"wind":80,"minutes":10,"settings":{"quality":"ultra"}}});
    let item = f.admin("POST", "/ambient/mix", body, 200).await;
    let id = item["track"]["id"].as_i64().unwrap();
    let path = format!("/api/v1/cast/tracks/{id}/audio?maxRate=96000&maxDepth=24");
    let res = f
        .call(&f.admin, "GET", &path, Value::Null, Some("bytes=0-43"))
        .await;
    assert_eq!(res.status(), 206);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "audio/wav");
    let bytes = to_bytes(res.into_body(), 44).await.unwrap();
    assert_eq!(&bytes[24..28], &96_000u32.to_le_bytes());
    assert_eq!(&bytes[34..36], &24u16.to_le_bytes());
}

#[tokio::test]
async fn surround_ambient_matches_the_track_metadata_and_negotiated_relay() {
    use std::io::{Read, Seek, SeekFrom};
    use tonearm_core::ambient::{Format, Mix, Wave};
    let f = Fixture::new().await;
    enable(&f, "ambient").await;
    let body = json!({"name":"Rear rain","mix":{"rain":80,"minutes":1,
        "settings":{"scene":{"layout":"surround71","positions":{"rain":{"azimuth":120}}}}}});
    let mix: Mix = serde_json::from_value(body["mix"].clone()).unwrap();
    let item = f.admin("POST", "/ambient/mix", body, 200).await;
    let track = &item["track"];
    let id = track["id"].as_i64().unwrap();
    assert_eq!(track["format"]["channels"], 8);
    assert_eq!(track["format"]["bitrateKbps"], 6144);
    assert_eq!(track["fileSize"], 46_080_068);
    let shared = format!("/ambient/stream/{}", item["id"].as_str().unwrap());
    let mut wave = Wave::with_channels(mix.clone(), Format::STANDARD, 8).unwrap();
    let mut expected = [0; 1024];
    wave.seek(SeekFrom::Start(6003)).unwrap();
    wave.read_exact(&mut expected).unwrap();
    for path in [track["streamUrl"].as_str().unwrap(), &shared] {
        let res = f
            .call(&f.admin, "GET", path, Value::Null, Some("bytes=6003-7026"))
            .await;
        assert_eq!(res.status(), 206);
        assert_eq!(
            res.headers()[header::CONTENT_RANGE],
            "bytes 6003-7026/46080068"
        );
        assert_eq!(res.headers()["x-tonearm-bitrate"], "6144");
        assert_eq!(to_bytes(res.into_body(), 1024).await.unwrap()[..], expected);
    }

    for (profile, channels) in [
        ("wavChannels=8&accepts=audio%2Fwav", 8u8),
        ("wavChannels=8&maxChannels=6", 6),
        ("wavChannels=8&maxChannels=2", 2),
        ("wavChannels=6&accepts=audio%2Fwav", 6),
        ("accepts=audio%2Fwav", 2),
        ("wavChannels=6&sonos=true", 2),
        ("wavChannels=6&stereo=true", 2),
        ("wavChannels=6&chromecast=true", 2),
    ] {
        let path = format!("/api/v1/cast/tracks/{id}");
        let desc = f
            .admin("GET", &format!("{path}?{profile}"), Value::Null, 200)
            .await;
        assert_eq!(desc["audio"]["channels"], channels);
        let res = f
            .call(
                &f.admin,
                "GET",
                &format!("{path}/audio?{profile}"),
                Value::Null,
                Some("bytes=0-1023"),
            )
            .await;
        assert_eq!(res.status(), 206);
        let mut wave = Wave::with_channels(mix.clone(), Format::STANDARD, channels).unwrap();
        wave.read_exact(&mut expected).unwrap();
        assert_eq!(to_bytes(res.into_body(), 1024).await.unwrap()[..], expected);
    }
    let path = format!("/api/v1/cast/tracks/{id}/audio?wavChannels=6");
    f.json(&f.other, "GET", &path, Value::Null, 404).await;
    f.admin("PUT", "/ambient", json!({"enabled":false}), 204)
        .await;
    f.admin("GET", &path, Value::Null, 404).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn shared_surround_grant_uses_the_advertised_wav_layout_for_every_range() {
    let f = Fixture::new().await;
    enable(&f, "ambient").await;
    let item = f
        .admin(
            "POST",
            "/ambient/mix",
            json!({
                "name":"Chamber","mix":{"ocean":60,"minutes":1,
                "settings":{"scene":{"layout":"surround51","room":"hall","reverb":70}}}
            }),
            200,
        )
        .await;
    let receiver = tonearm_cast::testing::Renderer::with_formats(
        "http-get:*:audio/wav;channels=2:*,http-get:*:audio/wav;channels=6:*",
    )
    .await;
    let saved = f
        .admin(
            "POST",
            "/api/v1/cast/devices",
            json!({"name":"Room","address":receiver.device.address,"protocol":"upnp"}),
            200,
        )
        .await;
    let session = format!("/api/v1/cast/devices/{}/session", saved["id"]);
    let load = json!({"command":{"type":"load","ids":[item["track"]["id"]],"index":0}});
    f.admin("POST", &session, load, 200).await;
    assert!(receiver.metadata().contains(r#"nrAudioChannels="6""#));
    let url = url::Url::parse(&receiver.url()).unwrap();
    let fetch = |method: &str, range: &str| {
        f.app.clone().oneshot(
            Request::builder()
                .method(method)
                .uri(url.path())
                .header(header::RANGE, range)
                .body(Body::empty())
                .unwrap(),
        )
    };
    let head = fetch("HEAD", "bytes=0-67").await.unwrap();
    assert_eq!(head.status(), 206);
    assert_eq!(head.headers()[header::CONTENT_RANGE], "bytes 0-67/34560068");
    assert_eq!(head.headers()[header::CONTENT_LENGTH], "68");
    assert!(to_bytes(head.into_body(), 0).await.unwrap().is_empty());
    let whole = fetch("GET", "bytes=0-1048700").await.unwrap();
    assert_eq!(whole.headers()["x-tonearm-bitrate"], "4608");
    let bytes = to_bytes(whole.into_body(), 1_048_701).await.unwrap();
    assert_eq!(&bytes[22..24], &6u16.to_le_bytes());
    let next = fetch("GET", "bytes=1048701-1049400").await.unwrap();
    let adjacent = to_bytes(next.into_body(), 700).await.unwrap();
    let fresh = fetch("GET", "bytes=1048501-1049400").await.unwrap();
    let tail = to_bytes(fresh.into_body(), 900).await.unwrap();
    assert_eq!(tail[..200], bytes[1_048_501..]);
    assert_eq!(tail[200..], adjacent[..]);
}

#[tokio::test]
async fn ambient_catalogue_browse_search_and_stream_agree_on_new_sounds() {
    use std::io::{Read, Seek, SeekFrom};
    use tonearm_core::ambient::{Mix, Wave};
    let f = Fixture::new().await;
    f.admin("GET", "/ambient/catalogue", Value::Null, 409).await;
    enable(&f, "ambient").await;
    let catalogue = f
        .json(&f.reader, "GET", "/ambient/catalogue", Value::Null, 200)
        .await;
    assert_eq!(catalogue["sounds"], json!(tonearm_core::ambient::sounds()));
    assert_eq!(
        catalogue["soundscapes"],
        json!(tonearm_core::ambient::soundscapes())
    );
    let response = f
        .call(
            &f.admin,
            "GET",
            "/ambient/browse?kind=sounds",
            Value::Null,
            None,
        )
        .await;
    assert_eq!(response.status(), 200);
    let bytes = to_bytes(response.into_body(), 128 * 1024).await.unwrap();
    let page: Value = serde_json::from_slice(&bytes).unwrap();
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 50);
    let mut ids = std::collections::BTreeSet::new();
    for item in items {
        assert!(ids.insert(item["track"]["id"].as_i64().unwrap()));
        assert!(item["track"]["provider"]["ambient"].is_object());
    }
    let forest = items.iter().find(|i| i["title"] == "Forest").unwrap();
    let search = f
        .admin("GET", "/ambient/search?q=forest", Value::Null, 200)
        .await;
    assert_eq!(&search["items"][0], forest);
    let mix: Mix = serde_json::from_value(forest["track"]["provider"]["ambient"].clone()).unwrap();
    assert!(mix.settings.layers.forest.is_some());
    assert_eq!(mix.channels(), 8);
    assert!(items.iter().any(|i| i["title"] == "Forest at daybreak"));
    let path = forest["track"]["streamUrl"].as_str().unwrap();
    f.json(&f.other, "GET", path, Value::Null, 404).await;
    let response = f
        .call(
            &f.admin,
            "GET",
            path,
            Value::Null,
            Some("bytes=8444001-8448096"),
        )
        .await;
    assert_eq!(response.status(), 206);
    let mut wave = Wave::with_channels(
        mix.clone(),
        tonearm_core::ambient::Format::STANDARD,
        mix.channels(),
    )
    .unwrap();
    let mut expected = [0; 4096];
    wave.seek(SeekFrom::Start(8_444_001)).unwrap();
    wave.read_exact(&mut expected).unwrap();
    assert_eq!(
        &to_bytes(response.into_body(), 4096).await.unwrap()[..],
        &expected
    );
    let mut body = json!({"name":"Fireside","mix":{"settings":{"layers":{
        "fireplace":{"wood":"pine","crackle":85},"vinyl":{"level":12}}}}});
    let first = f.admin("POST", "/ambient/mix", body.clone(), 200).await;
    assert_eq!(
        first["track"]["provider"]["ambient"]["settings"]["layers"]["fireplace"]["wood"],
        "pine"
    );
    body["mix"]["settings"]["layers"]["fireplace"]["wood"] = json!("oak");
    let other = f.admin("POST", "/ambient/mix", body.clone(), 200).await;
    assert_ne!(other["id"], first["id"]);
    body["mix"]["settings"]["layers"]["vinyl"]["dust"] = json!(101);
    f.admin("POST", "/ambient/mix", body, 422).await;
}
#[tokio::test]
async fn ambient_timeline_is_part_of_the_snapshot_and_the_cast_range() {
    let f = Fixture::new().await;
    enable(&f, "ambient").await;
    let flat = json!({"name":"Shift","mix":{"white":60,"minutes":1}});
    let mut recipe = flat.clone();
    recipe["mix"]["timeline"] = json!([{"atSec":4,"mix":{"pink":60}}]);
    let original = f.admin("POST", "/ambient/mix", flat, 200).await;
    let moving = f.admin("POST", "/ambient/mix", recipe.clone(), 200).await;
    assert_ne!(moving["track"]["id"], original["track"]["id"]);
    assert_eq!(moving, f.admin("POST", "/ambient/mix", recipe, 200).await);
    let id = moving["track"]["id"].as_i64().unwrap();
    let direct = format!("/api/v1/cast/tracks/{id}/audio");
    let mut buffers = vec![];
    for path in [
        moving["track"]["streamUrl"].as_str().unwrap(),
        &direct,
        original["track"]["streamUrl"].as_str().unwrap(),
    ] {
        let response = f
            .call(
                &f.admin,
                "GET",
                path,
                Value::Null,
                Some("bytes=480044-488044"),
            )
            .await;
        assert_eq!(response.status(), 206);
        buffers.push(to_bytes(response.into_body(), 8200).await.unwrap());
    }
    assert_eq!(buffers[0], buffers[1]);
    assert_ne!(buffers[0], buffers[2]);
}
