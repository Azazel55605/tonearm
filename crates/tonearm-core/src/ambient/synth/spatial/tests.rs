use super::*;
use crate::ambient::{Format, Layout, Renderer, catalogue::Binaural, soundscapes};
use serde_json::json;

fn noise() -> Mix {
    Mix {
        white: 64,
        ..Mix::default()
    }
}

#[test]
fn editable_scenes_round_trip_and_old_mixes_stay_compact() {
    let list = soundscapes();
    assert_eq!(list.len(), 16);
    let mut names = std::collections::HashSet::new();
    for preset in list {
        assert!(names.insert(preset.name.clone()));
        let mut mix = preset.checked().unwrap().mix;
        assert!(mix.active_layers() > 1);
        assert_eq!(mix.channels(), 8);
        mix.settings.scene.layout = Layout::Surround51;
        let saved = json!(mix);
        assert_eq!(saved["settings"]["scene"]["layout"], "surround51");
        let restored = serde_json::from_value::<Mix>(saved).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored, mix);
        assert_eq!(restored.channels(), 6);
    }

    let legacy = noise();
    let mut v = json!(legacy);
    assert!(v.get("settings").is_none());
    v["settings"] = json!({"scene": {}});
    assert_eq!(serde_json::from_value::<Mix>(v).unwrap(), legacy);
    for scene in [
        json!({"layout":"surround91"}),
        json!({"room":"outdoors"}),
        json!({"period":14}),
        json!({"period":601}),
        json!({"reverb":101}),
        json!({"evolution":101}),
        json!({"positions":{"misspelt":{}}}),
        json!({"positions":{"white":{"azimuth":-181}}}),
        json!({"positions":{"ocean":{"motion":101}}}),
        json!({"positions":{"wind":{"distance":101}}}),
        json!({"positions":{"binaural":{"azimuth":1}}}),
    ] {
        let v = json!({"white":35,"settings":{"scene":scene}});
        assert!(
            !serde_json::from_value::<Mix>(v).is_ok_and(|m| m.validate().is_ok()),
            "{scene}"
        );
    }
}

#[test]
fn pairwise_pan_keeps_power_around_the_whole_ring_and_never_uses_lfe() {
    for angle in -280..=280 {
        for channels in [6, 8] {
            let gains = speakers(f64::from(angle), channels);
            assert_eq!(gains[3].to_bits(), 0);
            assert!((gains.map(|g| g * g).iter().sum::<f64>() - 1.).abs() < 1e-12);
        }
    }
    for (angle, index) in [(-150., 4), (150., 5), (-90., 6), (90., 7)] {
        assert!(speakers(angle, 8)[index] > 0.999);
    }
    for (angle, index) in [(-110., 4), (-30., 0), (0., 2), (30., 1), (110., 5)] {
        assert!(speakers(angle, 6)[index] > 0.999);
    }
}

#[test]
fn a_single_sound_fills_all_eight_speakers_and_seeks_identically() {
    let mut mix = noise();
    mix.settings.scene.layout = Layout::Auto;
    let mut renderer = Renderer::new(mix.clone(), Format::STANDARD).unwrap();
    let mut pcm = [0; BLOCK * 8];
    let last = 206 * BLOCK as u64;
    for block in 200..=206 {
        renderer.render_71(block * BLOCK as u64, &mut pcm);
    }
    for speaker in 0..8 {
        assert!(
            pcm.iter().skip(speaker).step_by(8).any(|s| *s != 0),
            "speaker {speaker}"
        );
    }
    for (back, side) in [(4, 6), (5, 7)] {
        assert!(
            pcm.as_chunks::<8>()
                .0
                .iter()
                .any(|frame| frame[back] != frame[side])
        );
    }
    let mut sought = [0; BLOCK * 8];
    Renderer::new(mix, Format::STANDARD)
        .unwrap()
        .render_71(last, &mut sought);
    assert_eq!(sought, pcm);
}

#[test]
fn layer_position_and_distance_reach_the_rendered_channels() {
    for (angle, left, right) in [(-90, 0, 1), (90, 1, 0)] {
        let mut m = noise();
        m.settings.scene.positions.white.azimuth = angle;
        let mut stereo = [[0.; BLOCK]; 2];
        Bus::default().render(&m, 48_000, 0, &mut stereo);
        let power = |data: &Plane| data.iter().map(|x| x * x).sum::<f64>();
        let near = power(&stereo[left]);
        assert!(near > 0.01 && power(&stereo[right]) < 1e-9);
        let mut surround: Box<[Plane; 6]> =
            vec![[0.; BLOCK]; 6].into_boxed_slice().try_into().unwrap();
        Bus::default().render(&m, 48_000, 0, &mut surround);
        assert!(power(&surround[4 + left]) > power(&surround[left]));
        assert!(power(&surround[4 + right]) < 1e-9);
        m.settings.scene.positions.white.distance = 100;
        let mut far = [[0.; BLOCK]; 2];
        Bus::default().render(&m, 48_000, 0, &mut far);
        assert!(power(&far[left]) < near * 0.25);
    }
}

