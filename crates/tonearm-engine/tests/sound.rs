//! EQ, crossfeed and crossfade through the player into `MemoryOutput`.

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use tonearm_core::signal_path::{SignalPath, StageKind, StageStatus};
use tonearm_core::sound::{Band, BandKind, Crossfeed, EqPreset, SoundSettings, builtin_presets};
use tonearm_engine::testing::{signal, write_wav};
use tonearm_engine::{Command, Event, MemoryOutput, Player, TrackSpec};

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

fn last_path(events: &[Event]) -> SignalPath {
    events
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::SignalPath(p) => Some(p.clone()),
            _ => None,
        })
        .expect("a Signal Path")
}

fn play(path: &Path, settings: SoundSettings) -> (MemoryOutput, Vec<Event>) {
    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::SetSound(settings));
    player.send(Command::Load {
        queue: vec![TrackSpec::file("a", path)],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    (output, seen)
}

fn eq(name: &str, gain_db: f64, auto_headroom: bool) -> EqPreset {
    EqPreset {
        id: "user:test".into(),
        name: name.into(),
        preamp_db: 0.0,
        auto_headroom,
        graphic: false,
        bands: vec![Band {
            kind: BandKind::Peak,
            freq_hz: 1000.0,
            gain_db,
            q: 1.0,
        }],
    }
}

#[test]
fn an_inactive_chain_leaves_every_sample_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.wav");
    let samples = signal(20_000, 2, 24, 11);
    write_wav(&path, 96_000, 24, 2, &samples);
    for settings in [
        SoundSettings::default(),
        SoundSettings {
            eq: Some(builtin_presets()[0].clone()),
            crossfeed: Crossfeed::Off,
            ..SoundSettings::default()
        },
    ] {
        let (output, events) = play(&path, settings);
        assert_eq!(output.log().int, samples);
        let report = last_path(&events);
        assert!(
            report
                .stages
                .iter()
                .all(|s| s.kind != StageKind::Processing)
        );
    }
}

#[test]
fn an_active_chain_is_reported_and_changes_the_samples() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.wav");
    let samples = signal(20_000, 2, 16, 12);
    write_wav(&path, 44_100, 16, 2, &samples);
    let (output, events) = play(
        &path,
        SoundSettings {
            eq: Some(eq("Presence", 4.0, true)),
            crossfeed: Crossfeed::Medium,
            ..SoundSettings::default()
        },
    );
    assert_ne!(output.log().int, samples);
    assert_eq!(output.log().int.len(), samples.len());
    let stage = last_path(&events)
        .stages
        .into_iter()
        .find(|s| s.kind == StageKind::Processing)
        .expect("a Processing stage");
    assert_eq!(stage.status, StageStatus::Modified);
    assert!(
        stage
            .summary
            .starts_with("EQ: Presence (1 band, −4.0 dB preamp)"),
        "{}",
        stage.summary
    );
    assert!(
        stage
            .summary
            .contains(" · Crossfeed: Medium · Dither to 16-bit"),
        "{}",
        stage.summary
    );
}

#[test]
fn auto_headroom_protects_a_full_scale_sine_at_the_boost_frequency() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("headroom.wav");
    let samples: Vec<i32> = (0..48_000)
        .map(|frame| {
            let phase = std::f64::consts::TAU * 1280.0 * f64::from(frame) / 48_000.0;
            #[allow(clippy::cast_possible_truncation)]
            let value = (32_767.0 * phase.sin()).round() as i32;
            value
        })
        .collect();
    write_wav(&path, 48_000, 16, 1, &samples);
    let mut preset = eq("Headroom", 6.0, true);
    preset.bands[0].freq_hz = 1280.0;
    let (output, events) = play(
        &path,
        SoundSettings {
            eq: Some(preset),
            crossfeed: Crossfeed::Strong,
            ..SoundSettings::default()
        },
    );
    let stage = last_path(&events)
        .stages
        .into_iter()
        .find(|s| s.kind == StageKind::Processing)
        .unwrap();
    assert!(stage.summary.contains("−6.0 dB preamp"));
    assert!(!stage.summary.contains("Clipped"));
    assert!(!stage.summary.contains("Crossfeed"), "mono skips crossfeed");
    assert!(output.log().int.iter().any(|s| s.abs() > 32_000));
}

