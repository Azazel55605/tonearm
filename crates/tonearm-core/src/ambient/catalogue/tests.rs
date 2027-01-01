use super::{Mix, sounds, starters};
use crate::ambient::{BLOCK, Format, Renderer, Wave};
use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom};

fn recipe(id: &str, values: &Value) -> Mix {
    let v = json!({"settings":{"layers":{id:values}}});
    let mix = serde_json::from_value::<Mix>(v).unwrap();
    mix.validate().unwrap();
    mix
}

fn samples(mix: &Mix) -> Vec<i32> {
    let mut r = Renderer::new(mix.clone(), Format::HIGH).unwrap();
    let mut data = [0; BLOCK * 2];
    let mut excerpt = Vec::new();
    for frame in (0..256).step_by(5) {
        r.render(frame * BLOCK as u64, &mut data);
        excerpt.extend(data.into_iter().step_by(8));
    }
    excerpt
}

#[test]
fn catalogue_has_playable_unique_sounds_presets_and_controls() {
    let sounds = sounds();
    assert_eq!(sounds.len(), 28);
    let mut ids = std::collections::BTreeSet::new();
    let mut rendered = Vec::new();
    for (sound, (name, mix)) in sounds.iter().zip(starters()) {
        assert_eq!(sound.name, name);
        assert!(ids.insert(sound.id));
        assert_eq!(sound.headphones, sound.id == "binaural");
        let desc = json!(sound);
        let values = &desc["defaults"];
        assert_eq!(recipe(sound.id, &json!({})), mix);
        assert_eq!(recipe(sound.id, values), mix);
        let mut stored = json!(mix)["settings"]["layers"][sound.id].take();
        if sound.id == "space" {
            assert!(stored.get("style").is_none());
            stored["style"] = json!("hybrid");
        }
        assert_eq!(stored, *values);
        assert_eq!(values.as_object().unwrap().len(), sound.controls.len() + 1);
        let pcm = samples(&mix);
        assert!(pcm.iter().any(|s| s.unsigned_abs() > 1000), "{name} silent");
        assert!(!rendered.contains(&pcm), "{name} duplicates another sound");
        rendered.push(pcm);

        let mut presets = Vec::new();
        for preset in desc["presets"].as_array().unwrap() {
            let sound = recipe(sound.id, &preset["values"]);
            assert_ne!(sound, mix);
            assert!(!presets.contains(&sound));
            presets.push(sound);
        }
        assert_eq!(presets.len(), 3);
        for c in desc["controls"].as_array().unwrap() {
            let key = c["key"].as_str().unwrap();
            assert!(values.get(key).is_some());
            match c["kind"].as_str().unwrap() {
                "amount" => {
                    let min = c["min"].as_u64().unwrap();
                    let max = c["max"].as_u64().unwrap();
                    assert!(min < max && (min..=max).contains(&values[key].as_u64().unwrap()));
                    for v in [min, max] {
                        recipe(sound.id, &json!({key:v}));
                    }
                    let v = json!({"settings":{"layers":{(sound.id):{key:max+1}}}});
                    assert!(
                        serde_json::from_value::<Mix>(v)
                            .unwrap()
                            .validate()
                            .is_err(),
                        "{name} {key}"
                    );
                }
                "choice" => {
                    let options = c["options"].as_array().unwrap();
                    assert!(options.iter().any(|pair| pair[0] == values[key]));
                    for v in options {
                        recipe(sound.id, &json!({key:v[0]}));
                    }
                }
                _ => panic!("missing editor for {key}"),
            }
        }
    }
}

#[test]
fn partial_mixes_keep_muted_settings_and_reject_invalid_recipes() {
    for layers in [
        json!({"forest":{"level":0}}),
        json!({"unknown":{"level":20}}),
        json!({"fireplace":{"level":101}}),
        json!({"forest":{"time":"midnight"}}),
        json!({"binaural":{"beat":0}}),
        json!({"space":{"style":"unknown"}}),
        json!({"fan":{"blades":1}}),
        json!({"cave":{"interval":0}}),
        json!({"rain":{"intensity":25}}),
        json!({"car":{"settingThatDoesNotExist":12}}),
    ] {
        let v = json!({"settings":{"layers":layers}});
        assert!(
            serde_json::from_value::<Mix>(v)
                .ok()
                .and_then(|m| m.validate().ok())
                .is_none(),
            "{layers}"
        );
    }
    let old = Mix::presets()[4].1.clone();
    let mut m = old.clone();
    m.settings.layers.forest = Some(super::Forest {
        level: 0,
        birds: 64,
        ..super::Forest::default()
    });
    m.validate().unwrap();
    assert_eq!(samples(&m), samples(&old));
    assert_eq!(json!(m)["settings"]["layers"]["forest"]["birds"], 64);
    assert!(json!(old).get("settings").is_none());
    m.settings.layers = super::Layers::default();
    m.settings.seed = 57;
    assert!(json!(m)["settings"].get("layers").is_none());
}