#[test]
fn evolution_and_motion_are_independent_and_leave_binaural_dry() {
    let mut scene = Soundscape {
        evolution: 100,
        room: Room::Hall,
        ..Soundscape::default()
    };
    let changes = |scene: &Soundscape, pos| {
        let a = location(scene, pos, 74, 0.);
        let b = location(scene, pos, 74, 30.);
        ((b.0 - a.0).abs(), (b.1 - a.1).abs())
    };
    let (pan, gain) = changes(&scene, Position::default());
    assert!(pan < 1e-12 && gain > 0.01);
    scene.evolution = 0;
    let (pan, gain) = changes(
        &scene,
        Position {
            motion: 100,
            ..Position::default()
        },
    );
    assert!(pan > 1. && gain < 1e-12);

    let mut m = Mix::default();
    m.settings.layers.binaural = Some(Binaural::default());
    let mut reference = [0; BLOCK * 2];
    let frame = BLOCK as u64 * 112;
    Renderer::new(m.clone(), Format::HIGH)
        .unwrap()
        .render(frame, &mut reference);
    assert!(reference.iter().any(|v| *v != 0));
    m.settings.scene = Soundscape {
        evolution: 100,
        reverb: 100,
        layout: Layout::Surround51,
        ..scene
    };
    let mut surround = [0; BLOCK * 6];
    Renderer::new(m, Format::HIGH)
        .unwrap()
        .render_surround(frame, &mut surround);
    for ([l, r], block) in reference
        .as_chunks::<2>()
        .0
        .iter()
        .zip(surround.as_chunks::<6>().0)
    {
        assert_eq!(*block, [*l, *r, 0, 0, 0, 0]);
    }
}

#[test]
fn rooms_leave_finite_tails_and_subwoofer_rejects_treble() {
    let tail = |room| {
        let mut history = History::default();
        history.prepare(
            48_000,
            &Soundscape {
                room,
                ..Soundscape::default()
            },
            false,
        );
        let mut impulse = [0.; BLOCK];
        impulse[0] = 1.;
        let mut last = 0;
        for i in 0..140 {
            let mut wet = [[0.; BLOCK]; 2];
            history.apply(&impulse, &mut wet, 1., false);
            if wet[0].iter().any(|s| s.abs() > 1e-9) {
                last = i;
            }
            impulse[0] = 0.;
        }
        last
    };
    assert_eq!(tail(Room::Dry), 0);
    assert!((15..20).contains(&tail(Room::Studio)));
    assert!((65..76).contains(&tail(Room::Hall)));
    assert!((105..122).contains(&tail(Room::Cavern)));

    let level = |freq: f64| {
        let mut history = History::default();
        history.prepare(48_000, &Soundscape::default(), true);
        let mut out: Box<[Plane; 6]> = vec![[0.; BLOCK]; 6].into_boxed_slice().try_into().unwrap();
        for i in 0..8 {
            let sine =
                std::array::from_fn(|j| (TAU * (i * BLOCK + j) as f64 * freq / 48_000.).sin());
            history.apply(&sine, &mut out, 0., false);
        }
        out[3].iter().copied().fold(0., f64::max)
    };
    assert!(level(50.) > 0.18);
    assert!(level(900.) < 0.0001);
}

#[test]
fn continuous_and_seeked_moving_room_samples_match() {
    let mut m = noise();
    m.settings.scene.room = Room::Cavern;
    m.settings.scene.evolution = 93;
    m.settings.scene.positions.white.motion = 80;
    for sample_rate in [44_100, 48_000] {
        let format = Format {
            sample_rate,
            ..Format::HIGH
        };
        let mut renderer = Renderer::new(m.clone(), format).unwrap();
        let mut expected = [0; BLOCK * 6];
        let mut stereo = Renderer::new(m.clone(), format).unwrap();
        let mut expected_pair = [0; BLOCK * 2];
        for k in 0..=135 {
            renderer.render_surround(k * BLOCK as u64, &mut expected);
            stereo.render(k * BLOCK as u64, &mut expected_pair);
        }
        let mut actual = [0; BLOCK * 6];
        let mut actual_pair = [0; BLOCK * 2];
        let at = 135 * BLOCK as u64;
        Renderer::new(m.clone(), format)
            .unwrap()
            .render_surround(at, &mut actual);
        Renderer::new(m.clone(), format)
            .unwrap()
            .render(at, &mut actual_pair);
        assert_eq!(expected_pair, actual_pair);
        assert_eq!(expected, actual);
    }
}
