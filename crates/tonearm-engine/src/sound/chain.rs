//! Processing at the output rate, before the final quantization.

use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
use tonearm_core::sound::{Crossfeed, SoundSettings};

use super::crossfeed::Bs2b;
use super::eq::Eq;
use super::overlay::Overlay;
use crate::decode::Block;
use crate::process::Quantizer;

#[derive(Debug, Clone, Default)]
struct Filters {
    eq: Option<Eq>,
    eq_label: String,
    crossfeed: Option<(Bs2b, Crossfeed)>,
}

/// `−6.1`, `+2.0`, `0.0`, with a true minus sign.
fn signed(v: f64) -> String {
    if v <= -0.05 {
        format!("−{:.1}", -v)
    } else if v >= 0.05 {
        format!("+{v:.1}")
    } else {
        "0.0".into()
    }
}

impl Filters {
    fn set(&mut self, settings: &SoundSettings, format: AudioFormat) {
        let pcm = matches!(
            format.encoding,
            SampleEncoding::PcmInt | SampleEncoding::PcmFloat
        );
        let rate = format.sample_rate;
        let channels = usize::from(format.channels);
        match settings.eq.as_ref().filter(|p| pcm && !p.is_flat(rate)) {
            Some(p) => {
                let eq = match self.eq.take() {
                    Some(mut eq) => {
                        eq.update(p, rate);
                        eq
                    }
                    None => Eq::new(p, rate, channels),
                };
                let n = p.bands.len();
                self.eq_label = format!(
                    "EQ: {} ({n} {}, {} dB preamp)",
                    p.name,
                    if n == 1 { "band" } else { "bands" },
                    signed(eq.preamp_db()),
                );
                self.eq = Some(eq);
            }
            None => self.eq = None,
        }
        match settings.crossfeed.bs2b().filter(|_| pcm && channels == 2) {
            Some((fc, feed)) => match &mut self.crossfeed {
                Some((x, level)) => {
                    x.set(fc, feed, rate);
                    *level = settings.crossfeed;
                }
                None => self.crossfeed = Some((Bs2b::new(fc, feed, rate), settings.crossfeed)),
            },
            None => self.crossfeed = None,
        }
    }

    fn active(&self) -> bool {
        self.eq.is_some() || self.crossfeed.is_some()
    }

    fn process(&mut self, buf: &mut [f64]) {
        if let Some(eq) = &mut self.eq {
            eq.process(buf);
        }
        if let Some((x, _)) = &mut self.crossfeed {
            x.process(buf);
        }
    }

    fn describe(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if self.eq.is_some() {
            parts.push(self.eq_label.clone());
        }
        if let Some((_, level)) = &self.crossfeed {
            parts.push(format!("Crossfeed: {}", level.label()));
        }
        parts
    }
}

/// A sleep timer's fade: equal-power from full level to silence over `total` frames.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SleepFade {
    total: u64,
    done: u64,
}

impl SleepFade {
    fn gain(self) -> f64 {
        if self.done >= self.total {
            0.0
        } else {
            #[allow(clippy::cast_precision_loss)]
            let x = self.done as f64 / self.total as f64;
            (std::f64::consts::FRAC_PI_2 * x).cos()
        }
    }
}

/// A live change ramps from the actual gain, even when a second edit arrives
/// mid-ramp. A newly opened device starts directly at the saved level.
#[derive(Debug)]
struct Volume {
    level: u8,
    gain: f64,
    target: f64,
    remaining: u32,
}

impl Volume {
    fn new(level: u8) -> Self {
        let level = level.min(100);
        let target = (f64::from(level) / 100.0).powi(2);
        Self {
            level,
            gain: target,
            target,
            remaining: 0,
        }
    }

    fn active(&self) -> bool {
        self.level < 100 || self.remaining > 0
    }

    /// Return the first sample of a fully muted tail so even dither is silent.
    fn apply(&mut self, buf: &mut [f64], channels: usize) -> usize {
        if !self.active() {
            return buf.len();
        }
        let mut audible = 0;
        for frame in buf.chunks_exact_mut(channels) {
            if self.remaining > 0 {
                self.gain += (self.target - self.gain) / f64::from(self.remaining);
                self.remaining -= 1;
            }
            if self.remaining == 0 && self.level == 0 {
                break;
            }
            for v in frame {
                *v *= self.gain;
            }
            audible += channels;
        }
        buf[audible..].fill(0.0);
        audible
    }
}

/// The output-format EQ, stereo crossfeed and gain, followed by a single quantizer.
#[derive(Debug)]
pub struct Chain {
    pub overlay: Overlay,
    pub gain: super::gain::Gain,
    format: AudioFormat,
    filters: Filters,
    previous: Option<Filters>,
    transition: Vec<f64>,
    ramp_frame: u32,
    pending: Option<SoundSettings>,
    quantizer: Quantizer,
    volume: Volume,
    sleep: Option<SleepFade>,
    report_changed: bool,
    reported_clip: bool,
}

