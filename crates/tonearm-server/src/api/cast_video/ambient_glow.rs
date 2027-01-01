//! Ambient sound is nearly constant in bass, and some sounds have none, so
//! the music halo (a 150 Hz RMS meter) stays still. Measure the full band
//! against its own recent range and its last half second instead. The
//! encoder's input carries it as a third channel, so the sound is generated
//! once and encoding starts straight away.
use std::io::{self, Read, Seek, SeekFrom};

use tonearm_core::ambient::{FRAME, HEADER, Mix, RATE, Wave};

/// Analysed before a batch so its range and envelope match the last one.
const WARM_MS: u64 = 4000;
/// The narrowest range stretched to the full halo, in dB.
const MIN_SPAN: f32 = 6.0;
/// The widest, so a silent pause doesn't flatten everything after it.
const MAX_SPAN: f32 = 20.0;
/// The sound fades in. The halo starts once its real level is known.
const FADE_MS: u64 = 2000;
/// Video frames generated per read.
const FRAMES_PER_READ: u64 = 15;

/// The halo's opacity, one video frame at a time.
struct Halo {
    slow: f32,
    fast: f32,
    decay: f32,
    state: Option<(f32, f32, f32)>,
    envelope: f32,
}

impl Halo {
    #[allow(clippy::cast_precision_loss)]
    fn new(fps: u32, decay: f32) -> Self {
        Self {
            slow: 1.0 - (-1.0 / (fps as f32 * 8.0)).exp(),
            fast: 1.0 - (-1.0 / (fps as f32 * 0.5)).exp(),
            decay,
            state: None,
            envelope: 0.0,
        }
    }

    /// Takes one frame of 16-bit stereo samples; returns 0 to 1.
    #[allow(clippy::cast_precision_loss)]
    fn frame(&mut self, pcm: &[u8]) -> f32 {
        let samples = pcm.as_chunks::<4>().0;
        let power = samples
            .iter()
            .map(|s| {
                let l = f32::from(i16::from_le_bytes([s[0], s[1]]));
                let r = f32::from(i16::from_le_bytes([s[2], s[3]]));
                ((l + r) / 65_536.0).powi(2)
            })
            .sum::<f32>()
            / samples.len().max(1) as f32;
        let db = (10.0 * (power + 1e-10).log10()).max(-90.0);
        let (low, high, mean) = self.state.get_or_insert((db, db, db));
        // Extremes are taken at once and relax over several seconds.
        *low = if db < *low {
            db
        } else {
            *low + (db - *low) * self.slow
        };
        *high = if db > *high {
            db
        } else {
            *high + (db - *high) * self.slow
        };
        *low = low.max(*high - MAX_SPAN);
        let place = ((db - *low) / (*high - *low).max(MIN_SPAN)).clamp(0.0, 1.0);
        // A gust, wave, crackle or roll of thunder against the last half second.
        let rise = ((db - *mean) / MIN_SPAN).clamp(0.0, 1.0);
        *mean += (db - *mean) * self.fast;
        self.envelope = (0.65 * place + 0.6 * rise)
            .clamp(0.0, 1.0)
            .max(self.envelope * self.decay);
        self.envelope
    }
}

/// The encoder's ambient input: 48 kHz 16-bit stereo, plus the halo's
/// opacity as a third channel, held for each video frame.
pub(super) struct Source {
    wave: Wave,
    halo: Option<(Halo, u64)>,
    /// Sample positions: the next to generate, the first and the end to send.
    next: u64,
    begin: u64,
    end: u64,
}

impl Source {
    /// `halo` is the video frame rate and the envelope's per-frame decay.
    pub(super) fn new(
        mix: &Mix,
        start_ms: u64,
        ms: u64,
        halo: Option<(u32, f32)>,
    ) -> io::Result<Self> {
        let rate = u64::from(RATE) / 1000;
        let (begin, end) = (start_ms * rate, (start_ms + ms) * rate);
        let (next, halo) = match halo {
            Some((fps, decay)) => {
                // Frames sit on a grid from the start of the sound, as the
                // encoder's meter reads them.
                let samples = u64::from(RATE / fps);
                let warm = begin.saturating_sub(WARM_MS * rate) / samples * samples;
                (warm, Some((Halo::new(fps, decay), samples)))
            }
            None => (begin, None),
        };
        let mut wave = Wave::new(mix.clone()).map_err(io::Error::other)?;
        wave.seek(SeekFrom::Start(HEADER + next * FRAME))?;
        Ok(Self {
            wave,
            halo,
            next,
            begin,
            end,
        })
    }

    pub(super) fn channels(&self) -> u8 {
        if self.halo.is_some() { 3 } else { 2 }
    }

