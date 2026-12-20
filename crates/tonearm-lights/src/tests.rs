use super::*;
use effect::{Lamp, STEP_MS as S};
use protocol::{Command, Reply, Rgb, Snapshot, parse};

const IP: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 43);
const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };
const GREEN: Rgb = Rgb { r: 0, g: 255, b: 0 };

pub(crate) fn light(address: Ipv4Addr) -> Light {
    Light {
        address,
        name: "Floor lamp".into(),
        target: "local".into(),
        mode: Mode::Reactive,
        smoothing: 0,
        delay_ms: 0,
        brightness: 60,
    }
}

pub(crate) fn frame(position_ms: u64, energy: f32) -> Frame {
    Frame {
        track: 9,
        position_ms,
        color: Some("#700000".into()),
        levels: Some(Levels {
            bass: energy,
            loudness: energy,
            pulse: None,
        }),
    }
}

#[test]
fn settings_round_trip_and_bad_edits_leave_them_intact() {
    let dir = tempfile::tempdir().unwrap();
    let setup = Hub::new(dir.path());
    let mut entry = light(IP);
    let mut disabled = light(Ipv4Addr::new(10, 0, 1, 16));
    disabled.mode = Mode::Off;
    disabled.target = "direct".into();
    let saved = vec![entry.clone(), disabled];
    setup.save(saved.clone()).unwrap();
    assert_eq!(setup.targets(), BTreeMap::from([("local".into(), true)]));
    assert!(setup.save(vec![entry.clone(), entry.clone()]).is_err());
    entry.delay_ms = 3001;
    assert!(setup.save(vec![entry]).is_err());
    for ip in [
        "127.0.0.1",
        "224.0.0.1",
        "8.8.8.8",
        "169.254.1.1",
        "10.0.0.255",
    ] {
        assert!(setup.save(vec![light(ip.parse().unwrap())]).is_err());
    }
    assert_eq!(setup.status().lights, saved);
    assert_eq!(Hub::new(dir.path()).status().lights, saved);
    assert!(setup.worker.lock().unwrap().is_none());
    std::fs::write(&setup.path, b"invalid").unwrap();
    let damaged = Hub::new(dir.path());
    assert!(damaged.status().error.is_some());
    assert!(damaged.targets().is_empty());
}

#[test]
fn discovery_verifies_the_sender_and_requires_a_complete_status() {
    let scan =
        br#"{"msg":{"cmd":"scan","data":{"ip":"192.168.4.43","sku":"H6076","device":"01:23"}}}"#;
    assert!(
        matches!(parse(IP,scan),Some(Reply::Found(f)) if f.model == "H6076" && f.address == IP)
    );
    assert!(parse(Ipv4Addr::new(192, 168, 4, 44), scan).is_none());
    for malformed in [
        br#"{"msg":{"cmd":"devStatus","data":{"onOff":0}}}"#.as_slice(),
        br#"{"msg":{"cmd":"devStatus","data":{"onOff":1,"brightness":105,"color":{"r":0,"g":0,"b":0}}}}"#,
        br#"{"msg":{"cmd":"turn","data":{"value":1}}}"#,
    ] {
        assert!(parse(IP,malformed).is_none());
    }
}

#[test]
fn no_status_means_no_writes_and_bounded_retries() {
    let mut lamp = Lamp::default();
    let light = light(IP);
    let frame = frame(0, 0.3);
    let mut count = 0;
    for at in 0..15_000 {
        if let Some(command) = lamp.tick(at, Some((&light, &frame))) {
            assert_eq!(command, Command::Status);
            count += 1;
        }
    }
    assert_eq!(count, 3);
    assert!(lamp.error.is_some());
    assert!(lamp.restore().is_none());
}

#[test]
fn ambient_delays_then_holds_an_artwork_color_and_restores_rgb() {
    let mut lamp = Lamp::default();
    let mut light = light(IP);
    light.mode = Mode::Ambient;
    light.delay_ms = u16::try_from(2 * S).unwrap();
    let input = frame(0, 0.0);
    let wanted = Some((&light, &input));
    assert_eq!(lamp.tick(0, wanted), Some(Command::Status));
    lamp.capture(Snapshot {
        on_off: 1,
        brightness: 30,
        color: GREEN,
        color_tem_in_kelvin: 0,
    });
    assert_eq!(lamp.tick(S, wanted), None);
    assert_eq!(lamp.tick(2 * S, wanted), Some(Command::Color(RED, 0)));
    assert_eq!(lamp.tick(3 * S - 1, wanted), None);
    assert_eq!(lamp.tick(3 * S, wanted), Some(Command::Brightness(60)));
    assert_eq!(lamp.tick(4 * S, Some((&light, &frame(4 * S, 1.0)))), None);
    assert_eq!(lamp.tick(5 * S, None), Some(Command::Color(GREEN, 0)));
    assert_eq!(lamp.tick(6 * S, None), Some(Command::Brightness(30)));
    assert_eq!(lamp.tick(7 * S, None), None);
    assert!(lamp.finished());
}

