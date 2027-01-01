//! A bounded history of post-conversion PCM. Only the reader allocates or waits.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use tonearm_core::signal_path::{AudioFormat, SampleEncoding};

use super::Window;
use crate::Samples;

// Over two seconds at 384 kHz, including the output queue and FFT history.
pub(super) const CAPACITY: usize = 1 << 20;
const NO_REPORT: u64 = u64::MAX;

#[derive(Debug, Default)]
struct Ring {
    spatial: super::spatial::History,
    left: Vec<f32>,
    right: Vec<f32>,
    epoch: u64,
    written: u64,
    last_write: Option<Instant>,
    block_frames: u64,
    format: Option<AudioFormat>,
}

impl Ring {
    fn put(&mut self, left: f32, right: f32) {
        let at = self.written as usize & (CAPACITY - 1);
        self.left[at] = left;
        self.right[at] = right;
        self.written += 1;
    }

    fn skip(&mut self, frames: usize) {
        let count = frames.min(CAPACITY);
        let at = self.written as usize & (CAPACITY - 1);
        let first = count.min(CAPACITY - at);
        for channel in [&mut self.left, &mut self.right] {
            channel[at..at + first].fill(0.0);
            channel[..count - first].fill(0.0);
        }
        self.written += frames as u64;
    }
}

/// The cursor tracks *audible* samples, so overlapping FFT windows never double-count clips.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Cursor {
    pub epoch: u64,
    pub heard: u64,
}

pub(super) struct Snapshot {
    pub spatial: Option<super::SpatialReading>,
    pub cursor: Cursor,
    pub fresh: usize,
    pub format: Option<AudioFormat>,
}

/// A read-only tap on the engine's output. Idle playback only does an atomic load per block.
#[derive(Debug)]
pub struct Tap {
    subscribers: AtomicUsize,
    epoch: AtomicU64,
    delay_ms: AtomicU64,
    playing: AtomicBool,
    missed: AtomicUsize,
    rate: AtomicU32,
    ring: Mutex<Ring>,
}

impl Default for Tap {
    fn default() -> Self {
        Self {
            subscribers: 0.into(),
            epoch: 0.into(),
            delay_ms: NO_REPORT.into(),
            playing: true.into(),
            missed: 0.into(),
            rate: 0.into(),
            ring: Mutex::default(),
        }
    }
}

impl Tap {
    pub(super) fn subscribe(&self, spatial: bool) {
        let mut ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        if spatial {
            ring.spatial.subscribe();
        }
        if !self.active() {
            ring.left.resize(CAPACITY, 0.0);
            ring.right.resize(CAPACITY, 0.0);
            self.missed.store(0, Ordering::Relaxed);
        }
        self.subscribers.fetch_add(1, Ordering::Release);
    }

    pub(super) fn unsubscribe(&self, spatial: bool) {
        let mut ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        if spatial {
            ring.spatial.unsubscribe();
        }
        if self.subscribers.fetch_sub(1, Ordering::AcqRel) == 1 {
            *ring = Ring::default();
            self.rate.store(0, Ordering::Relaxed);
        }
    }

    #[must_use]
    pub fn active(&self) -> bool {
        self.subscribers.load(Ordering::Acquire) != 0
    }

    pub(crate) fn set_delay_ms(&self, ms: Option<u64>) {
        self.delay_ms
            .store(ms.unwrap_or(NO_REPORT), Ordering::Relaxed);
    }

    pub(crate) fn set_playing(&self, playing: bool) {
        self.playing.store(playing, Ordering::Release);
    }

    /// Invalidate the history immediately, including when a reader holds the ring.
    pub(crate) fn clear(&self) {
        self.epoch.fetch_add(1, Ordering::Release);
        self.set_delay_ms(None);
        self.missed.store(0, Ordering::Relaxed);
    }

    pub(crate) fn push(&self, samples: Samples<'_>, format: AudioFormat) {
        if !self.active()
            || !matches!(
                format.encoding,
                SampleEncoding::PcmInt | SampleEncoding::PcmFloat
            )
        {
            return;
        }
        let channels = usize::from(format.channels);
        if channels == 0 || format.sample_rate == 0 || samples.is_empty() {
            return;
        }
        let frames = samples.len() / channels;
        let Ok(mut ring) = self.ring.try_lock() else {
            self.missed.fetch_add(frames, Ordering::Relaxed);
            return;
        };
        if ring.left.is_empty() {
            return;
        }
        let epoch = self.epoch.load(Ordering::Acquire);
        let missed = self.missed.swap(0, Ordering::Relaxed);
        if ring.epoch != epoch || ring.format != Some(format) {
            ring.epoch = epoch;
            ring.format = Some(format);
            let written = ring.written;
            ring.spatial.reset(written);
            ring.written = 0;
            self.rate.store(format.sample_rate, Ordering::Release);
        } else if missed > 0 {
            ring.skip(missed);
        }
        let right = usize::from(channels > 1);
        match samples {
            Samples::Int(pcm) => {
                let bits = format.bit_depth.clamp(1, 32);
                let rail = i32::MAX >> (32 - bits);
                let scale = 1.0 / (1_u32 << (bits - 1)) as f32;
                let normalize = |s: i32| {
                    let value = s as f32 * scale;
                    // Near a 32-bit rail several integers round to the same float. Keep
                    // non-clipping samples just inside the rail for the clip counter.
                    if bits > 25 && value.abs() >= 1.0 && s != rail && s != !rail {
                        1.0_f32.next_down().copysign(value)
                    } else {
                        value
                    }
                };
                for frame in pcm.chunks_exact(channels) {
                    let at = ring.written;
                    ring.spatial.push(at, frame, normalize);
                    ring.put(normalize(frame[0]), normalize(frame[right]));
                }
            }
            Samples::Float(pcm) => {
                let finite = |s: f32| if s.is_finite() { s } else { 0.0 };
                for frame in pcm.chunks_exact(channels) {
                    let at = ring.written;
                    ring.spatial.push(at, frame, finite);
                    ring.put(finite(frame[0]), finite(frame[right]));
                }
            }
        }
        ring.block_frames = frames as u64;
        ring.last_write = Some(Instant::now());
    }

