//! What runs between conversion and the device when EQ or crossfeed is on.

use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
use tonearm_core::sound::{Crossfeed, SoundSettings};

use super::crossfeed::Bs2b;
use super::eq::Eq;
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

/// The output-format EQ and stereo crossfeed, followed by a single quantizer.
#[derive(Debug)]
pub struct Chain {
    format: AudioFormat,
    filters: Filters,
    previous: Option<Filters>,
    transition: Vec<f64>,
    ramp_frame: u32,
    pending: Option<SoundSettings>,
    quantizer: Quantizer,
    report_changed: bool,
    reported_clip: bool,
}

impl Chain {
    #[must_use]
    pub fn new(format: AudioFormat) -> Self {
        Self {
            format,
            filters: Filters::default(),
            previous: None,
            transition: Vec::new(),
            ramp_frame: 0,
            pending: None,
            quantizer: Quantizer::new(format),
            report_changed: false,
            reported_clip: false,
        }
    }

    pub fn set(&mut self, settings: &SoundSettings) {
        self.filters.set(settings, self.format);
        self.clear_clip();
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
        self.filters.active() || self.previous.is_some()
    }

    fn ramp_samples(&self) -> usize {
        ((self.format.sample_rate / 200).max(1) - self.ramp_frame) as usize
            * usize::from(self.format.channels)
    }

    /// After a bypass edit only this prefix needs DSP. The remainder can use the original PCM.
    pub fn processed_prefix(&self, len: usize) -> usize {
        if self.filters.active() {
            len
        } else {
            len.min(self.ramp_samples())
        }
    }

    pub fn process(&mut self, buf: &mut [f64]) -> Block {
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
        self.quantizer.quantize(buf)
    }

    #[must_use]
    pub fn describe(&self, fading: bool) -> Vec<String> {
        let mut parts = if self.filters.active() {
            self.filters.describe()
        } else {
            self.previous
                .as_ref()
                .map(Filters::describe)
                .unwrap_or_default()
        };
        if fading {
            parts.insert(0, "Crossfade".into());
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
