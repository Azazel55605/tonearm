//! Finite, sparse room responses. Use the actual dry mix as excitation.
//! A small mono ring covers the longest tail at all output rates. Only
//! reflected sound and the LFE send run at 11.025 or 12 kHz.
use super::{BLOCK, Plane, Room, Soundscape, TAU, roll};

const RING: usize = 16384;
const MASK: usize = RING - 1;

#[derive(Debug, Default)]
pub(super) struct History {
    ring: Vec<f64>,
    cursor: usize,
    stride: usize,
    room: Room,
    taps: Vec<(usize, f64, f64)>,
    low_pass: Vec<f64>,
}

impl History {
    pub fn clear(&mut self) {
        self.ring.fill(0.);
        self.cursor = 0;
    }

    pub fn copy_from(&mut self, previous: &Self) {
        self.ring.clone_from(&previous.ring);
        self.cursor = previous.cursor;
    }

    pub fn prepare(&mut self, hz: u32, config: &Soundscape, surround: bool) -> u64 {
        let room = if config.reverb == 0 {
            Room::Dry
        } else {
            config.room
        };
        self.stride = 1 << (hz / 11_025).ilog2();
        let rate = f64::from(hz) / self.stride as f64;
        if self.ring.is_empty() {
            self.ring.resize(RING, 0.);
        }
        if self.room != room {
            self.room = room;
            self.taps = impulse(rate, room);
        }
        if surround && self.low_pass.is_empty() {
            self.low_pass = bass_filter(rate);
        }
        let delay = self.taps.last().map_or(0, |t| t.0);
        let longest = delay.max(if surround { self.low_pass.len() } else { 0 });
        (((longest + 2) * self.stride).div_ceil(BLOCK) * BLOCK) as u64
    }

    fn push(&mut self, group: &[f64]) {
        self.ring[self.cursor] = group.iter().sum::<f64>() / self.stride as f64;
        self.cursor = (self.cursor + 1) & MASK;
    }

    pub fn feed(&mut self, send: &Plane) {
        for group in send.chunks_exact(self.stride) {
            self.push(group);
        }
    }

    fn response(&self, surround: bool) -> [f64; 3] {
        let sample = |delay| self.ring[self.cursor.wrapping_sub(delay) & MASK];
        let mut left = 0.;
        let mut right = 0.;
        for &(delay, a, b) in &self.taps {
            let value = sample(delay);
            left += a * value;
            right += b * value;
        }
        let mut bass = 0.;
        if surround {
            for (i, coefficient) in self.low_pass.iter().enumerate() {
                bass += coefficient * sample(i + 1);
            }
        }
        [left, right, bass]
    }

    pub fn apply<const N: usize>(
        &mut self,
        send: &Plane,
        out: &mut [Plane; N],
        wet: f64,
        diffuse: bool,
    ) {
        let mut from = self.response(N >= 6);
        for (i, group) in send.chunks_exact(self.stride).enumerate() {
            self.push(group);
            let to = self.response(N >= 6);
            for j in 0..self.stride {
                let fraction = j as f64 / self.stride as f64;
                let sample = |ch: usize| from[ch] + fraction * (to[ch] - from[ch]);
                let frame = i * self.stride + j;
                let l = wet * sample(0);
                let r = wet * sample(1);
                if N >= 6 {
                    out[0][frame] += 0.46 * l;
                    out[1][frame] += 0.46 * r;
                    out[3][frame] = 0.24 * sample(2);
                    let back = if N == 8 { 0.64 } else { 0.86 };
                    out[4][frame] += back * r;
                    out[5][frame] += back * l;
                    if N == 8 {
                        out[6][frame] += 0.56 * l;
                        out[7][frame] += 0.56 * r;
                    }
                } else {
                    out[0][frame] += l;
                    out[1][frame] += r;
                }
            }
            if diffuse {
                // A centred solo sound should surround the listener without
                // moving its direct image. Distinct short, decorrelated paths
                // stay inside the bass filter history for repeatable seeking.
                for (ear, channel) in out[4..].iter_mut().enumerate() {
                    let delay = [187, 211, 109, 137][ear];
                    let field = |d| self.ring[self.cursor.wrapping_sub(d) & MASK];
                    let surround = |d| 0.32 * field(d) - 0.19 * field(d + 37);
                    let a = surround(delay + 1);
                    let step = (surround(delay) - a) / self.stride as f64;
                    for j in 0..self.stride {
                        channel[i * self.stride + j] += a + j as f64 * step;
                    }
                }
            }
            from = to;
        }
    }
}

// Irregular, independently signed arrivals give a diffuse tail instead of
// an equally spaced echo train. Keep a little common energy in both ears.
fn impulse(rate: f64, room: Room) -> Vec<(usize, f64, f64)> {
    let (early, tail, count) = match room {
        Room::Dry => return Vec::new(),
        Room::Studio => (0.008, 0.19, 53),
        Room::Hall => (0.022, 0.79, 109),
        Room::Cavern => (0.054, 1.28, 149),
    };
    let mut taps = Vec::with_capacity(count);
    let mut energy = 0.;
    for i in 0..count {
        let key = 0x92e5 + 3 * i as u64;
        let x = (i as f64 + roll(key)) / count as f64;
        let delay = (rate * (early + (tail - early) * x)) as usize;
        let amp = (-4.2 * x).exp();
        let a = if roll(key + 1) < 0.5 { -amp } else { amp };
        let b = if roll(key + 2) < 0.44 { -a } else { a };
        taps.push((delay, a, b));
        energy += amp * amp;
    }
    let gain = 0.85 / energy.sqrt();
    for (_, a, b) in &mut taps {
        *a *= gain;
        *b *= gain;
    }
    taps
}

// Windowed sinc with a 100 Hz corner. Finite support makes an arbitrary
// byte-range seek to an LFE sample repeatable without filter state.
fn bass_filter(rate: f64) -> Vec<f64> {
    let f = TAU * 100. / rate;
    let mut taps: Vec<_> = (-144..=144)
        .map(|i| {
            let x = f64::from(i);
            let sinc = if i == 0 { f } else { (x * f).sin() / x };
            sinc * (0.5 + 0.5 * (x * TAU / 288.).cos())
        })
        .collect();
    let sum = taps.iter().sum::<f64>();
    for tap in &mut taps {
        *tap /= sum;
    }
    taps
}
