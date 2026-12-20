use super::*;
use effect::Lamp;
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
    light.delay_ms = 250;
    let input = frame(0, 0.0);
    let wanted = Some((&light, &input));
    assert_eq!(lamp.tick(0, wanted), Some(Command::Status));
    lamp.capture(Snapshot {
        on_off: 1,
        brightness: 30,
        color: GREEN,
        color_tem_in_kelvin: 0,
    });
    assert_eq!(lamp.tick(125, wanted), None);
    assert_eq!(lamp.tick(250, wanted), Some(Command::Color(RED, 0)));
    assert_eq!(lamp.tick(374, wanted), None);
    assert_eq!(lamp.tick(375, wanted), Some(Command::Brightness(60)));
    assert_eq!(lamp.tick(500, Some((&light, &frame(500, 1.0)))), None);
    assert_eq!(lamp.tick(625, None), Some(Command::Color(GREEN, 0)));
    assert_eq!(lamp.tick(750, None), Some(Command::Brightness(30)));
    assert_eq!(lamp.tick(875, None), None);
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
        lamp.tick(125, sample);
        let Some(Command::Brightness(value)) = lamp.tick(250, Some((&entry, &frame(250, 1.0))))
        else {
            panic!("expected an attack")
        };
        entry.delay_ms = 500;
        assert_eq!(lamp.tick(375, Some((&entry, &quiet))), None);
        assert_eq!(lamp.tick(875, Some((&entry, &frame(50_000, 1.0)))), None);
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
    lamp.drive(125, sample, |_| false);
    assert!(lamp.error.is_some());
    let mut commands = Vec::new();
    lamp.drive(250, sample, |cmd| {
        commands.push(cmd);
        true
    });
    assert_eq!(commands, [Command::Color(RED, 0)]);
    assert!(lamp.error.is_none());
    for tick in 3..=6 {
        lamp.drive(125 * tick, None, |cmd| {
            commands.push(cmd);
            false
        });
    }
    assert!(lamp.finished());
    assert_eq!(commands[1..], [Command::Color(GREEN, 0); 3]);
}