#[test]
fn clipping_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("loud.wav");
    let samples: Vec<i32> = (0..44_100 * 2)
        .map(|i| {
            let t = f64::from(i / 2) / 44_100.0;
            #[allow(clippy::cast_possible_truncation)]
            let v = (30_000.0 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin()) as i32;
            v
        })
        .collect();
    write_wav(&path, 44_100, 16, 2, &samples);
    let (_, events) = play(
        &path,
        SoundSettings {
            eq: Some(eq("Hot", 12.0, false)),
            crossfeed: Crossfeed::Off,
            ..SoundSettings::default()
        },
    );
    let summary = last_path(&events)
        .stages
        .into_iter()
        .find(|s| s.kind == StageKind::Processing)
        .unwrap()
        .summary;
    assert!(summary.ends_with(" · Clipped"), "{summary}");
}

fn sine_track(path: &Path, freq: f64, seconds: u32) {
    let rate = 48_000_u32;
    let samples: Vec<i32> = (0..rate * seconds)
        .flat_map(|i| {
            let t = f64::from(i) / f64::from(rate);
            #[allow(clippy::cast_possible_truncation)]
            let v = (16_000.0 * (2.0 * std::f64::consts::PI * freq * t).sin()) as i32;
            [v, v]
        })
        .collect();
    write_wav(path, rate, 16, 2, &samples);
}

fn play_two(a: TrackSpec, b: TrackSpec, fade: Option<u32>) -> (Vec<i32>, Vec<Event>) {
    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    player.send(Command::SetCrossfade(fade));
    player.send(Command::Load {
        queue: vec![a, b],
        start: 0,
        play: true,
    });
    let seen = until_ended(&events);
    (output.log().int, seen)
}

#[test]
fn crossfade_overlaps_tracks_at_a_steady_level() {
    let dir = tempfile::tempdir().unwrap();
    let (pa, pb) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
    sine_track(&pa, 1000.0, 4);
    sine_track(&pb, 1500.0, 4);
    let (out, events) = play_two(
        TrackSpec::file("a", &pa),
        TrackSpec::file("b", &pb),
        Some(1),
    );
    assert_eq!(
        out.len(),
        7 * 48_000 * 2,
        "one second of overlap, to the frame"
    );
    // Equal power: the level stays steady through the fade (50 ms windows, left channel).
    let left: Vec<f64> = out.iter().step_by(2).map(|v| f64::from(*v)).collect();
    let rms = |w: &[f64]| {
        (w.iter().map(|v| v * v).sum::<f64>() / f64::from(u32::try_from(w.len()).unwrap())).sqrt()
    };
    let reference = rms(&left[0..2400]);
    for w in left[48_000..48_000 * 6].as_chunks::<2400>().0 {
        let db = 20.0 * (rms(w) / reference).log10();
        assert!(db.abs() < 0.5, "{db} dB");
    }
    assert!(events.iter().any(|e| matches!(e, Event::SignalPath(p)
        if p.stages.iter().any(|s| s.summary.contains("Crossfade")))));
}

#[test]
fn same_album_and_format_changes_stay_gapless() {
    let dir = tempfile::tempdir().unwrap();
    let (pa, pb, pc) = (
        dir.path().join("a.wav"),
        dir.path().join("b.wav"),
        dir.path().join("c.wav"),
    );
    let a = signal(48_000 * 3, 2, 16, 1);
    let b = signal(48_000 * 3, 2, 16, 2);
    write_wav(&pa, 48_000, 16, 2, &a);
    write_wav(&pb, 48_000, 16, 2, &b);
    write_wav(&pc, 44_100, 16, 2, &signal(44_100 * 3, 2, 16, 3));
    let album = |id: &str, p: &Path| TrackSpec {
        album_id: Some("7".into()),
        ..TrackSpec::file(id, p)
    };
    let (out, _) = play_two(album("a", &pa), album("b", &pb), Some(1));
    assert_eq!(
        out,
        [a.clone(), b].concat(),
        "same album: bit-perfect and gapless"
    );
    let (out, _) = play_two(
        TrackSpec::file("a", &pa),
        TrackSpec::file("c", &pc),
        Some(1),
    );
    assert_eq!(
        out.len(),
        a.len() + 44_100 * 3 * 2,
        "different rate: no overlap"
    );
}

