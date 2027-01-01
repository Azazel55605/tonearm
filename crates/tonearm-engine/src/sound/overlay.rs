//! A session-only ambient layer. Its clock counts music frames reaching
//! the output, independently of track boundaries, pauses and seeks.
use crate::Samples;
use crate::process::{Converter, to_f64};
use tonearm_core::ambient::{BLOCK, Format, Mix, RATES, Renderer};
use tonearm_core::signal_path::{AudioFormat, SampleEncoding};

/// Keep the request across temporary suspensions (DSD or a soundscape).
/// Only an active overlay needs a renderer and PCM storage.
#[derive(Debug, Default)]
pub(crate) struct Overlay {
    mix: Option<Box<Mix>>,
    route: Option<AudioFormat>,
    voice: Option<Box<Voice>>,
    level: u8,
    gain: f64,
    remaining: u32,
}

impl Overlay {
    pub fn bind(&mut self, route: Option<AudioFormat>) {
        let route = route.filter(|f| {
            matches!(
                f.encoding,
                SampleEncoding::PcmInt | SampleEncoding::PcmFloat
            ) && (8_000..=384_000).contains(&f.sample_rate)
                && f.channels > 0
        });
        if self.route == route {
            return;
        }
        self.route = route;
        if self.level == 0 {
            self.clear();
        } else {
            self.refresh();
        }
    }

    pub fn set(&mut self, mix: Option<Box<Mix>>, level: u8, live: bool) {
        let level = if mix.is_some() { level.min(100) } else { 0 };
        if level > 0 && self.mix != mix {
            self.mix = mix;
            self.refresh();
        }
        self.level = level;
        if let Some(format) = self.route.filter(|_| live && self.voice.is_some()) {
            // Ramp from the last audible level, including during rapid edits.
            self.remaining = (format.sample_rate / 50).max(1);
        } else if level == 0 {
            self.clear();
        } else {
            self.gain = self.target();
            self.remaining = 0;
        }
    }

    fn clear(&mut self) {
        self.mix = None;
        self.voice = None;
        self.remaining = 0;
        self.gain = 0.;
    }

    fn refresh(&mut self) {
        let (Some(mix), Some(route)) = (self.mix.as_deref(), self.route) else {
            return;
        };
        let channels = match route.channels {
            8 => mix.channels(),
            6 => mix.channels().min(6),
            _ => 2,
        };
        let mut start = 0;
        if let Some(voice) = &mut self.voice {
            if voice.rate == route.sample_rate && voice.channels == usize::from(channels) {
                let _ = voice.renderer.preview(mix.clone());
                return;
            }
            start = (voice.played * u64::from(route.sample_rate)).div_ceil(u64::from(voice.rate));
        }
        self.voice = Voice::new(mix, channels, route.sample_rate, start).map(Box::new);
    }

    fn target(&self) -> f64 {
        // Fixed headroom, independent of peaks in either source. At 100%
        // both sources contribute equally. At 0% music is unchanged.
        let level = f64::from(self.level);
        level / (100. + level)
    }

    pub fn active(&self) -> bool {
        self.route.is_some() && self.voice.is_some()
    }

    pub fn frames(&self) -> usize {
        if !self.active() {
            0
        } else if self.level == 0 {
            self.remaining as usize
        } else {
            usize::MAX
        }
    }

    pub fn description(&self) -> Option<String> {
        self.active()
            .then(|| format!("Ambient sound: {}%", self.level))
    }

    /// Returns true once the final release ramp has completed.
    pub fn process(&mut self, pcm: &mut [f64]) -> bool {
        let target = self.target();
        let (Some(route), Some(voice)) = (self.route, self.voice.as_mut()) else {
            return false;
        };
        for frame in pcm.chunks_exact_mut(usize::from(route.channels)) {
            if self.remaining > 0 {
                self.gain += (target - self.gain) / f64::from(self.remaining);
                self.remaining -= 1;
            }
            if self.remaining == 0 && self.level == 0 {
                self.clear();
                return true;
            }
            let Some(ambient) = voice.next() else {
                self.clear();
                return true;
            };
            if let [mono] = frame {
                *mono += self.gain * (ambient[0].midpoint(ambient[1]) - *mono);
            } else {
                for (i, sample) in frame.iter_mut().enumerate() {
                    *sample += self.gain * (ambient.get(i).copied().unwrap_or(0.) - *sample);
                }
            }
        }
        false
    }
}

/// The renderer emits 512 frames at a time. Music buffers can have any
/// length, so keep the unused portion instead of advancing the scene early.
#[derive(Debug)]
struct Voice {
    rate: u32,
    channels: usize,
    played: u64,
    renderer: Renderer,
    next_block: u64,
    converter: Option<Converter>,
    pending: Vec<f64>,
    offset: usize,
}