    /// The next part of the input; empty at the end.
    pub(super) fn read(&mut self) -> io::Result<Vec<u8>> {
        let Some((halo, samples)) = &mut self.halo else {
            let n = (self.end - self.next).min(16_384);
            let mut out = vec![0; usize::try_from(n * FRAME).map_err(io::Error::other)?];
            self.wave.read_exact(&mut out)?;
            self.next += n;
            return Ok(out);
        };
        let mut out = Vec::new();
        let mut pcm = Vec::new();
        // The warm-up before `begin` is measured but not sent.
        let mut sent = 0;
        while sent < FRAMES_PER_READ && self.next < self.end {
            if self.next >= self.begin {
                sent += 1;
            }
            let n = (*samples).min(self.end - self.next);
            pcm.resize(usize::try_from(n * FRAME).map_err(io::Error::other)?, 0);
            self.wave.read_exact(&mut pcm)?;
            if self.next < FADE_MS * u64::from(RATE) / 1000 {
                halo.state = None;
            }
            #[allow(clippy::cast_possible_truncation)]
            let level = ((halo.frame(&pcm) * f32::from(i16::MAX)).round() as i16).to_le_bytes();
            let skip =
                usize::try_from(self.begin.saturating_sub(self.next)).map_err(io::Error::other)?;
            for sample in pcm.as_chunks::<4>().0.iter().skip(skip) {
                out.extend_from_slice(sample);
                out.extend_from_slice(&level);
            }
            self.next += n;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One opacity byte per video frame from `start_ms`, read from a source.
    fn levels(mix: &Mix, start_ms: u64, frames: u64, fps: u32, decay: f32) -> io::Result<Vec<u8>> {
        let samples = u64::from(RATE / fps);
        let ms = frames * samples * 1000 / u64::from(RATE);
        let mut source = Source::new(mix, start_ms, ms, Some((fps, decay)))?;
        let mut out = Vec::new();
        loop {
            let data = source.read()?;
            if data.is_empty() {
                break;
            }
            out.extend(
                data.as_chunks::<6>()
                    .0
                    .iter()
                    .step_by(usize::try_from(samples).unwrap())
                    .map(|s| {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let v = (f32::from(i16::from_le_bytes([s[4], s[5]])) / f32::from(i16::MAX)
                            * 255.0)
                            .round() as u8;
                        v
                    }),
            );
        }
        Ok(out)
    }

    #[test]
    fn the_sound_is_unchanged_and_the_halo_holds_for_each_video_frame() {
        let mix = Mix {
            ocean: 80,
            ..Mix::default()
        };
        // A batch after the first: 320 ms of preroll, off the 30 fps grid.
        let (start, ms) = (6400 - 320, 1000);
        let mut source = Source::new(&mix, start, ms, Some((30, 0.77))).unwrap();
        assert_eq!(source.channels(), 3);
        let mut data = Vec::new();
        loop {
            let part = source.read().unwrap();
            if part.is_empty() {
                break;
            }
            data.extend(part);
        }
        let frames = data.as_chunks::<6>().0;
        assert_eq!(frames.len(), 48 * 1000);
        let mut wave = Wave::new(mix.clone()).unwrap();
        wave.seek(SeekFrom::Start(HEADER + start * 48 * FRAME))
            .unwrap();
        let mut expected = vec![0; 48 * 1000 * 4];
        wave.read_exact(&mut expected).unwrap();
        let stereo: Vec<u8> = frames.iter().flat_map(|f| f[..4].to_vec()).collect();
        assert_eq!(stereo, expected);
        // The level only changes on the 1600-sample grid from the sound's start.
        for (i, pair) in frames.windows(2).enumerate() {
            let at = start * 48 + i as u64 + 1;
            if !at.is_multiple_of(1600) {
                assert_eq!(
                    pair[0][4..],
                    pair[1][4..],
                    "level changed mid-frame at {at}"
                );
            }
        }
        let plain = Source::new(&mix, start, ms, None).unwrap();
        assert_eq!(plain.channels(), 2);
    }

    fn spread(mix: &Mix) -> (u8, u8) {
        let values = levels(mix, 6400, 600, 30, 0.77).unwrap();
        assert_eq!(values.len(), 600);
        let mut sorted = values.clone();
        sorted.sort_unstable();
        (sorted[60], sorted[540])
    }

    #[test]
    fn changing_sounds_move_the_halo_and_constant_noise_stays_still() {
        for mix in [
            Mix {
                ocean: 80,
                ..Mix::default()
            },
            Mix {
                wind: 75,
                ..Mix::default()
            },
            Mix {
                brown: 75,
                ..Mix::default()
            },
        ] {
            let (low, high) = spread(&mix);
            assert!(high - low > 60, "{mix:?}: {low}..{high}");
        }
        let (low, high) = spread(&Mix {
            white: 60,
            ..Mix::default()
        });
        assert!(high - low < 40, "white noise: {low}..{high}");
    }

    #[test]
    fn a_batch_continues_the_previous_one() {
        let mix = Mix {
            ocean: 80,
            ..Mix::default()
        };
        for start in [3200, 64_000, 70_400, 76_800] {
            let whole = levels(&mix, start, 192, 30, 0.77).unwrap();
            let later = levels(&mix, start + 3200, 96, 30, 0.77).unwrap();
            let diff = whole[96..]
                .iter()
                .zip(&later)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(diff <= 12, "levels jump by {diff} at {start} ms");
        }
    }
}