#[test]
fn all_layers_seek_deterministically_at_high_rates() {
    let mut layers = json!({});
    for sound in sounds() {
        layers[sound.id] = json!({"level":75});
    }
    let v = json!({"minutes":360,"white":18,"pink":75,"brown":50,"ocean":91,"rain":58,"wind":44,
        "settings":{"layers":layers,"seed":u32::MAX}});
    let mix: Mix = serde_json::from_value(v).unwrap();
    assert_eq!(mix.settings.layers.total(), 28 * 75);
    for f in [
        Format::STANDARD,
        Format {
            sample_rate: 384_000,
            bit_depth: 32,
        },
    ] {
        let mut source = Wave::with_format(mix.clone(), f).unwrap();
        let mut data = [0; 16000];
        source.seek(SeekFrom::End(-16_000)).unwrap();
        source.read_exact(&mut data).unwrap();
        let mut range = [0; 4801];
        source.seek(SeekFrom::End(-12_121)).unwrap();
        source.read_exact(&mut range).unwrap();
        assert_eq!(&data[3879..8680], &range);
        assert!(range.iter().any(|v| *v != 0));
    }
}

#[test]
fn additional_layers_participate_in_the_same_gain_normalisation() {
    let forest = recipe("forest", &json!({"level":100}));
    let rain = Mix {
        rain: 100,
        ..Mix::default()
    };
    let both = Mix {
        rain: 100,
        ..forest.clone()
    };
    let blended = samples(&both);
    for ((a, b), c) in samples(&rain).iter().zip(samples(&forest)).zip(&blended) {
        // Two sounds at full level add up by power.
        let sum = f64::from(a + b) * std::f64::consts::FRAC_1_SQRT_2;
        assert!((sum - f64::from(*c)).abs() <= 2.);
    }
    let mut variation = both;
    variation.settings.seed = 12;
    assert_ne!(samples(&variation), blended);
}

#[test]
fn binaural_tones_keep_each_ear_at_the_selected_frequency() {
    for rate in [44_100, 96_000, 384_000] {
        let mix = recipe("binaural", &json!({"carrier":207,"beat":13}));
        let mut renderer = Renderer::new(
            mix,
            Format {
                sample_rate: rate,
                bit_depth: 24,
            },
        )
        .unwrap();
        let mut pcm = [0; 2 * BLOCK];
        let mut previous = [0; 2];
        let mut count = [0; 2];
        for frame in (0..rate).step_by(BLOCK) {
            renderer.render(u64::from(frame), &mut pcm);
            for pair in pcm.as_chunks::<2>().0.iter().take((rate - frame) as usize) {
                for ch in 0..2 {
                    if previous[ch] <= 0 && pair[ch] > 0 {
                        count[ch] += 1;
                    }
                    previous[ch] = pair[ch];
                }
            }
        }
        assert_eq!(count, [207, 220]);
    }
}

// Relative power in the first difference distinguishes progressively
// brighter noise from the more correlated midrange of green noise.
fn brightness(m: &Mix) -> f64 {
    brightness_from(m, 200)
}

fn brightness_from(m: &Mix, start: u64) -> f64 {
    let mut renderer = Renderer::new(m.clone(), Format::HIGH).unwrap();
    let mut energy = 0.;
    let mut delta = 0.;
    let mut last = 0.;
    for k in start..start + 96 {
        let mut pcm = [0; 2 * BLOCK];
        renderer.render(k * BLOCK as u64, &mut pcm);
        for &[s, _] in pcm.as_chunks::<2>().0 {
            let x = f64::from(s);
            energy += x * x;
            delta += (x - last).powi(2);
            last = x;
        }
    }
    delta / energy
}

#[test]
fn coloured_noise_spectra_remain_distinct() {
    let low = brightness(&recipe("green", &json!({"centre":300})));
    let high = brightness(&recipe("green", &json!({"centre":1350})));
    let white = brightness(&Mix::presets()[0].1);
    let blue = brightness(&recipe("blue", &json!({})));
    let violet = brightness(&recipe("violet", &json!({})));
    assert!(low < high && high < white && white < blue && blue < violet);
    assert!((2.9..3.1).contains(&violet));
}

