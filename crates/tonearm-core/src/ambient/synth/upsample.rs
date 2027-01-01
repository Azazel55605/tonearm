//! Noise is made at 44.1 or 48 kHz and interpolated to multiples of it, so a
//! sound keeps its level and timbre when the output picks a higher rate.
//! Finite filters need no state: every block can be made on its own.
use super::{BLOCK, Plane};
use std::f64::consts::PI;
use std::sync::OnceLock;

/// Source samples on either side of an interpolated one.
const REACH: usize = 20;
/// Noise below the first frame, so the filter can look back from the start.
/// A multiple of every octave's period.
pub(super) const LEAD: u64 = 1 << 16;

fn kernel(ratio: usize) -> &'static [f64] {
    static KERNELS: [OnceLock<Vec<f64>>; 4] = [const { OnceLock::new() }; 4];
    KERNELS[ratio.ilog2() as usize - 1].get_or_init(|| {
        let mut taps = Vec::with_capacity(ratio * 2 * REACH);
        for phase in 0..ratio {
            let row: Vec<_> = (0..2 * REACH)
                .map(|i| {
                    let x = i as f64 - (REACH - 1) as f64 - phase as f64 / ratio as f64;
                    let sinc = if x == 0. {
                        0.96
                    } else {
                        (PI * 0.96 * x).sin() / (PI * x)
                    };
                    let window = (PI * x / (2 * REACH) as f64).cos();
                    sinc * window * window
                })
                .collect();
            let sum: f64 = row.iter().sum();
            taps.extend(row.iter().map(|tap| tap / sum));
        }
        taps
    })
}

/// Fill at the base rate from the given frame, then add to the block with a
/// linear gain from `early` to `late`.
pub(super) fn add(
    out: &mut Plane,
    frame: u64,
    ratio: usize,
    early: f64,
    late: f64,
    fill: impl FnOnce(&mut [f64], u64),
) {
    let step = (late - early) / BLOCK as f64;
    let gain = |i: usize| early + step * i as f64;
    let mut source = [0.; BLOCK];
    let base = frame / ratio as u64 + LEAD;
    if ratio == 1 {
        fill(&mut source, base);
        for (i, (dst, x)) in out.iter_mut().zip(source).enumerate() {
            *dst += x * gain(i);
        }
        return;
    }
    let source = &mut source[..BLOCK / ratio + 2 * REACH];
    fill(source, base - (REACH as u64 - 1));
    let taps = kernel(ratio);
    let groups = out.chunks_exact_mut(ratio).zip(source.windows(2 * REACH));
    for (i, (group, near)) in groups.enumerate() {
        let rows = taps.as_chunks::<{ 2 * REACH }>().0;
        for (phase, (dst, row)) in group.iter_mut().zip(rows).enumerate() {
            let x: f64 = near.iter().zip(row).map(|(a, b)| a * b).sum();
            *dst += x * gain(i * ratio + phase);
        }
    }
}