#[test]
fn smoothing_attenuates_a_bass_attack_and_seek_discards_delayed_frames() {
    let reaction = |smoothing| {
        let mut lamp = Lamp::default();
        let mut entry = light(IP);
        entry.smoothing = smoothing;
        let quiet = frame(0, 0.0);
        let sample = Some((&entry, &quiet));
        assert_eq!(lamp.tick(0, sample), Some(Command::Status));
        lamp.capture(Snapshot {
            on_off: 1,
            brightness: 11,
            color: RED,
            color_tem_in_kelvin: 0,
        });
        lamp.tick(S, sample);
        let Some(Command::Brightness(value)) = lamp.tick(2 * S, Some((&entry, &frame(2 * S, 1.0))))
        else {
            panic!("expected an attack")
        };
        entry.delay_ms = 500;
        assert_eq!(lamp.tick(3 * S, Some((&entry, &quiet))), None);
        assert_eq!(
            lamp.tick(3 * S + 500, Some((&entry, &frame(50_000, 1.0)))),
            None
        );
        value
    };
    assert_eq!(reaction(0), 60);
    assert!(reaction(100) < 20);
}

#[test]
fn failed_send_retries_and_restore_eventually_releases_the_socket() {
    let mut lamp = Lamp::default();
    let mut entry = light(IP);
    entry.mode = Mode::Ambient;
    let input = frame(0, 0.0);
    let sample = Some((&entry, &input));
    lamp.drive(0, sample, |_| true);
    lamp.capture(Snapshot {
        on_off: 1,
        brightness: 60,
        color: GREEN,
        color_tem_in_kelvin: 0,
    });
    lamp.drive(S, sample, |_| false);
    assert!(lamp.error.is_some());
    let mut commands = Vec::new();
    lamp.drive(2 * S, sample, |cmd| {
        commands.push(cmd);
        true
    });
    assert_eq!(commands, [Command::Color(RED, 0)]);
    assert!(lamp.error.is_none());
    for tick in 3..=6 {
        lamp.drive(S * tick, None, |cmd| {
            commands.push(cmd);
            false
        });
    }
    assert!(lamp.finished());
    assert_eq!(commands[1..], [Command::Color(GREEN, 0); 3]);
}

#[test]
fn loud_music_still_uses_most_of_the_brightness_range() {
    // Mastered music keeps bass within the top fifth of the meter's range.
    let mut lamp = Lamp::default();
    let entry = light(IP);
    let quiet = frame(0, 0.75);
    assert_eq!(lamp.tick(0, Some((&entry, &quiet))), Some(Command::Status));
    lamp.capture(Snapshot {
        on_off: 1,
        brightness: 30,
        color: RED,
        color_tem_in_kelvin: 0,
    });
    let mut seen = Vec::new();
    for step in 1..=40 {
        let energy = if step % 4 == 0 { 0.9 } else { 0.75 };
        let now = step * S;
        if let Some(Command::Brightness(v)) = lamp.tick(now, Some((&entry, &frame(now, energy)))) {
            seen.push(v);
        }
    }
    let late = &seen[seen.len() / 2..];
    let (low, high) = (late.iter().min().unwrap(), late.iter().max().unwrap());
    assert!(*high >= 55, "hits reach near full brightness: {seen:?}");
    assert!(*low <= 15, "gaps between hits fall dark: {seen:?}");
}

#[test]
fn music_flashes_on_the_beat_and_falls_away_between_beats() {
    let mut lamp = Lamp::default();
    let entry = light(IP);
    let at = |position_ms: u64, beat: f32| {
        let mut input = frame(position_ms, 0.8);
        if let Some(levels) = &mut input.levels {
            levels.pulse = Some(tonearm_core::pulse::Pulse {
                hit: beat,
                beat,
                confidence: 0.5,
            });
        }
        input
    };
    let quiet = at(0, 0.0);
    assert_eq!(lamp.tick(0, Some((&entry, &quiet))), Some(Command::Status));
    lamp.capture(Snapshot {
        on_off: 1,
        brightness: 30,
        color: RED,
        color_tem_in_kelvin: 0,
    });
    // A loud but steady passage stays dim: brightness follows beats, not level.
    let mut values = Vec::new();
    for step in 1..=12 {
        let now = step * S;
        let beat = if step % 4 == 0 { 1.0 } else { 0.0 };
        if let Some(Command::Brightness(v)) = lamp.tick(now, Some((&entry, &at(now, beat)))) {
            values.push((step, v));
        }
    }
    let on_beat = values.iter().filter(|(s, _)| s % 4 == 0).map(|&(_, v)| v);
    let between = values.iter().filter(|(s, _)| s % 4 == 2).map(|&(_, v)| v);
    assert!(on_beat.clone().all(|v| v >= 55), "{values:?}");
    assert!(between.clone().all(|v| v <= 20), "{values:?}");
}