#[test]
fn deep_space_preserves_old_snapshot_ids_and_exposes_all_styles() {
    // Both the server track key and the device snapshot depend on these
    // exact bytes. Existing recipes use Hybrid without adding a field.
    let old = r#"{"level":37,"depth":76,"shimmer":22,"drift":15}"#;
    let space: super::Space = serde_json::from_str(old).unwrap();
    assert_eq!(space.style, super::SpaceStyle::Hybrid);
    assert_eq!(serde_json::to_string(&space).unwrap(), old);
    for (preset, style) in super::Space::presets()
        .into_iter()
        .zip(["dark", "cinematic", "hybrid"])
    {
        let values = json!(preset.values);
        assert_eq!(values["style"], style);
        let mix = recipe("space", &values);
        assert_eq!(serde_json::from_value::<Mix>(json!(mix)).unwrap(), mix);
    }
}

#[test]
fn hybrid_space_blends_both_styles_without_losing_the_bass_in_mono() {
    let hybrid = recipe("space", &json!({}));
    let cinematic = recipe("space", &json!({"style":"cinematic"}));
    let dark = recipe("space", &json!({"style":"dark"}));
    for ((a, b), mix) in samples(&cinematic)
        .into_iter()
        .zip(samples(&dark))
        .zip(samples(&hybrid))
    {
        let expected = f64::from(a + b) * std::f64::consts::FRAC_1_SQRT_2;
        assert!((f64::from(mix) - expected).abs() < 1.3);
    }
    // Sample half-second windows around the orbit. A phase-shifted bass
    // can lose most of its power when a single speaker sums both ears.
    for mix in [hybrid, cinematic.clone(), dark.clone()] {
        for start in (0..8400).step_by(375) {
            let (_, side) = stereo_energy(&mix, start..start + 47);
            assert!(side < 0.4, "lost {side:.2} of the mix in mono");
        }
    }
    let windows = || (0..8400).step_by(7);
    let (music, width) = stereo_energy(&cinematic, windows());
    let (rumble, _) = stereo_energy(&dark, windows());
    assert!(width > 0.05 && (0.4..2.).contains(&(music / rumble)));
    assert!(brightness(&cinematic) > 2. * brightness(&dark));
}

#[test]
fn silence_between_events_is_not_filled_by_an_unrelated_noise_source() {
    // Leave the layer on and the modifiers (wood, distance, room size, etc.)
    // at their defaults. Only turn down the controls that emit sound.
    for (id, controls) in [
        (
            "fireplace",
            json!({"intensity":0, "embers":0, "crackle":0, "pops":0}),
        ),
        ("forest", json!({"birds":0, "leaves":0, "insects":0})),
        ("coffeeShop", json!({"chatter":0, "machine":0, "dishes":0})),
        ("coffeeShop", json!({"crowd":0, "machine":0, "dishes":0})),
        ("airplane", json!({"air":0, "engine":0, "turbulence":0})),
        ("cabin", json!({"weather":0, "creaks":0, "fire":0})),
        ("library", json!({"room":0, "typing":0, "pages":0})),
        (
            "vinyl",
            json!({"hum":0, "surface":0, "crackle":0, "dust":0}),
        ),
        ("cave", json!({"stream":0, "drips":0})),
        ("city", json!({"traffic":0, "vehicles":0, "activity":0})),
        (
            "summerNight",
            json!({"crickets":0, "cicadas":0, "frogs":0, "owls":0, "breeze":0}),
        ),
        ("mountain", json!({"wildlife":0, "wind":0})),
        ("underwater", json!({"current":0, "waves":0, "bubbles":0})),
        ("river", json!({"flow":0, "rocks":0, "bubbles":0})),
        ("waterfall", json!({"strength":0, "spray":0})),
        ("thunderstorm", json!({"rain":0, "intensity":0})),
        ("snowstorm", json!({"wind":0, "gusts":0, "snow":0})),
        (
            "spaceship",
            json!({"engine":0, "air":0, "machinery":0, "pulses":0}),
        ),
        ("space", json!({"depth":0, "shimmer":0})),
    ] {
        let data = samples(&recipe(id, &controls));
        assert!(data.iter().all(|&v| v == 0), "{id} has a noise floor");
    }
}

#[test]
fn ambient_details_are_not_masked_by_broadband_hiss() {
    // Relative first-difference power at 48 kHz. Turning down the entire
    // scene cannot pass these limits. Small birds sing clear notes between
    // 3 and 6 kHz, and the forest includes bright, brief leaf contacts. Check
    // their contrast against quiet passages below.
    for (id, limit) in [
        ("fireplace", 0.035),
        ("forest", 0.35),
        ("coffeeShop", 0.025),
        ("airplane", 0.01),
        ("cabin", 0.025),
    ] {
        let ratio = brightness(&recipe(id, &json!({})));
        assert!(ratio < limit, "{id} has too much broadband energy: {ratio}");
    }
}

