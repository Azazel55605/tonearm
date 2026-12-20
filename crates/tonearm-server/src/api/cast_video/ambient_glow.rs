//! Ambient sound is nearly constant in bass, and some sounds have none, so
//! the music halo (a 150 Hz RMS meter) stays still. Measure the full band
//! against its own recent range and its last half second instead, ahead of
//! the encoder, as one opacity byte per video frame.
use std::io::{self, Read, Seek, SeekFrom};

use tonearm_core::ambient::{FRAME, HEADER, Mix, RATE, Wave};

/// Analysed before a batch so its range and envelope match the last one.
const WARM_MS: u64 = 4000;
/// The narrowest range stretched to the full halo, in dB.
const MIN_SPAN: f32 = 6.0;

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub(super) fn levels(
    mix: &Mix,
    start_ms: u64,
    frames: u64,
    fps: u32,
    decay: f32,
) -> io::Result<Vec<u8>> {
    let per_ms = FRAME * u64::from(RATE) / 1000;
    let warm_ms = start_ms.min(WARM_MS);
    let warm = warm_ms * u64::from(fps) / 1000;
    let mut wave = Wave::new(*mix).map_err(io::Error::other)?;
    wave.seek(SeekFrom::Start(HEADER + (start_ms - warm_ms) * per_ms))?;
    let samples = u64::from(RATE / fps);
    let mut chunk = vec![0; usize::try_from(samples * FRAME).map_err(io::Error::other)?];
    let slow = 1.0 - (-1.0 / (fps as f32 * 8.0)).exp();
    let fast = 1.0 - (-1.0 / (fps as f32 * 0.5)).exp();
    let mut state: Option<(f32, f32, f32)> = None;
    let mut envelope = 0.0_f32;
    let mut out = Vec::with_capacity(usize::try_from(frames).unwrap_or_default());
    for frame in 0..warm + frames {
        wave.read_exact(&mut chunk)?;
        let power = chunk
            .as_chunks::<4>()
            .0
            .iter()
            .map(|s| {
                let l = f32::from(i16::from_le_bytes([s[0], s[1]]));
                let r = f32::from(i16::from_le_bytes([s[2], s[3]]));
                ((l + r) / 65_536.0).powi(2)
            })
            .sum::<f32>()
            / samples as f32;
        let db = (10.0 * (power + 1e-10).log10()).max(-90.0);
        let (low, high, mean) = state.get_or_insert((db, db, db));
        // Extremes are taken at once and relax over several seconds.
        *low = if db < *low {
            db
        } else {
            *low + (db - *low) * slow
        };
        *high = if db > *high {
            db
        } else {
            *high + (db - *high) * slow
        };
        let place = ((db - *low) / (*high - *low).max(MIN_SPAN)).clamp(0.0, 1.0);
        // A gust, wave, crackle or roll of thunder against the last half second.
        let rise = ((db - *mean) / MIN_SPAN).clamp(0.0, 1.0);
        *mean += (db - *mean) * fast;
        envelope = (0.65 * place + 0.6 * rise)
            .clamp(0.0, 1.0)
            .max(envelope * decay);
        if frame >= warm {
            out.push((envelope * 255.0).round() as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spread(mix: &Mix) -> (u8, u8) {
        let values = levels(mix, 6400, 600, 30, 0.77).unwrap();
        assert_eq!(values.len(), 600);
        let mut sorted = values.clone();
        sorted.sort_unstable();
        (sorted[60], sorted[540])
    }

    #[test]
    fn changing_sounds_move_the_halo_and_constant_noise_stays_still() {
        let d = Mix::default();
        for mix in [
            Mix { ocean: 80, ..d },
            Mix { wind: 75, ..d },
            Mix { brown: 75, ..d },
        ] {
            let (low, high) = spread(&mix);
            assert!(high - low > 60, "{mix:?}: {low}..{high}");
        }
        let (low, high) = spread(&Mix { white: 60, ..d });
        assert!(high - low < 40, "white noise: {low}..{high}");
    }

    #[test]
    fn a_batch_continues_the_previous_one() {
        let mix = Mix {
            ocean: 80,
            ..Mix::default()
        };
        let whole = levels(&mix, 3200, 192, 30, 0.77).unwrap();
        let later = levels(&mix, 3200 + 3200, 96, 30, 0.77).unwrap();
        let diff = whole[96..]
            .iter()
            .zip(&later)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(diff <= 12, "levels jump by {diff} at a batch boundary");
    }
}
