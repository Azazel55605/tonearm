//! A cast receiver can buffer a whole file. Meter a separate, seekable
//! reader at the transport position rather than watching HTTP transfers.
use crate::{Frame, Levels};
use std::{
    io::{Read, Seek, SeekFrom},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tonearm_core::{
    ambient::{Mix, Wave},
    glow::Glow,
    smart_fade::Analysis,
};
use tonearm_decode::{Block, Decoder, StreamReader};

struct Ambient(Wave);
impl Read for Ambient {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(out)
    }
}
impl Seek for Ambient {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}
impl StreamReader for Ambient {
    fn byte_len(&self) -> Option<u64> {
        Some(self.0.byte_len())
    }
}

#[derive(Debug)]
pub struct Meter {
    decoder: Decoder,
    start_ms: u64,
    glow: Glow,
    /// Music tracks kicks and beats; ambient sound follows its level.
    beats: bool,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Meter {
    pub fn file(path: &std::path::Path, start_ms: u64) -> Option<Self> {
        Self::new(Decoder::open_file(path).ok()?, start_ms)
    }

    pub fn stream(reader: Box<dyn StreamReader>, ext: Option<&str>, start_ms: u64) -> Option<Self> {
        if !reader.is_seekable() {
            return None;
        }
        Self::new(Decoder::open_stream(reader, ext).ok()?, start_ms)
    }

    pub fn ambient(mix: Mix) -> Option<Self> {
        let mut meter = Self::stream(Box::new(Ambient(Wave::new(mix).ok()?)), Some("wav"), 0)?;
        meter.beats = false;
        meter.glow = Glow::default();
        Some(meter)
    }

    fn new(decoder: Decoder, start_ms: u64) -> Option<Self> {
        let format = decoder.info().format;
        if !(8_000..=768_000).contains(&format.sample_rate) || format.channels == 0 {
            return None;
        }
        Some(Self {
            decoder,
            start_ms,
            glow: Glow::with_beats(),
            beats: true,
            left: vec![],
            right: vec![],
        })
    }

    #[allow(clippy::cast_precision_loss)]
    fn read(&mut self, position_ms: u64) -> Option<Levels> {
        let format = self.decoder.info().format;
        let rate = u64::from(format.sample_rate);
        let channels = usize::from(format.channels);
        let goal = position_ms.checked_add(self.start_ms)?.checked_mul(rate)? / 1000;
        let cursor = self.decoder.position();
        if cursor > goal + rate / 4 || goal > cursor + rate / 2 || (cursor == 0 && goal > 0) {
            self.decoder.seek(goal).ok()?;
            self.glow = if self.beats {
                Glow::with_beats()
            } else {
                Glow::default()
            };
        }
        let end = goal + rate / 10;
        if self.decoder.position() >= end {
            return None;
        }
        self.left.clear();
        self.right.clear();
        let scale = 2_f32.powi(1 - i32::from(format.bit_depth));
        while self.decoder.position() < end {
            let Some(block) = self.decoder.next_block().ok()? else {
                break;
            };
            match block {
                Block::Int(data) => {
                    for ch in data.chunks_exact(channels) {
                        self.left.push(ch[0] as f32 * scale);
                        self.right.push(ch[1 % channels] as f32 * scale);
                    }
                }
                Block::Float(data) => {
                    for ch in data.chunks_exact(channels) {
                        self.left.push(ch[0]);
                        self.right.push(ch[1 % channels]);
                    }
                }
            }
        }
        if self.left.is_empty() {
            return None;
        }
        Some(
            self.glow
                .measure(format.sample_rate, &self.left, &self.right),
        )
    }
}

#[derive(Default, Debug)]
struct Reading {
    analysis: Option<Analysis>,
    color: Option<String>,
    levels: Option<(u64, Levels)>,
}

/// Only use reliable timestamps inside measured passages. Live hits keep
/// their strength, and the beat tracker takes over in the unmeasured middle.
fn align_pulse(grid: &Analysis, at: u64, levels: &mut Levels) {
    let Some(pulse) = levels.pulse.as_mut() else {
        return;
    };
    let Some(edge) = [&grid.intro, &grid.outro]
        .into_iter()
        .filter(|e| {
            (0.6..=1.).contains(&e.beat_confidence)
                && (e.start_ms..e.end_ms).contains(&at)
                && e.beats_ms.first().is_some_and(|&t| at >= t)
                && e.beats_ms
                    .last()
                    .is_some_and(|&t| at <= t.saturating_add(100))
        })
        .max_by(|a, b| a.beat_confidence.total_cmp(&b.beat_confidence))
    else {
        return;
    };
    let i = edge.beats_ms.partition_point(|&ms| ms <= at);
    let Some(&beat) = edge.beats_ms[..i].last() else {
        return;
    };
    pulse.confidence = edge.beat_confidence;
    pulse.beat = if at.saturating_sub(beat) >= 100 || levels.loudness < 0.08 {
        0.
    } else if edge.downbeat_confidence >= 0.5 && edge.downbeats_ms.binary_search(&beat).is_ok() {
        1.
    } else {
        0.5 + 0.4 * edge.beat_confidence
    };
}

#[derive(Debug)]
struct Live {
    identity: (i64, u64, bool),
    position: AtomicU64,
    reading: Mutex<Reading>,
}

/// No decoder on local outputs. The app supplies their post-output tap.
#[derive(Default, Debug)]
pub struct Follow {
    live: Option<Arc<Live>>,
    clock: Option<(u64, Instant)>,
}

impl Follow {
    pub fn frame(
        &mut self,
        track: i64,
        load: u64,
        reactive: bool,
        position: u64,
        tap: Option<Levels>,
        open: impl FnOnce() -> (Option<String>, Option<Meter>, Option<Analysis>) + Send + 'static,
    ) -> Frame {
        let identity = (track, load, reactive);
        let now = Instant::now();
        if self.live.as_ref().is_some_and(|a| a.identity != identity) {
            self.live = None;
        }
        let live = self.live.get_or_insert_with(|| {
            self.clock = None;
            let source = Arc::new(Live {
                identity,
                position: AtomicU64::new(position),
                reading: Mutex::default(),
            });
            let weak = Arc::downgrade(&source);
            let _ = std::thread::Builder::new()
                .name("lighting-meter".into())
                .spawn(move || {
                    let (color, meter, analysis) = open();
                    if let Some(live) = weak.upgrade() {
                        let mut reading =
                            live.reading.lock().unwrap_or_else(PoisonError::into_inner);
                        reading.color = color;
                        reading.analysis = analysis;
                    }
                    let Some(mut meter) = meter else {
                        return;
                    };
                    while let Some(live) = weak.upgrade() {
                        let at = live.position.load(Ordering::Relaxed);
                        if let Some(value) = meter.read(at) {
                            live.reading
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .levels = Some((at, value));
                        }
                        drop(live);
                        std::thread::sleep(Duration::from_millis(40));
                    }
                });
            source
        });
        // UPnP positions often arrive only once per second. Interpolate
        // between reports, but never run far ahead of a stalled receiver.
        let at = match self.clock {
            Some((pos, at)) if pos == position => position.saturating_add(
                u64::try_from(now.duration_since(at).as_millis())
                    .unwrap_or_default()
                    .min(1200),
            ),
            _ => {
                self.clock = Some((position, now));
                position
            }
        };
        live.position.store(at, Ordering::Relaxed);
        let reading = live.reading.lock().unwrap_or_else(PoisonError::into_inner);
        let mut levels = tap.or_else(|| {
            reading
                .levels
                .filter(|(pos, _)| at.abs_diff(*pos) < 450)
                .map(|(_, v)| v)
        });
        if let (Some(grid), Some(value)) = (&reading.analysis, &mut levels) {
            align_pulse(grid, at, value);
        }
        Frame {
            track,
            position_ms: at,
            color: reading.color.clone(),
            levels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn cached_beats_respect_measured_windows_and_preserve_live_kicks() {
        let mut grid = Analysis::default();
        grid.intro.end_ms = 2_000;
        grid.intro.beat_confidence = 0.8;
        grid.intro.downbeat_confidence = 0.7;
        grid.intro.beats_ms = vec![200, 700, 1200, 1700];
        grid.intro.downbeats_ms = vec![200];
        let live = tonearm_core::pulse::Pulse {
            hit: 0.65,
            beat: 0.3,
            confidence: 0.4,
        };
        let mut reading = Levels {
            loudness: 0.75,
            bass: 0.5,
            pulse: Some(live),
        };
        align_pulse(&grid, 250, &mut reading);
        let aligned = reading.pulse.unwrap();
        assert!(aligned.beat > 0.99 && (aligned.hit - live.hit).abs() < 0.001);
        align_pulse(&grid, 400, &mut reading);
        assert!(reading.pulse.unwrap().beat.abs() < 0.001);
        reading.pulse = Some(live);
        align_pulse(&grid, 20_000, &mut reading);
        assert_eq!(reading.pulse, Some(live));
        grid.intro.beat_confidence = 0.1;
        align_pulse(&grid, 205, &mut reading);
        assert_eq!(reading.pulse, Some(live));
    }

    // Real mono PCM. One second of silence, then low bass, then silence.
    // The test simulates a receiver jumping in either direction and a CUE cut.
    fn wav() -> tempfile::NamedTempFile {
        let mut file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
        let data = 3 * 16_000_u32;
        file.write_all(b"RIFF").unwrap();
        file.write_all(&(36 + data).to_le_bytes()).unwrap();
        file.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0").unwrap();
        file.write_all(&8000_u32.to_le_bytes()).unwrap();
        file.write_all(&16_000_u32.to_le_bytes()).unwrap();
        file.write_all(b"\x02\0\x10\0data").unwrap();
        file.write_all(&data.to_le_bytes()).unwrap();
        let samples = (0..24_000)
            .flat_map(|i| {
                let value: i16 = if (8000..16_000).contains(&i) {
                    if i % 160 < 80 { 14000 } else { -14000 }
                } else {
                    0
                };
                value.to_le_bytes()
            })
            .collect::<Vec<_>>();
        file.write_all(&samples).unwrap();
        file
    }

    #[test]
    fn cast_energy_follows_render_time_and_cue_offsets() {
        let input = wav();
        let mut meter = Meter::file(input.path(), 0).unwrap();
        assert!(meter.read(0).unwrap().loudness < 0.01);
        assert!(meter.read(1200).unwrap().bass > 0.7);
        assert!(meter.read(2200).unwrap().loudness < 0.01);
        assert!(meter.read(1100).unwrap().bass > 0.7);
        let mut cue = Meter::file(input.path(), 1000).unwrap();
        assert!(cue.read(0).unwrap().bass > 0.7);
    }

    #[test]
    fn ambient_meter_reads_the_generated_audio_at_a_seek_point() {
        let mut meter = Meter::ambient(Mix {
            brown: 80,
            ..Mix::default()
        })
        .unwrap();
        let levels = meter.read(150_000).unwrap();
        assert!(levels.bass > 0.1 && levels.loudness > 0.1);
    }
}