#[test]
fn wood_splits_in_clusters_separated_by_quiet_gaps() {
    // Solo the crackles. Count distinct sharp attacks over four seconds.
    for wood in ["oak", "pine", "birch"] {
        let mix = recipe(
            "fireplace",
            &json!({"wood":wood, "intensity":0, "embers":0, "pops":0}),
        );
        let mut renderer = Renderer::new(mix, Format::STANDARD).unwrap();
        let mut pcm = [0; 2 * BLOCK];
        let mut attacks = Vec::new();
        let mut active = false;
        for block in 0..375 {
            renderer.render(block * BLOCK as u64, &mut pcm);
            let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
            let loud = peak > 900;
            if loud && !active {
                attacks.push(block);
            }
            active = loud;
        }
        let gaps: Vec<_> = attacks.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().any(|&d| d < 8), "{wood} lacks a cluster");
        assert!(gaps.iter().any(|&d| d > 16), "{wood} lacks pauses");
    }
}

#[test]
fn fast_river_keeps_headroom_when_all_sources_are_at_full_level() {
    let mix = recipe(
        "river",
        &json!({"level":100, "flow":100, "depth":100, "turbulence":100, "bubbles":100, "rocks":100}),
    );
    let mut renderer = Renderer::new(mix, Format::STANDARD).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    let mut peak = 0;
    for frame in (0..3 * 48_000).step_by(BLOCK) {
        renderer.render(frame, &mut pcm);
        peak = peak.max(pcm.iter().map(|s| s.unsigned_abs()).max().unwrap());
    }
    assert!(peak > 0 && peak < 30_000, "16-bit peak: {peak}");
}

// Measure total energy and the fraction in the stereo difference. A louder
// copy of a dry source must not pass as a wider, reflected sound.
fn stereo_energy(mix: &Mix, blocks: impl Iterator<Item = u64>) -> (f64, f64) {
    let mut renderer = Renderer::new(mix.clone(), Format::HIGH).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    let (mut total, mut side) = (0., 0.);
    for block in blocks {
        renderer.render(block * BLOCK as u64, &mut pcm);
        for &[l, r] in pcm.as_chunks::<2>().0 {
            let (l, r) = (f64::from(l), f64::from(r));
            total += l * l + r * r;
            side += (l - r).powi(2);
        }
    }
    assert!(total > 0.);
    (total, side / (2. * total))
}

#[test]
fn vinyl_dust_repeats_once_per_revolution_with_quiet_grooves_between() {
    for (speed, rpm) in [("33", 100. / 3.), ("45", 45.), ("78", 78.)] {
        let mix = recipe(
            "vinyl",
            &json!({"speed":speed,"surface":0,"crackle":0,"hum":0,"dust":100}),
        );
        let mut renderer = Renderer::new(mix, Format::STANDARD).unwrap();
        let mut pcm = [0; 2 * BLOCK];
        let mut marks = Vec::new();
        let mut last = None;
        // Group the stylus rebound with the initial impact.
        for block in 0..600u32 {
            renderer.render(u64::from(block) * BLOCK as u64, &mut pcm);
            if pcm.iter().any(|s| s.unsigned_abs() > 300) {
                if last.is_none_or(|prev| block - prev > 6) {
                    marks.push(block);
                }
                last = Some(block);
            }
        }
        let blocks_per_turn = 60. * f64::from(Format::STANDARD.sample_rate)
            / rpm
            / f64::from(u32::try_from(BLOCK).unwrap());
        assert!(marks.len() >= 3, "{speed} rpm: {marks:?}");
        for pair in marks.windows(2) {
            let interval = f64::from(pair[1] - pair[0]);
            assert!(
                (interval - blocks_per_turn).abs() <= 1.,
                "{speed} rpm: {marks:?}"
            );
        }
    }
}

#[test]
fn cafe_conversations_overlap_without_swallowing_their_rhythm() {
    let mix = recipe("coffeeShop", &json!({"machine":0, "dishes":0}));
    // Measure the voices alone. A master volume cut cannot reduce this
    // ratio, and the nearby dishes should still have a much sharper edge.
    let voices = brightness(&mix);
    let cups = recipe("coffeeShop", &json!({"machine":0,"chatter":0}));
    // Nobody puts a cup down in some of these seconds.
    let dishes = (2..30)
        .map(|i| brightness_from(&cups, i * 100))
        .find(|ratio| ratio.is_finite())
        .unwrap();
    assert!(
        (0.004..0.011).contains(&voices),
        "vocal brightness {voices}"
    );
    assert!(dishes > 4. * voices, "dishes {dishes}, voices {voices}");

    // Sample at roughly syllable length. A flat wash loses the variation
    // between phrases, while isolated vowels punch through the crowd.
    let mut power = [0.; 64];
    for (i, value) in (0u64..).zip(&mut power) {
        *value = stereo_energy(&mix, i * 12..(i + 1) * 12).0;
    }
    power.sort_by(f64::total_cmp);
    let contrast = power[57] / power[6];
    assert!((1.8..5.5).contains(&contrast), "speech contrast {contrast}");
}

