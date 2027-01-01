//! Random-access primitives for the additional layers. Phase and event
//! envelopes use the absolute sample clock, including on an HTTP range seek.
use super::{
    BLOCK, Plane, Scene, TAU, balance, band, drift, noise, pct, roll, smooth, upsample, whistle,
};
use crate::ambient::Rain;
use crate::ambient::catalogue::{Thunderstorm, Values};
mod bands;
mod everyday;
mod fire;
mod nature;
mod synthetic;
use bands::{noise_band, pressure_band};

/// The storm behind the rain, from the same source as a thunderstorm.
pub(super) fn thunder(scene: &Scene, stereo: &mut [Plane; 2], level: f64, rain: Rain) {
    let storm = Thunderstorm {
        rain: 0,
        intensity: rain.thunder,
        distance: 40 + rain.distance / 2,
        interval: 46,
        roll: 62,
        ..Thunderstorm::default()
    };
    render(
        scene,
        stereo,
        "rainThunder",
        level,
        Values::Thunderstorm(storm),
    );
}

pub(super) fn render(scene: &Scene, stereo: &mut [Plane; 2], id: &str, level: f64, sound: Values) {
    // Separate random sequences by wire name, independent of catalogue order.
    let seed = id.bytes().fold(scene.seed ^ 0x43f2_c845_225b_15a3, |n, b| {
        (n ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    for (ch, out) in stereo.iter_mut().enumerate() {
        let mut v = Voice {
            scene,
            out,
            seed,
            ch,
            level,
        };
        match sound {
            Values::Fireplace(s) => v.fireplace(s),
            Values::Forest(s) => v.forest(s),
            Values::River(s) => v.river(s),
            Values::Waterfall(s) => v.waterfall(s),
            Values::Thunderstorm(s) => v.thunderstorm(s),
            Values::SummerNight(s) => v.summer_night(s),
            Values::Snowstorm(s) => v.snowstorm(s),
            Values::Mountain(s) => v.mountain(s),
            Values::Underwater(s) => v.underwater(s),
            Values::Cave(s) => v.cave(s),
            Values::CoffeeShop(s) => v.coffee_shop(s),
            Values::Train(s) => v.train(s),
            Values::Airplane(s) => v.airplane(s),
            Values::Car(s) => v.car(s),
            Values::City(s) => v.city(s),
            Values::Library(s) => v.library(s),
            Values::Fan(s) => v.fan(s),
            Values::Cabin(s) => v.cabin(s),
            Values::Vinyl(s) => v.vinyl(s),
            Values::Spaceship(s) => v.spaceship(s),
            Values::Green(s) => v.green(s),
            Values::Blue(s) => v.bright_noise(s.width, s.movement, false),
            Values::Violet(s) => v.bright_noise(s.width, s.movement, true),
            Values::Binaural(s) => v.binaural(s),
            Values::Drone(s) => v.drone(s),
            Values::Bowls(s) => v.bowls(s),
            Values::Chimes(s) => v.chimes(s),
            Values::Space(s) => v.space(s),
        }
    }
}

struct Voice<'a> {
    scene: &'a Scene,
    out: &'a mut Plane,
    seed: u64,
    ch: usize,
    level: f64,
}

#[derive(Clone, Copy)]
struct Hit {
    at: f64,
    key: u64,
    gain: f64,
}

impl Hit {
    /// Give a detail its own stream, keeping its location within the scene.
    fn detail(self, i: u64, delay: f64) -> Self {
        Self {
            key: self.key ^ (i + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15),
            at: self.at + delay,
            ..self
        }
    }

    fn draw(self, which: u64) -> f64 {
        roll(self.key.wrapping_add(which))
    }
}

impl Voice<'_> {
    fn key(&self, stream: u64) -> u64 {
        self.seed ^ stream.wrapping_mul(0x632b_e59b_d9b4_e019)
    }

    fn pressure(&mut self, seed: u64, centre: f64, gain: impl Fn(f64) -> f64) {
        self.pressure_block(seed, centre, [gain(self.scene.start), gain(self.scene.end)]);
    }

    fn pressure_block(&mut self, seed: u64, centre: f64, gain: [f64; 2]) {
        let start = gain[0] * self.level;
        let step = (gain[1] * self.level - start) / self.out.len() as f64;
        if start == 0. && step == 0. {
            return;
        }
        let mut band = pressure_band(seed, centre);
        for (i, dst) in self.out.iter_mut().enumerate() {
            let time = (self.scene.frame + i as u64) as f64 / self.scene.rate;
            *dst += (start + step * i as f64) * band(time);
        }
    }

    /// A pressure pulse with a compression and a rarefaction. Scaling its
    /// width changes the size of the snap without a sustained pitched note.
    fn snap(&mut self, at: f64, width: f64, amp: f64) {
        self.transient(at, 10. * width, amp, |t| {
            let x = (t / width - 5.).powi(2);
            (1. - x) * (-0.5 * x).exp()
        });
    }

    fn filtered(
        &mut self,
        stream: u64,
        gain: impl Fn(f64) -> f64,
        spectrum: impl Fn(f64) -> (f64, bool),
    ) {
        let key = self.key(stream) ^ ((self.ch as u64) << 56);
        let a = gain(self.scene.start) * self.level;
        let b = gain(self.scene.end) * self.level;
        if a == 0. && b == 0. {
            return;
        }
        self.scene.filtered_bed(self.out, key, spectrum, a, b);
    }

    /// Concentrate a sound around the octaves its source excites. Differencing
    /// the knots keeps the bass out of the higher bands. Fall off steeply above
    /// the top octave so e.g. a vent doesn't hiss all the way up to Nyquist.
    fn texture(&mut self, stream: u64, hz: std::ops::Range<f64>, gain: impl Fn(f64) -> f64) {
        self.filtered(stream, gain, |f| {
            let weight = (f / hz.start).min(1.).powi(2) * (hz.end / f).min(1.).powi(3);
            (weight, true)
        });
    }

    /// Evaluate a modulated oscillator without evaluating sin for every sample.
    /// The phase function returns cycles, never a wrapped angle.
    fn oscillator(&mut self, phase: impl Fn(f64) -> f64, gain: impl Fn(f64) -> f64) {
        let (start, end) = (self.scene.start, self.scene.end);
        self.oscillator_block([phase(start), phase(end)], [gain(start), gain(end)]);
    }

    fn oscillator_block(&mut self, phase: [f64; 2], gain: [f64; 2]) {
        let mut amp = gain[0] * self.level;
        let step = (gain[1] * self.level - amp) / BLOCK as f64;
        if amp == 0. && step == 0. {
            return;
        }
        let [cycles, end] = phase;
        let (mut y, mut x) = (TAU * cycles).sin_cos();
        let (sin, cos) = (TAU * (end - cycles) / BLOCK as f64).sin_cos();
        for sample in self.out.iter_mut() {
            *sample += amp * y;
            (x, y) = (x * cos - y * sin, y * cos + x * sin);
            amp += step;
        }
    }

    /// Make something without much treble at half the base rate, which takes
    /// the same small effort at every output rate.
    fn at_half_rate(&mut self, play: impl FnOnce(&mut Voice)) {
        let scene = self.scene;
        let rate = scene.base / 2.;
        let (seed, ch, level) = (self.seed, self.ch, self.level);
        let fill = |bed: &mut [f64], frame: u64| {
            let start = (frame as f64 - upsample::LEAD as f64) / rate;
            let part = Scene {
                frame: frame.saturating_sub(upsample::LEAD),
                rate,
                start,
                end: start + bed.len() as f64 / rate,
                ..*scene
            };
            let mut out = [0.; BLOCK];
            play(&mut Voice {
                scene: &part,
                out: &mut out,
                seed,
                ch,
                level,
            });
            bed.copy_from_slice(&out[..bed.len()]);
        };
        upsample::add(self.out, scene.frame, 2 * scene.ratio, 1., 1., fill);
    }

    fn tone(&mut self, hz: f64, amp: f64) {
        self.oscillator(|t| t * hz, |_| amp);
    }

    /// One onset per slot, with independent time, position and velocity.
    /// Revisit only slots whose tails could still be audible in this block.
    fn events(
        &mut self,
        stream: u64,
        period: f64,
        tail: f64,
        jitter: f64,
        play: impl FnMut(&mut Self, Hit),
    ) {
        self.events_after(stream, period, tail, jitter, 0., play);
    }

    /// Like `events`, for what happens when it happens. Some slots stay empty
    /// and others hold two or three, so there are runs and long pauses.
    fn sporadic(
        &mut self,
        stream: u64,
        period: f64,
        tail: f64,
        mut play: impl FnMut(&mut Self, Hit),
    ) {
        let (start, stop) = (self.scene.start, self.scene.end);
        // The counts below average 1.1 for each slot.
        let period = 1.1 * period;
        let first = ((start - tail) / period).floor() as i64;
        let end = (stop / period).floor() as i64;
        let seed = self.key(stream) ^ 0x91c3_77a5;
        for slot in first..=end {
            let slot_key = seed.wrapping_add((slot as u64).wrapping_mul(64));
            let count = match roll(slot_key ^ 0x5bd1_e995_0000) {
                x if x < 0.33 => 0,
                x if x < 0.68 => 1,
                x if x < 0.90 => 2,
                _ => 3,
            };
            for i in 0..count {
                let key = slot_key ^ (i + 1_u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                let at = (slot as f64 + (i as f64 + roll(key)) / count as f64) * period;
                if at >= stop || at + tail <= start {
                    continue;
                }
                let pan = noise(key.wrapping_add(1)) * 0.77;
                let gain = (0.56 + 0.44 * roll(key.wrapping_add(2))) * balance(self.ch, pan);
                play(self, Hit { at, key, gain });
            }
        }
    }

    /// Move the lookup window back by one reflection's travel time. The
    /// callback sees the original hit, including its time and position.
    fn events_after(
        &mut self,
        stream: u64,
        period: f64,
        tail: f64,
        jitter: f64,
        delay: f64,
        mut play: impl FnMut(&mut Self, Hit),
    ) {
        let start = self.scene.start - delay;
        let stop = self.scene.end - delay;
        let first = ((start - tail) / period).floor() as i64 - 1;
        let end = (stop / period).floor() as i64;
        let seed = self.key(stream);
        for slot in first..=end {
            let key = seed.wrapping_add((slot as u64).wrapping_mul(64));
            let offset = if slot == 0 { period.min(1.6) } else { period };
            let at = slot as f64 * period + roll(key) * jitter * offset;
            if at >= stop || at + tail <= start {
                continue;
            }
            let pan = noise(key.wrapping_add(1)) * 0.77;
            let gain = (0.56 + 0.44 * roll(key.wrapping_add(2))) * balance(self.ch, pan);
            play(self, Hit { at, key, gain });
        }
    }

    /// Only evaluate a transient over the portion intersecting this block.
    fn transient(&mut self, at: f64, length: f64, amp: f64, mut signal: impl FnMut(f64) -> f64) {
        if amp == 0. || at >= self.scene.end || at + length <= self.scene.start {
            return;
        }
        let scale = amp * self.level;
        let first = ((at - self.scene.start) * self.scene.rate).ceil().max(0.) as usize;
        let end = (((at + length - self.scene.start) * self.scene.rate).ceil() as usize).min(BLOCK);
        if first >= end {
            return;
        }
        let mut t = self.scene.start - at + first as f64 / self.scene.rate;
        for value in &mut self.out[first..end] {
            *value += scale * signal(t.max(0.));
            t += 1. / self.scene.rate;
        }
    }

    /// Struck, exponentially decaying partial with a short attack and
    /// a smooth release. Keep a single voice cheap even at high rates.
    fn ring(&mut self, at: f64, hz: f64, tau: f64, amp: f64) {
        let length = 6. * tau;
        if amp == 0. || at >= self.scene.end || at + length <= self.scene.start {
            return;
        }
        let age = (self.scene.start - at).max(0.);
        let first = ((at - self.scene.start) * self.scene.rate).ceil().max(0.) as usize;
        let dt = 1. / self.scene.rate;
        let t0 = (self.scene.start - at + first as f64 * dt).max(0.);
        let (mut y, mut x) = (TAU * hz * t0).sin_cos();
        let (sin, cos) = (TAU * hz * dt).sin_cos();
        let decay = (-dt / tau).exp();
        let mut volume = (-age / tau).exp();
        let attack = (tau * 0.08).min(0.01);
        self.transient(at, length, amp, |t| {
            let result = y * volume * smooth(t / attack) * smooth((length - t) / tau);
            (x, y) = (x * cos - y * sin, y * cos + x * sin);
            volume *= decay;
            result
        });
    }

    /// A tapered linear frequency sweep for calls, bubbles and creaks.
    fn sweep(&mut self, at: f64, duration: f64, from: f64, to: f64, amp: f64) {
        self.transient(at, duration, amp, |t| {
            let u = t / duration;
            smooth(u * 8.)
                * smooth((1. - u) * 2.3)
                * (TAU * t * (from + (to - from) * 0.5 * u)).sin()
        });
    }

    fn burst(&mut self, hit: Hit, length: f64, hz: f64, amp: f64) {
        self.transient(hit.at, length, amp * hit.gain, |t| {
            let p = t * hz;
            let key = hit.key.wrapping_add((p as u64).wrapping_mul(137));
            let a = noise(key);
            let b = noise(key.wrapping_add(137));
            let (a, b) = if hz < 180. {
                ((a - noise(key.wrapping_sub(137))) * 0.71, (b - a) * 0.71)
            } else {
                (a, b)
            };
            let sample = a * (1. - p.fract()) + b * p.fract();
            let progress = t / length;
            sample * smooth(progress * 48.) * (1. - progress).powi(3)
        });
    }
}
