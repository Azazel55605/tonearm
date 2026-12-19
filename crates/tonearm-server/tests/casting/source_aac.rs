//! Playback feasibility check for an externally supplied AAC-LC track. The
//! current casting API needs a scanned file, so use a disposable library.
use super::*;
use std::io::{self, Cursor, IsTerminal, Read, Write};
use std::time::Instant;
use symphonia::core::io::ReadOnlySource;
use tonearm_decode::{Block, Decoder};

const DEVICES: &str = "/api/v1/cast/devices";
const LIMIT: u64 = 8 * 1024 * 1024;

// The decoder only gets a sequential pipe with unknown length. Save the
// bytes as it reads them so the receiver tests can replay the same track.
struct Capture<R> {
    input: R,
    file: std::fs::File,
}

impl<R: Read> Read for Capture<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.input.read(buf)?;
        self.file.write_all(&buf[..n])?;
        Ok(n)
    }
}

fn decode(input: impl Read + Send + Sync + 'static, seconds: u64, capture: Option<&Path>) {
    let started = Instant::now();
    let ext = if capture.is_some() { "m4a" } else { "flac" };
    let mut decoder = Decoder::open(Box::new(ReadOnlySource::new(input)), Some(ext)).unwrap();
    let info = decoder.info();
    let rate = u64::from(info.format.sample_rate);
    let channels = u64::from(info.format.channels);
    assert_eq!(channels, 2);
    assert_eq!(rate, 44_100);
    let codec = info.codec.clone();
    if capture.is_some() {
        assert_eq!(info.codec, "aac");
        assert!(!info.lossless);
    } else {
        assert_eq!(info.codec, "flac");
    }
    let mut samples = 0;
    let mut audible = false;
    while let Some(block) = decoder.next_block().unwrap() {
        if samples == 0
            && let Some(path) = capture
        {
            let first = path.metadata().unwrap().len();
            eprintln!(
                "First AAC block after {first} bytes, {:?} from opening the pipe",
                started.elapsed()
            );
            assert!(first <= 64 * 1024, "Expected progressive playback");
        }
        samples += block.len() as u64;
        audible |= match block {
            Block::Float(data) => data.iter().any(|v| v.abs() > 0.001),
            Block::Int(data) => data.iter().any(|v| *v != 0),
        };
    }
    assert!(audible, "Decoded only silence");
    let frames = samples / channels;
    // Count decoded samples. A preview or interrupted file can still have
    // the complete track's duration in its MP4 header.
    assert!(
        frames.abs_diff(seconds * rate) <= rate / 4,
        "{frames} frames at {rate} Hz"
    );
    let ms = frames * 1000 / rate;
    eprintln!("{codec}: {frames} frames ({ms} ms), {rate} Hz stereo");
}

fn seek(bytes: Vec<u8>, ext: &str, seconds: u64) {
    let mut decoder = Decoder::open(Box::new(Cursor::new(bytes)), Some(ext)).unwrap();
    let rate = u64::from(decoder.info().format.sample_rate);
    assert!(decoder.next_block().unwrap().is_some());
    decoder.seek((seconds - 1) * rate).unwrap();
    assert!(decoder.next_block().unwrap().is_some());
    assert!(decoder.position() > (seconds - 1) * rate);
    eprintln!("{ext}: final second seekable");
}

async fn load(s: &Server, token: &str, id: i64, protocol: &str, address: &str) -> String {
    let saved = s
        .call(
            "POST",
            DEVICES,
            Some(token),
            Some(json!({"protocol":protocol, "address":address})),
            &[],
        )
        .await
        .json();
    let target = saved["id"].as_i64().unwrap();
    let path = format!("{DEVICES}/{target}/session");
    let result = s
        .call(
            "POST",
            &path,
            Some(token),
            Some(json!({"command":{"type":"load","ids":[id],"index":0}})),
            &[],
        )
        .await
        .json();
    assert_eq!(result["state"], "playing", "{result}");
    path
}