#[test]
fn cafe_talk_has_vowels_and_consonants_at_the_level_of_real_speech() {
    // Power in dB around a frequency, over ten seconds of talk.
    let mix = recipe("coffeeShop", &json!({"machine":0, "dishes":0}));
    let mut renderer = Renderer::new(mix, Format::STANDARD).unwrap();
    let centres = [250_f64, 500., 1000., 2000., 3150.];
    let mut power = [0.; 5];
    let mut pcm = [0; 2 * BLOCK];
    for block in (200..1100).step_by(3) {
        renderer.render(block * BLOCK as u64, &mut pcm);
        for (centre, total) in centres.iter().zip(&mut power) {
            // A few probes across a third of an octave.
            for k in 0..5 {
                let hz = centre * 2_f64.powf((f64::from(k) - 2.) / 12.);
                let (mut re, mut im) = (0., 0.);
                for (i, [l, _]) in (0_u32..).map(f64::from).zip(pcm.as_chunks::<2>().0) {
                    let x = i / 512.;
                    let window = (std::f64::consts::PI * x).sin().powi(2);
                    let (s, c) = (std::f64::consts::TAU * hz * i / 48_000.).sin_cos();
                    re += f64::from(*l) * window * c;
                    im += f64::from(*l) * window * s;
                }
                // Per band rather than per Hz.
                *total += (re * re + im * im) * centre;
            }
        }
    }
    // Long-term averages over many speakers and languages.
    let speech = [60.3, 62.1, 53.7, 48.7, 46.8];
    let measured = power.map(|p| 10. * p.log10());
    for i in [0, 2, 3, 4] {
        let error = (measured[i] - measured[1]) - (speech[i] - speech[1]);
        assert!(
            error.abs() < 6.,
            "{} Hz is off by {error:.1} dB",
            centres[i]
        );
    }
}

#[test]
fn cafe_keeps_the_counter_audible_when_the_room_fills_up() {
    let lunch = super::CoffeeShop::presets()
        .into_iter()
        .find(|p| p.name == "Lunch rush")
        .unwrap();
    for mix in [
        recipe("coffeeShop", &json!({})),
        recipe("coffeeShop", &json!(lunch.values)),
    ] {
        let mut voices = mix.clone();
        let talk = voices.settings.layers.coffee_shop.as_mut().unwrap();
        talk.machine = 0;
        talk.dishes = 0;
        let mut counter = mix;
        counter
            .settings
            .layers
            .coffee_shop
            .as_mut()
            .unwrap()
            .chatter = 0;
        // Sample 45 s at matching times. Neither group should dominate,
        // even at the higher talker count and voice level of Lunch rush.
        let blocks = (0..150).map(|i| i * 14_400 / BLOCK as u64);
        let ratio = stereo_energy(&voices, blocks.clone()).0 / stereo_energy(&counter, blocks).0;
        assert!(
            (0.5..1.25).contains(&ratio),
            "voice to counter power {ratio}"
        );
    }
}

#[test]
fn quiet_cafe_tables_do_not_all_fall_silent_between_replies() {
    let mut talk = recipe("coffeeShop", &json!({"crowd":10,"machine":0,"dishes":0}));
    // At Opening time the previous independent phrase clocks left a
    // 700 ms hole around 55.3 s for this seed. Seek straight into it.
    talk.settings.seed = 123_456_789;
    let mut renderer = Renderer::new(talk, Format::STANDARD).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    for tick in 553..560 {
        renderer.render(tick * 4800 / BLOCK as u64 * BLOCK as u64, &mut pcm);
        assert!(
            pcm.iter().any(|x| x.unsigned_abs() > 5),
            "gap at {tick} tenths"
        );
    }
}

#[test]
fn library_contacts_are_dry_without_a_bass_note_or_full_band_hiss() {
    // The first page turns after about thirteen seconds.
    for (pages, typing, start) in [(100, 0, 1200), (0, 100, 200)] {
        let mix = recipe("library", &json!({"room":0,"typing":typing,"pages":pages}));
        let ratio = brightness_from(&mix, start);
        assert!(
            (0.045..0.17).contains(&ratio),
            "pages {pages}, typing {typing}: {ratio}"
        );
    }
}

