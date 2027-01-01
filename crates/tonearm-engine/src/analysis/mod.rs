//! Read-only analysis of PCM accepted by the output, after any format conversion.
//! All DSP runs on the subscriber's thread, independently of audio delivery.

// The analysis is f32 DSP. Buffer indices and sample rates are bounded before conversion.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

mod meters;
mod scope;
mod spatial;
pub use spatial::SpatialReading;
mod spectrum;
mod tap;

pub use meters::MeterReading;
pub use scope::GlowReading;
pub use tap::Tap;

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tonearm_core::signal_path::AudioFormat;

use meters::Meters;
use scope::{Glow, STEREO_PAIRS};
use spectrum::{BANDS, Spectrum};

#[derive(Debug, Default)]
struct Window {
    rate: u32,
    left: Vec<f32>,
    right: Vec<f32>,
}

/// The measurements requested by the visible consumers.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Kinds {
    pub spectrum: bool,
    pub spectrogram: bool,
    pub meters: bool,
    pub scope: bool,
    pub stereo: bool,
    pub glow: bool,
    /// Glow also tracks kicks and beats, for lighting.
    pub beats: bool,
    pub spatial: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Frame {
    pub spatial: Option<SpatialReading>,
    pub spectrum: Option<[f32; BANDS]>,
    pub spectrogram: Option<[f32; BANDS]>,
    pub meters: Option<MeterReading>,
    pub scope: Option<(Vec<f32>, Vec<f32>)>,
    pub stereo: Option<Vec<f32>>,
    pub glow: Option<GlowReading>,
}

/// Only subscribed processors are constructed or advanced.
#[derive(Debug)]
struct Analyser {
    kinds: Kinds,
    spectrum: Option<Spectrum>,
    meters: Option<Meters>,
    glow: Option<Glow>,
}

impl Analyser {
    fn new(kinds: Kinds) -> Self {
        Self {
            kinds,
            spectrum: (kinds.spectrum || kinds.spectrogram).then(Spectrum::default),
            meters: kinds.meters.then(Meters::default),
            glow: kinds.glow.then(|| Glow::new(kinds.beats)),
        }
    }

    fn history(&self, rate: u32) -> usize {
        let mut frames = 0;
        if self.spectrum.is_some() {
            frames = Spectrum::frames_needed(rate);
        }
        if self.kinds.scope {
            frames = frames.max(scope::frames_needed(rate));
        }
        if self.kinds.stereo {
            frames = frames.max(STEREO_PAIRS);
        }
        frames
    }

    fn frame(&mut self, w: &Window, fresh: usize, dt: f32, format: Option<AudioFormat>) -> Frame {
        let mut spectrum = None;
        let mut spectrogram = None;
        if let Some(s) = &mut self.spectrum {
            let bars = s.bands(w, dt);
            spectrum = self.kinds.spectrum.then_some(bars);
            spectrogram = self.kinds.spectrogram.then_some(s.instant);
        }
        Frame {
            spatial: None,
            spectrum,
            spectrogram,
            meters: self.meters.as_mut().map(|m| m.read(w, fresh, dt, format)),
            scope: self.kinds.scope.then(|| scope::scope(w)),
            stereo: self.kinds.stereo.then(|| scope::stereo(w)),
            glow: self.glow.as_mut().map(|g| g.read(w, fresh)),
        }
    }
}

struct Subscription(Arc<Tap>, bool);

impl Drop for Subscription {
    fn drop(&mut self) {
        self.0.unsubscribe(self.1);
    }
}

/// Dropping the handle wakes and stops the analyser. A disconnected receiver also
/// releases its tap immediately, even if the owner keeps the handle.
#[derive(Debug, Default)]
pub struct Visualizer {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Visualizer {
    /// Starts a worker for a nonempty subscription, at 1–60 frames per second.
    /// Returning false from `send` ends the subscription.
    ///
    /// # Errors
    /// Returns an error if the operating system cannot start the worker.
    pub fn start(
        tap: Arc<Tap>,
        kinds: Kinds,
        fps: u32,
        mut send: impl FnMut(Frame) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        if kinds == Kinds::default() {
            return Ok(Self::default());
        }
        let fps = fps.clamp(1, 60);
        let period = Duration::from_secs(1) / fps;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        tap.subscribe(kinds.spatial);
        let sub = Subscription(tap, kinds.spatial);
        let thread = thread::Builder::new()
            .name("tonearm-visualizer".into())
            .spawn(move || {
                let tap = &sub.0;
                let mut analyser = Analyser::new(kinds);
                let mut window = Window::default();
                let mut cursor: Option<tap::Cursor> = None;
                let mut last = Instant::now();
                while !flag.load(Ordering::Acquire) {
                    let now = Instant::now();
                    let dt = if cursor.is_none() { period } else { now - last };
                    last = now;
                    let rate = tap.rate();
                    let rate = if rate == 0 { 48_000 } else { rate };
                    let interval = if kinds.meters || kinds.glow {
                        (dt.as_secs_f64() * f64::from(rate)).round().max(1.0) as usize
                    } else {
                        0
                    };
                    let snap = tap.read(&mut window, analyser.history(rate), interval, cursor, now);
                    if cursor.is_some_and(|p| p.epoch != snap.cursor.epoch) {
                        analyser = Analyser::new(kinds);
                    }
                    cursor = Some(snap.cursor);
                    let mut frame =
                        analyser.frame(&window, snap.fresh, dt.as_secs_f32(), snap.format);
                    if kinds.spatial {
                        frame.spatial = snap.spatial;
                    }
                    if tap.epoch() == snap.cursor.epoch
                        && !flag.load(Ordering::Acquire)
                        && !send(frame)
                    {
                        break;
                    }
                    thread::park_timeout(period.saturating_sub(now.elapsed()));
                }
                drop(sub);
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }

    #[must_use]
    pub fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }
}

impl Drop for Visualizer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests;
