use super::{Mix, sounds, starters};
use crate::ambient::{BLOCK, Format, Renderer, Wave};
use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom};

fn recipe(id: &str, values: &Value) -> Mix {
    let v = json!({"settings":{"layers":{id:values}}});
    serde_json::from_value::<Mix>(v)
        .unwrap()
        .validate()
        .unwrap()
}

fn samples(mix: Mix) -> Vec<i32> {
    let mut r = Renderer::new(mix, Format::HIGH).unwrap();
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
        assert_eq!(json!(mix)["settings"]["layers"][sound.id], *values);
        assert_eq!(values.as_object().unwrap().len(), sound.controls.len() + 1);
        let pcm = samples(mix);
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
    let old = Mix::presets()[4].1;
    let mut m = old;
    m.settings.layers.forest = Some(super::Forest {
        level: 0,
        birds: 64,
        ..super::Forest::default()
    });
    assert_eq!(m.validate().unwrap(), m);
    assert_eq!(samples(m), samples(old));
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
        let mut source = Wave::with_format(mix, f).unwrap();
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
        ..forest
    };
    let blended = samples(both);
    for ((a, b), c) in samples(rain).iter().zip(samples(forest)).zip(&blended) {
        assert!((a + b - 2 * c).abs() <= 2);
    }
    let mut variation = both;
    variation.settings.seed = 12;
    assert_ne!(samples(variation), blended);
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
fn brightness(m: Mix) -> f64 {
    let mut renderer = Renderer::new(m, Format::HIGH).unwrap();
    let mut energy = 0.;
    let mut delta = 0.;
    let mut last = 0.;
    for k in 0..96 {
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
    let low = brightness(recipe("green", &json!({"centre":300})));
    let high = brightness(recipe("green", &json!({"centre":1350})));
    let white = brightness(Mix::presets()[0].1);
    let blue = brightness(recipe("blue", &json!({})));
    let violet = brightness(recipe("violet", &json!({})));
    assert!(low < high && high < white && white < blue && blue < violet);
    assert!((2.9..3.1).contains(&violet));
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
        ("airplane", json!({"air":0, "engine":0, "turbulence":0})),
        ("cabin", json!({"weather":0, "creaks":0, "fire":0})),
        ("library", json!({"room":0, "typing":0, "pages":0})),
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
        let data = samples(recipe(id, &controls));
        assert!(data.iter().all(|&v| v == 0), "{id} has a noise floor");
    }
}

#[test]
fn ambient_details_are_not_masked_by_broadband_hiss() {
    // Relative first-difference power at 48 kHz. Turning down the entire
    // scene cannot pass these limits. The forest includes bright, brief
    // leaf contacts. Check their contrast against quiet passages below.
    for (id, limit) in [
        ("fireplace", 0.035),
        ("forest", 0.12),
        ("coffeeShop", 0.025),
        ("airplane", 0.01),
        ("cabin", 0.025),
    ] {
        let ratio = brightness(recipe(id, &json!({})));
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
fn stereo_energy(mix: Mix, blocks: impl Iterator<Item = u64>) -> (f64, f64) {
    let mut renderer = Renderer::new(mix, Format::HIGH).unwrap();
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
fn forest_leaves_have_bright_contacts_with_quiet_gaps() {
    let leaves = recipe("forest", &json!({"birds":0, "insects":0}));
    // Keep the short contacts, but leave room for the broader flutter.
    assert!((0.14..0.20).contains(&brightness(leaves)));
    assert!(stereo_energy(leaves, 0..375).1 > 0.10);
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
        let mut leaves = mix;
        let forest = leaves.settings.layers.forest.as_mut().unwrap();
        forest.birds = 0;
        forest.insects = 0;
        let mut wildlife = mix;
        wildlife.settings.layers.forest.as_mut().unwrap().leaves = 0;

        let blocks = (0..4200).step_by(21);
        stereo_energy(leaves, blocks.clone()).0 / stereo_energy(wildlife, blocks).0
    };
    let forest = recipe("forest", &json!({}));
    let deep = super::Forest::presets()
        .into_iter()
        .find(|p| p.name == "Deep woods")
        .unwrap();
    // Default foliage sits 6–14 dB below wildlife. Deep woods deliberately
    // brings it forward, but the sparse calls should still come through.
    assert!((0.04..0.25).contains(&balance(forest)));
    assert!((0.3..1.5).contains(&balance(recipe("forest", &json!(deep.values)))));
}

#[test]
fn tree_density_changes_leaf_overlap_without_a_volume_jump() {
    let energy = |density: u8| {
        let mix = recipe("forest", &json!({"density":density,"birds":0,"insects":0}));
        stereo_energy(mix, (0..4200).step_by(21)).0
    };
    assert!((0.7..1.4).contains(&(energy(100) / energy(0))));
}

#[test]
fn underwater_keeps_detail_while_depth_damps_the_highs() {
    // Increasing depth damps both the steady current and the bubble clouds.
    let bubbles = |depth: u8| {
        brightness(recipe(
            "underwater",
            &json!({"current":0, "waves":0, "depth":depth}),
        ))
    };
    assert!(bubbles(96) < 0.5 * bubbles(10));
    let submerged = brightness(recipe("underwater", &json!({})));
    assert!((0.00025..0.0005).contains(&submerged));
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
    let pcm = samples(breeze);
    assert!(pcm.iter().any(|&v| v != 0));
    old["breeze"] = json!(20);
    assert_eq!(breeze, recipe("summerNight", &old));
    old["breeze"] = json!(100);
    assert_ne!(pcm, samples(recipe("summerNight", &old)));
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
                renderer.render((window * 44 + block) * BLOCK as u64, &mut pcm);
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
        stereo_energy(mix, (0..2720).step_by(34))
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
    // At two seconds even a paired drop has finished. Only the room remains.
    assert!(tail(0, 188).iter().all(|&x| x == 0));
    let wet = tail(100, 188);
    assert!(wet.as_chunks::<2>().0.iter().any(|[l, r]| l != r));
    // At four seconds only the larger chamber should still be audible.
    assert!(tail(72, 375).iter().all(|&x| x == 0));
    assert!(tail(98, 375).iter().any(|&x| x != 0));
    assert!(tail(98, 656).iter().all(|&x| x == 0));
}

#[test]
fn dry_thunder_has_early_stereo_returns_without_a_rain_bed() {
    let mix = recipe(
        "thunderstorm",
        &json!({"rain":0,"distance":66,"roll":96,"interval":90}),
    );
    // The impact is mostly centred. Reflected energy should already be
    // present before the long stereo roll takes over.
    let (_, side) = stereo_energy(mix, 106..185);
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
    for block in 7700..7760 {
        r.render(block * BLOCK as u64, &mut pcm);
        assert!(pcm.iter().all(|x| x.unsigned_abs() < 32_000));
    }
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
