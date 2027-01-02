use super::super::dto::LyricLine;
use super::*;
use std::process::Command;
use tempfile::TempDir;

// Shared runners encode real HEVC on the CPU, often with several tests in parallel.
const SEGMENT_TIMEOUT: Duration = Duration::from_secs(90);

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
    generated_source(dir, "anoisesrc=color=pink:sample_rate=44100:duration=30")
}

fn generated_source(dir: &TempDir, audio: &str) -> cast_media::Prepared {
    let path = dir.path().join("music.wav");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", audio])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    cast_media::Prepared {
        ambient: None,
        description: cast_media::Description {
            live: false,
            audio: tonearm_cast::upnp::AudioOutput {
                normalization: None,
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
            bitrate: if quality == Quality::Hd {
                Bitrate::High
            } else {
                Bitrate::Maximum
            },
            upnp: None,
            encoder: Encoder::Software,
            ..Display::default()
        };
        let mut scene = scene();
        if mode == VideoMode::Visualizer {
            scene.lines.clear();
        }
        let journal = tonearm_core::diagnostics::Journal::default();
        let recorder = journal.trace("rx-1".into());
        let stream = Stream::start(settings, &track, scene, SEGMENT_TIMEOUT, Some(recorder))
            .await
            .unwrap();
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
        assert_eq!(streams[0]["color_space"], "bt709");
        assert_eq!(streams[0]["color_range"], "tv");
        assert_eq!(streams[0]["color_primaries"], "bt709");
        assert_eq!(streams[0]["color_transfer"], "bt709");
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
            assert!(journal.snapshot(0).iter().any(|e| e.metric
                == tonearm_core::diagnostics::Metric::EncoderPermille
                && e.value > 0));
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
        SEGMENT_TIMEOUT,
        None,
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
    let assets = scene.render(Display::default(), 4500, None).unwrap();
    let text = std::fs::read_to_string(assets.path().join("room.ass")).unwrap();
    assert!(!text.contains("Music\n"));
    assert!(!text.contains(r"Dialogue: {\p1}"));
    assert!(text.contains("0:00:00.75,0:00:02.50"));
}

async fn probe_dash(stream: &dyn Video, index: u64) -> serde_json::Value {
    let mut tracks = Vec::new();
    for kind in [SegmentKind::Video, SegmentKind::Audio] {
        let mut bytes = stream.initialization(kind).unwrap().to_vec();
        bytes.extend(stream.fragment(index, kind).await.unwrap());
        let track = probe(&bytes)[0].clone();
        assert_eq!(track["time_base"], "1/48000");
        assert_eq!(track["start_pts"], index * 1600 * 48);
        if kind == SegmentKind::Audio {
            let file = NamedTempFile::new().unwrap();
            std::fs::write(file.path(), bytes).unwrap();
            let pcm = extract(file.path(), &["-map", "0:a", "-f", "s16le"]);
            assert!(pcm.iter().any(|&b| b != 0), "silent DASH audio at {index}");
        }
        tracks.push(track);
    }
    assert_eq!(tracks[0]["codec_tag_string"], "hev1");
    assert_eq!(tracks[0]["level"], 153);
    assert_eq!(tracks[1]["codec_name"], "aac");
    assert_eq!(tracks[1]["channels"], 2);
    serde_json::Value::Array(tracks)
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
        (VideoMode::ListeningRoom, Some(Delivery::Ts)),
        (VideoMode::ListeningRoom, Some(Delivery::HevcTs)),
    ] {
        display.upnp = delivery.map(|d| Options {
            delivery: Some(d),
            ..Options::default()
        });
        display.mode = mode;
        let uhd = Stream::start(display, &track, scene(), SEGMENT_TIMEOUT, None)
            .await
            .unwrap();
        assert_eq!(uhd.output().hls_fmp4, delivery.is_none());
        let actual = if delivery.is_none() {
            let manifest = uhd.playlist();
            assert!(manifest.contains("hev1.1."));
            assert!(manifest.contains("mp4a.40.2"));
            assert!(
                uhd.rendition(SegmentKind::Audio)
                    .unwrap()
                    .contains("#EXTINF:0.400,")
            );
            probe_dash(&uhd, 0).await
        } else {
            assert!(uhd.initialization(SegmentKind::Video).is_none());
            assert!(uhd.fallback().is_none());
            probe(&uhd.segment(0).await.unwrap())
        };
        assert_eq!(actual[0]["width"], 3840);
        assert_eq!(actual[0]["height"], 2160);
        assert_eq!(actual[0]["r_frame_rate"], "60/1");
        if delivery == Some(Delivery::Ts) {
            assert_eq!(actual[0]["level"], 52);
            assert_eq!(actual[0]["profile"], "High");
        } else {
            assert_eq!(actual[0]["codec_name"], "hevc");
            assert_eq!(actual[0]["profile"], "Main");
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
    let fallback = Stream::start_with(display, &track, scene(), hw, SEGMENT_TIMEOUT, None)
        .await
        .unwrap();
    let output = fallback.output();
    let actual = probe(&fallback.segment(0).await.unwrap());
    assert_eq!((output.width, output.height, output.fps), (1920, 1080, 60));
    assert_eq!(output.encoder, VideoEncoder::Software);
    assert!(!output.dash);
    assert!(!output.hls_fmp4);
    assert_eq!(actual[0]["width"], output.width);
    assert_eq!(actual[0]["height"], output.height);
    assert_eq!(actual[0]["r_frame_rate"], "60/1");
    assert_eq!(display.quality, Quality::UltraHd60);
}

#[tokio::test]
async fn dash_seeks_keep_one_timeline_and_can_step_down_without_losing_the_scene() {
    let dir = tempfile::tempdir().unwrap();
    let mut track = source(&dir);
    track.description.duration_ms = 27_200;
    let settings = Display {
        mode: VideoMode::ListeningRoom,
        quality: Quality::UltraHd60,
        encoder: Encoder::Software,
        bitrate: Bitrate::Standard,
        chromecast_4k: Some(Cast4k::Dash),
        ..Display::default()
    };
    let stream = Stream::start(settings, &track, scene(), SEGMENT_TIMEOUT, None)
        .await
        .unwrap();
    assert!(stream.output().dash);
    assert_eq!(stream.segments(), 17);
    for index in [0, 16, 0] {
        let tracks = probe_dash(&stream, index).await;
        assert_eq!(tracks[0]["nb_read_packets"], "96");
        assert_eq!(tracks[1]["nb_read_packets"], "75");
    }
    let fallback = stream.fallback().unwrap();
    drop(stream);
    assert_eq!(fallback.mode(), VideoMode::ListeningRoom);
    assert_eq!(fallback.output().width, 1920);
    assert_eq!(fallback.output().fps, 60);
    assert!(fallback.fallback().is_none());
    assert!(fallback.playlist().starts_with("#EXTM3U"));
    let actual = probe(&fallback.segment(0).await.unwrap());
    assert_eq!(actual[0]["codec_name"], "h264");
    assert_eq!(actual[1]["codec_name"], "aac");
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
            ..Display::default()
        };
        let stream = Stream::start(display, &track, scene(), SEGMENT_TIMEOUT, None)
            .await
            .unwrap();
        assert_eq!(stream.output().encoder, VideoEncoder::Nvenc);
        let dash = delivery.is_none();
        for index in [0, 1, if dash { 16 } else { 8 }] {
            let actual = if dash {
                probe_dash(&stream, index).await
            } else {
                probe(&stream.segment(index).await.unwrap())
            };
            assert_eq!(actual[0]["width"], 3840);
            assert_eq!(actual[0]["height"], 2160);
            assert_eq!(actual[0]["codec_name"], "hevc");
            assert_eq!(
                actual[0]["nb_read_packets"],
                if dash { "96" } else { "192" }
            );
            assert_eq!(
                actual[1]["nb_read_packets"],
                if dash { "75" } else { "150" }
            );
            assert_eq!(actual[0]["start_pts"], actual[1]["start_pts"]);
        }
    }
}

