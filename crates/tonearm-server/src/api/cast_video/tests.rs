use super::super::dto::LyricLine;
use super::*;
use std::process::Command;

fn scene() -> scene::Scene {
    scene::Scene {
        title: "Across the Inlet".into(),
        artist: "North Channel".into(),
        album: "Night Ferry".into(),
        cover: None,
        waveform: (0..512)
            .map(|i| u8::try_from((i * 97) % 230).unwrap())
            .collect(),
        lines: [
            "Count the lights along the shoreline",
            "Watch the water catch the sky",
            "There’s a train across the inlet",
        ]
        .into_iter()
        .zip([0, 750, 2500])
        .map(|(text, ms)| LyricLine {
            time_ms: Some(ms),
            text: text.into(),
        })
        .collect(),
    }
}

fn probe(data: &[u8]) -> serde_json::Value {
    let file = NamedTempFile::new().unwrap();
    std::fs::write(file.path(), data).unwrap();
    let result = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_packets",
            "-show_streams",
            "-of",
            "json",
        ])
        .arg(file.path())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()["streams"].clone()
}

fn source(dir: &TempDir) -> cast_media::Prepared {
    let path = dir.path().join("music.wav");
    let status = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=color=pink:sample_rate=44100:duration=30",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    cast_media::Prepared {
        description: cast_media::Description {
            audio: tonearm_cast::upnp::AudioOutput {
                codec: "PCM".into(),
                sample_rate: Some(44100),
                channels: Some(1),
                bit_depth: Some(16),
                converted: false,
            },
            title: "Test".into(),
            mime: "audio/wav".into(),
            duration_ms: 30_000,
            metadata: tonearm_cast::CastMetadata::default(),
        },
        path,
        keep: None,
    }
}

#[tokio::test]
async fn real_hls_with_aligned_audio_seeks_and_both_scenes() {
    let dir = tempfile::tempdir().unwrap();
    let mut track = source(&dir);
    for (mode, quality) in [
        (VideoMode::ListeningRoom, Quality::Hd),
        (VideoMode::Visualizer, Quality::Hd),
        (VideoMode::ListeningRoom, Quality::FullHd),
        (VideoMode::Visualizer, Quality::FullHd60),
    ] {
        let settings = Display {
            mode,
            quality,
            upnp: None,
            encoder: Encoder::Software,
        };
        let mut scene = scene();
        if mode == VideoMode::Visualizer {
            scene.lines.clear();
        }
        let stream = Stream::start(settings, &track, scene).await.unwrap();
        assert_eq!(stream.segments(), 10);
        assert!(
            stream
                .playlist()
                .ends_with("#EXTINF:1.200,\n9.ts\n#EXT-X-ENDLIST\n")
        );
        assert!(stream.segment(10).await.is_err());
        let first = stream.segment(0).await.unwrap();
        let streams = probe(&first);
        assert_eq!(streams[0]["codec_name"], "h264");
        let (width, height, fps) = quality.dimensions();
        assert_eq!(streams[0]["width"], width);
        assert_eq!(streams[0]["height"], height);
        assert_eq!(streams[0]["r_frame_rate"], format!("{fps}/1"));
        assert_eq!(streams[0]["nb_read_packets"], (fps * 32 / 10).to_string());
        assert_eq!(streams[1]["codec_name"], "aac");
        assert_eq!(streams[1]["sample_rate"], "48000");
        assert_eq!(streams[1]["channels"], 2);
        assert_eq!(streams[1]["nb_read_packets"], "150");
        assert_eq!(streams[0]["start_pts"], streams[1]["start_pts"]);
        if mode == VideoMode::ListeningRoom && quality == Quality::Hd {
            let distant = probe(&stream.segment(8).await.unwrap());
            assert_eq!(
                distant[0]["start_pts"].as_i64().unwrap()
                    - streams[0]["start_pts"].as_i64().unwrap(),
                25_600 * 90
            );
            assert_eq!(distant[0]["start_pts"], distant[1]["start_pts"]);
            assert_eq!(distant[1]["nb_read_packets"], "150");
            let last = probe(&stream.segment(9).await.unwrap());
            assert_eq!(last[0]["nb_read_packets"], "36");
            let previous = probe(&stream.segment(1).await.unwrap());
            assert_eq!(
                previous[1]["start_pts"].as_i64().unwrap()
                    - streams[1]["start_pts"].as_i64().unwrap(),
                3200 * 90
            );
        }
        let path = stream.assets.path().to_owned();
        drop(stream);
        assert!(!path.exists());
    }

    // One millisecond after a boundary still needs a real final .ts file.
    track.description.duration_ms = SEGMENT_MS + 1;
    let stream = Stream::start(
        Display {
            mode: VideoMode::ListeningRoom,
            ..Display::default()
        },
        &track,
        scene(),
    )
    .await
    .unwrap();
    let tail = probe(&stream.segment(1).await.unwrap());
    assert_eq!(tail[0]["nb_read_packets"], "1");
    assert_eq!(tail[1]["nb_read_packets"], "1");
}

