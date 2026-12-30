use super::*;

/// A train of clicks with a stronger attack at the top of each bar.
fn clicks(analyzer: &mut Analyzer, ms: u64, interval: u64, offset: u64, meter: u64) {
    for t in 0..ms {
        let v = if t < offset || (t - offset) % interval >= 25 {
            0.
        } else if ((t - offset) / interval).is_multiple_of(meter) {
            0.9
        } else {
            0.35
        };
        for _ in 0..8 {
            analyzer.add(v, 0.);
        }
    }
}

fn track(duration: u64, offset: u64) -> Analysis {
    let mut analyzer = Analyzer::new(8_000, duration);
    clicks(&mut analyzer, duration, 500, offset, 4);
    analyzer.finish()
}

#[test]
fn fractional_period_and_skipped_middle_match_a_full_scan() {
    let length = 81_000;
    let mut scan = Analyzer::with_summary(8_000, length);
    let mut edges = Analyzer::new(8_000, length);
    for t in 0..length {
        // 123 BPM isn't an integer number of 10 ms analysis hops.
        let pulse = t * 123;
        let level = if pulse % 60_000 >= 25 * 123 {
            0.02
        } else if (pulse / 60_000).is_multiple_of(4) {
            0.75
        } else {
            0.28
        };
        if t == length - EDGE_MS {
            edges.seek_to(t * 8);
        }
        for _ in 0..8 {
            scan.add(level, 0.);
            if t < EDGE_MS || t >= length - EDGE_MS {
                edges.add(level, 0.);
            }
        }
    }
    let result = edges.finish();
    assert_eq!(scan.finish(), result);
    assert_eq!(result.intro.bpm, Some(123));
    assert_eq!(result.outro.bpm, Some(123));
    assert!(result.intro.downbeat_confidence > 0.5);
    assert!(plan(&result, &result, 7000).is_some());
}

#[test]
fn detects_separate_edges_with_an_unmeasured_middle() {
    let length = 3_720_000;
    let mut analyzer = Analyzer::new(8_000, length);
    clicks(&mut analyzer, EDGE_MS, 500, 140, 4);
    let at = length - EDGE_MS;
    analyzer.seek_to(at * 8);
    clicks(&mut analyzer, EDGE_MS, 600, 80, 3);
    let analysis = analyzer.finish();
    assert_eq!(analysis.intro.bpm, Some(120));
    assert_eq!(analysis.outro.bpm, Some(100));
    assert_eq!(analysis.intro.energy.len(), 320);
    assert_eq!(analysis.outro.energy.len(), 320);
    assert_eq!(analysis.intro.end_ms, EDGE_MS);
    assert_eq!(analysis.outro.start_ms, at);
    assert_eq!(analysis.intro.downbeats_ms[..3], [140, 2140, 4140]);
    assert_eq!(
        analysis.outro.downbeats_ms[..3],
        [at + 80, at + 1880, at + 3680]
    );
    assert!(analysis.outro.downbeat_confidence > 0.5);
    assert!(analysis.intro.beat_confidence > 0.75);
    let json = serde_json::to_value(&analysis).unwrap();
    assert_eq!(json["durationMs"], length);
    assert_eq!(json["outro"]["beatsMs"][0], at + 80);
    assert_eq!(serde_json::from_value::<Analysis>(json).unwrap(), analysis);
}

#[test]
fn syncs_the_downbeats_at_original_speed_without_trimming() {
    let a = track(24_000, 70);
    let b = track(24_000, 300);
    let transition = plan(&a, &b, 8_500).unwrap();
    assert!(transition.downbeat);
    assert!(transition.length_ms <= 8_500);
    assert_eq!(transition.length_ms, 6230);
    assert_eq!(
        transition.start_ms + u64::from(transition.length_ms),
        a.duration_ms
    );
    assert!(a.outro.downbeats_ms.iter().any(|&beat| {
        b.intro
            .downbeats_ms
            .iter()
            .any(|&other| beat == transition.start_ms + other)
    }));
}

