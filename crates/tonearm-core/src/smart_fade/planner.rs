use super::{Analysis, EDGE_MS, ENERGY_STEP_MS, Edge, Transition, music::NAMES};

/// Find a beat-aligned overlap up to the configured fade length. The caller
/// first checks album, format and repeat policy, and uses the ordinary fade
/// when this returns `None`. This calculation does not allocate or access I/O.
pub fn plan(outgoing: &Analysis, incoming: &Analysis, max_ms: u32) -> Option<Transition> {
    let limit = u64::from(max_ms.min(15_000));
    let end = outgoing.duration_ms;
    let (a, b) = (&outgoing.outro, &incoming.intro);
    if limit < 500
        || end < 2 * limit
        || incoming.duration_ms < 2 * limit
        || a.end_ms != end
        || b.start_ms != 0
        || !valid(a, limit)
        || !valid(b, limit)
    {
        return None;
    }
    let slower = f32::from(a.bpm?.min(b.bpm?));
    let faster = f32::from(a.bpm?.max(b.bpm?));
    // Half-time and double-time grids still share every second beat.
    let ratio = faster / slower;
    let drift = (ratio - 1.).min((ratio * 0.5 - 1.).abs());
    if !drift.is_finite() || drift > 0.06 {
        return None;
    }
    let confidence = a.beat_confidence.min(b.beat_confidence);
    let harmony = compatibility(a, b);
    // Let quieter intros/outros and harmonically compatible tracks share
    // more of the overlap. Dense, dissonant or diverging parts get less.
    let quiet_ms = (end - a.boundary_ms)
        .saturating_add(b.boundary_ms)
        .min(limit);
    let ideal = (limit as f32 * (0.45 + 0.5 * harmony)).max(quiet_ms as f32);
    let mut best = None;
    let mut cost = f32::INFINITY;
    // At incoming beat y, the outgoing track should be at x. Therefore
    // the mix starts at x-y and lasts (duration-x)+y, with no speed change.
    for &x in a.beats_ms.iter().rev().take_while(|&&x| x >= end - limit) {
        let remain = end.checked_sub(x)?;
        let strong = a.downbeat_confidence >= 0.35 && a.downbeats_ms.binary_search(&x).is_ok();
        for &y in &b.beats_ms {
            if y > limit - remain {
                break;
            }
            let length = remain + y;
            if length < 500 || length < limit / 4 {
                continue;
            }
            // Avoid two distinct attacks around the equal-power midpoint.
            // Account for accumulated drift on both sides of the anchor.
            let spread = remain.max(y) as f32 * drift;
            if spread > 85. {
                continue;
            }
            let downbeat =
                strong && b.downbeat_confidence >= 0.35 && b.downbeats_ms.binary_search(&y).is_ok();
            let at = end - length;
            let out_level = level(a, at + length / 2);
            let in_level = level(b, length / 2);
            let both_loud = (in_level.min(out_level) - 0.6).max(0.);
            let distance = (length as f32 - ideal).abs() / limit as f32;
            let centre = y.abs_diff(remain) as f32 / length as f32;
            let penalty = distance
                + 0.24 * centre
                + spread / 300.
                + both_loud * (1.3 - harmony)
                + 0.40 * (in_level - out_level).abs()
                - if downbeat { 0.23 } else { 0. };
            if penalty < cost {
                cost = penalty;
                best = Some(Transition {
                    length_ms: length as u32,
                    start_ms: at,
                    confidence: confidence * (1. - spread / 300.),
                    downbeat,
                });
            }
        }
    }
    best
}

fn valid(edge: &Edge, limit: u64) -> bool {
    let span = edge.end_ms.saturating_sub(edge.start_ms);
    (limit..=EDGE_MS).contains(&span)
        && (edge.start_ms..=edge.end_ms).contains(&edge.boundary_ms)
        && (0.32..=1.).contains(&edge.beat_confidence)
        && matches!(edge.bpm, Some(60..=200))
        && (4..=128).contains(&edge.beats_ms.len())
        && edge.beats_ms.is_sorted()
        && edge.beats_ms[0] >= edge.start_ms
        && edge
            .beats_ms
            .last()
            .is_some_and(|&last| last <= edge.end_ms)
        && !edge.energy.is_empty()
}

/// Smooth over a half-second so a single loud kick doesn't dominate.
fn level(edge: &Edge, time: u64) -> f32 {
    let i = ((time - edge.start_ms) / ENERGY_STEP_MS) as usize;
    let end = (i + 3).min(edge.energy.len());
    let start = i.saturating_sub(2).min(end);
    let bins = &edge.energy[start..end];
    bins.iter().map(|&x| f32::from(x)).sum::<f32>() / (255. * bins.len().max(1) as f32)
}

// Compare major keys and their relative minors on the circle of fifths.
fn compatibility(a: &Edge, b: &Edge) -> f32 {
    fn major(edge: &Edge) -> Option<usize> {
        if !(0.3..=1.).contains(&edge.key_confidence) {
            return None;
        }
        let (root, mode) = edge.key.as_ref()?.split_once(' ')?;
        let note = NAMES.iter().position(|&n| n == root)?;
        match mode {
            "major" => Some(note),
            "minor" => Some((note + 3) % 12),
            _ => None,
        }
    }
    match (major(a), major(b)) {
        (Some(x), Some(y)) => match x.abs_diff(y) {
            0 => 1.,
            5 | 7 => 0.9,
            2 | 10 => 0.5,
            _ => 0.1,
        },
        _ => 0.65,
    }
}
