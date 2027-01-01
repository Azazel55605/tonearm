use super::*;
use crate::ambient::{catalogue, soundscapes};

fn format(sample_rate: u32) -> Format {
    Format {
        sample_rate,
        bit_depth: 24,
    }
}

/// Every sound at its starting settings.
fn singles() -> Vec<(&'static str, Mix)> {
    Mix::presets()
        .into_iter()
        .chain(catalogue::starters())
        .collect()
}

/// RMS in dB of full scale over `seconds`, from four seconds in.
fn level(mix: &Mix, rate: u32, seconds: f64) -> f64 {
    let mut renderer = Renderer::new(mix.clone(), format(rate)).unwrap();
    let blocks = |s: f64| (s * f64::from(rate) / BLOCK as f64) as u64;
    let mut pcm = [0; 2 * BLOCK];
    let (mut power, mut count) = (0., 0.);
    // Blocks spread over the time cover quiet and loud moments alike.
    let step = blocks(seconds) as usize / 150;
    for block in (blocks(4.)..blocks(4. + seconds)).step_by(step) {
        renderer.render(block * BLOCK as u64, &mut pcm);
        for &v in &pcm {
            power += (f64::from(v) / 8_388_608.).powi(2);
            count += 1.;
        }
    }
    10. * (power / count).log10()
}

#[test]
fn noise_has_the_same_level_at_every_sample_rate() {
    for name in ["White noise", "Pink noise", "Brown noise"] {
        let mix = singles().into_iter().find(|(n, _)| *n == name).unwrap().1;
        let reference = level(&mix, 48_000, 20.);
        for rate in [44_100, 96_000, 192_000, 384_000] {
            let other = level(&mix, rate, 20.);
            assert!(
                (other - reference).abs() < 1.,
                "{name} at {rate} Hz: {other:.1} dB, not {reference:.1} dB"
            );
        }
    }
}

#[test]
fn soundscapes_are_about_as_loud_as_single_sounds() {
    // RMS counts low rumble that loudness in LUFS mostly ignores, so this
    // only catches a sound that is far off. `levels.rs` holds the real fit.
    let all: Vec<_> = singles()
        .into_iter()
        .map(|(name, mix)| (name.to_owned(), mix))
        .chain(soundscapes().into_iter().map(|p| (p.name, p.mix)))
        .collect();
    std::thread::scope(|scope| {
        for part in all.chunks(5) {
            scope.spawn(move || {
                for (name, mix) in part {
                    let db = level(mix, 48_000, 60.);
                    assert!((-36. ..-12.).contains(&db), "{name}: {db:.1} dB");
                }
            });
        }
    });
}

#[test]
fn playback_fades_in_and_out_but_a_background_sound_keeps_going() {
    let mix = Mix {
        white: 80,
        minutes: 1,
        ..Mix::default()
    };
    let total = format(48_000).frames(1);
    let peak = |renderer: &mut Renderer, frame: u64| {
        let mut pcm = [0; 2 * BLOCK];
        renderer.render(frame / BLOCK as u64 * BLOCK as u64, &mut pcm);
        f64::from(pcm.iter().map(|v| v.unsigned_abs()).max().unwrap())
    };
    let mut track = Renderer::new(mix.clone(), format(48_000)).unwrap();
    let middle = peak(&mut track, total / 2);
    assert!(peak(&mut track, 0) < 0.05 * middle);
    assert!(peak(&mut track, 2 * 48_000) > 0.6 * middle);
    assert!(peak(&mut track, total - 7 * 48_000) > 0.6 * middle);
    assert!(peak(&mut track, total - 2_048) < 0.05 * middle);

    let mut background = Renderer::new(mix, format(48_000)).unwrap().endless();
    assert!(peak(&mut background, total - 2_048) > 0.6 * middle);
    assert!(peak(&mut background, 5 * total) > 0.6 * middle);
}

#[test]
fn rare_peaks_are_rounded_off_without_touching_the_rest() {
    for x in [-0.75, -0.2, 0., 0.5, 0.75] {
        assert!((levels::limit(x) - x).abs() < 1e-15);
    }
    let mut last = 0.75;
    for i in 1..200 {
        let y = levels::limit(0.75 + f64::from(i) * 0.005);
        assert!(y > last && y < 1.);
        last = y;
    }
    assert!((levels::limit(-1.3) + levels::limit(1.3)).abs() < 1e-15);
}

#[test]
fn every_sound_changes_with_its_variation() {
    for (name, mix) in singles() {
        // Two pure tones have nothing to vary.
        if name == "Binaural beats" {
            continue;
        }
        let render = |take: u32| {
            let mut r = Renderer::new(mix.clone().with_take(take), format(48_000)).unwrap();
            let mut pcm = [0; 2 * BLOCK];
            r.render(400 * BLOCK as u64, &mut pcm);
            pcm
        };
        assert_ne!(render(1), render(2), "{name}");
        assert_eq!(render(3), render(3), "{name}");
    }
}