impl Voice {
    fn new(mix: &Mix, channels: u8, rate: u32, played: u64) -> Option<Self> {
        let mut format = Format {
            sample_rate: rate,
            bit_depth: 32,
        };
        // Low-rate recordings may lie outside the synthesis rates. Resample
        // just the ambience, leaving the music at the negotiated output rate.
        let converter = if RATES.contains(&rate) {
            None
        } else {
            format.sample_rate = 48_000;
            let to = AudioFormat {
                sample_rate: rate,
                bit_depth: 32,
                channels: u16::from(channels),
                encoding: SampleEncoding::PcmInt,
            };
            let from = AudioFormat {
                sample_rate: format.sample_rate,
                ..to
            };
            Some(Converter::new(from, to).ok()?)
        };
        let at = played * u64::from(format.sample_rate) / u64::from(rate);
        let channels = usize::from(channels);
        Some(Self {
            rate,
            channels,
            played,
            converter,
            renderer: Renderer::new(mix.clone(), format).ok()?.endless(),
            next_block: at / BLOCK as u64 * BLOCK as u64,
            pending: Vec::with_capacity(BLOCK * channels),
            offset: usize::try_from(
                (at % BLOCK as u64) * u64::from(rate) / u64::from(format.sample_rate),
            )
            .ok()?
                * channels,
        })
    }

    fn fill(&mut self) {
        let mut raw = [0; BLOCK * 8];
        if self.channels == 8 {
            self.renderer.render_71(self.next_block, &mut raw);
        } else if self.channels == 6 {
            self.renderer
                .render_surround(self.next_block, (&mut raw[..BLOCK * 6]).try_into().unwrap());
        } else {
            self.renderer
                .render(self.next_block, (&mut raw[..BLOCK * 2]).try_into().unwrap());
        }
        self.next_block += BLOCK as u64;
        let samples = Samples::Int(&raw[..BLOCK * self.channels]);
        if let Some(c) = &mut self.converter {
            c.process_samples(samples, &mut self.pending);
        } else {
            to_f64(samples, 32, &mut self.pending);
        }
    }

    fn next(&mut self) -> Option<&[f64]> {
        // A converter may buffer its input, especially at unusual rates.
        // A stalled converter must never stall the player.
        let mut blocks = 0;
        while self.offset >= self.pending.len() {
            if blocks >= 256 {
                return None;
            }
            blocks += 1;
            self.offset -= self.pending.len();
            self.pending.clear();
            self.fill();
        }
        let start = self.offset;
        self.offset += self.channels;
        self.played += 1;
        self.pending.get(start..self.offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(rate: u32) -> AudioFormat {
        AudioFormat {
            sample_rate: rate,
            channels: 2,
            bit_depth: 24,
            encoding: SampleEncoding::PcmInt,
        }
    }

    #[test]
    fn live_levels_ramp_from_the_last_gain_and_release_restores_the_original_pcm() {
        let mix = Mix::presets()[0].1.clone();
        let mut layer = Overlay::default();
        layer.bind(Some(pcm(48_000)));
        layer.set(Some(Box::new(mix.clone())), 100, true);
        let mut audio = [1.; 480 * 2];
        layer.process(&mut audio);
        assert!((layer.gain - 0.25).abs() < 1e-10);
        assert!(audio[0] > 0.998);
        assert!(audio.iter().all(|v| v.abs() <= 1.));
        layer.set(Some(Box::new(mix)), 25, true);
        layer.process(&mut audio);
        assert!((layer.gain - 0.225).abs() < 1e-10);
        layer.set(None, 0, true);
        assert_eq!(layer.frames(), 960);
        let mut release = [0.75; 1024 * 2];
        assert!(layer.process(&mut release));
        assert!(!layer.active());
        assert_eq!(layer.frames(), 0);
        assert_eq!(&release[960 * 2..], &[0.75; 64 * 2]);
    }

    #[test]
    fn overlay_resamples_only_the_scene_at_low_music_rates_and_keeps_time_on_reroute() {
        let mut layer = Overlay::default();
        layer.set(Some(Box::new(Mix::presets()[1].1.clone())), 40, false);
        layer.bind(Some(pcm(32_000)));
        // Let the sound fade in first.
        layer.process(&mut vec![0.; 64_000 * 2]);
        let mut pcm32 = vec![0.; 3200 * 2];
        layer.process(&mut pcm32);
        assert!(
            pcm32
                .as_chunks::<200>()
                .0
                .iter()
                .all(|part| part.iter().any(|v| v.abs() > 0.001))
        );
        layer.bind(None);
        assert!(!layer.active());
        layer.bind(Some(pcm(48_000)));
        let voice = layer.voice.as_ref().unwrap();
        assert_eq!(voice.played, 96_000 + 4800);
        assert!(voice.converter.is_none());
    }
}
