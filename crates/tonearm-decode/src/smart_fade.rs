//! Smart fade measurements from an independent, seekable PCM decoder.
//! Playback never has to read ahead through a track or seek back for analysis.

use tonearm_core::smart_fade::{Analysis, Analyzer, EDGE_MS};

use crate::{Block, Decoder};

fn add(analyser: &mut Analyzer, frame: impl Iterator<Item = f32>, channels: u16) {
    let (peak, sum) = frame.fold((0f32, 0f32), |(peak, sum), sample| {
        (peak.max(sample.abs()), sum + sample)
    });
    analyser.add(peak, sum / f32::from(channels));
}

/// Analyse the intro and outro of a file or CUE range. Return `None` if
/// cancelled, truncated, or the end of the range cannot be found reliably.
/// Call on a background worker with a freshly opened decoder.
#[allow(clippy::cast_precision_loss)]
pub fn analyse(
    decoder: &mut Decoder,
    start_ms: u64,
    end_ms: Option<u64>,
    active: &dyn Fn() -> bool,
) -> Option<Analysis> {
    let format = decoder.info().format;
    let rate = u64::from(format.sample_rate);
    if !active() || !(8_000..=768_000).contains(&rate) || !(1..=32).contains(&format.channels) {
        return None;
    }
    let start = start_ms.checked_mul(rate)? / 1000;
    let end = match end_ms {
        Some(ms) => ms.checked_mul(rate)? / 1000,
        None => decoder.info().total_frames?,
    };
    let length = end.checked_sub(start)?;
    let duration_ms = length.checked_mul(1000)? / rate;
    if duration_ms == 0 {
        return None;
    }
    let edge = EDGE_MS * rate / 1000;
    let channels = usize::from(format.channels);
    let scale = 2f32.powi(1 - i32::from(format.bit_depth));
    let mut analyser = Analyzer::new(format.sample_rate, duration_ms);
    decoder.set_end(Some(end));
    if start > 0 {
        decoder.seek(start).ok()?;
    }
    while decoder.position() < end {
        if !active() {
            return None;
        }
        let offset = decoder.position().checked_sub(start)?;
        if offset >= edge && length - offset > edge {
            decoder.seek(end - edge).ok()?;
            analyser.seek_to(length - edge);
        }
        match decoder.next_block().ok()?? {
            Block::Float(data) => {
                for frame in data.chunks_exact(channels) {
                    add(&mut analyser, frame.iter().copied(), format.channels);
                }
            }
            Block::Int(data) => {
                for frame in data.chunks_exact(channels) {
                    add(
                        &mut analyser,
                        frame.iter().map(|&v| v as f32 * scale),
                        format.channels,
                    );
                }
            }
        }
    }
    active().then(|| analyser.finish())
}