#[tokio::test]
async fn hls_handles_parallel_requests_and_primes_the_next_batch_before_rollover() {
    let dir = tempfile::tempdir().unwrap();
    let settings = Display {
        mode: VideoMode::ListeningRoom,
        quality: Quality::Hd,
        encoder: Encoder::Software,
        ..Display::default()
    };
    let stream = Stream::start(settings, &source(&dir), scene(), SEGMENT_TIMEOUT, None)
        .await
        .unwrap();
    // The second request overtakes the first while the worker is encoding.
    stream.segment(2).await.unwrap();
    let earlier = stream.segment(1).await.unwrap();
    {
        let batches = stream.batches.lock().await;
        let batch = batches.current.as_ref().unwrap();
        assert_eq!(batch.end(), BATCH_SIZE);
        // Simulate a receiver that consumes more slowly than the encoder.
        tokio::time::timeout(SEGMENT_TIMEOUT, async {
            while !batch.can_prefetch(BATCH_SIZE - 2, stream.segments()) {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
        assert!(!batch.can_prefetch(1, stream.segments()));
        assert!(!batch.can_prefetch(BATCH_SIZE - 1, BATCH_SIZE));
    }

    stream.segment(BATCH_SIZE - 2).await.unwrap();
    {
        let batches = stream.batches.lock().await;
        assert_eq!(batches.previous.as_ref().unwrap().end(), BATCH_SIZE);
        assert_eq!(batches.current.as_ref().unwrap().end(), 2 * BATCH_SIZE);
    }
    // The remaining segment and retries must leave that next worker alone.
    let tail = stream.segment(BATCH_SIZE - 1).await.unwrap();
    assert_eq!(stream.segment(1).await.unwrap(), earlier);
    let next = stream.segment(BATCH_SIZE).await.unwrap();
    let (a, b) = (probe(&tail), probe(&next));
    for track in [0, 1] {
        assert_eq!(
            b[track]["start_pts"].as_i64().unwrap() - a[track]["start_pts"].as_i64().unwrap(),
            3_200 * 90
        );
    }
}

#[tokio::test]
async fn continuous_upnp_stream_crosses_encoder_batches() {
    continuous_upnp_stream(Delivery::Ts).await;
}

#[tokio::test]
async fn continuous_upnp_mp4_crosses_encoder_batches() {
    continuous_upnp_stream(Delivery::Mp4).await;
}

async fn continuous_upnp_stream(delivery: Delivery) {
    use http_body_util::BodyExt;
    let dir = tempfile::tempdir().unwrap();
    let track = source(&dir);
    let settings = Display {
        mode: VideoMode::ListeningRoom,
        quality: Quality::Hd,
        upnp: Some(Options {
            delivery: Some(delivery),
            ..Options::default()
        }),
        encoder: Encoder::Software,
        ..Display::default()
    };
    let stream: Arc<dyn Video> = Arc::new(
        Stream::start(settings, &track, scene(), SEGMENT_TIMEOUT, None)
            .await
            .unwrap(),
    );
    let req = axum::extract::Request::new(axum::body::Body::empty());
    let response = dlna::response(&stream, delivery, &req).unwrap();
    assert_eq!(response.status(), 200);
    let length = response.headers()["content-length"].to_str().unwrap();
    let length = length.parse::<usize>().unwrap();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    // Like a file: the promised length, and any part of it on request.
    assert_eq!(body.len(), length);
    let middle = format!("bytes={}-{}", length / 2, length / 2 + 99_999);
    for (range, first, last) in [
        ("bytes=0-", 0, length - 1),
        ("bytes=1000-2999", 1000, 2999),
        ("bytes=-500", length - 500, length - 1),
        (&middle, length / 2, length / 2 + 99_999),
    ] {
        let req = axum::extract::Request::builder()
            .header("range", range)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = dlna::response(&stream, delivery, &req).unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(
            response.headers()["content-range"],
            format!("bytes {first}-{last}/{length}")
        );
        let part = response.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(part.len(), last - first + 1, "{range}");
        // A transport stream restarts its packet counters, an MP4 is exact.
        if delivery.mp4() {
            assert!(part == body[first..=last], "{range}");
        }
    }
    let req = axum::extract::Request::builder()
        .header("range", format!("bytes={length}-"))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = dlna::response(&stream, delivery, &req).unwrap();
    assert_eq!(response.status(), 416);
    if delivery.mp4() {
        // Some players need the header to describe the audio: AAC-LC, 48 kHz,
        // stereo. FFmpeg would also read it from the packets.
        let config = [0x05, 0x80, 0x80, 0x80, 0x02, 0x11, 0x90];
        assert!(body[..4096].windows(7).any(|w| w == config));
    }
    let file = dir.path().join(delivery.file());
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

#[test]
fn older_tv_preferences_use_high_bitrate_and_subtle_glow() {
    let display: Display =
        serde_json::from_str(r#"{"mode":"listeningRoom","quality":"1080p30","encoder":"auto"}"#)
            .unwrap();
    assert_eq!(display.glow, Glow::Subtle);
    assert_eq!(display.bitrate, Bitrate::High);
    let steps = ["low", "standard", "high", "ultra", "maximum"]
        .map(|s| serde_json::from_value::<Bitrate>(serde_json::json!(s)).unwrap());
    for (quality, targets) in [
        (Quality::Hd, [1500, 2500, 4000, 6000, 8000]),
        (Quality::FullHd, [3000, 4200, 8000, 12000, 20000]),
        (Quality::FullHd60, [4500, 6500, 12000, 18000, 30000]),
        (Quality::UltraHd60, [12000, 16000, 24000, 32000, 40000]),
    ] {
        assert_eq!(steps.map(|step| quality.bitrate_kbps(step)), targets);
    }
}

fn extract(path: &std::path::Path, args: &[&str]) -> Vec<u8> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(args)
        .arg("-")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[tokio::test]
async fn glow_follows_bass_without_changing_the_cover_or_aac() {
    let dir = tempfile::tempdir().unwrap();
    let mut track = generated_source(
        &dir,
        r"aevalsrc=0.46*sin(2*PI*70*t)*between(t\,0.8\,1.35):s=44100:d=3.2",
    );
    track.description.duration_ms = SEGMENT_MS;
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(120, 120, image::Rgb([182, 72, 48]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut reference = Vec::new();
    let mut last_rise = 0;
    for glow in [Glow::Off, Glow::Subtle, Glow::Lively] {
        let mut scene = scene();
        scene.cover = Some(png.get_ref().clone());
        scene.lines.clear();
        let display = Display {
            quality: Quality::FullHd,
            mode: VideoMode::ListeningRoom,
            glow,
            encoder: Encoder::Software,
            ..Display::default()
        };
        let stream = Stream::start(display, &track, scene, SEGMENT_TIMEOUT, None)
            .await
            .unwrap();
        assert_eq!(
            stream.assets.path().join("glow.ppm").exists(),
            glow != Glow::Off
        );
        let file = dir.path().join("segment.ts");
        std::fs::write(&file, stream.segment(0).await.unwrap()).unwrap();
        let audio = extract(&file, &["-map", "0:a", "-c", "copy", "-f", "adts"]);
        if glow == Glow::Off {
            assert_ne!(audio.len(), 0);
            reference = audio;
        } else {
            assert!(reference == audio, "the envelope changed the audio stream");
        }

        // Take a strip through the background, halo and sleeve before,
        // during and after the pulse, from the actual decoded H.264 frames.
        let pixels = extract(
            &file,
            &[
                "-vf",
                r"select='eq(n,10)+eq(n,33)+eq(n,63)',crop=iw:16:0:400,extractplanes=y",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
            ],
        );
        assert_eq!(pixels.len(), 3 * 1920 * 16);
        // The left margin is outside the glow. Even after compression it
        // should retain fine dither between the few dark gradient levels.
        let changes = pixels[..464].windows(2).filter(|p| p[0] != p[1]).count();
        assert!(
            changes > 32,
            "dark background has only {changes} transitions"
        );
        let mean = |frame: usize, x: usize| {
            let start = frame * 1920 * 16 + x;
            (0..16)
                .flat_map(|row| &pixels[start + row * 1920..][..40])
                .map(|&v| i32::from(v))
                .sum::<i32>()
                / (16 * 40)
        };
        let rise = mean(1, 600) - mean(0, 600);
        if glow == Glow::Off {
            assert!(rise.abs() <= 1);
        } else {
            assert!(rise > last_rise + 2, "{glow:?} rose by {rise}");
            last_rise = rise;
        }
        assert!(mean(2, 600).abs_diff(mean(0, 600)) <= 1);
        assert!(mean(1, 760).abs_diff(mean(0, 760)) <= 1);
    }
}

#[tokio::test]
async fn ambient_video_uses_real_pcm_for_glow_and_visualizer_without_a_file() {
    let mix = tonearm_core::ambient::Mix {
        ocean: 48,
        pink: 20,
        settings: tonearm_core::ambient::Settings {
            layers: tonearm_core::ambient::Layers {
                fireplace: Some(tonearm_core::ambient::catalogue::Fireplace::default()),
                ..Default::default()
            },
            ..Default::default()
        },
        minutes: 1,
        ..Default::default()
    };
    let track = cast_media::Prepared {
        ambient: Some(Arc::new(mix.clone())),
        path: PathBuf::new(),
        keep: None,
        description: cast_media::Description {
            live: false,
            title: "Coast".into(),
            duration_ms: mix.duration_ms(),
            mime: "audio/wav".into(),
            audio: tonearm_cast::upnp::AudioOutput {
                normalization: None,
                codec: "PCM".into(),
                sample_rate: Some(48000),
                channels: Some(2),
                bit_depth: Some(16),
                converted: false,
            },
            metadata: tonearm_cast::CastMetadata::default(),
        },
    };
    for mode in [VideoMode::ListeningRoom, VideoMode::Visualizer] {
        let settings = Display {
            mode,
            glow: Glow::Lively,
            quality: Quality::Hd,
            encoder: Encoder::Software,
            ..Display::default()
        };
        let mut scene = scene();
        scene.lines.clear();
        scene.waveform.clear();
        let stream = Stream::start(settings, &track, scene, SEGMENT_TIMEOUT, None)
            .await
            .unwrap();
        for index in [0, 14] {
            let part = stream.segment(index).await.unwrap();
            let streams = probe(&part);
            assert_eq!(streams[0]["codec_name"], "h264");
            assert_eq!(streams[1]["codec_name"], "aac");
        }
    }
}

#[tokio::test]
#[ignore = "requires an NVENC-capable NVIDIA GPU, driver and FFmpeg build"]
async fn nvenc_ambient_glow_keeps_1080p60_segments_small() {
    let dir = tempfile::tempdir().unwrap();
    let mix = tonearm_core::ambient::soundscapes()
        .into_iter()
        .find(|p| p.name == "Rain at the window")
        .unwrap()
        .mix;
    let mut track = generated_source(&dir, "anullsrc=d=1");
    track.ambient = Some(Arc::new(mix.clone()));
    track.description.duration_ms = SEGMENT_MS * 3;
    let cover = scene::ambient_cover(&mix).unwrap();
    for delivery in [None, Some(Delivery::HevcMp4)] {
        let mut art = scene();
        art.cover = Some(cover.clone());
        art.lines.clear();
        art.waveform.clear();
        let settings = Display {
            mode: VideoMode::ListeningRoom,
            quality: Quality::FullHd60,
            glow: Glow::Lively,
            encoder: Encoder::Auto,
            bitrate: Bitrate::Maximum,
            upnp: delivery.map(|d| Options {
                delivery: Some(d),
                ..Options::default()
            }),
            ..Display::default()
        };
        let stream = Stream::start(settings, &track, art, SEGMENT_TIMEOUT, None)
            .await
            .unwrap();
        assert_eq!(stream.output().encoder, VideoEncoder::Nvenc);
        for index in 0..stream.segments() {
            let data = stream.segment(index).await.unwrap();
            let tracks = probe(&data);
            assert_eq!(tracks[0]["nb_read_packets"], "192");
            assert_eq!(tracks[1]["nb_read_packets"], "150");
            // This nearly static fixture used 6–8.5 MB per 3.2 s segment.
            // A reactive halo alone should stay below half of Maximum.
            assert!(
                data.len() < 6_000_000,
                "{delivery:?} {index}: {} bytes",
                data.len()
            );
        }
    }
}

/// The styles that move the most, at the highest bitrate. They used 9–12 MB
/// per 3.2 s segment, more than some receivers could take in.
async fn visualizer_segments_stay_small(backend: encoder::Backend, delivery: Option<Delivery>) {
    let dir = tempfile::tempdir().unwrap();
    let mut track = generated_source(
        &dir,
        "anoisesrc=color=pink:sample_rate=44100:duration=10:amplitude=0.6",
    );
    track.description.duration_ms = SEGMENT_MS * 2;
    for visualizer in [Style::Waveform, Style::Spectrogram] {
        let settings = Display {
            mode: VideoMode::Visualizer,
            quality: Quality::FullHd60,
            glow: Glow::Lively,
            bitrate: Bitrate::Maximum,
            visualizer,
            upnp: delivery.map(|d| Options {
                delivery: Some(d),
                ..Options::default()
            }),
            ..Display::default()
        };
        let stream = Stream::start_with(
            settings,
            &track,
            scene(),
            vec![backend.clone()],
            SEGMENT_TIMEOUT,
            None,
        )
        .await
        .unwrap();
        for index in 0..stream.segments() {
            let bytes = stream.segment(index).await.unwrap().len();
            assert!(
                bytes < 7_500_000,
                "{visualizer:?} {delivery:?} {index}: {bytes} bytes"
            );
        }
    }
}

#[tokio::test]
async fn visualizer_segments_stay_small_in_software() {
    visualizer_segments_stay_small(encoder::Backend::Software, None).await;
}

#[tokio::test]
#[ignore = "requires an NVENC-capable NVIDIA GPU, driver and FFmpeg build"]
async fn visualizer_segments_stay_small_with_nvenc() {
    for delivery in [None, Some(Delivery::HevcMp4)] {
        visualizer_segments_stay_small(encoder::Backend::Nvenc, delivery).await;
    }
}

#[tokio::test]
async fn ambient_halo_moves_with_the_sound_and_has_a_cover() {
    let dir = tempfile::tempdir().unwrap();
    let mix = tonearm_core::ambient::Mix {
        ocean: 80,
        minutes: 1,
        ..Default::default()
    };
    let mut track = generated_source(&dir, "anullsrc=d=1");
    track.ambient = Some(Arc::new(mix.clone()));
    track.description.duration_ms = mix.duration_ms();
    let mut scene = scene();
    scene.lines.clear();
    scene.cover = scene::ambient_cover(&mix);
    let png = image::load_from_memory(scene.cover.as_deref().unwrap())
        .unwrap()
        .into_rgb8();
    // Ocean's light fills a single-sound cover: blue outweighs red.
    let px = png.get_pixel(150, 150);
    assert!(px[2] > px[0] + 40, "{px:?}");
    let settings = Display {
        quality: Quality::Hd,
        mode: VideoMode::ListeningRoom,
        glow: Glow::Lively,
        encoder: Encoder::Software,
        ..Display::default()
    };
    let stream = Stream::start(settings, &track, scene, SEGMENT_TIMEOUT, None)
        .await
        .unwrap();
    let file = dir.path().join("segment.ts");
    std::fs::write(&file, stream.segment(3).await.unwrap()).unwrap();
    // A patch of the halo just left of the sleeve, in every frame.
    let pixels = extract(
        &file,
        &[
            "-vf",
            "crop=16:16:400:292,extractplanes=y",
            "-f",
            "rawvideo",
        ],
    );
    let means: Vec<u32> = pixels
        .as_chunks::<256>()
        .0
        .iter()
        .map(|f| f.iter().map(|&v| u32::from(v)).sum::<u32>() / 256)
        .collect();
    assert!(means.len() > 60);
    let (low, high) = (means.iter().min().unwrap(), means.iter().max().unwrap());
    assert!(high - low >= 6, "the halo barely moves: {low}..{high}");
}

#[test]
fn the_moving_cover_loops_seamlessly_and_starts_as_the_still() {
    let mix = tonearm_core::ambient::Mix {
        ocean: 60,
        wind: 30,
        ..Default::default()
    };
    let cover = moving_cover::Cover::draw(&mix, 205).unwrap();
    let frame = |time: f64| {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(205, 205).unwrap();
        cover.frame(time, &mut pixmap);
        pixmap.data().to_vec()
    };
    let difference = |a: &[u8], b: &[u8]| {
        a.iter()
            .zip(b)
            .map(|(x, y)| u64::from(x.abs_diff(*y)))
            .sum::<u64>()
            / a.len() as u64
    };
    let start = frame(0.0);
    let end = frame(f64::from(moving_cover::LOOP_SECONDS));
    assert!(difference(&start, &end) == 0, "the loop jumps at its end");
    let later = frame(3.0);
    assert!(difference(&start, &later) > 0, "the cover doesn't move");
    let still = cover.still();
    assert_eq!(still.dimensions(), (205, 205));
    let p = still.get_pixel(30, 170);
    assert_eq!(p.0, start[(170 * 205 + 30) * 4..][..3]);
}

#[tokio::test]
async fn ambient_cover_moves_on_the_tv_once_its_loop_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let mix = tonearm_core::ambient::Mix {
        ocean: 80,
        minutes: 2,
        ..Default::default()
    };
    let mut track = generated_source(&dir, "anullsrc=d=1");
    track.ambient = Some(Arc::new(mix.clone()));
    track.description.duration_ms = mix.duration_ms();
    let mut scene = scene();
    scene.lines.clear();
    scene.cover = scene::ambient_cover(&mix);
    let settings = Display {
        quality: Quality::Hd,
        mode: VideoMode::ListeningRoom,
        glow: Glow::Lively,
        encoder: Encoder::Software,
        ..Display::default()
    };
    let stream = Stream::start(settings, &track, scene, SEGMENT_TIMEOUT, None)
        .await
        .unwrap();
    // How much the inside of the cover changes across one segment.
    let change = |data: Vec<u8>| {
        let file = dir.path().join("segment.ts");
        std::fs::write(&file, data).unwrap();
        let frames = extract(
            &file,
            &[
                "-vf",
                "crop=360:360:460:121,scale=90:90,format=gray",
                "-f",
                "rawvideo",
            ],
        );
        let frames = frames.as_chunks::<8100>().0;
        let (first, last) = (frames[0], frames[frames.len() - 1]);
        first
            .iter()
            .zip(last)
            .map(|(a, b)| u32::from(a.abs_diff(b)))
            .sum::<u32>()
    };
    let still = change(stream.segment(1).await.unwrap());
    let cover = stream.cover.as_ref().unwrap();
    for _ in 0..600 {
        if cover.ready().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(cover.ready().is_some(), "the loop took over a minute");
    // A later batch picks the loop up.
    let moving = change(stream.segment(BATCH_SIZE * 2 + 1).await.unwrap());
    assert!(moving > still * 4 + 2000, "still {still}, moving {moving}");
}

/// A beat with bass, tones that move and different sides.
const BEAT: &str = "aevalsrc='0.55*sin(2*PI*55*t)*exp(-6*mod(t,0.5))+0.18*sin(2*PI*220*t)+0.1*sin(2*PI*(900+300*sin(t))*t)|0.5*sin(2*PI*55*t)*exp(-6*mod(t,0.5))+0.15*sin(2*PI*331*t)+0.1*(random(0)-0.5)*exp(-18*mod(t+0.25,0.5))':s=48000:d=40";

fn gray(dir: &TempDir, data: &[u8], filter: &str) -> Vec<u8> {
    let file = dir.path().join("segment.ts");
    std::fs::write(&file, data).unwrap();
    extract(&file, &["-vf", filter, "-f", "rawvideo"])
}

fn difference(a: &[u8], b: &[u8]) -> f64 {
    let sum: u32 = a
        .iter()
        .zip(b)
        .map(|(a, b)| u32::from(a.abs_diff(*b)))
        .sum();
    f64::from(sum) / f64::from(u32::try_from(a.len()).unwrap())
}

#[tokio::test]
async fn every_visualizer_style_moves_and_continues_across_batches() {
    const PANEL: usize = 144 * 92;
    let dir = tempfile::tempdir().unwrap();
    let mut track = generated_source(&dir, BEAT);
    track.description.duration_ms = 40_000;
    for style in [
        Style::Curve,
        Style::Segments,
        Style::Spectrogram,
        Style::MeterBars,
        Style::Needles,
        Style::Waveform,
        Style::Stereo,
    ] {
        let settings = Display {
            mode: VideoMode::Visualizer,
            visualizer: style,
            encoder: Encoder::Software,
            ..Display::default()
        };
        let stream = Stream::start(settings, &track, scene(), SEGMENT_TIMEOUT, None)
            .await
            .unwrap();
        let filter = "crop=576:368:590:116,scale=144:92,format=gray";
        let before = stream.segment(BATCH_SIZE - 1).await.unwrap();
        let after = stream.segment(BATCH_SIZE).await.unwrap();
        assert_eq!(probe(&after)[0]["nb_read_packets"], "96", "{style:?}");
        let before = gray(&dir, &before, filter);
        let after = gray(&dir, &after, filter);
        let before = before.as_chunks::<PANEL>().0;
        let after = after.as_chunks::<PANEL>().0;
        assert_eq!((before.len(), after.len()), (96, 96), "{style:?}");
        let moved = difference(&after[0], &after[8]);
        assert!(moved > 0.15, "{style:?} stands still: {moved}");
        // The step between batches is no larger than any other.
        let steps = after.windows(2).map(|f| difference(&f[0], &f[1]));
        let largest = steps.fold(0.0, f64::max);
        let seam = difference(&before[95], &after[0]);
        assert!(seam <= largest * 1.3 + 0.5, "{style:?}: {seam} {largest}");
    }
}

#[tokio::test]
async fn ambient_sound_can_fill_the_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mix = tonearm_core::ambient::Mix {
        ocean: 80,
        minutes: 2,
        ..Default::default()
    };
    let mut track = generated_source(&dir, "anullsrc=d=1");
    track.ambient = Some(Arc::new(mix.clone()));
    track.description.duration_ms = mix.duration_ms();
    let settings = Display {
        mode: VideoMode::Visualizer,
        visualizer: Style::Needles,
        ambient: AmbientView::Screen,
        encoder: Encoder::Software,
        ..Display::default()
    };
    let stream = Stream::start(settings, &track, scene(), SEGMENT_TIMEOUT, None)
        .await
        .unwrap();
    assert_eq!(stream.mode(), VideoMode::ListeningRoom);
    let started = std::time::Instant::now();
    let cover = stream.cover.as_ref().unwrap();
    while cover.ready().is_none() {
        assert!(started.elapsed() < Duration::from_secs(120), "no loop");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let data = stream.segment(BATCH_SIZE * 2).await.unwrap();
    assert_eq!(probe(&data)[0]["nb_read_packets"], "96");
    let frames = gray(&dir, &data, "scale=160:90,format=gray");
    let frames = frames.as_chunks::<{ 160 * 90 }>().0;
    assert!(difference(&frames[0], &frames[95]) > 0.3, "it stands still");
    // No dark room, card or cover edges: the picture reaches every side.
    let bright = |x: usize, y: usize| frames[95][y * 160 + x];
    for (x, y) in [(2, 45), (157, 45), (80, 2), (80, 87)] {
        assert!(bright(x, y) > 24, "dark at {x},{y}: {}", bright(x, y));
    }
}

#[test]
fn saved_displays_without_the_new_choices_keep_their_look() {
    let saved: Display =
        serde_json::from_str(r#"{"mode":"visualizer","quality":"1080p30","encoder":"auto"}"#)
            .unwrap();
    assert_eq!(saved.visualizer, Style::Bars);
    assert_eq!(saved.ambient, AmbientView::Cover);
    let text = serde_json::to_string(&Display {
        visualizer: Style::MeterBars,
        ambient: AmbientView::Screen,
        ..saved
    })
    .unwrap();
    assert!(text.contains(r#""visualizer":"meterBars","ambient":"screen""#));
}

fn plain_cover(colour: [u8; 3]) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(64, 64, image::Rgb(colour));
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

#[test]
fn the_visualizer_takes_the_covers_colour_as_the_apps_do() {
    let accent = |cover: Option<Vec<u8>>| {
        let mut scene = scene();
        scene.cover = cover;
        let c = scene
            .render(Display::default(), 30_000, None)
            .unwrap()
            .accent;
        [c.r, c.g, c.b]
    };
    let cover = plain_cover([200, 60, 40]);
    let library = tonearm_library::artwork::inspect(&cover).unwrap().palette;
    assert_eq!(library.unwrap().vibrant, "#c83c28");
    assert_eq!(accent(Some(cover)), [200, 60, 40]);
    // Nearly black would vanish in the dark room.
    let [r, g, b] = accent(Some(plain_cover([10, 10, 60])));
    assert!(r > 60 && g > 60 && b > r, "{r} {g} {b}");
    let token = tonearm_core::tokens::COLOR_ACCENT_DEFAULT;
    assert_eq!(accent(None), [token.r, token.g, token.b]);
}

#[tokio::test]
async fn every_visualizer_style_is_drawn_in_the_albums_colour() {
    let dir = tempfile::tempdir().unwrap();
    let track = generated_source(&dir, BEAT);
    for style in [
        Style::Bars,
        Style::Curve,
        Style::Segments,
        Style::Spectrogram,
        Style::MeterBars,
        Style::Needles,
        Style::Waveform,
        Style::Stereo,
    ] {
        let settings = Display {
            mode: VideoMode::Visualizer,
            visualizer: style,
            glow: Glow::Off,
            encoder: Encoder::Software,
            ..Display::default()
        };
        let mut pixels = Vec::new();
        for colour in [[220, 40, 30], [30, 200, 60]] {
            let mut scene = scene();
            scene.cover = Some(plain_cover(colour));
            let stream = Stream::start(settings, &track, scene, SEGMENT_TIMEOUT, None)
                .await
                .unwrap();
            let video = stream.segment(0).await.unwrap();
            let file = dir.path().join("coloured.ts");
            std::fs::write(&file, video).unwrap();
            let filter = "select=eq(n\\,60),crop=576:368:590:116,scale=144:92";
            pixels.push(extract(
                &file,
                &[
                    "-vf",
                    filter,
                    "-frames:v",
                    "1",
                    "-pix_fmt",
                    "rgb24",
                    "-f",
                    "rawvideo",
                ],
            ));
        }
        let strongest = |data: &[u8], of: usize, against: usize| {
            data.as_chunks::<3>()
                .0
                .iter()
                .map(|p| i16::from(p[of]) - i16::from(p[against]))
                .max()
                .unwrap()
        };
        let (red, green) = (strongest(&pixels[0], 0, 1), strongest(&pixels[1], 1, 0));
        assert!(red > 60 && green > 60, "{style:?}: {red} {green}");
    }
}

#[tokio::test]
#[ignore = "a benchmark: run alone, optimized, with --nocapture"]
async fn visualizer_styles_are_painted_well_ahead_of_playback() {
    let dir = tempfile::tempdir().unwrap();
    let mut track = generated_source(
        &dir,
        "anoisesrc=color=pink:sample_rate=44100:duration=60:amplitude=0.6",
    );
    track.description.duration_ms = 60_000;
    for style in [
        Style::Bars,
        Style::Curve,
        Style::Segments,
        Style::Spectrogram,
        Style::MeterBars,
        Style::Needles,
        Style::Waveform,
        Style::Stereo,
    ] {
        let span = panel::Span {
            start_ms: 25_600,
            frames: 1536,
            fps: 60,
            screen: 1920,
            accent: tonearm_core::tokens::COLOR_ACCENT_DEFAULT,
        };
        let painted = std::time::Instant::now();
        if style != Style::Bars {
            let input = Input::File(track.path.clone());
            tokio::task::spawn_blocking(move || {
                panel::run(&input, style, &span, &mut std::io::sink())
            })
            .await
            .unwrap()
            .unwrap();
        }
        let painted = 25.6 / painted.elapsed().as_secs_f64();
        let settings = Display {
            mode: VideoMode::Visualizer,
            quality: Quality::FullHd60,
            bitrate: Bitrate::Maximum,
            glow: Glow::Lively,
            visualizer: style,
            ..Display::default()
        };
        let stream = Stream::start(settings, &track, scene(), SEGMENT_TIMEOUT, None)
            .await
            .unwrap();
        // A later batch, as in the middle of a track.
        let started = std::time::Instant::now();
        stream.segment(BATCH_SIZE).await.unwrap();
        let first = started.elapsed().as_secs_f64();
        for index in BATCH_SIZE + 1..BATCH_SIZE * 2 {
            stream.segment(index).await.unwrap();
        }
        let all = 25.6 / started.elapsed().as_secs_f64();
        assert!(all > 2.0, "{style:?} is encoded at {all:.1}x");
        println!(
            "{style:?}: painting {painted:.1}x, whole {all:.1}x, first segment {first:.2} s, {:?}",
            stream.backend
        );
    }
}
