//! Work on 10 ms RMS hops. The estimates for the start and end are
//! independent, so a change of tempo in the middle needs no special case.
use super::{ENERGY_STEP_MS, Edge};

pub(super) fn measure(edge: &mut Edge, levels: &[f32], onsets: &[f32], outro: bool) {
    edge.energy = levels
        .chunks(10)
        .map(|bin| {
            let rms = (bin.iter().map(|v| v * v).sum::<f32>() / bin.len() as f32).sqrt();
            ((20. * rms.max(0.001).log10() + 60.) * (255. / 60.)).round() as u8
        })
        .collect();
    edge.boundary_ms = boundary(edge, outro);
    if levels.len() < 500 {
        return;
    }
    // Suppress tiny RMS fluctuations in a sustained sound. Compress the
    // attacks used for periodicity, preserving their accents for bar phase.
    let attacks: Vec<_> = onsets
        .iter()
        .zip(levels)
        .map(|(rise, level)| (rise - level * 0.09 - 0.0001).max(0.))
        .collect();
    let mut pulse = vec![0.; attacks.len()];
    for (i, &v) in attacks.iter().enumerate().filter(|(_, v)| **v > 0.) {
        for j in i.saturating_sub(2)..=(i + 2).min(attacks.len() - 1) {
            pulse[j] += v.sqrt() * [1., 0.7, 0.3][j.abs_diff(i)];
        }
    }
    let Some((period, strength)) = period(&pulse) else {
        return;
    };
    let phase = phase(&pulse, period);
    let floor = attacks.iter().sum::<f32>() / attacks.len() as f32;
    let mut accents = vec![];
    let mut tick = phase;
    while (tick.round() as usize) < pulse.len() {
        let t = tick.round() as usize;
        let (at, accent) = (t.saturating_sub(4)..=(t + 4).min(pulse.len() - 1))
            .map(|i| (i, attacks[i]))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((t, 0.));
        if accent > floor {
            edge.beats_ms.push(edge.start_ms + at as u64 * 10);
            accents.push(accent);
        } else {
            // Keep the bar index through a missing kick but never project
            // beat markers into quiet passages.
            accents.push(0.);
        }
        tick += period;
    }
    let coverage = edge.beats_ms.len() as f32 / accents.len() as f32;
    if edge.beats_ms.len() < 5 || coverage < 0.35 {
        edge.beats_ms.clear();
        return;
    }
    edge.bpm = Some((6000. / period).round() as u16);
    edge.beat_confidence = (strength * coverage.sqrt()).clamp(0., 1.);
    let Some((meter, first, strength)) = bar(&accents) else {
        return;
    };
    edge.downbeat_confidence = strength * edge.beat_confidence;
    let beats = accents.iter().enumerate().filter(|(_, v)| **v > 0.);
    for ((index, _), &at) in beats.zip(&edge.beats_ms) {
        if index % meter == first {
            edge.downbeats_ms.push(at);
        }
    }
}

/// Avoid defining the start of the main section by one stray attack.
/// Compare half-second level averages to a typical loud passage.
fn boundary(edge: &Edge, outro: bool) -> u64 {
    let none = if outro { edge.end_ms } else { edge.start_ms };
    if edge.energy.len() < 10 {
        return none;
    }
    let mut levels: Vec<_> = edge
        .energy
        .windows(5)
        .map(|w| w.iter().map(|&x| u16::from(x)).sum::<u16>() / 5)
        .collect();
    if outro {
        levels.reverse();
    }
    let mut sorted = levels.clone();
    sorted.sort_unstable();
    let reference = sorted[sorted.len() * 3 / 4];
    // Approximately 6 dB below the loud part of this edge.
    let threshold = reference.saturating_sub(25).max(20);
    let bins = levels
        .iter()
        .position(|v| *v >= threshold)
        .unwrap_or_default();
    let offset = bins as u64 * ENERGY_STEP_MS;
    if outro {
        edge.end_ms.saturating_sub(offset)
    } else {
        edge.start_ms + offset
    }
}

/// Normalized autocorrelation at several multiples of each candidate
/// beat period. Interpolation resolves fractional 10 ms periods.
fn period(pulse: &[f32]) -> Option<(f32, f32)> {
    let mean = pulse.iter().sum::<f32>() / pulse.len() as f32;
    let centred: Vec<_> = pulse.iter().map(|v| v - mean).collect();
    let energy: f32 = centred.iter().map(|x| x * x).sum();
    if energy < 0.0001 {
        return None;
    }
    let corr: Vec<_> = (0..=401)
        .map(|lag| {
            centred[lag..]
                .iter()
                .zip(&centred)
                .map(|(a, b)| a * b)
                .sum::<f32>()
                / energy
        })
        .collect();
    let at = |t: f32| {
        let i = t as usize;
        corr[i] + t.fract() * (corr[i + 1] - corr[i])
    };
    let mut best = (0., 0., 0.);
    for step in 240..=800 {
        let bpm = step as f32 * 0.25;
        let lag = 6000. / bpm;
        let fit = 0.45 * at(lag) + 0.27 * at(2. * lag) + 0.17 * at(3. * lag) + 0.11 * at(4. * lag);
        // Prefer a regular pulse to a subdivision when both are plausible.
        let score = fit * (1. - 0.23 * (bpm / 115.).log2().abs());
        if score > best.0 {
            best = (score, lag, fit);
        }
    }
    (best.2 >= 0.18).then_some((best.1, best.2))
}

fn phase(pulse: &[f32], period: f32) -> f32 {
    let mut best = (0., 0.);
    let mut phase = 0.;
    while phase < period {
        let mut v = 0.;
        let mut t: f32 = phase;
        while let Some(value) = pulse.get(t.round() as usize) {
            v += value;
            t += period;
        }
        if v > best.0 {
            best = (v, phase);
        }
        phase += 0.5;
    }
    best.1
}

/// Test triple and quadruple metre. Repeated phase wins are required to
/// avoid inferring a downbeat from a lone, louder-than-usual hit.
fn bar(accents: &[f32]) -> Option<(usize, usize, f32)> {
    let mut best = (0, 0, 0.);
    for meter in [3, 4] {
        let bars = accents.len() / meter;
        if bars < 3 {
            continue;
        }
        for phase in 0..meter {
            let mut margin = 0.;
            for beats in accents.chunks_exact(meter) {
                let rival = beats
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != phase)
                    .map(|(_, x)| *x)
                    .fold(0., f32::max);
                let strong = beats[phase];
                margin += (strong - rival) / strong.max(rival).max(0.0001);
            }
            let strength = (margin * 2. / bars as f32).clamp(0., 1.);
            if strength > best.2 {
                best = (meter, phase, strength);
            }
        }
    }
    (best.2 > 0.25).then_some(best)
}