#[test]
fn a_page_turn_moves_across_the_book_then_settles() {
    let mix = recipe("library", &json!({"room":0,"typing":0,"pages":100}));
    let mut renderer = Renderer::new(mix, Format::STANDARD).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    let mut energy = |blocks: std::ops::Range<u64>| {
        let mut left = 0.;
        let mut right = 0.;
        for block in blocks {
            renderer.render(block * BLOCK as u64, &mut pcm);
            for &[l, r] in pcm.as_chunks::<2>().0 {
                left += f64::from(l).powi(2);
                right += f64::from(r).powi(2);
            }
        }
        (left, right)
    };
    // At the default seed the first sheet travels from right to left.
    let (left, right) = energy(1205..1225);
    assert!(right > 1.5 * left);
    let (left, right) = energy(1265..1290);
    assert!(left > 1.5 * right);
    assert_eq!(energy(1292..1320), (0., 0.));
}

#[test]
fn windscreen_drops_stand_out_above_muffled_wet_tyres() {
    let car = |road: &str, rain: u8| recipe("car", &json!({"surface":road,"rain":rain,"engine":0}));
    let dry = brightness(&car("asphalt", 0));
    let spray = brightness(&car("wet", 0));
    let rain = brightness(&car("wet", 100));
    assert!(spray > 1.5 * dry && spray < 0.004);
    assert!(
        rain > 5. * spray && rain < 0.011,
        "windshield brightness {rain}"
    );
}

#[test]
fn spaceship_presets_change_the_spectrum_and_stereo_image() {
    let preset = |name| {
        let p = super::Spaceship::presets()
            .into_iter()
            .find(|p| p.name == name)
            .unwrap();
        recipe("spaceship", &json!(p.values))
    };
    let bridge = preset("Bridge");
    let room = preset("Engine room");
    let pod = preset("Sleep pod");
    // Console tones carry well above the drive. The pod has a wider
    // diffuse field than the shared low-frequency drive in the engine room.
    // Look while a console tone sounds.
    let bright = |mix| brightness_from(mix, 1000);
    assert!(bright(&bridge) > 2. * bright(&room).max(bright(&pod)));
    let width = |mix| stereo_energy(&mix, (0..1200).step_by(9)).1;
    assert!(width(pod) > 2. * width(room));
}

#[test]
fn forest_leaves_have_bright_contacts_with_quiet_gaps() {
    let leaves = recipe("forest", &json!({"birds":0, "insects":0}));
    // Keep the short contacts, but leave room for the broader flutter.
    assert!((0.14..0.20).contains(&brightness(&leaves)));
    assert!(stereo_energy(&leaves, 0..375).1 > 0.10);
    let mut renderer = Renderer::new(leaves, Format::HIGH).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    let mut energy = [0.; 375];
    for (block, e) in energy.iter_mut().enumerate() {
        renderer.render((block * BLOCK) as u64, &mut pcm);
        *e = pcm
            .windows(3)
            .map(|p| (f64::from(p[2]) - f64::from(p[0])).powi(2))
            .sum::<f64>();
    }
    // At least 15 dB between the quietest and loudest tenths over 4 s.
    energy.sort_unstable_by(f64::total_cmp);
    assert!(energy[337] > 32. * energy[37]);
}

#[test]
fn forest_rustles_leave_room_for_birdsong_and_insects() {
    // Sample the same gusts and calls across 45 seconds. Measure the two
    // parts separately so a master volume change cannot hide an imbalance.
    let balance = |mix: Mix| {
        let mut leaves = mix.clone();
        let forest = leaves.settings.layers.forest.as_mut().unwrap();
        forest.birds = 0;
        forest.insects = 0;
        let mut wildlife = mix;
        wildlife.settings.layers.forest.as_mut().unwrap().leaves = 0;

        let blocks = (0..4200).step_by(21);
        stereo_energy(&leaves, blocks.clone()).0 / stereo_energy(&wildlife, blocks).0
    };
    let forest = recipe("forest", &json!({}));
    let deep = super::Forest::presets()
        .into_iter()
        .find(|p| p.name == "Deep woods")
        .unwrap();
    // Default foliage sits 6–14 dB below wildlife. Deep woods deliberately
    // brings it forward, but the sparse calls should still come through.
    let usual = balance(forest);
    assert!((0.04..0.25).contains(&usual), "{usual}");
    assert!((0.3..1.5).contains(&balance(recipe("forest", &json!(deep.values)))));
}

#[test]
fn tree_density_changes_leaf_overlap_without_a_volume_jump() {
    let energy = |density: u8| {
        let mix = recipe("forest", &json!({"density":density,"birds":0,"insects":0}));
        stereo_energy(&mix, (0..4200).step_by(21)).0
    };
    assert!((0.7..1.4).contains(&(energy(100) / energy(0))));
}

#[test]
fn underwater_keeps_detail_while_depth_damps_the_highs() {
    // Increasing depth damps both the steady current and the bubble clouds.
    let bubbles = |depth: u8| {
        brightness(&recipe(
            "underwater",
            &json!({"current":0, "waves":0, "depth":depth}),
        ))
    };
    assert!(bubbles(96) < 0.5 * bubbles(10));
    let submerged = brightness(&recipe("underwater", &json!({})));
    assert!((0.00025..0.0005).contains(&submerged));
}