#[test]
fn key_and_energy_can_change_the_overlap() {
    let mut a = track(24_000, 0);
    let mut b = a.clone();
    a.outro.key = Some("C major".into());
    a.outro.key_confidence = 0.8;
    b.intro.key_confidence = 0.8;
    b.intro.key = Some("A minor".into());
    let first = plan(&a, &b, 8_000).unwrap();
    b.intro.key = Some("F♯ major".into());
    let second = plan(&a, &b, 8_000).unwrap();
    assert!(second.length_ms < first.length_ms);
    // A dense chorus at the preferred meeting point favours a quieter join.
    a.outro.energy.fill(100);
    b.intro.energy.fill(100);
    let quiet = plan(&a, &b, 8_000).unwrap();
    let centre = quiet.length_ms as usize / 200;
    b.intro.energy[centre - 3..=centre + 3].fill(255);
    a.outro.energy[240 - centre - 3..=240 - centre + 3].fill(255);
    assert_ne!(plan(&a, &b, 8_000).unwrap().length_ms, quiet.length_ms);
}

#[test]
fn weak_rhythm_unrelated_tempos_and_short_tracks_leave_the_standard_fade() {
    let a = track(20_000, 0);
    let mut b = a.clone();
    assert!(plan(&a, &b, 12_000).is_none());
    assert!(plan(&a, &b, 0).is_none());
    b.intro.bpm = Some(137);
    assert!(plan(&a, &b, 8_000).is_none());
    b.intro.bpm = Some(120);
    b.intro.beat_confidence = 0.05;
    assert!(plan(&a, &b, 8_000).is_none());
    b.intro.beat_confidence = 1.;
    b.intro.beats_ms.reverse();
    assert!(plan(&a, &b, 8_000).is_none());
}

#[test]
fn silent_margins_and_even_pulses_do_not_invent_downbeats() {
    let mut analyzer = Analyzer::new(8_000, 30_000);
    clicks(&mut analyzer, 26_000, 500, 3000, 1);
    for _ in 0..32_000 {
        analyzer.add(0., 0.);
    }
    let a = analyzer.finish();
    assert!(
        a.intro.boundary_ms.abs_diff(3_000) <= 400,
        "{:?}",
        a.intro.boundary_ms
    );
    assert!(
        a.outro.boundary_ms.abs_diff(26_000) <= 500,
        "{:?}",
        a.outro.boundary_ms
    );
    assert_eq!(a.outro.downbeats_ms, Vec::<u64>::new());
    assert!(a.outro.beats_ms.iter().all(|t| (3000..26_000).contains(t)));
    let mut analyzer = Analyzer::new(8_000, 12_000);
    for _ in 0..96_000 {
        analyzer.add(0., 0.);
    }
    let silence = analyzer.finish();
    assert_eq!(silence.intro.beats_ms, Vec::<u64>::new());
    assert!(silence.intro.bpm.is_none());
    assert!(plan(&a, &silence, 4_000).is_none());
}

#[test]
fn discovery_hears_the_middle_and_music_after_five_minutes() {
    let mut scan = Analyzer::with_summary(8_000, 360_000);
    clicks(&mut scan, 300_000, 500, 301_000, 4);
    assert!(scan.profile().is_none());
    clicks(&mut scan, 60_000, 500, 0, 4);
    let p = scan.profile().unwrap();
    assert_eq!(p.bpm, Some(120));
    assert!(p.energy > 0 && p.rhythm > 0);
    assert!(scan.finish().intro.bpm.is_none());
}

#[test]
fn timbre_distinguishes_low_and_bright_tones() {
    let profile = |hz: f32| {
        let mut scan = Analyzer::with_summary(8_000, 8_000);
        for i in 0..64_000 {
            let v = 0.2 * (std::f32::consts::TAU * hz * i as f32 / 8000.).sin();
            scan.add(v.abs(), v);
        }
        scan.profile().unwrap()
    };
    assert!(profile(90.).bass > 90);
    assert!(profile(3000.).brightness > 90);
}
