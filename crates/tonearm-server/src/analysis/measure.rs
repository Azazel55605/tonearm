//! One streaming measurement per CUE range. Upgrades skip the R128 meter.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use serde_json::{Value, json};
use tonearm_decode::loudness::{Blocks, Meter};
use tonearm_decode::{Block, Decoder};

use super::Job;
use tonearm_core::smart_fade::Analyzer;

const BINS: usize = 512;

pub(super) fn analyse(job: &Job, cancelled: impl Fn() -> bool) -> Option<(Value, Blocks)> {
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
    let mut meter = if job.backfill {
        None
    } else {
        Some(Meter::new(format)?)
    };
    let duration_ms = length.checked_mul(1000)? / u64::from(rate);
    let mut music = Analyzer::with_summary(rate, duration_ms);
    let mut waveform = [0_f32; BINS];
    let mut bandwidth = super::bandwidth::Probe::new(rate, length);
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
        if let Some(m) = &mut meter {
            m.push(samples)?;
        }
        for frame in samples.chunks_exact(channels) {
            let i = ((position * BINS as u64 / length) as usize).min(BINS - 1);
            let peak = frame.iter().map(|f| f.abs()).fold(0., f32::max);
            if !job.backfill {
                waveform[i] = waveform[i].max(peak);
            }
            let mono = frame.iter().sum::<f32>() / channels as f32;
            music.add(peak, mono);
            if !job.backfill {
                bandwidth.push(position, mono);
            }
            position += 1;
        }
    }
    if position == 0 {
        return None;
    }
    let (blocks, loudness, range) = meter.map(Meter::finish).unwrap_or_default();
    let true_peak = blocks.peak_db;
    let profile = music.profile();
    let bpm = profile.as_ref().and_then(|p| p.bpm);
    let key = profile.as_ref().and_then(|p| p.key.as_ref());
    // Metadata for a truncated stream can point far beyond its real end.
    // Keep useful waveform and loudness results but don't plan to a false tail.
    let smart_fade = (length.abs_diff(position) <= u64::from(rate) / 20).then(|| music.finish());
    let waveform: Vec<_> = waveform
        .iter()
        .map(|v| (v.min(1.) * 255.).round() as u8)
        .collect();
    Some((
        json!({
            "status":"ready","suspiciousCutoffHz":bandwidth.cutoff(),"waveform":waveform,"bpm":bpm,"key":key,
            "smartFade":smart_fade,"profile":profile,
            "loudnessLufs": loudness, "truePeakDb":true_peak, "loudnessRangeLu": range,
            "dynamicRangeDb":true_peak.zip(loudness).map(|(p,l)| p-l)
        }),
        blocks,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::smart_fade::Analysis;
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
            backfill: false,
            track_id: 1,
            path: path.to_string_lossy().into_owned(),
            start_ms: 1000,
            end_ms: Some(2000),
            duration_ms: 1000,
        };
        let (result, _) = analyse(&cue, || false).unwrap();
        let peaks = result["waveform"].as_array().unwrap();
        assert_eq!(peaks.len(), BINS);
        assert!(peaks.iter().all(|p| *p == 32));
        assert!(result["truePeakDb"].as_f64().unwrap() < -14.);
        assert!(analyse(&cue, || true).is_none());
        let smart: Analysis = serde_json::from_value(result["smartFade"].clone()).unwrap();
        assert_eq!(smart.duration_ms, 1000);
        assert!(smart.intro.energy.iter().all(|level| *level < 190));
        assert!(result["profile"]["energy"].is_number());
        let again = analyse(
            &Job {
                backfill: true,
                ..cue
            },
            || false,
        )
        .unwrap()
        .0;
        assert_eq!(again["profile"], result["profile"]);
        assert_eq!(again["smartFade"], result["smartFade"]);
    }
}