#[test]
fn subtitles_cannot_inject_commands_or_dialogue() {
    let mut scene = scene();
    scene.title = "Music\nDialogue: {\\p1}\\N".into();
    let assets = scene.render(Display::default(), 4500).unwrap();
    let text = std::fs::read_to_string(assets.path().join("room.ass")).unwrap();
    assert!(!text.contains("Music\n"));
    assert!(!text.contains(r"Dialogue: {\p1}"));
    assert!(text.contains("0:00:00.75,0:00:02.50"));
}

#[tokio::test]
async fn uhd_profile_and_hardware_fallback_match_the_reported_stream() {
    let dir = tempfile::tempdir().unwrap();
    let mut track = source(&dir);
    track.description.duration_ms = 400;
    let mut display: Display =
        serde_json::from_str(r#"{"mode":"visualizer","quality":"2160p60","encoder":"software"}"#)
            .unwrap();
    for (mode, delivery) in [
        (VideoMode::ListeningRoom, None),
        (VideoMode::Visualizer, None),
        (VideoMode::ListeningRoom, Some(Delivery::HevcTs)),
    ] {
        display.upnp = delivery.map(|d| Options {
            delivery: Some(d),
            ..Options::default()
        });
        display.mode = mode;
        let uhd = Stream::start(display, &track, scene()).await.unwrap();
        let actual = probe(&uhd.segment(0).await.unwrap());
        assert_eq!(actual[0]["width"], 3840);
        assert_eq!(actual[0]["height"], 2160);
        assert_eq!(actual[0]["r_frame_rate"], "60/1");
        if delivery.is_some() {
            assert_eq!(actual[0]["codec_name"], "hevc");
            assert_eq!(actual[0]["profile"], "Main");
        } else {
            assert_eq!(actual[0]["level"], 52);
            assert_eq!(actual[0]["profile"], "High");
        }
        assert_eq!(actual[0]["pix_fmt"], "yuv420p");
        assert_eq!(actual[0]["nb_read_packets"], "24");
        assert_eq!(actual[0]["start_pts"], actual[1]["start_pts"]);
        assert_eq!(uhd.output().encoder, VideoEncoder::Software);
    }

    // Simulate a visible but unusable render node. The already-rendered
    // background must also be reduced to the resolution reported to clients.
    display.encoder = Encoder::Auto;
    let hw = vec![encoder::Backend::Vaapi(
        dir.path().join("missing-render-node"),
    )];
    let fallback = Stream::start_with(display, &track, scene(), hw)
        .await
        .unwrap();
    let output = fallback.output();
    let actual = probe(&fallback.segment(0).await.unwrap());
    assert_eq!((output.width, output.height, output.fps), (1920, 1080, 60));
    assert_eq!(output.encoder, VideoEncoder::Software);
    assert_eq!(actual[0]["width"], output.width);
    assert_eq!(actual[0]["height"], output.height);
    assert_eq!(actual[0]["r_frame_rate"], "60/1");
    assert_eq!(display.quality, Quality::UltraHd60);
}

#[tokio::test]
#[ignore = "requires an NVENC-capable NVIDIA GPU, driver and FFmpeg build"]
async fn nvenc_encodes_4k60_on_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let track = source(&dir);
    for (mode, delivery) in [
        (VideoMode::ListeningRoom, None),
        (VideoMode::Visualizer, None),
        (VideoMode::ListeningRoom, Some(Delivery::HevcTs)),
    ] {
        let display = Display {
            mode,
            quality: Quality::UltraHd60,
            upnp: delivery.map(|d| Options {
                delivery: Some(d),
                ..Options::default()
            }),
            encoder: Encoder::Auto,
        };
        let stream = Stream::start(display, &track, scene()).await.unwrap();
        assert_eq!(stream.output().encoder, VideoEncoder::Nvenc);
        for index in [0, 1, 8] {
            let actual = probe(&stream.segment(index).await.unwrap());
            assert_eq!(actual[0]["width"], 3840);
            assert_eq!(actual[0]["height"], 2160);
            if delivery.is_some() {
                assert_eq!(actual[0]["codec_name"], "hevc");
            } else {
                assert_eq!(actual[0]["level"], 52);
            }
            assert_eq!(actual[0]["nb_read_packets"], "192");
            assert_eq!(actual[1]["nb_read_packets"], "150");
            assert_eq!(actual[0]["start_pts"], actual[1]["start_pts"]);
        }
    }
}

#[tokio::test]
async fn continuous_upnp_stream_crosses_encoder_batches() {
    use http_body_util::BodyExt;
    let dir = tempfile::tempdir().unwrap();
    let track = source(&dir);
    let settings = Display {
        mode: VideoMode::ListeningRoom,
        quality: Quality::Hd,
        upnp: Some(Options {
            delivery: Some(Delivery::Ts),
            ..Options::default()
        }),
        encoder: Encoder::Software,
    };
    let stream: Arc<dyn Video> = Arc::new(Stream::start(settings, &track, scene()).await.unwrap());
    let req = axum::extract::Request::new(axum::body::Body::empty());
    let body = dlna::response(&stream, Delivery::Ts, &req)
        .unwrap()
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes();
    let file = dir.path().join("stream.ts");
    std::fs::write(&file, &body).unwrap();
    let result = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(file)
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let streams = probe(&body);
    assert_eq!(streams[0]["nb_read_packets"], "900");
    assert_eq!(streams[1]["nb_read_packets"], "1407");
}