#[test]
fn normalization_selects_the_right_gain_on_gapless_album_changes() {
    use tonearm_core::loudness::{Normalization, NormalizationMode};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.wav");
    let samples = vec![12000; 48_000];
    write_wav(&path, 48000, 16, 2, &samples);
    let play = |mode| {
        let output = MemoryOutput::new();
        let (player, events) = Player::spawn(Box::new(output.clone()));
        player.send(Command::SetNormalization(Normalization {
            mode,
            ..Normalization::default()
        }));
        let queue = ["one", "one", "two"]
            .into_iter()
            .enumerate()
            .map(|(i, album)| {
                let mut track = TrackSpec::file(i.to_string(), &path);
                track.album_id = Some(album.to_owned());
                track.loudness.album_lufs = Some(-11.979);
                track.loudness.track_lufs = Some(-5.959);
                track.replay_gain.track_gain = Some(-3.0);
                track
            })
            .collect();
        player.send(Command::Load {
            queue,
            start: 0,
            play: true,
        });
        let seen = until_ended(&events);
        (output.log().int, seen)
    };

    let (unchanged, events) = play(NormalizationMode::Off);
    assert_eq!(unchanged, samples.repeat(3));
    assert!(
        last_path(&events)
            .stages
            .iter()
            .all(|s| s.kind != StageKind::Processing)
    );

    let (normalized, events) = play(NormalizationMode::Auto);
    assert_eq!(normalized.len(), samples.len() * 3);
    for (track, expected) in normalized
        .chunks_exact(samples.len())
        .zip([6000, 6000, 3000])
    {
        assert!(
            track.iter().all(|&s| (s - expected).abs() <= 2),
            "unexpected level for {expected}: {:?}",
            &track[..4]
        );
    }
    for text in [
        "Normalization: -6.02 dB (album, measured)",
        "Normalization: -12.04 dB (track, measured)",
    ] {
        assert!(events.iter().any(|e| matches!(e, Event::SignalPath(p) if p.stages.iter().any(|s| s.kind == StageKind::Processing && s.summary.contains(text)))), "missing {text}");
    }
}

#[test]
fn normalization_of_each_source_precedes_the_equal_power_mix() {
    use tonearm_core::loudness::{Normalization, NormalizationMode};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.wav");
    write_wav(&path, 48000, 16, 2, &vec![12000; 4 * 48000 * 2]);
    let output = MemoryOutput::new();
    let (player, events) = Player::spawn(Box::new(output.clone()));
    let mut a = TrackSpec::file("first", &path);
    let mut b = TrackSpec::file("second", &path);
    a.replay_gain.track_gain = Some(-6.021);
    b.replay_gain.track_gain = Some(-12.041);
    player.send(Command::SetNormalization(Normalization {
        mode: NormalizationMode::Track,
        ..Normalization::default()
    }));
    player.send(Command::SetCrossfade(Some(1)));
    player.send(Command::Load {
        queue: vec![a, b],
        start: 0,
        play: true,
    });
    until_ended(&events);
    let samples = output.log().int;
    // At halfway, the two source levels contribute (6000 + 3000) / sqrt(2).
    for (frame, expected) in [(0, 6000), (3 * 48000 + 24000, 6364), (4 * 48000, 3000)] {
        assert!(
            (samples[frame * 2] - expected).abs() <= 2,
            "frame {frame}: {}",
            samples[frame * 2]
        );
    }
}