async fn fetch(s: &Server, token: &str, session: &str, url: &str, mime: &str) -> Vec<u8> {
    let url = url::Url::parse(url).unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    let path = &url[url::Position::BeforePath..];
    assert!(path.starts_with("/cast/media/"));
    let track = s.call("GET", path, None, None, &[]).await;
    assert_eq!(track.status, StatusCode::OK);
    assert_eq!(track.headers[header::CONTENT_TYPE], mime);
    let tail = s
        .call("GET", path, None, None, &[("range", "bytes=-512")])
        .await;
    assert_eq!(tail.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(tail.body, track.body[track.body.len() - 512..]);
    s.call(
        "POST",
        session,
        Some(token),
        Some(json!({"command":{"type":"stop"}})),
        &[],
    )
    .await;
    assert_eq!(
        s.call("GET", path, None, None, &[]).await.status,
        StatusCode::NOT_FOUND
    );
    track.body
}

fn inspect_aac(bytes: &[u8], expect_high: bool) {
    let streams = upnp::inspect(bytes);
    let audio = streams
        .as_array()
        .unwrap()
        .iter()
        .find(|stream| stream["codec_type"] == "audio")
        .unwrap();
    assert_eq!(audio["codec_name"], "aac");
    assert_eq!(audio["profile"], "LC");
    let rate = audio["bit_rate"].as_str().unwrap().parse::<u64>().unwrap();
    eprintln!("Source AAC-LC: {rate} bits/s, {} bytes in M4A", bytes.len());
    if expect_high {
        assert!(
            rate.abs_diff(256_000) <= 25_600,
            "Expected about 256 kbps, got {rate} bits/s"
        );
    }
}

async fn check(
    s: Server,
    input: impl Read + Send + Sync + 'static,
    seconds: u64,
    expect_high: bool,
) {
    let path = s.music.join("sample.m4a");
    let pipe = Capture {
        input: input.take(LIMIT + 1),
        file: std::fs::File::create(&path).unwrap(),
    };
    decode(pipe, seconds, Some(&path));
    assert!(
        path.metadata().unwrap().len() <= LIMIT,
        "Expected up to 8 MiB of AAC audio"
    );
    let token = s
        .call(
            "POST",
            "/api/v1/setup",
            None,
            Some(json!({"username":"admin","password":"correct horse"})),
            &[],
        )
        .await
        .json();
    let token = token["token"].as_str().unwrap();
    s.call(
        "POST",
        "/api/v1/library/roots",
        Some(token),
        Some(json!({"path":s.music})),
        &[],
    )
    .await;
    s.scan(token).await;
    let tracks = s.get("/api/v1/tracks/random?limit=2", token).await.json();
    assert_eq!(tracks.as_array().unwrap().len(), 1);
    let id = tracks[0]["id"].as_i64().unwrap();
    let original = s.get(&format!("/api/v1/tracks/{id}/stream"), token).await;
    assert_eq!(original.status, StatusCode::OK);
    inspect_aac(&original.body, expect_high);

    let (address, loads) = tonearm_cast::testing::television();
    let session = load(&s, token, id, "chromecast", &address.to_string()).await;
    let media = loads.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(media["contentType"], "audio/mp4");
    let cast = fetch(
        &s,
        token,
        &session,
        media["contentId"].as_str().unwrap(),
        "audio/mp4",
    )
    .await;
    assert!(
        cast == original.body,
        "Chromecast should receive the original AAC"
    );
    seek(cast, "m4a", seconds);

    // This SYMFONISK fixture only advertises FLAC. Exercise the conversion
    // path as well as native AAC playback on the Cast receiver.
    let speaker = Renderer::sonos(
        "RINCON_TEST",
        r#"<ZoneGroups><ZoneGroup Coordinator="RINCON_TEST">
            <ZoneGroupMember UUID="RINCON_TEST" ZoneName="Shelf"/>
        </ZoneGroup></ZoneGroups>"#,
    )
    .await;
    let session = load(&s, token, id, "upnp", &speaker.device.address).await;
    let flac = fetch(&s, token, &session, &speaker.url(), "audio/flac").await;
    decode(Cursor::new(flac.clone()), seconds, None);
    seek(flac, "flac", seconds);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn stereo_aac_plays_and_seeks_on_cast_and_sonos() {
    let s = Server::new().await;
    let path = s.dir.path().join("test.m4a");
    let Ok(result) = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            // Independent channels keep the stereo encoder near 256 kbps.
            // Duplicating mono can undershoot by 14% on FFmpeg 7 and 8.
            "anoisesrc=seed=17:sample_rate=44100:duration=6[l];\
             anoisesrc=seed=18:sample_rate=44100:duration=6[r];[l][r]amerge=inputs=2",
            "-c:a",
            "aac",
            "-b:a",
            "256k",
            "-movflags",
            "+faststart",
        ])
        .arg(&path)
        .status()
    else {
        return;
    };
    assert!(result.success());
    check(s, std::fs::File::open(path).unwrap(), 6, true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "requires the authorised 125-second YouTube Music sample on stdin, see docs/providers.md"]
async fn youtube_music_full_track() {
    let s = Server::new().await;
    let input = io::stdin();
    assert!(!input.is_terminal(), "Pipe the test track into this check");
    let high = std::env::var("TONEARM_EXPECT_256K").is_ok_and(|v| v == "1");
    check(s, input, 125, high).await;
}
