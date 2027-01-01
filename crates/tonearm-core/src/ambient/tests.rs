use super::*;
use serde_json::{Value, json};

#[test]
fn old_mixes_and_all_layer_presets_round_trip() {
    let v1: Mix = serde_json::from_value(json!({"ocean":71,"wind":32})).unwrap();
    assert_eq!(v1.settings, Settings::default());
    assert!(serde_json::to_value(v1).unwrap().get("settings").is_none());
    let groups = layer_presets();
    assert_eq!(groups.len(), 6);
    for (layer, list) in groups {
        assert_eq!(list.len(), 3);
        let mut sounds = Vec::new();
        for p in list {
            let sound = p.checked().unwrap().mix;
            let json = json!(sound);
            assert!(json[layer].as_u64().unwrap() > 0);
            assert_eq!(sound.levels().iter().filter(|&&v| v > 0).count(), 1);
            assert_eq!(serde_json::from_value::<Mix>(json).unwrap(), sound);
            let mut renderer = Renderer::new(sound, Format::HIGH).unwrap();
            let mut audio = [0; 2 * BLOCK];
            renderer.render(19 * BLOCK as u64, &mut audio);
            assert!(audio.iter().any(|&v| v != 0));
            assert!(!sounds.contains(&audio));
            sounds.push(audio);
        }
    }
}

#[test]
fn settings_and_nested_control_ranges_are_enforced() {
    for settings in [
        json!({"version":3}),
        json!({"quality":"maximum"}),
        json!({"sampleRate":192_001}),
        json!({"bitDepth":20}),
        json!({"wind":{"interval":1}}),
        json!({"wind":{"duration":21}}),
        json!({"ocean":{"strength":101}}),
        json!({"ocean":{"interval":31}}),
        json!({"rain":{"dripInterval":0}}),
        json!({"rain":{"surface":"unknown"}}),
        json!({"white":{"width":104}}),
        json!({"pink":{"lowCutHz":700,"highCutHz":690}}),
        json!({"brown":{"highCutHz":10}}),
        json!({"rain":{"typo":1}}),
    ] {
        let input = json!({"rain":55, "settings":settings});
        assert!(
            serde_json::from_value::<Mix>(input)
                .ok()
                .and_then(|m| m.validate().ok())
                .is_none(),
            "{settings}"
        );
    }
    let valid = json!({"quality":"hiRes","wind":{"environment":"trees"},"pink":{"colour":null}});
    let parsed: Settings = serde_json::from_value(valid.clone()).unwrap();
    assert_eq!(parsed.format(Format::HIGH).sample_rate, 96_000);
    assert_eq!(json!(parsed)["pink"]["colour"], Value::Null);
}

#[test]
fn all_quality_combinations_render_real_precision_after_unaligned_seeks() {
    let mut mix = Mix {
        ocean: 40,
        rain: 32,
        wind: 25,
        minutes: 360,
        ..Mix::default()
    };
    mix.settings.seed = u32::MAX;
    mix.settings.rain.drips = 80;
    mix.settings.rain.thunder = 70;
    mix.settings.wind.whistling = 35;
    for &sample_rate in RATES {
        for &bit_depth in DEPTHS {
            let format = Format {
                sample_rate,
                bit_depth,
            };
            let mut bytes = Wave::with_format(mix.clone(), format).unwrap();
            let header = if bytes.is_caf() { 68 } else { 44 };
            let frame = format.frames(mix.minutes) - u64::from(sample_rate);
            let aligned = (frame / BLOCK as u64) * BLOCK as u64;
            let offset = header + aligned * format.frame_bytes();
            let mut samples = [0; 2 * BLOCK];
            Renderer::new(mix.clone(), format)
                .unwrap()
                .render(aligned, &mut samples);
            let width = usize::from(bit_depth / 8);
            let pcm: Vec<_> = samples
                .into_iter()
                .flat_map(|x| x.to_le_bytes().into_iter().take(width))
                .collect();
            assert!(pcm.chunks_exact(width).any(|s| s[0] != 0));
            let mut part = [0; 999];
            bytes.seek(SeekFrom::Start(offset + 349)).unwrap();
            bytes.read_exact(&mut part).unwrap();
            assert_eq!(&pcm[349..1348], &part);
            bytes.seek(SeekFrom::End(-2)).unwrap();
            assert_eq!(bytes.read(&mut part).unwrap(), 2);
            assert_eq!(bytes.read(&mut part).unwrap(), 0);
        }
    }
}