    pub(super) fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(crate) fn capture_for_test(&self, write: impl FnOnce() -> usize) -> (u32, Vec<f32>) {
        self.subscribe(false);
        let before = Instant::now();
        let frames = write();
        self.set_delay_ms(Some(0));
        let mut window = Window::default();
        self.read(&mut window, frames, 0, None, before);
        self.unsubscribe(false);
        (
            window.rate,
            window
                .left
                .into_iter()
                .zip(window.right)
                .flat_map(|(l, r)| [l, r])
                .collect(),
        )
    }

    #[cfg(test)]
    pub(super) fn last_write_for_test(&self) -> Option<Instant> {
        self.ring.lock().unwrap().last_write
    }

    pub(super) fn rate(&self) -> u32 {
        self.rate.load(Ordering::Acquire)
    }

    /// Copy at most two contiguous spans per channel, and release the lock before doing DSP.
    /// `now` lets tests drive the same output clock without sleeping.
    pub(super) fn read(
        &self,
        window: &mut Window,
        history: usize,
        interval: usize,
        previous: Option<Cursor>,
        now: Instant,
    ) -> Snapshot {
        let ring = self.ring.lock().unwrap_or_else(PoisonError::into_inner);
        let epoch = self.epoch.load(Ordering::Acquire);
        window.rate = ring.format.map_or(48_000, |f| f.sample_rate);
        let previous = previous.filter(|p| p.epoch == epoch);
        let running = ring.epoch == epoch
            && self.playing.load(Ordering::Acquire)
            && ring.last_write.is_some();
        let (heard, trailing) = if running {
            let delay = match self.delay_ms.load(Ordering::Relaxed) {
                NO_REPORT => ring.block_frames,
                ms => ms.saturating_mul(u64::from(window.rate)) / 1000,
            };
            let elapsed = now.saturating_duration_since(ring.last_write.unwrap_or(now));
            let elapsed = (elapsed.as_secs_f64() * f64::from(window.rate)) as u64;
            let heard = ring.written.saturating_sub(delay.saturating_sub(elapsed));
            // Revised device delay estimates can slow the cursor, never replay a sample.
            (
                heard.max(previous.map_or(0, |p| p.heard)).min(ring.written),
                elapsed.saturating_sub(delay),
            )
        } else {
            (previous.map_or(0, |p| p.heard), u64::MAX)
        };
        let new_audio = previous.map_or(interval, |p| heard.saturating_sub(p.heard) as usize);
        let fresh = if interval == 0 {
            0
        } else {
            new_audio
                .saturating_add((trailing.min(interval as u64)) as usize)
                .min(CAPACITY - 16)
        };
        let len = history
            .max(if interval > 0 { fresh + 16 } else { 0 })
            .min(CAPACITY);
        let zeros = trailing.min(len as u64) as usize;
        let available = heard.saturating_sub(ring.written.saturating_sub(CAPACITY as u64));
        let count = (len - zeros).min(available as usize);
        let at = (heard - count as u64) as usize & (CAPACITY - 1);
        let first = count.min(CAPACITY - at);
        let pad = len - count - zeros;
        for (src, dst) in [
            (&ring.left, &mut window.left),
            (&ring.right, &mut window.right),
        ] {
            dst.resize(len, 0.0);
            dst[..pad].fill(0.0);
            if count > 0 {
                dst[pad..pad + first].copy_from_slice(&src[at..at + first]);
                dst[pad + first..pad + count].copy_from_slice(&src[..count - first]);
            }
            dst[pad + count..].fill(0.0);
        }
        let spatial = ring
            .format
            .filter(|_| ring.epoch == epoch && ring.last_write.is_some())
            .and_then(|f| {
                ring.spatial.read(
                    f.channels,
                    heard,
                    (window.rate as usize / 20).min(CAPACITY),
                    trailing,
                )
            });
        Snapshot {
            spatial,
            cursor: Cursor { epoch, heard },
            fresh,
            format: ring.format,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_writes_and_flushes_return_while_a_reader_owns_the_ring() {
        let tap = Tap::default();
        tap.subscribe(false);
        let reader = tap.ring.lock().unwrap();
        std::thread::scope(|threads| {
            let (done, completion) = std::sync::mpsc::channel();
            let tap = &tap;
            threads.spawn(move || {
                tap.push(
                    Samples::Float(&[0.5; 64]),
                    AudioFormat {
                        sample_rate: 48_000,
                        channels: 1,
                        bit_depth: 32,
                        encoding: SampleEncoding::PcmFloat,
                    },
                );
                tap.clear();
                done.send(()).unwrap();
            });
            let completed_without_lock = completion.recv_timeout(std::time::Duration::from_secs(2));
            drop(reader);
            completed_without_lock.expect("the audio thread waited for the reader");
        });
        assert_eq!(tap.rate(), 0);
        tap.unsubscribe(false);
    }
}