#[test]
fn birds_sing_in_turns_with_quiet_between() {
    let birds = recipe("forest", &json!({"leaves":0, "insects":0}));
    let mut renderer = Renderer::new(birds, Format::STANDARD).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    let (mut silent, mut heard) = (0, 0);
    for block in (0..11_250).step_by(3) {
        renderer.render(block * BLOCK as u64, &mut pcm);
        if pcm.iter().all(|&v| v == 0) {
            silent += 1;
        } else {
            heard += 1;
        }
    }
    // Songs come and go: neither a constant chorus nor an empty forest.
    assert!(
        silent > 300 && heard > 900,
        "{silent} silent, {heard} heard"
    );
}

#[test]
fn crickets_keep_time_and_stay_in_place() {
    let crickets = recipe(
        "summerNight",
        &json!({"cicadas":0,"breeze":0,"owls":0,"frogs":0,"crickets":70}),
    );
    // The balance between the ears comes from three fixed places. A chirp
    // from a random spot would drown one side now and then.
    let mut renderer = Renderer::new(crickets, Format::STANDARD).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    let mut sides = [0.; 2];
    for block in 400..3400 {
        renderer.render(block * BLOCK as u64, &mut pcm);
        let mut energy = [0.; 2];
        for frame in pcm.as_chunks::<2>().0 {
            for (e, v) in energy.iter_mut().zip(frame) {
                *e += f64::from(*v).powi(2);
            }
        }
        let [l, r] = energy;
        // Rounding decides the balance where a chirp starts and ends.
        if l + r > 1e6 {
            sides[0] = f64::max(sides[0], l / r);
            sides[1] = f64::max(sides[1], r / l);
        }
    }
    assert!(
        sides.iter().all(|&most| (1.5..40.).contains(&most)),
        "{sides:?}"
    );
}

#[test]
fn pond_has_two_separate_callers_and_quiet_intervals() {
    let mix = recipe(
        "summerNight",
        &json!({"crickets":0,"cicadas":0,"breeze":0,"owls":0,"frogs":74}),
    );
    let mut r = Renderer::new(mix, Format::STANDARD).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    let (mut left, mut right, mut quiet) = (0, 0, 0);
    for block in 0..750 {
        r.render(block * BLOCK as u64, &mut pcm);
        let mut energy = [0.; 2];
        for [l, r] in pcm.as_chunks::<2>().0 {
            energy[0] += f64::from(*l).powi(2);
            energy[1] += f64::from(*r).powi(2);
        }
        let [l, r] = energy;
        if l > 2. * r {
            left += 1;
        } else if r > 2. * l {
            right += 1;
        } else if l + r == 0. {
            quiet += 1;
        }
    }
    assert!(left > 20 && right > 20 && quiet > 375);
}

#[test]
fn summer_breeze_is_adjustable_separately_from_wildlife() {
    let mut old = json!({"crickets":0, "cicadas":0, "frogs":0, "owls":0});
    let breeze = recipe("summerNight", &old);
    let pcm = samples(&breeze);
    assert!(pcm.iter().any(|&v| v != 0));
    old["breeze"] = json!(20);
    assert_eq!(breeze, recipe("summerNight", &old));
    old["breeze"] = json!(100);
    assert_ne!(pcm, samples(&recipe("summerNight", &old)));
}

#[test]
fn waterfall_is_steady_up_close_but_retains_the_distant_swell() {
    // Measure both channels in short windows across eleven seconds.
    let variation = |values: &Value| {
        let mut renderer = Renderer::new(recipe("waterfall", values), Format::HIGH).unwrap();
        let mut pcm = [0; 2 * BLOCK];
        let mut quietest = f64::MAX;
        let mut loudest: f64 = 0.;
        for window in 0..24 {
            let mut energy = 0.;
            for block in 0..8 {
                renderer.render((200 + window * 44 + block) * BLOCK as u64, &mut pcm);
                energy += pcm.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>();
            }
            quietest = quietest.min(energy);
            loudest = loudest.max(energy);
        }
        loudest / quietest
    };
    assert!(variation(&json!({})) < 1.65);
    for preset in super::Waterfall::presets() {
        let ratio = variation(&json!(preset.values));
        if preset.name == "Across the valley" {
            assert!(ratio > 2.);
        } else {
            assert!(ratio < 1.65, "{}: {ratio}", preset.name);
        }
    }
}