#[test]
fn noise_width_seed_and_cutoffs_change_the_signal() {
    let mut mix = Mix {
        white: 70,
        ..Mix::default()
    };
    let samples = |m| {
        let mut data = [0; BLOCK * 2];
        Renderer::new(m, Format::HIGH).unwrap().render(0, &mut data);
        data
    };
    let stereo = samples(mix.clone());
    assert!(stereo.as_chunks::<2>().0.iter().any(|s| s[0] != s[1]));
    mix.settings.white.width = 0;
    let mono = samples(mix.clone());
    assert!(mono.as_chunks::<2>().0.iter().all(|s| s[0] == s[1]));
    mix.settings.seed = 187;
    let seeded = samples(mix.clone());
    assert_ne!(mono, seeded);
    mix.settings.white.high_cut_hz = 420;
    let filtered = samples(mix);
    let roughness = |data: [i32; BLOCK * 2]| {
        data.windows(2)
            .map(|p| i64::from(p[0] - p[1]).pow(2))
            .sum::<i64>()
    };
    assert!(roughness(filtered) < roughness(seeded) / 4);
}

#[test]
fn receiver_quality_respects_the_length_and_target() {
    let mut mix = Mix::presets()[3].1.clone();
    mix.settings.quality = Quality::Ultra;
    for minutes in [1, 60, 90, 120, 240, 360] {
        mix.minutes = minutes;
        assert_eq!(mix.receiver_format(None, None, false), Format::STANDARD);
        assert_eq!(
            mix.receiver_format(Some(192_000), Some(24), true),
            Format::STANDARD
        );
        let receiver = mix.receiver_format(Some(192_000), Some(24), false);
        assert!(receiver.fits_wav(minutes));
        assert!(receiver.sample_rate <= 192_000 && receiver.bit_depth <= 24);
        if minutes == 1 {
            assert_eq!(receiver.sample_rate, 192_000);
        }
        if minutes == 360 {
            assert_eq!(receiver, Format::STANDARD);
        }
    }
}

#[test]
fn weather_controls_change_their_own_events() {
    // Compare the same seed at the same times. Small, sparse windows catch
    // both short drops and slower changes in the gust and surf envelopes.
    fn changed_windows(before: &Mix, after: &Mix) -> usize {
        let mut a = Renderer::new(before.clone(), Format::STANDARD).unwrap();
        let mut b = Renderer::new(after.clone(), Format::STANDARD).unwrap();
        let mut left = [0; 2 * BLOCK];
        let mut right = [0; 2 * BLOCK];
        (0..160)
            .filter(|i| {
                let frame = i * 16 * BLOCK as u64;
                a.render(frame, &mut left);
                b.render(frame, &mut right);
                left != right
            })
            .count()
    }
    let presets = Mix::presets();
    let beach = presets[3].1.clone();
    let mut fast = beach.clone();
    fast.settings.ocean.interval = 5;
    assert!(changed_windows(&beach, &fast) > 0);
    let mut foamy = fast.clone();
    foamy.settings.ocean.foam = 100;
    assert!(changed_windows(&fast, &foamy) > 0);

    let rain = presets[4].1.clone();
    let mut drippy = rain.clone();
    drippy.settings.rain.drips = 80;
    drippy.settings.rain.drip_interval = 2;
    assert!((1..80).contains(&changed_windows(&rain, &drippy)));
    let mut heavy = rain.clone();
    heavy.settings.rain.intensity = 92;
    assert_eq!(changed_windows(&rain, &heavy), 160);

    let wind = presets[5].1.clone();
    let mut sharp = wind.clone();
    sharp.settings.wind.swell = 5;
    assert!(changed_windows(&wind, &sharp) > 0);
    let mut frequent = sharp.clone();
    frequent.settings.wind.interval = 3;
    assert!(changed_windows(&sharp, &frequent) > 0);
}

#[test]
fn turning_off_surf_rain_and_gusts_leaves_no_residual_noise() {
    let presets = Mix::presets();
    let mut ocean = presets[3].1.clone();
    ocean.settings.ocean.strength = 0;
    let mut rain = presets[4].1.clone();
    rain.settings.rain.intensity = 0;
    let mut wind = presets[5].1.clone();
    wind.settings.wind.strength = 0;
    wind.settings.wind.gust_strength = 0;
    for mix in [ocean, rain, wind] {
        let mut renderer = Renderer::new(mix, Format::HIGH).unwrap();
        for second in 0..15 {
            let mut pcm = [0; 2 * BLOCK];
            renderer.render(second * 48_000, &mut pcm);
            assert!(pcm.iter().all(|&v| v == 0));
        }
    }
}
