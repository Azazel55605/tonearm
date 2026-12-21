//! Golden tests: generated signals go through the decoder and player into
//! `MemoryOutput`, and the samples that come out must equal the samples that
//! went in (ADR 0003).
//!
//! Real-encoder cases (LPC FLAC from `flac`, ALAC from `ffmpeg`, gapless MP3)
//! run when those tools are installed. In CI (`CI` set) a missing tool fails
//! the test instead of skipping it.

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use tonearm_core::signal_path::{SampleEncoding, StageStatus};
use tonearm_engine::testing::{signal, write_flac, write_wav};
use tonearm_engine::{
    Command, Decoder, Event, MemoryOutput, PlaybackState, Player, TrackSource, TrackSpec,
};

fn decode_all(path: &Path) -> (Decoder, Vec<i32>) {
    let mut d = Decoder::open_file(path).unwrap();
    let mut out = Vec::new();
    while let Some(b) = d.next_block().unwrap() {
        match b {
            tonearm_engine::Block::Int(s) => out.extend(s),
            tonearm_engine::Block::Float(_) => panic!("integer source decoded as float"),
        }
    }
    (d, out)
}

#[test]
fn releases_a_device_that_holds_mixer_preferences_when_the_queue_ends() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tonearm_core::signal_path::{AudioFormat, Stage, StageKind};
    use tonearm_engine::{AudioOutput, OutputRequest, OutputSession, Samples};

    struct Output(Arc<AtomicBool>);
    struct Session(AudioFormat, Arc<AtomicBool>);
    impl AudioOutput for Output {
        fn open(&mut self, r: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>> {
            self.0.store(true, Ordering::SeqCst);
            Ok(Box::new(Session(r.format, self.0.clone())))
        }
    }
    impl OutputSession for Session {
        fn accepted_format(&self) -> AudioFormat {
            self.0
        }
        fn release_on_stop(&self) -> bool {
            true
        }
        fn write(&mut self, _: Samples<'_>) -> tonearm_core::Result<()> {
            Ok(())
        }
        fn signal_path_stage(&self) -> Stage {
            Stage::new(StageKind::Output, StageStatus::Unknown, "Test device")
        }
    }
    impl Drop for Session {
        fn drop(&mut self) {
            self.1.store(false, Ordering::SeqCst);
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.wav");
    write_wav(&path, 44_100, 16, 2, &signal(2048, 2, 16, 1));
    let open = Arc::new(AtomicBool::new(false));
    let (player, events) = Player::spawn(Box::new(Output(open.clone())));
    player.send(Command::Load {
        queue: vec![spec("test", path)],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    assert!(seen.iter().any(|e| matches!(e, Event::SignalPath(_))));
    assert!(!open.load(Ordering::SeqCst));
}

fn tool(name: &str) -> bool {
    let found = Process::new(name)
        .arg("--version")
        .output()
        .or_else(|_| Process::new(name).arg("-version").output())
        .is_ok();
    assert!(
        found || std::env::var_os("CI").is_none(),
        "{name} is required in CI"
    );
    if !found {
        eprintln!("skipped: {name} is not installed");
    }
    found
}

fn run(cmd: &mut Process) {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{cmd:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn wav_decodes_bit_perfect() {
    let dir = tempfile::tempdir().unwrap();
    for (bits, rate) in [(16, 44_100), (24, 96_000), (32, 192_000)] {
        let input = signal(10_000, 2, bits, u32::from(bits));
        let path = dir.path().join(format!("{bits}.wav"));
        write_wav(&path, rate, bits, 2, &input);
        let (d, out) = decode_all(&path);
        assert_eq!(d.info().format.bit_depth, bits);
        assert_eq!(d.info().format.sample_rate, rate);
        assert_eq!(d.info().format.encoding, SampleEncoding::PcmInt);
        assert!(out == input, "{bits}-bit WAV changed in decoding");
    }
}

#[test]
fn flac_decodes_bit_perfect() {
    let dir = tempfile::tempdir().unwrap();
    for (bits, rate, channels) in [
        (16, 44_100, 2),
        (24, 96_000, 2),
        (24, 48_000, 1),
        (16, 48_000, 6),
    ] {
        let input = signal(20_000, usize::from(channels), bits, 3);
        let path = dir.path().join(format!("{bits}-{channels}.flac"));
        write_flac(&path, rate, bits, channels, &input);
        let (d, out) = decode_all(&path);
        assert_eq!(d.info().codec, "flac");
        assert_eq!(d.info().format.channels, channels);
        assert_eq!(d.info().total_frames, Some(20_000));
        assert!(
            out == input,
            "{bits}-bit {channels}-channel FLAC changed in decoding"
        );
    }
}

#[test]
fn real_encoders_round_trip_bit_perfect() {
    let dir = tempfile::tempdir().unwrap();
    let input = signal(100_000, 2, 24, 11);
    let wav = dir.path().join("in.wav");
    write_wav(&wav, 96_000, 24, 2, &input);

    if tool("flac") {
        let flac = dir.path().join("lpc.flac");
        run(Process::new("flac")
            .args(["--silent", "--best", "-o"])
            .arg(&flac)
            .arg(&wav));
        let (_, out) = decode_all(&flac);
        assert!(out == input, "LPC FLAC from the reference encoder changed");
    }
    if tool("ffmpeg") {
        for (name, codec) in [("alac.m4a", "alac"), ("in.aiff", "pcm_s24be")] {
            let path = dir.path().join(name);
            run(Process::new("ffmpeg")
                .args(["-loglevel", "error", "-i"])
                .arg(&wav)
                .args(["-c:a", codec])
                .arg(&path));
            let (_, out) = decode_all(&path);
            assert!(out == input, "{codec} changed in decoding");
        }
    }
}

#[test]
fn ranges_and_seeks_are_sample_exact() {
    let dir = tempfile::tempdir().unwrap();
    let input = signal(50_000, 2, 16, 5);
    let path = dir.path().join("a.flac");
    write_flac(&path, 44_100, 16, 2, &input);

    // A CUE-style range across block boundaries.
    let mut d = Decoder::open_file(&path).unwrap();
    d.seek(4_000).unwrap();
    d.set_end(Some(13_333));
    let mut out = Vec::new();
    while let Some(tonearm_engine::Block::Int(s)) = d.next_block().unwrap() {
        out.extend(s);
    }
    assert!(out == input[4_000 * 2..13_333 * 2], "range is not exact");

    // Seeking backwards and to the very end.
    d.set_end(None);
    d.seek(17).unwrap();
    let Some(tonearm_engine::Block::Int(first)) = d.next_block().unwrap() else {
        panic!("no audio after seeking");
    };
    assert_eq!(first[..10], input[17 * 2..17 * 2 + 10]);
    d.seek(50_000).unwrap();
    assert_eq!(d.next_block().unwrap(), None);
}

/// Collects events until the queue ends.
fn until_ended(events: &Receiver<Event>) -> Vec<Event> {
    let mut seen = Vec::new();
    loop {
        let e = events
            .recv_timeout(Duration::from_secs(20))
            .expect("player stopped reporting");
        let end = e == Event::QueueEnded;
        seen.push(e);
        if end {
            return seen;
        }
    }
}

fn spec(id: &str, path: PathBuf) -> TrackSpec {
    TrackSpec::file(id, path)
}

#[test]
fn player_joins_tracks_gaplessly_and_reports_bit_perfect() {
    let dir = tempfile::tempdir().unwrap();
    let a = signal(30_001, 2, 24, 1);
    let b = signal(12_345, 2, 24, 2);
    let c = signal(5_000, 2, 16, 3);
    let (pa, pb, pc) = (
        dir.path().join("a.flac"),
        dir.path().join("b.wav"),
        dir.path().join("c.flac"),
    );
    write_flac(&pa, 96_000, 24, 2, &a);
    write_wav(&pb, 96_000, 24, 2, &b);
    write_flac(&pc, 44_100, 16, 2, &c);

    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::Load {
        queue: vec![spec("a", pa), spec("b", pb), spec("c", pc)],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    drop(player);

    let log = output.log();
    let expected: Vec<i32> = a.iter().chain(&b).chain(&c).copied().collect();
    assert!(log.int == expected, "samples changed or gaps were inserted");
    // A and B share a format and one session; C needs a new one.
    assert_eq!(log.opened.len(), 2, "{:?}", log.opened);
    assert_eq!(log.opened[1].sample_rate, 44_100);

    let tracks: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            Event::Track { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(tracks, ["a", "b", "c"]);
    let paths: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            Event::SignalPath(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(paths.len(), 3, "one report per track");
    for p in paths {
        assert!(p.is_well_ordered());
        assert_eq!(p.overall(), StageStatus::BitPerfect, "{p:?}");
    }
    assert!(seen.contains(&Event::State(PlaybackState::Stopped)));
}

#[test]
fn player_plays_cue_ranges_back_to_back() {
    let dir = tempfile::tempdir().unwrap();
    let image = signal(44_100 * 3, 2, 16, 9);
    let path = dir.path().join("image.flac");
    write_flac(&path, 44_100, 16, 2, &image);
    let part = |id: &str, start_ms, end_ms| TrackSpec {
        id: id.into(),
        source: TrackSource::File(path.clone()),
        start_ms,
        album_id: None,
        loudness: tonearm_core::loudness::Loudness::default(),
        replay_gain: tonearm_core::loudness::ReplayGain::default(),
        end_ms,
    };
    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::Load {
        queue: vec![
            part("1", 0, Some(1_013)),
            part("2", 1_013, Some(2_500)),
            part("3", 2_500, None),
        ],
        start: 0,
        play: true,
    });
    until_ended(&events);
    drop(player);
    let log = output.log();
    assert!(
        log.int == image,
        "CUE tracks don't join into the original image"
    );
    assert_eq!(log.opened.len(), 1);
}

#[test]
fn player_skips_unreadable_tracks_and_reports_them() {
    let dir = tempfile::tempdir().unwrap();
    let good = signal(1_000, 2, 16, 4);
    let ok = dir.path().join("ok.wav");
    write_wav(&ok, 44_100, 16, 2, &good);
    let bad = dir.path().join("bad.flac");
    std::fs::write(&bad, b"not audio").unwrap();

    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::Load {
        queue: vec![spec("bad", bad), spec("ok", ok)],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    drop(player);
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::Error { index: Some(0), .. }))
    );
    assert_eq!(output.log().int, good);
}

#[test]
fn lossy_tracks_are_trimmed_and_reported_as_modified() {
    if !tool("ffmpeg") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("in.wav");
    let frames = 44_100 * 2 + 123;
    write_wav(&wav, 44_100, 16, 2, &signal(frames, 2, 16, 8));
    let mp3 = dir.path().join("out.mp3");
    run(Process::new("ffmpeg")
        .args(["-loglevel", "error", "-i"])
        .arg(&wav)
        .args(["-c:a", "libmp3lame", "-b:a", "320k"])
        .arg(&mp3));

    let mut d = Decoder::open_file(&mp3).unwrap();
    assert!(!d.info().lossless);
    assert_eq!(d.info().format.encoding, SampleEncoding::PcmFloat);
    let mut n = 0;
    while let Some(b) = d.next_block().unwrap() {
        n += b.len();
    }
    // Encoder delay and padding are removed: the decoded length matches the
    // source to the frame.
    assert_eq!(n / 2, frames);

    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::Load {
        queue: vec![spec("mp3", mp3)],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    let path = seen
        .iter()
        .find_map(|e| match e {
            Event::SignalPath(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(path.overall(), StageStatus::Modified);
}

/// A stream over bytes in memory, standing in for a server stream.
struct MemoryStream(std::io::Cursor<Vec<u8>>);

impl std::io::Read for MemoryStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl std::io::Seek for MemoryStream {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

impl tonearm_engine::StreamReader for MemoryStream {
    fn byte_len(&self) -> Option<u64> {
        Some(self.0.get_ref().len() as u64)
    }
    fn buffer_monitor(&self) -> Option<tonearm_engine::BufferMonitor> {
        let size = self.0.get_ref().len() as u64;
        Some(Box::new(move || Some((size, size))))
    }
}

struct MemoryOpener(Vec<u8>);

impl tonearm_engine::StreamOpener for MemoryOpener {
    fn open(&self) -> tonearm_core::Result<Box<dyn tonearm_engine::StreamReader>> {
        Ok(Box::new(MemoryStream(std::io::Cursor::new(self.0.clone()))))
    }
    fn extension(&self) -> Option<String> {
        Some("flac".into())
    }
    fn describe(&self) -> String {
        "Streamed from memory · original file".into()
    }
}

#[test]
fn streams_play_bit_perfect_like_files() {
    let dir = tempfile::tempdir().unwrap();
    let input = signal(20_000, 2, 24, 21);
    let path = dir.path().join("s.flac");
    write_flac(&path, 48_000, 24, 2, &input);
    let opener = std::sync::Arc::new(MemoryOpener(std::fs::read(&path).unwrap()));

    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::Load {
        queue: vec![TrackSpec {
            id: "s".into(),
            source: TrackSource::Stream(opener),
            start_ms: 0,
            album_id: None,
            loudness: tonearm_core::loudness::Loudness::default(),
            replay_gain: tonearm_core::loudness::ReplayGain::default(),
            end_ms: None,
        }],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    drop(player);
    assert!(output.log().int == input, "streamed samples changed");
    assert!(seen.contains(&Event::Buffered { ms: 416 }));
    let path = seen
        .iter()
        .find_map(|e| match e {
            Event::SignalPath(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(path.overall(), StageStatus::BitPerfect);
    assert!(path.stages[1].summary.starts_with("Streamed from memory"));
}

#[test]
fn buffered_stream_time_is_relative_to_the_cue_track() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cue.flac");
    write_flac(&path, 48_000, 24, 2, &signal(24_000, 2, 24, 14));
    let opener = std::sync::Arc::new(MemoryOpener(std::fs::read(path).unwrap()));
    let (player, events) = Player::spawn(Box::new(MemoryOutput::new()));
    player.send(Command::Load {
        queue: vec![TrackSpec {
            id: "excerpt".into(),
            source: TrackSource::Stream(opener),
            start_ms: 100,
            album_id: None,
            loudness: tonearm_core::loudness::Loudness::default(),
            replay_gain: tonearm_core::loudness::ReplayGain::default(),
            end_ms: Some(350),
        }],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    let buffered: Vec<_> = seen
        .iter()
        .filter_map(|event| match event {
            Event::Buffered { ms } => Some(*ms),
            _ => None,
        })
        .collect();
    assert_eq!(buffered, [250]);
}

/// Opens a stream after a delay, recording when it was asked to.
struct SlowOpener {
    live: bool,
    bytes: Vec<u8>,
    delay: Duration,
    opened: std::sync::Mutex<Vec<std::time::Instant>>,
}

impl tonearm_engine::StreamOpener for SlowOpener {
    fn open(&self) -> tonearm_core::Result<Box<dyn tonearm_engine::StreamReader>> {
        self.opened.lock().unwrap().push(std::time::Instant::now());
        std::thread::sleep(self.delay);
        Ok(Box::new(MemoryStream(std::io::Cursor::new(
            self.bytes.clone(),
        ))))
    }
    fn extension(&self) -> Option<String> {
        Some("flac".into())
    }
    fn describe(&self) -> String {
        "Slow stream".into()
    }
    fn live(&self) -> bool {
        self.live
    }
}

#[test]
fn next_track_opens_while_the_current_one_plays() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (signal(48_000, 2, 16, 1), signal(4_800, 2, 16, 2));
    let (pa, pb) = (dir.path().join("a.flac"), dir.path().join("b.flac"));
    write_flac(&pa, 48_000, 16, 2, &a);
    write_flac(&pb, 48_000, 16, 2, &b);
    let slow = std::sync::Arc::new(SlowOpener {
        live: false,
        bytes: std::fs::read(&pb).unwrap(),
        delay: Duration::from_millis(300),
        opened: std::sync::Mutex::new(Vec::new()),
    });

    // The silent output plays in real time: track A lasts one second.
    let (player, events) = Player::spawn(Box::new(tonearm_engine::NullOutput));
    let start = std::time::Instant::now();
    player.send(Command::Load {
        queue: vec![
            spec("a", pa),
            TrackSpec {
                id: "b".into(),
                source: TrackSource::Stream(slow.clone()),
                start_ms: 0,
                album_id: None,
                loudness: tonearm_core::loudness::Loudness::default(),
                replay_gain: tonearm_core::loudness::ReplayGain::default(),
                end_ms: None,
            },
        ],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    drop(player);
    let opened = slow.opened.lock().unwrap()[0];
    assert!(
        opened.duration_since(start) < Duration::from_millis(500),
        "track B was opened only after A ended"
    );
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::Track { index: 1, .. }))
    );
    assert_eq!(slow.opened.lock().unwrap().len(), 1, "opened twice");
}

/// Android may open a different route format on the first attempt. The samples
/// written to that one session must match the negotiated rate for the whole track.
#[test]
fn negotiated_output_preserves_duration_and_reports_conversion() {
    use tonearm_engine::{AudioOutput, OutputRequest, OutputSession};
    struct Negotiated(MemoryOutput);
    impl AudioOutput for Negotiated {
        fn open(
            &mut self,
            mut request: OutputRequest,
        ) -> tonearm_core::Result<Box<dyn OutputSession>> {
            request.format.sample_rate = 96_000;
            self.0.open(request)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.wav");
    write_wav(&path, 192_000, 24, 2, &signal(192_000, 2, 24, 17));
    let out = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(Negotiated(out.clone())));
    player.send(Command::Load {
        queue: vec![spec("music", path)],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    drop(player);
    let log = out.log();
    assert_eq!(log.opened.len(), 1);
    assert_eq!(log.int.len(), 96_000 * 2);
    assert!(seen.iter().any(|e| matches!(e, Event::SignalPath(p) if p.stages.iter()
        .any(|s| s.kind == tonearm_core::signal_path::StageKind::Processing && s.status == StageStatus::Modified))));
}

#[test]
fn a_route_change_renegotiates_without_losing_samples() {
    use tonearm_core::signal_path::{AudioFormat, Stage};
    use tonearm_engine::{AudioOutput, OutputRequest, OutputSession, Samples};

    struct Routed(MemoryOutput, bool);
    struct Changed(Box<dyn OutputSession>);
    impl AudioOutput for Routed {
        fn open(&mut self, r: OutputRequest) -> tonearm_core::Result<Box<dyn OutputSession>> {
            let session = self.0.open(r)?;
            if std::mem::take(&mut self.1) {
                Ok(Box::new(Changed(session)))
            } else {
                Ok(session)
            }
        }
    }
    impl OutputSession for Changed {
        fn accepted_format(&self) -> AudioFormat {
            self.0.accepted_format()
        }
        fn signal_path_stage(&self) -> Stage {
            self.0.signal_path_stage()
        }
        fn write(&mut self, samples: Samples<'_>) -> tonearm_core::Result<()> {
            self.0.write(samples)
        }
        fn needs_reopen(&self) -> bool {
            true
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("route.wav");
    let samples = signal(96_000, 2, 24, 23);
    write_wav(&path, 96_000, 24, 2, &samples);
    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(Routed(output.clone(), true)));
    player.send(Command::Load {
        queue: vec![spec("music", path)],
        start: 0,
        play: true,
    });
    until_ended(&events);
    drop(player);
    let log = output.log();
    assert_eq!(log.opened.len(), 2);
    assert_eq!(log.int, samples);
}

/// A device that only runs at 48 kHz/16-bit gets a resampled stream, the
/// Signal Path says so, and albums stay gapless through the converter.
#[test]
fn falls_back_to_a_supported_rate_and_reports_it() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (signal(44_100, 2, 24, 1), signal(22_050, 2, 24, 2));
    let (pa, pb) = (dir.path().join("a.flac"), dir.path().join("b.flac"));
    write_flac(&pa, 44_100, 24, 2, &a);
    write_flac(&pb, 44_100, 24, 2, &b);
    let output = MemoryOutput::limited(tonearm_engine::process::Capabilities {
        rates: vec![48_000],
        int_bits: vec![16],
        float: false,
    });
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::Load {
        queue: vec![spec("a", pa), spec("b", pb)],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    drop(player);
    assert!(
        !seen.iter().any(|e| matches!(e, Event::Error { .. })),
        "{seen:?}"
    );
    let log = output.log();
    assert_eq!(log.opened.len(), 1, "one session for both tracks");
    assert_eq!(
        (log.opened[0].sample_rate, log.opened[0].bit_depth),
        (48_000, 16)
    );
    // 1.5 s at 44.1 kHz becomes exactly 1.5 s at 48 kHz: no gap between tracks.
    assert_eq!(log.int.len() / 2, 72_000);
    let path = seen
        .iter()
        .find_map(|e| match e {
            Event::SignalPath(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    assert!(path.is_well_ordered());
    assert_eq!(path.overall(), StageStatus::Modified);
    let processing = path
        .stages
        .iter()
        .find(|s| s.kind == tonearm_core::signal_path::StageKind::Processing)
        .expect("a Processing stage");
    assert_eq!(
        processing.summary,
        "Resampled to 48 kHz, converted to 16-bit"
    );
    assert!(
        processing.notes[0].contains("44.1 kHz"),
        "{:?}",
        processing.notes
    );
}

/// A device that takes the source format directly gets it untouched.
#[test]
fn no_processing_when_the_device_takes_the_format() {
    let dir = tempfile::tempdir().unwrap();
    let a = signal(10_000, 2, 16, 5);
    let pa = dir.path().join("a.flac");
    write_flac(&pa, 48_000, 16, 2, &a);
    let output = MemoryOutput::limited(tonearm_engine::process::Capabilities {
        rates: vec![44_100, 48_000],
        int_bits: vec![16, 24],
        float: false,
    });
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::Load {
        queue: vec![spec("a", pa)],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    drop(player);
    assert!(output.log().int == a, "samples changed");
    let path = seen
        .iter()
        .find_map(|e| match e {
            Event::SignalPath(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(path.overall(), StageStatus::BitPerfect);
}

/// Fails one read in the middle of the stream, like a dropped connection.
struct FlakyStream {
    inner: std::io::Cursor<Vec<u8>>,
    /// Reads before the error: past opening, into playback.
    reads_left: u32,
    failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl std::io::Read for FlakyStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use std::sync::atomic::Ordering;
        if self.reads_left == 0 && !self.failed.swap(true, Ordering::SeqCst) {
            return Err(std::io::Error::other("connection reset"));
        }
        self.reads_left = self.reads_left.saturating_sub(1);
        self.inner.read(buf)
    }
}

impl std::io::Seek for FlakyStream {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

impl tonearm_engine::StreamReader for FlakyStream {
    fn byte_len(&self) -> Option<u64> {
        Some(self.inner.get_ref().len() as u64)
    }
}

struct FlakyOpener {
    bytes: Vec<u8>,
    failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl tonearm_engine::StreamOpener for FlakyOpener {
    fn open(&self) -> tonearm_core::Result<Box<dyn tonearm_engine::StreamReader>> {
        Ok(Box::new(FlakyStream {
            inner: std::io::Cursor::new(self.bytes.clone()),
            // Opening takes a few reads; the whole file about fourteen.
            reads_left: 9,
            failed: self.failed.clone(),
        }))
    }
    fn extension(&self) -> Option<String> {
        Some("flac".into())
    }
    fn describe(&self) -> String {
        "Flaky stream".into()
    }
}

#[test]
fn a_read_error_mid_track_resumes_where_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let input = signal(60_000, 2, 16, 13);
    let path = dir.path().join("f.flac");
    write_flac(&path, 44_100, 16, 2, &input);
    let failed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let opener = std::sync::Arc::new(FlakyOpener {
        bytes: std::fs::read(&path).unwrap(),
        failed: failed.clone(),
    });
    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::Load {
        queue: vec![TrackSpec {
            id: "f".into(),
            source: TrackSource::Stream(opener),
            start_ms: 0,
            album_id: None,
            loudness: tonearm_core::loudness::Loudness::default(),
            replay_gain: tonearm_core::loudness::ReplayGain::default(),
            end_ms: None,
        }],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    drop(player);
    assert!(
        failed.load(std::sync::atomic::Ordering::SeqCst),
        "the error never happened"
    );
    assert!(
        !seen.iter().any(|e| matches!(e, Event::Error { .. })),
        "{seen:?}"
    );
    assert!(
        output.log().int == input,
        "audio was lost or repeated around the error"
    );
}

/// Editing the queue while playing: insert after the current track, move,
/// remove and jump; the output gets exactly the tracks in the edited order.
#[test]
fn queue_edits_change_what_plays_next() {
    let dir = tempfile::tempdir().unwrap();
    let mut specs = Vec::new();
    let mut audio = std::collections::HashMap::new();
    for (i, name) in [(0u32, "a"), (1, "b"), (2, "c"), (3, "d")] {
        let samples = signal(4_800, 2, 16, 40 + i);
        let path = dir.path().join(format!("{name}.flac"));
        write_flac(&path, 48_000, 16, 2, &samples);
        audio.insert(name, samples);
        specs.push(spec(name, path));
    }
    // The silent output paces playback so the edits land while "a" plays.
    let (player, events) = Player::spawn(Box::new(tonearm_engine::NullOutput));
    let (a, b, c, d) = (
        specs[0].clone(),
        specs[1].clone(),
        specs[2].clone(),
        specs[3].clone(),
    );
    player.send(Command::Load {
        queue: vec![a, b],
        start: 0,
        play: true,
    });
    // a b → a d b (play next) → a d b c (add to the end) → a b c d (move d
    // to the end) → a c d (remove b).
    player.send(Command::Insert {
        at: 1,
        tracks: vec![d],
    });
    player.send(Command::Insert {
        at: 99,
        tracks: vec![c],
    });
    player.send(Command::Move { from: 1, to: 3 });
    player.send(Command::Remove(1));
    let seen = until_ended(&events);
    drop(player);
    let order: Vec<_> = seen
        .iter()
        .filter_map(|e| match e {
            Event::Track { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["a", "c", "d"]);
    let last_queue = seen
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::Queue { ids, .. } => Some(ids.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(last_queue, ["a", "c", "d"]);
}

fn short_tracks(dir: &Path, names: &[&str]) -> Vec<TrackSpec> {
    names
        .iter()
        .zip(0u32..)
        .map(|(name, i)| {
            let path = dir.join(format!("{name}.flac"));
            write_flac(&path, 48_000, 16, 2, &signal(2_400, 2, 16, 60 + i));
            spec(name, path)
        })
        .collect()
}

fn queue_ids(events: &Receiver<Event>) -> Vec<String> {
    loop {
        if let Event::Queue { ids, .. } = events
            .recv_timeout(Duration::from_secs(5))
            .expect("a queue event")
        {
            return ids;
        }
    }
}

#[test]
fn shuffle_keeps_the_chosen_track_first_and_can_be_undone() {
    let dir = tempfile::tempdir().unwrap();
    let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let specs = short_tracks(dir.path(), &names);
    let (player, events) = Player::spawn(Box::new(MemoryOutput::new()));
    player.send(Command::SetShuffle(true));
    player.send(Command::Load {
        queue: specs,
        start: 2,
        play: false,
    });
    let shuffled = queue_ids(&events);
    assert_eq!(shuffled[0], "c", "the chosen track plays first");
    let mut sorted = shuffled.clone();
    sorted.sort();
    assert_eq!(sorted, names, "every track is still there once");

    player.send(Command::SetShuffle(false));
    let restored = queue_ids(&events);
    // c stays current; the rest goes back to album order.
    assert_eq!(restored, ["c", "a", "b", "d", "e", "f", "g", "h"]);
    drop(player);
}

/// Collects track ids from Track events until `n` have started.
fn tracks_started(events: &Receiver<Event>, n: usize) -> Vec<String> {
    let mut ids = Vec::new();
    while ids.len() < n {
        if let Event::Track { id, .. } = events
            .recv_timeout(Duration::from_secs(10))
            .expect("tracks keep starting")
        {
            ids.push(id);
        }
    }
    ids
}

#[test]
fn repeat_all_wraps_and_repeat_one_replays() {
    let dir = tempfile::tempdir().unwrap();
    let specs = short_tracks(dir.path(), &["a", "b"]);
    let (player, events) = Player::spawn(Box::new(MemoryOutput::new()));
    player.send(Command::SetRepeat(tonearm_engine::Repeat::All));
    player.send(Command::Load {
        queue: specs.clone(),
        start: 0,
        play: true,
    });
    assert_eq!(tracks_started(&events, 4), ["a", "b", "a", "b"]);
    drop(player);

    let (player, events) = Player::spawn(Box::new(MemoryOutput::new()));
    player.send(Command::SetRepeat(tonearm_engine::Repeat::One));
    player.send(Command::Load {
        queue: specs,
        start: 1,
        play: true,
    });
    assert_eq!(tracks_started(&events, 3), ["b", "b", "b"]);
    // Next still moves on (and wraps, since the queue repeats).
    player.send(Command::Next);
    let after: Vec<_> = tracks_started(&events, 4).into_iter().collect();
    assert!(after.contains(&"a".to_owned()), "{after:?}");
    drop(player);
}

#[test]
fn offline_queue_skips_once_and_keeps_available_samples_in_order() {
    struct Missing;
    impl tonearm_engine::StreamOpener for Missing {
        fn open(&self) -> tonearm_core::Result<Box<dyn tonearm_engine::StreamReader>> {
            Err(tonearm_core::Error::UnavailableOffline)
        }
        fn extension(&self) -> Option<String> {
            None
        }
        fn describe(&self) -> String {
            "Remote track".into()
        }
        fn unavailable_offline(&self) -> bool {
            true
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("available.flac");
    let samples = signal(4000, 2, 24, 44);
    write_flac(&path, 96_000, 24, 2, &samples);
    let ok = TrackSpec::file("-1", path);
    let missing = TrackSpec {
        id: "2".into(),
        source: TrackSource::Stream(std::sync::Arc::new(Missing)),
        start_ms: 0,
        album_id: None,
        loudness: tonearm_core::loudness::Loudness::default(),
        replay_gain: tonearm_core::loudness::ReplayGain::default(),
        end_ms: None,
    };
    for (queue, count, plays) in [
        (vec![ok.clone(), missing.clone(), ok, missing.clone()], 2, 2),
        (vec![missing], 1, 0),
    ] {
        let out = MemoryOutput::new();
        let (p, events) = Player::spawn(Box::new(out.clone()));
        p.send(Command::Load {
            queue,
            start: 0,
            play: true,
        });
        let mut notices = Vec::new();
        loop {
            match events.recv_timeout(Duration::from_secs(5)).unwrap() {
                Event::SkippedOffline(n) => notices.push(n),
                Event::Error { message, .. } => panic!("{message}"),
                Event::QueueEnded => break,
                _ => {}
            }
        }
        assert_eq!(notices, [count]);
        assert_eq!(out.log().int, samples.repeat(plays));
    }
}

#[test]
fn stations_open_only_when_selected_and_ignore_seek() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signal.flac");
    write_flac(&path, 48_000, 16, 2, &signal(48_000, 2, 16, 1));
    let live = std::sync::Arc::new(SlowOpener {
        live: true,
        bytes: std::fs::read(&path).unwrap(),
        delay: Duration::ZERO,
        opened: std::sync::Mutex::new(vec![]),
    });
    let out = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(out.clone()));
    let station = TrackSpec {
        id: "radio".into(),
        source: TrackSource::Stream(live.clone()),
        start_ms: 0,
        end_ms: None,
        album_id: None,
        loudness: tonearm_core::loudness::Loudness::default(),
        replay_gain: tonearm_core::loudness::ReplayGain::default(),
    };
    player.send(Command::Load {
        queue: vec![spec("file", path), station],
        start: 0,
        play: false,
    });
    // A seek on the file is a barrier after the preparer would have started.
    player.send(Command::Seek(500));
    while !matches!(
        events.recv_timeout(Duration::from_secs(2)).unwrap(),
        Event::Position { ms: 500 }
    ) {}
    assert!(live.opened.lock().unwrap().is_empty());
    player.send(Command::Jump(1));
    player.send(Command::Seek(500));
    player.send(Command::Play);
    let seen = until_ended(&events);
    assert_eq!(out.log().int, signal(48_000, 2, 16, 1));
    assert!(!seen.iter().any(|e| matches!(e, Event::Error { .. })));
    assert_eq!(live.opened.lock().unwrap().len(), 1);
}

#[test]
fn an_expired_provider_link_stops_once_and_leaves_the_queue_for_retry() {
    struct Expired;
    impl tonearm_engine::StreamOpener for Expired {
        fn open(&self) -> tonearm_core::Result<Box<dyn tonearm_engine::StreamReader>> {
            Err(tonearm_core::Error::ProviderUnavailable(
                "Link expired".into(),
            ))
        }
        fn extension(&self) -> Option<String> {
            None
        }
        fn describe(&self) -> String {
            "Provider".into()
        }
    }
    let spec = TrackSpec {
        id: "song".into(),
        source: TrackSource::Stream(std::sync::Arc::new(Expired)),
        start_ms: 0,
        end_ms: None,
        album_id: None,
        loudness: tonearm_core::loudness::Loudness::default(),
        replay_gain: tonearm_core::loudness::ReplayGain::default(),
    };
    let (player, events) = Player::spawn(Box::new(MemoryOutput::new()));
    player.send(Command::Load {
        queue: vec![spec; 10],
        start: 0,
        play: true,
    });
    for i in 0..2 {
        if i == 1 {
            player.send(Command::Play);
        }
        player.send(Command::Fence(i));
        let mut errors = vec![];
        loop {
            match events.recv_timeout(Duration::from_secs(2)).unwrap() {
                Event::Fence(_) => break,
                Event::Error { index, message } => errors.push((index, message)),
                Event::QueueEnded | Event::State(PlaybackState::Playing) => panic!("queue lost"),
                _ => {}
            }
        }
        assert_eq!(errors, vec![(Some(0), "Link expired".to_owned())]);
    }
}

#[test]
fn speculative_prefetch_is_beyond_the_gapless_decoder_and_cancelled_on_stop() {
    use std::sync::{Arc, mpsc};
    use tonearm_engine::StreamOpener;
    struct Speculative(mpsc::Sender<bool>);
    impl StreamOpener for Speculative {
        fn open(&self) -> tonearm_core::Result<Box<dyn tonearm_engine::StreamReader>> {
            panic!("prefetch must not open another decoder")
        }
        fn extension(&self) -> Option<String> {
            None
        }
        fn describe(&self) -> String {
            "unused".into()
        }
        fn prefetch(&self, active: &dyn Fn() -> bool) {
            self.0.send(active()).unwrap();
            while active() {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.0.send(false).unwrap();
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let mut queue = short_tracks(dir.path(), &["a", "b"]);
    let (tx, rx) = mpsc::channel();
    queue.push(TrackSpec {
        id: "c".into(),
        source: TrackSource::Stream(Arc::new(Speculative(tx))),
        start_ms: 0,
        end_ms: None,
        album_id: None,
        loudness: tonearm_core::loudness::Loudness::default(),
        replay_gain: tonearm_core::loudness::ReplayGain::default(),
    });
    let (player, _events) = Player::spawn(Box::new(MemoryOutput::new()));
    player.send(Command::Load {
        queue,
        start: 0,
        play: false,
    });
    assert!(rx.recv_timeout(Duration::from_secs(3)).unwrap());
    player.send(Command::Stop);
    assert!(!rx.recv_timeout(Duration::from_secs(3)).unwrap());
}