impl Chain {
    /// Starts fading to silence over `frames`. False for DSD, which can't be scaled.
    pub fn start_sleep_fade(&mut self, frames: u64) -> bool {
        if !matches!(
            self.format.encoding,
            SampleEncoding::PcmInt | SampleEncoding::PcmFloat
        ) {
            return false;
        }
        self.sleep = Some(SleepFade {
            total: frames.max(1),
            done: 0,
        });
        self.report_changed = true;
        true
    }

    #[must_use]
    pub fn sleeping(&self) -> bool {
        self.sleep.is_some()
    }

    /// Keep the gain and elapsed fraction when the output rate changes.
    pub fn sleep_fade(&self) -> Option<SleepFade> {
        self.sleep
    }

    pub fn resume_sleep_fade(&mut self, fade: SleepFade, frames: u64) {
        if self.start_sleep_fade(frames)
            && let Some(sleep) = &mut self.sleep
        {
            sleep.done = fade.done * frames / fade.total;
        }
    }

    /// The fade reached silence.
    #[must_use]
    pub fn sleep_faded(&self) -> bool {
        self.sleep.is_some_and(|f| f.done >= f.total)
    }

    /// Back to full level.
    pub fn stop_sleep_fade(&mut self) {
        if self.sleep.take().is_some() {
            self.report_changed = true;
        }
    }

    #[must_use]
    pub fn new(format: AudioFormat) -> Self {
        Self {
            overlay: Overlay::default(),
            gain: super::gain::Gain::default(),
            format,
            filters: Filters::default(),
            previous: None,
            transition: Vec::new(),
            ramp_frame: 0,
            pending: None,
            quantizer: Quantizer::new(format),
            volume: Volume::new(100),
            sleep: None,
            report_changed: false,
            reported_clip: false,
        }
    }

    pub fn set(&mut self, settings: &SoundSettings) {
        self.filters.set(settings, self.format);
        self.clear_clip();
    }

    pub fn set_volume(&mut self, level: u8, live: bool) {
        let mut volume = Volume::new(level);
        if live && (volume.target - self.volume.gain).abs() > f64::EPSILON {
            volume.gain = self.volume.gain;
            volume.remaining = (self.format.sample_rate / 200).max(1);
        }
        self.volume = volume;
    }

    pub fn check_volume(&self) -> tonearm_core::Result<()> {
        if self.volume.active()
            && matches!(
                self.format.encoding,
                SampleEncoding::Dsd | SampleEncoding::Dop
            )
        {
            return Err(tonearm_core::Error::UnsupportedFormat(
                "DSD requires hardware volume control. Check your amplifier before using 100%."
                    .into(),
            ));
        }
        Ok(())
    }

    pub fn clear_clip(&mut self) {
        self.quantizer.reset_clipped();
        self.reported_clip = false;
    }

    /// Keep the last audible settings through coalesced edits, then blend into the new filters
    /// over five milliseconds, even across a packet boundary, to avoid a gain or phase step.
    pub fn update(&mut self, settings: &SoundSettings) {
        if self.previous.is_some() && self.ramp_frame > 0 {
            self.pending = Some(settings.clone());
            return;
        }
        self.previous.get_or_insert_with(|| self.filters.clone());
        self.set(settings);
        if !self.filters.active() && self.previous.as_ref().is_some_and(|p| !p.active()) {
            self.previous = None;
        }
    }

    pub fn reset(&mut self) {
        self.gain.reset();
        self.set_volume(self.volume.level, false);
        self.sleep = None;
        self.previous = None;
        self.ramp_frame = 0;
        if let Some(settings) = self.pending.take() {
            self.set(&settings);
        }
        if let Some(eq) = &mut self.filters.eq {
            eq.reset();
        }
        if let Some((x, _)) = &mut self.filters.crossfeed {
            x.reset();
        }
        self.quantizer.reset_clipped();
        self.reported_clip = false;
        self.report_changed = true;
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.gain.frames() != 0
            || self.overlay.active()
            || self.filters.active()
            || self.previous.is_some()
            || self.sleep.is_some()
            || self.volume.active()
    }

    fn ramp_samples(&self) -> usize {
        ((self.format.sample_rate / 200).max(1) - self.ramp_frame) as usize
            * usize::from(self.format.channels)
    }

    /// After a bypass edit only this prefix needs DSP. The remainder can use the original PCM.
    pub fn processed_prefix(&self, len: usize) -> usize {
        if self.filters.active() || self.sleeping() || self.volume.level < 100 {
            len
        } else {
            let filter = if self.previous.is_some() {
                self.ramp_samples()
            } else {
                0
            };
            let frames = self
                .overlay
                .frames()
                .max(self.volume.remaining as usize)
                .max(self.gain.frames());
            len.min(filter.max(frames.saturating_mul(usize::from(self.format.channels))))
        }
    }

    pub fn normalize(&mut self, buf: &mut [f64], channels: usize) {
        self.report_changed |= self.gain.apply(buf, channels);
    }

