//! Small, delay-addressable level bins. A 384 kHz route needs about
//! 1.3 MiB instead of another six full-size PCM ring buffers.
use super::meters::db;

const FRAMES: u64 = 64;
const LEN: usize = (super::tap::CAPACITY / FRAMES as usize) + 1;

#[derive(Debug, Clone, PartialEq)]
pub struct SpatialReading {
    pub channels: u16,
    /// dBFS in output order FL, FR, FC, LFE, BL, BR, then SL, SR on 7.1.
    pub rms: [f32; 8],
    pub peak: [f32; 8],
}

#[derive(Default, Debug, Clone)]
struct Bin {
    end: u64,
    count: u32,
    power: [f32; 8],
    peak: [f32; 8],
}

#[derive(Default, Debug)]
pub(super) struct History {
    bins: Vec<Bin>,
    readers: usize,
    // Move the absolute origin on a flush without clearing 1 MiB on the audio thread.
    origin: u64,
}
impl History {
    pub fn subscribe(&mut self) {
        if self.readers == 0 {
            self.bins.resize(LEN, Bin::default());
        }
        self.readers += 1;
    }
    pub fn unsubscribe(&mut self) {
        self.readers -= 1;
        if self.readers == 0 {
            *self = Self::default();
        }
    }
    pub fn reset(&mut self, written: u64) {
        self.origin += (written + FRAMES).next_multiple_of(FRAMES);
    }
    pub fn push<T: Copy>(&mut self, frame: u64, pcm: &[T], normalize: impl Fn(T) -> f32) {
        if self.readers == 0 || !matches!(pcm.len(), 6 | 8) {
            return;
        }
        let n = self.origin + frame;
        let bin = &mut self.bins[(n / FRAMES) as usize % LEN];
        if n.is_multiple_of(FRAMES) || bin.end != n {
            *bin = Bin::default();
        }
        bin.end = n + 1;
        bin.count += 1;
        for (i, &sample) in pcm.iter().enumerate() {
            let v = normalize(sample).abs().min(64.);
            bin.power[i] += v * v;
            bin.peak[i] = bin.peak[i].max(v);
        }
    }

    pub fn read(
        &self,
        channels: u16,
        heard: u64,
        len: usize,
        trailing: u64,
    ) -> Option<SpatialReading> {
        if self.readers == 0 || !matches!(channels, 6 | 8) || heard == 0 {
            return None;
        }
        let end = self.origin + heard;
        let start = end
            .saturating_sub((len as u64).saturating_sub(trailing))
            .max(self.origin);
        let mut rms = [0.; 8];
        let mut peak = [0.0_f32; 8];
        let mut count = trailing.min(len as u64);
        for n in start / FRAMES..end.div_ceil(FRAMES) {
            let b = &self.bins[n as usize % LEN];
            // Never report a block that is still in the device queue.
            if b.end <= start || b.end > end || (b.end - 1) / FRAMES != n {
                continue;
            }
            for ch in 0..usize::from(channels) {
                rms[ch] += b.power[ch];
                peak[ch] = peak[ch].max(b.peak[ch]);
            }
            count += u64::from(b.count);
        }
        (count > 0).then(|| SpatialReading {
            channels,
            rms: rms.map(|sum| db((sum / count as f32).sqrt())),
            peak: peak.map(db),
        })
    }
}