#[test]
fn resonance_opens_up_the_underground_stream_even_with_drips_off() {
    let stream = |resonance: u8| {
        let mix = recipe(
            "cave",
            &json!({"drips":0,"stream":76,"resonance":resonance}),
        );
        stereo_energy(&mix, (0..2720).step_by(34))
    };
    let (dry, narrow) = stream(0);
    let (_, mid) = stream(72);
    let (wet, wide) = stream(100);
    assert!(narrow < mid && mid < wide && wide > narrow * 3.);
    assert!((0.7..1.4).contains(&(wet / dry)));
}

#[test]
fn cave_reflections_outlast_the_drops_and_survive_a_seek() {
    let tail = |resonance: u8, block| {
        let mix = recipe(
            "cave",
            &json!({"interval":45, "stream":0, "resonance":resonance}),
        );
        let mut r = Renderer::new(mix, Format::HIGH).unwrap();
        let mut pcm = [0; 2 * BLOCK];
        r.render(block * BLOCK as u64, &mut pcm);
        let mut repeated = [0; 2 * BLOCK];
        r.render(0, &mut repeated);
        r.render(block * BLOCK as u64, &mut repeated);
        assert_eq!(pcm, repeated);
        pcm
    };
    // The second of two close drops falls at block 876. Two seconds later
    // both have finished. Only the room remains.
    assert!(tail(0, 1064).iter().all(|&x| x == 0));
    let wet = tail(100, 1064);
    assert!(wet.as_chunks::<2>().0.iter().any(|[l, r]| l != r));
    // At four seconds only the larger chamber should still be audible.
    assert!(tail(72, 1251).iter().all(|&x| x == 0));
    assert!(tail(98, 1251).iter().any(|&x| x != 0));
    assert!(tail(98, 1532).iter().all(|&x| x == 0));
}

#[test]
fn dry_thunder_has_early_stereo_returns_without_a_rain_bed() {
    let mix = recipe(
        "thunderstorm",
        &json!({"rain":0,"distance":66,"roll":96,"interval":90}),
    );
    // The impact is mostly centred. Reflected energy should already be
    // present before the long stereo roll takes over.
    let (_, side) = stereo_energy(&mix, 106..185);
    assert!((0.03..0.25).contains(&side));
    let mut r = Renderer::new(mix, Format::HIGH).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    r.render(32 * 48_000, &mut pcm);
    assert!(pcm.iter().all(|&x| x == 0));
}

#[test]
fn rolling_thunder_can_outlast_the_initial_strike_by_many_seconds() {
    let peak = |roll: u8, seconds: u64| {
        let mix = recipe(
            "thunderstorm",
            &json!({"rain":0,"interval":90,"distance":34,"roll":roll}),
        );
        let mut r = Renderer::new(mix, Format::STANDARD).unwrap();
        let mut pcm = [0; 2 * BLOCK];
        r.render(seconds * 48_000, &mut pcm);
        pcm.iter().map(|x| x.unsigned_abs()).max().unwrap()
    };
    assert_eq!(peak(0, 4), 0);
    assert!(peak(100, 12) > 500);
    assert!(peak(100, 16) > 200);
    assert_eq!(peak(100, 28), 0);
}

#[test]
fn overhead_strikes_have_headroom_above_rain_and_earlier_rolls() {
    let mut mix = recipe(
        "thunderstorm",
        &json!({"level":100,"distance":0,"rain":100,"interval":5,"intensity":100,"roll":100}),
    );
    // This seed produces a particularly strong overlapping crack at 82.48 s.
    mix.settings.seed = 1_111_111_101;
    let mut r = Renderer::new(mix, Format::STANDARD).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    let mut loud = 0;
    for block in 7700..7760 {
        r.render(block * BLOCK as u64, &mut pcm);
        // Rounded off now and then, but never cut flat at full scale.
        loud += pcm.iter().filter(|x| x.unsigned_abs() > 24_600).count();
        assert!(pcm.iter().all(|x| x.unsigned_abs() < 32_760));
    }
    assert!(loud < 60 * 2 * BLOCK / 50, "{loud} samples near full scale");
}

#[test]
fn thunder_impact_has_sustained_low_end_in_mono() {
    let mix = recipe(
        "thunderstorm",
        &json!({"rain":0,"interval":9,"distance":14,"roll":85}),
    );
    let mut r = Renderer::new(mix, Format::STANDARD).unwrap();
    let mut pcm = [0; 2 * BLOCK];
    // Average ~5 ms of stereo at a time to suppress the high crack. The
    // initial pressure wave should still have energy over the next second.
    let mut energy = 0.;
    let mut count = 0.;
    for block in 94..188 {
        r.render(block * BLOCK as u64, &mut pcm);
        for span in pcm.as_chunks::<BLOCK>().0 {
            let mean = span.iter().map(|&x| f64::from(x)).sum::<f64>() / (512. * 32767.);
            energy += mean * mean;
            count += 1.;
        }
    }
    assert!((energy / count).sqrt() > 0.055);
}