    pub fn process(&mut self, buf: &mut [f64]) -> Block {
        self.report_changed |= self.overlay.process(buf);
        if let Some(mut old) = self.previous.take() {
            let n = buf.len().min(self.ramp_samples());
            self.transition.clear();
            self.transition.extend_from_slice(&buf[..n]);
            old.process(&mut self.transition);
            self.filters.process(buf);
            let channels = usize::from(self.format.channels);
            let frames = (self.format.sample_rate / 200).max(1);
            let steps = f64::from(frames.saturating_sub(1).max(1));
            for (frame, previous) in buf[..n]
                .chunks_exact_mut(channels)
                .zip(self.transition.chunks_exact(channels))
            {
                let weight = f64::from(self.ramp_frame) / steps;
                self.ramp_frame += 1;
                for (v, p) in frame.iter_mut().zip(previous) {
                    *v = p + (*v - p) * weight;
                }
            }
            if self.ramp_frame == frames {
                self.ramp_frame = 0;
                self.report_changed = true;
                if let Some(settings) = self.pending.take() {
                    self.update(&settings);
                }
            } else {
                self.previous = Some(old);
            }
        } else {
            self.filters.process(buf);
        }
        if let Some(fade) = &mut self.sleep {
            for frame in buf.chunks_exact_mut(usize::from(self.format.channels)) {
                let gain = fade.gain();
                for v in frame {
                    *v *= gain;
                }
                fade.done = (fade.done + 1).min(fade.total);
            }
        }
        let ramping = self.volume.remaining > 0;
        let end = self.volume.apply(buf, usize::from(self.format.channels));
        self.report_changed |= ramping && self.volume.remaining == 0 && self.volume.level == 100;
        let mut out = self.quantizer.quantize(&buf[..end]);
        if end < buf.len() {
            match &mut out {
                Block::Int(v) => v.resize(buf.len(), 0),
                Block::Float(v) => v.resize(buf.len(), 0.0),
            }
        }
        out
    }

    #[must_use]
    pub fn describe(&self, fading: Option<super::fade::Mode>) -> Vec<String> {
        let mut parts = if self.filters.active() {
            self.filters.describe()
        } else {
            self.previous
                .as_ref()
                .map(Filters::describe)
                .unwrap_or_default()
        };
        if let Some(layer) = self.overlay.description() {
            parts.insert(0, layer);
        }
        if let Some(summary) = self.gain.describe() {
            parts.insert(0, summary);
        }
        if let Some(mode) = fading {
            let summary = match mode {
                super::fade::Mode::Aligned(plan) => format!("Smart fade · {} ms", plan.length_ms),
                super::fade::Mode::Fixed | super::fade::Mode::Fallback => "Crossfade".into(),
            };
            parts.insert(0, summary);
        }
        if self.sleep.is_some() {
            parts.insert(0, "Sleep fade".into());
        }
        if self.volume.active() {
            parts.push(match self.volume.level {
                0 => "Volume: muted".into(),
                100 => "Volume: returning to 100%".into(),
                level => format!(
                    "Volume: {level}% ({} dB)",
                    signed(20.0 * self.volume.target.log10())
                ),
            });
        }
        if parts.is_empty() {
            return parts;
        }
        if self.format.encoding == SampleEncoding::PcmInt {
            parts.push(format!("Dither to {}-bit", self.format.bit_depth));
        }
        if self.quantizer.clipped() {
            parts.push("Clipped".into());
        }
        parts
    }

    pub fn take_report_change(&mut self) -> bool {
        let clipped = self.quantizer.clipped();
        let changed = std::mem::take(&mut self.report_changed) || self.reported_clip != clipped;
        self.reported_clip = clipped;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(rate: u32) -> AudioFormat {
        AudioFormat {
            sample_rate: rate,
            bit_depth: 24,
            channels: 1,
            encoding: SampleEncoding::PcmFloat,
        }
    }

    #[test]
    fn a_sleep_fade_follows_an_equal_power_curve_to_silence() {
        let mut chain = Chain::new(pcm(1000));
        assert!(chain.start_sleep_fade(1000));
        assert!(chain.active());
        let mut buf = vec![1.0; 1200];
        chain.process(&mut buf);
        assert!((buf[0] - 1.0).abs() < 1e-9);
        assert!((buf[500] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert!(buf[1000..].iter().all(|&v| v == 0.0));
        assert!(chain.sleep_faded());
        assert_eq!(chain.describe(None)[0], "Sleep fade");
        chain.stop_sleep_fade();
        assert!(!chain.active() && !chain.sleeping());
    }

    #[test]
    fn dsd_cannot_fade() {
        let mut chain = Chain::new(AudioFormat {
            sample_rate: 2_822_400,
            bit_depth: 1,
            channels: 2,
            encoding: SampleEncoding::Dsd,
        });
        assert!(!chain.start_sleep_fade(1000));
        assert!(!chain.sleeping());
    }

    #[test]
    fn a_reset_cancels_the_fade() {
        let mut chain = Chain::new(pcm(1000));
        chain.start_sleep_fade(1000);
        chain.reset();
        assert!(!chain.sleeping());
    }
}
