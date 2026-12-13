//! Streaming measurements. Only the envelope and pitch estimates are time
//! limited. The waveform and R128 meter cover every decoded frame of the range.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use ebur128::{EbuR128, Mode};
use serde_json::{Value, json};
use tonearm_decode::{Block, Decoder};

use super::{Job, music::Music};

const BINS: usize = 512;

pub(super) fn analyse(job: &Job, cancelled: impl Fn() -> bool) -> Option<Value> {
    let mut decoder = Decoder::open_file(job.path.as_ref()).ok()?;
    let format = decoder.info().format;
    let rate = format.sample_rate;
    let channels = usize::from(format.channels);
    if channels == 0 || channels > 32 || !(8_000..=768_000).contains(&rate) {
        return None;
    }
    let frames = |ms: i64| {
        u64::try_from(ms)
            .ok()?
            .checked_mul(u64::from(rate))
            .map(|n| n / 1000)
    };
    let start = frames(job.start_ms)?;
    if start > 0 {
        decoder.seek(start).ok()?;
    }
    if let Some(end) = job.end_ms {
        decoder.set_end(Some(frames(end)?));
    }
    let length = decoder
        .end()
        .or(decoder.info().total_frames.filter(|frames| *frames > start))
        .and_then(|end| end.checked_sub(start))
        .or_else(|| frames(job.duration_ms))
        .filter(|n| *n > 0)?;
    let mut meter = EbuR128::new(
        u32::from(format.channels),
        rate,
        Mode::I | Mode::LRA | Mode::TRUE_PEAK | Mode::HISTOGRAM,
    )
    .ok()?;
    let mut music = Music::new(rate);
    let mut waveform = [0_f32; BINS];
    let mut position = 0_u64;
    let scale = 2_f32.powi(1 - i32::from(format.bit_depth));
    let mut floats = Vec::new();
    while let Some(block) = decoder.next_block().ok()? {
        if cancelled() {
            return None;
        }
        let samples = match &block {
            Block::Float(data) => data,
            Block::Int(data) => {
                floats.clear();
                floats.extend(data.iter().map(|&s| s as f32 * scale));
                &floats
            }
        };
        if !samples.iter().all(|s| s.is_finite()) {
            return None;
        }
        meter.add_frames_f32(samples).ok()?;
        for frame in samples.chunks_exact(channels) {
            let i = ((position * BINS as u64 / length) as usize).min(BINS - 1);
            let peak = frame.iter().map(|f| f.abs()).fold(0., f32::max);
            waveform[i] = waveform[i].max(peak);
            if position < u64::from(rate) * 300 {
                music.add(peak, frame.iter().sum::<f32>() / channels as f32);
            }
            position += 1;
        }
    }
    if position == 0 {
        return None;
    }
    let peak = (0..u32::from(format.channels))
        .filter_map(|ch| meter.true_peak(ch).ok())
        .fold(0., f64::max);
    let loudness = meter.loudness_global().ok().filter(|v| v.is_finite());
    let true_peak = (peak > 0.).then(|| 20. * peak.log10());
    let range = meter
        .loudness_range()
        .ok()
        .filter(|_| loudness.is_some() && position >= u64::from(rate) * 3);
    let (bpm, key) = music.estimates();
    let waveform: Vec<_> = waveform
        .iter()
        .map(|v| (v.min(1.) * 255.).round() as u8)
        .collect();
    Some(json!({
        "status":"ready","waveform":waveform,"bpm":bpm,"key":key,
        "loudnessLufs": loudness, "truePeakDb":true_peak, "loudnessRangeLu": range,
        "dynamicRangeDb":true_peak.zip(loudness).map(|(p,l)| p-l)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_library::testing::{FixtureTags, write_wav};

    #[test]
    fn a_cue_cut_only_measures_its_own_samples() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("album.wav");
        // Quiet middle second between two louder cuts.
        write_wav(&path, &FixtureTags::default(), 48_000, 16, 144_000, None);
        let mut bytes = std::fs::read(&path).unwrap();
        let offset = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
        for (i, pair) in bytes[offset..offset + 144_000 * 4]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let gain = if (48_000..96_000).contains(&i) {
                4096_i16
            } else {
                30_000
            };
            let sample = if i % 48 < 24 { gain } else { -gain };
            pair[..2].copy_from_slice(&sample.to_le_bytes());
            pair[2..].copy_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(&path, bytes).unwrap();
        let cue = Job {
            generation: 1,
            track_id: 1,
            path: path.to_string_lossy().into_owned(),
            start_ms: 1000,
            end_ms: Some(2000),
            duration_ms: 1000,
        };
        let result = analyse(&cue, || false).unwrap();
        let peaks = result["waveform"].as_array().unwrap();
        assert_eq!(peaks.len(), BINS);
        assert!(peaks.iter().all(|p| *p == 32));
        assert!(result["truePeakDb"].as_f64().unwrap() < -14.);
        assert!(analyse(&cue, || true).is_none());
    }
}
