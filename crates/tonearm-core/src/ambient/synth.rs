//! Synthesis uses absolute frame coordinates. Each event slot owns a
//! deterministic onset and parameters. Overlapping tails can be recovered
//! at any seek point without playing through the skipped audio.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use super::{BLOCK, Environment, Format, Mix, Noise, Ocean, Rain, Surface, Wind};
use std::f64::consts::TAU;

mod levels;
mod spatial;
#[cfg(test)]
mod tests;
mod upsample;
mod voices;
use levels::{limit, trim};

type Plane = [f64; BLOCK];

fn pct(v: u8) -> f64 {
    f64::from(v) * 0.01
}

#[inline]
fn noise(mut x: u64) -> f64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    f64::from(((x ^ (x >> 31)) >> 32) as u32) / 2_147_483_648.0 - 1.0
}
fn roll(seed: u64) -> f64 {
    noise(seed).mul_add(0.5, 0.5)
}
fn smooth(x: f64) -> f64 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn drift(time: f64, period: f64, seed: u64) -> f64 {
    let pos = time / period;
    let n = seed.wrapping_add(pos as u64);
    let a = roll(n);
    (roll(n.wrapping_add(1)) - a).mul_add(smooth(pos.fract()), a)
}

// Band-limited value noise with independent random knots at each octave.
// Linear interpolation keeps boundaries continuous across reads.
fn band(out: &mut [f64], frame: u64, period: usize, seed: u64, gain: f64, high_pass: bool) {
    if gain.abs() < 1e-10 {
        return;
    }
    let len = out.len();
    let mut at = 0;
    while at < len {
        let f = frame + at as u64;
        let index = (f / period as u64).wrapping_add(seed);
        let offset = (f % period as u64) as usize;
        let count = (period - offset).min(len - at);
        let a = noise(index);
        let b = noise(index.wrapping_add(1));
        let (a, b) = if high_pass {
            ((a - noise(index.wrapping_sub(1))) * 0.71, (b - a) * 0.71)
        } else {
            (a, b)
        };
        let step = (b - a) * gain / period as f64;
        let mut sample = a * gain + offset as f64 * step;
        for v in &mut out[at..at + count] {
            *v += sample;
            sample += step;
        }
        at += count;
    }
}

struct Scene {
    frame: u64,
    rate: f64,
    /// The rate noise is made at, and how many output frames each of its samples spans.
    base: f64,
    ratio: usize,
    start: f64,
    end: f64,
    seed: u64,
    octaves: u32,
}

impl Scene {
    fn new(frame: u64, rate: u32, seed: u32) -> Self {
        let hz = f64::from(rate);
        let ratio = 1 << (rate / 44_100).max(1).ilog2();
        let base = rate / ratio;
        Self {
            frame,
            rate: hz,
            base: f64::from(base),
            ratio: ratio as usize,
            start: frame as f64 / hz,
            end: (frame + BLOCK as u64) as f64 / hz,
            seed: u64::from(seed) << 28,
            octaves: (base / 40).ilog2(),
        }
    }
    fn key(&self, layer: u64, channel: usize) -> u64 {
        self.seed ^ (layer << 57) ^ ((channel as u64) << 56)
    }
    // Keep weather energy in the audible range at every render rate. Value
    // noise otherwise puts much of the wind and undertow below 20 Hz.
    fn weather(
        &self,
        out: &mut Plane,
        seed: u64,
        colour: &impl Fn(f64) -> f64,
        early: f64,
        late: f64,
    ) {
        self.filtered_bed(
            out,
            seed,
            |f| {
                let weight = (f / 42.).min(1.).powi(2) * (4600. / f).min(1.).powi(2);
                (colour(f) * weight, true)
            },
            early,
            late,
        );
    }

    fn filtered_bed(
        &self,
        out: &mut Plane,
        seed: u64,
        spectrum: impl Fn(f64) -> (f64, bool),
        early: f64,
        late: f64,
    ) {
        upsample::add(out, self.frame, self.ratio, early, late, |bed, frame| {
            for i in 0..=self.octaves {
                let period = 1 << i;
                let freq = self.base / (4. * period as f64);
                let (gain, high_pass) = spectrum(freq);
                let key = seed ^ (u64::from(i) << 48);
                band(bed, frame, period, key, gain, high_pass);
            }
        });
    }

    fn coloured(&self, stereo: &mut [Plane; 2], index: u8, level: f64, noise: Noise) {
        let colour = pct(noise.colour.unwrap_or(index * 50));
        let seed = self.key(u64::from(index), 0);
        let mut channels = [[0.; BLOCK]; 2];
        // Equal RMS per octave for pink, 3 dB more per lower octave
        // for brown. At the white end use independent samples.
        let tint = (2. * colour).min(1.);
        let slope = (colour - 0.5).max(0.);
        let mut gains = [0.; 16];
        let mut power = 0.;
        for i in 0..=self.octaves {
            let freq = self.base / (4. * f64::from(1u32 << i));
            let spectral_gain = (20. / freq).powf(slope);
            // Gentle 12 dB/octave rolloffs on individual octave bands.
            let low = 1. / (1. + (f64::from(noise.low_cut_hz) / freq).powi(4)).sqrt();
            let high = if noise.high_cut_hz == 0 {
                1.
            } else {
                1. / (1. + (freq / f64::from(noise.high_cut_hz)).powi(4)).sqrt()
            };
            let weight = if i == 0 {
                1. - 0.30 * tint
            } else {
                (if noise.low_cut_hz > 0 || noise.high_cut_hz > 0 {
                    1.
                } else {
                    tint
                }) * 2.0_f64.powf(-0.5 * (1. - tint) * f64::from(i))
            };
            let gain = weight * spectral_gain * high * low;
            gains[i as usize] = gain;
            power += gain * gain;
        }
        let gain = 0.235 * level / power.sqrt().max(0.12);
        for (ch, buf) in channels.iter_mut().enumerate() {
            upsample::add(buf, self.frame, self.ratio, gain, gain, |bed, frame| {
                for i in 0..=self.octaves {
                    let key = self.key(u64::from(index), ch) ^ (u64::from(i) << 48);
                    band(
                        bed,
                        frame,
                        1 << i,
                        key,
                        gains[i as usize],
                        noise.low_cut_hz > 0,
                    );
                }
            });
        }
        let width = pct(noise.width);
        let scale = (2. / (1. + width * width)).sqrt() * 0.5;
        let envelope = |t| {
            scale
                * (1.
                    - pct(noise.modulation)
                        * (1. - drift(t, f64::from(noise.period) / 2., seed ^ 0x98ac)))
        };
        let a = envelope(self.start);
        let step = (envelope(self.end) - a) / BLOCK as f64;
        for i in 0..BLOCK {
            let (l, r) = (channels[0][i], channels[1][i]);
            let mid = l + r;
            let side = (l - r) * width;
            let v = a + step * i as f64;
            stereo[0][i] += (mid + side) * v;
            stereo[1][i] += (mid - side) * v;
        }
    }

    /// A wave swells, breaks with a bright crash and runs out in a hiss that
    /// gets duller as it recedes. Four bands with their own decay make that
    /// sweep. Other waves further along the shore never quite stop.
    fn ocean(&self, out: &mut Plane, channel: usize, level: f64, o: Ocean) {
        let seed = self.key(4, 0);
        let interval = f64::from(o.interval);
        let duration = f64::from(o.duration);
        let variation = pct(o.irregularity);
        let distance = pct(o.distance);
        let strength = pct(o.strength);
        // The last of the hiss outlives the swell that carried it in.
        let life = 1.45;
        let waves = |time: f64| {
            let far = 0.16 + 0.13 * drift(time, 5.3, seed ^ 0x5f1 ^ ((channel as u64) << 40));
            let mut env = [far * 1.3, far, far * 0.5, far * 0.1, 0.];
            // Start the beach in motion, with the preceding waves still receding.
            let t = time + 64.;
            let n = (t / interval) as u64;
            for k in n.saturating_sub((life * duration / interval).ceil() as u64 + 1)..=n + 1 {
                let key = seed ^ (k * 8);
                let onset = (k as f64 + noise(key) * variation * 0.42) * interval;
                let x = (t - onset) / duration;
                if !(0.0..life).contains(&x) {
                    continue;
                }
                let pan = noise(key + 1) * (x / life * 2. - 1.) * pct(o.movement);
                // Bigger waves tend to arrive in sets.
                let set = drift(k as f64, 3.7, seed ^ 0x3b) - 0.5;
                let size = 1. + variation * (0.42 * noise(key + 2) + 0.7 * set);
                let amp = size * balance(channel, pan);
                let crest = 0.32 + 0.12 * noise(key + 3) * variation;
                let rise = smooth(x / crest);
                let age = (x - crest).max(0.);
                let crash = smooth((x - crest + 0.05) / 0.08);
                let end = smooth((life - x) / 0.5);
                let fall = |rate: f64| (-rate * age).exp();
                env[0] += amp * rise * smooth((1.08 - x) / 0.72);
                env[1] += amp * end * (0.3 * rise * rise + 0.8 * crash) * fall(2.3);
                env[2] += amp
                    * end
                    * (0.1 * rise.powi(3) * fall(3.)
                        + crash * (0.62 * fall(8.) + 0.44 * fall(1.9)));
                env[3] += amp * end * crash * (0.85 * fall(11.) + 0.24 * fall(3.9));
                env[4] += amp * smooth((x - 0.44) / 0.28) * smooth((1. - x) / 0.25);
            }
            env
        };
        let a = waves(self.start);
        let b = waves(self.end);
        let scale = level * strength.sqrt() / (duration / interval).max(1.).sqrt();
        let foam = pct(o.foam);
        // Smooth crossovers, so the balance doesn't hinge on where the
        // octaves happen to fall at this sample rate.
        let below = |f: f64, corner: f64| 1. / (1. + (f / corner).powi(4));
        let bands: [(&dyn Fn(f64) -> f64, f64); 5] = [
            (&|f| 0.085 * below(f, 260.), 1.),
            (
                &|f| 0.074 * (1. - below(f, 260.)) * below(f, 950.),
                1. - 0.45 * distance,
            ),
            (
                &|f| 0.098 * (1. - below(f, 950.)) * below(f, 3600.),
                (0.22 + 1.5 * foam) * (1. - 0.88 * distance),
            ),
            (
                &|f| 0.12 * (1. - below(f, 3600.)),
                1.9 * foam * (1. - distance).powi(2),
            ),
            (&|f| 0.14 * below(f, 170.), pct(o.undertow)),
        ];
        for (i, (shape, gain)) in bands.into_iter().enumerate() {
            self.weather(
                out,
                self.key(20 + i as u64, channel),
                &shape,
                a[i] * gain * scale,
                b[i] * gain * scale,
            );
        }
    }

    fn wind(&self, out: &mut Plane, channel: usize, level: f64, w: Wind) {
        let seed = self.key(8, 0);
        let gap = f64::from(w.interval);
        let span = f64::from(w.duration);
        // Each gust by its key, age and strength.
        let gusts = |t: f64| {
            let slot = (t / gap) as u64;
            (slot.saturating_sub((span / gap).ceil() as u64 + 1)..=slot + 1).map(move |k| {
                let key = seed ^ (k * 4);
                let onset = (k as f64 + 0.25 * noise(key)) * gap;
                (key, onset, 0.42 + 0.58 * roll(key + 1))
            })
        };
        let pan = |t: f64| {
            let movement = pct(w.movement) * (drift(t, 2.4, seed ^ 0x5678) * 2. - 1.);
            balance(channel, movement)
        };
        let gust = |t: f64| {
            let t = t + 33.;
            let ramp = 0.05 + 0.45 * pct(w.swell);
            let peak = gusts(t).fold(0_f64, |peak, (_, onset, strength)| {
                let x = (t - onset) / span;
                peak.max(smooth(x / ramp) * smooth((1. - x) / ramp) * strength)
            });
            let turbulence = 1. + pct(w.turbulence) * (drift(t, 0.12, seed ^ 0x9843) - 0.5);
            let volume = 0.74 * pct(w.strength) + pct(w.gust_strength) * peak;
            (level * volume * pan(t) * turbulence, 0.72 + 0.7 * peak)
        };
        let (a, rough) = gust(self.start);
        let (b, rougher) = gust(self.end);
        let (bass, leaves, tone) = match w.environment {
            Environment::Open => (0.12, 0.015, 350.),
            Environment::Trees => (0.086, 0.064, 525.),
            Environment::Mountain => (0.13, 0.042, 720.),
            Environment::Buildings => (0.115, 0.025, 220.),
        };
        let high = |f: f64| 1. / (1. + (340. / f).powi(4));
        self.weather(out, self.key(9, channel), &|f| bass * (1. - high(f)), a, b);
        // A stronger gust doesn't just get louder, it stirs up the small eddies.
        self.weather(
            out,
            self.key(13, channel),
            &|f| high(f) * (leaves * (1150. / f).min(1.) + 0.12 * bass * (500. / f).powi(2)),
            a * rough,
            b * rougher,
        );
        if w.whistling > 0 {
            let gain = 0.2 * level * pct(w.whistling) * (0.3 + 0.7 * pct(w.gust_strength));
            let from = self.start + 33.;
            let to = self.end + 33.;
            for (key, onset, strength) in gusts(from) {
                let hz = tone * (0.8 + 0.3 * roll(key + 2));
                let [early, late] =
                    [from, to].map(|t| whistle(t - onset, span, hz, 0.75 * strength, key));
                if early.1 == 0. && late.1 == 0. {
                    continue;
                }
                let amp = gain * strength;
                let mut angle = TAU * early.0;
                let inc = (TAU * late.0 - angle) / BLOCK as f64;
                let mut volume = amp * early.1 * pan(from);
                let step = (amp * late.1 * pan(to) - volume) / BLOCK as f64;
                for y in out.iter_mut() {
                    *y += volume * (angle.sin() + 0.12 * (2. * angle).sin());
                    angle += inc;
                    volume += step;
                }
            }
        }
    }

    fn rain_variation(&self, time: f64, variation: u8) -> f64 {
        1. + pct(variation) * (drift(time, 3.8, self.key(10, 0) ^ 0x2367) * 1.8 - 0.9)
    }

    fn rain(&self, out: &mut Plane, channel: usize, level: f64, r: Rain) {
        let density = pct(r.intensity);
        let near = 1. - pct(r.distance) * 0.90;
        let size = pct(r.drop_size);
        let (pitch, decay, hiss, body) = match r.surface {
            Surface::Water => (1040., 0.022, 0.062, 0.045),
            Surface::Leaves => (2800., 0.005, 0.080, 0.026),
            Surface::Window => (1630., 0.012, 0.040, 0.037),
            Surface::Roof => (570., 0.028, 0.058, 0.068),
            Surface::Pavement => (2200., 0.009, 0.067, 0.052),
        };
        let activity = |time| density * self.rain_variation(time, r.variation);
        let wet = |time| level * activity(time) * 1.32;
        self.weather(
            out,
            self.key(11, channel),
            &|f| {
                let high = 1. / (1. + (700. / f).powi(6));
                high * hiss * near + (1. - high) * body * (0.45 + size)
            },
            wet(self.start),
            wet(self.end),
        );
        // Each slot can emit a resonant impact. Evaluate density at onset,
        // never at the read boundary, so the decay survives arbitrary seeks.
        for drip in [false, true] {
            let level = level * near * if drip { pct(r.drips) } else { pct(r.droplets) };
            if level == 0. {
                continue;
            }
            let step = if drip {
                f64::from(r.drip_interval)
            } else {
                1. / (4. + density * 116.)
            };
            let start = (self.start - 0.5).max(0.);
            let events = if drip { 13 } else { 14 };
            for slot in (start / step) as u64..=(self.end / step) as u64 {
                let key = self.key(events, 0) ^ (slot * 8);
                let onset = (slot as f64 + roll(key) * 0.96) * step;
                if onset >= self.end
                    || (!drip && roll(key + 1) > 0.76 * activity(onset) / density.max(0.01))
                {
                    continue;
                }
                let scale = (0.45 + 0.55 * roll(key + 2)) * (0.7 + size * 0.6);
                let amp = level
                    * scale
                    * balance(channel, noise(key + 3))
                    * if drip { 0.19 } else { 0.078 };
                let hz = (1.35 - 0.78 * size)
                    * (0.65 + 0.8 * roll(key + 4))
                    * if drip { 740. } else { pitch };
                let tau = if drip { 0.052 } else { decay * scale };
                self.impact(out, onset, amp, hz, tau);
            }
        }
    }

    fn impact(&self, out: &mut Plane, onset: f64, amplitude: f64, hz: f64, tau: f64) {
        let start = (onset * self.rate).round() as u64;
        let length = (tau * self.rate * 7.) as u64;
        let first = start.max(self.frame);
        let last = (start + length).min(self.frame + BLOCK as u64);
        if first >= last {
            return;
        }
        let dt = 1. / self.rate;
        let mut t = (first - start) as f64 * dt;
        for value in &mut out[(first - self.frame) as usize..(last - self.frame) as usize] {
            let phase = TAU * hz * t * (1. + 0.16 * t / tau);
            *value += amplitude * (-t / tau).exp() * (phase.sin() + 0.28 * (phase * 1.73).sin());
            t += dt;
        }
    }
}

/// Cycles and level of wind singing through a gap. The pitch climbs with the
/// gust and falls back as it passes. Integrated, so it can be joined midway.
fn whistle(age: f64, span: f64, hz: f64, rise: f64, key: u64) -> (f64, f64) {
    let age = age.clamp(0., span);
    let turn = TAU * age / span;
    let bend = rise * (age - span * turn.sin() / TAU) * 0.5;
    let waver = 1.9 * drift(age, 0.37, key ^ 0x2a1) + 0.23 * drift(age, 0.09, key ^ 0x77);
    let swell = 0.5 - 0.5 * turn.cos();
    (hz * (age + bend) + waver, swell * swell)
}

fn balance(ch: usize, pan: f64) -> f64 {
    (1. + if ch == 0 { -pan } else { pan }).sqrt()
}

/// One of the six original sounds, at its level in the mix.
fn original(scene: &Scene, out: &mut [Plane; 2], id: &str, m: &Mix) {
    let s = &m.settings;
    let level = |value: u8| pct(value) * trim(id);
    match id {
        "white" => scene.coloured(out, 0, level(m.white), s.white),
        "pink" => scene.coloured(out, 1, level(m.pink), s.pink),
        "brown" => scene.coloured(out, 2, level(m.brown), s.brown),
        _ => {
            for (ch, plane) in out.iter_mut().enumerate() {
                match id {
                    "ocean" => scene.ocean(plane, ch, level(m.ocean), s.ocean),
                    "rain" => scene.rain(plane, ch, level(m.rain), s.rain),
                    _ => scene.wind(plane, ch, level(m.wind), s.wind),
                }
            }
            if id == "rain" && s.rain.thunder > 0 {
                voices::thunder(scene, out, level(m.rain), s.rain);
            }
        }
    }
}

/// Every audible sound in the mix, rendered on its own.
fn each(scene: &Scene, m: &Mix, mut add: impl FnMut(&str, &[Plane; 2])) {
    m.settings.layers.visit(|id, level, sound| {
        let mut samples = [[0.; BLOCK]; 2];
        voices::render(scene, &mut samples, id, pct(level) * trim(id), sound);
        add(id, &samples);
    });
    for (id, level) in [
        ("white", m.white),
        ("pink", m.pink),
        ("brown", m.brown),
        ("ocean", m.ocean),
        ("rain", m.rain),
        ("wind", m.wind),
    ] {
        if level > 0 {
            let mut samples = [[0.; BLOCK]; 2];
            original(scene, &mut samples, id, m);
            add(id, &samples);
        }
    }
}

/// Separate sounds add up by power. Keep a full mix as loud as one sound at
/// full level, without turning a main sound down for a few quiet ones.
fn headroom(m: &Mix) -> f64 {
    let power: f64 = m
        .layers()
        .into_iter()
        .map(|(_, level)| pct(level).powi(2))
        .sum();
    1. / power.sqrt().max(1.)
}

fn stereo(m: &Mix, hz: u32, start: u64) -> [Plane; 2] {
    let scene = Scene::new(start, hz, m.settings.seed);
    let mut out = [[0.; BLOCK]; 2];
    let norm = headroom(m);
    each(&scene, m, |_, samples| {
        for (dst, src) in out.iter_mut().zip(samples) {
            for (d, x) in dst.iter_mut().zip(src) {
                *d += x * norm;
            }
        }
    });
    out
}

/// A sound comes up over the first second and a half, and takes six to leave.
const FADE_IN: f64 = 1.5;
const FADE_OUT: f64 = 6.;

/// Settings change at block boundaries with a 90 ms crossfade. Coalesce
/// rapid slider movements into one pending change, keeping work bounded.
#[derive(Debug)]
pub struct Renderer {
    mix: Mix,
    format: Format,
    target: Option<(Mix, u64)>,
    pending: Option<Mix>,
    /// The last frame, unless it plays on for as long as it's wanted.
    length: Option<u64>,
    bus: spatial::Bus,
    preview_bus: spatial::Bus,
}

impl Renderer {
    /// # Errors
    /// Invalid settings or unsupported PCM format.
    pub fn new(mix: Mix, format: Format) -> Result<Self, &'static str> {
        if !format.valid() {
            return Err("Unsupported ambient output format.");
        }
        mix.validate()?;
        let length = Some(format.frames(mix.minutes));
        Ok(Self {
            length,
            mix,
            format,
            target: None,
            pending: None,
            bus: spatial::Bus::default(),
            preview_bus: spatial::Bus::default(),
        })
    }

    /// For background sound, which has no end of its own to fade towards.
    #[must_use]
    pub fn endless(mut self) -> Self {
        self.length = None;
        self
    }

    /// Fade at the start and the end of the programme.
    fn fade(&self, frame: u64) -> f64 {
        let hz = f64::from(self.format.sample_rate);
        let left = self
            .length
            .map_or(FADE_OUT, |end| end.saturating_sub(frame) as f64 / hz);
        smooth(frame as f64 / hz / FADE_IN) * smooth(left / FADE_OUT)
    }

    /// # Errors
    /// Rejects invalid settings. The reader owns duration and format.
    pub fn preview(&mut self, mix: Mix) -> Result<(), &'static str> {
        mix.validate()?;
        self.pending = Some(mix);
        Ok(())
    }

    pub fn finish_transition(&mut self) {
        self.bus.reset();
        if let Some((mix, _)) = self.target.take() {
            self.mix = mix;
        }
        if let Some(mix) = self.pending.take() {
            self.mix = mix;
        }
    }

    /// Full stereo blocks are aligned to the start of the programme.
    pub fn render(&mut self, start: u64, output: &mut [i32; BLOCK * 2]) {
        self.channels::<2>(start, output);
    }

    /// Discrete 5.1 PCM in FL, FR, FC, LFE, BL, BR order. The caller
    /// chooses the layout after negotiating with the output device.
    pub fn render_surround(&mut self, start: u64, output: &mut [i32; BLOCK * 6]) {
        self.channels::<6>(start, output);
    }

    /// Discrete 7.1 PCM in FL, FR, FC, LFE, BL, BR, SL, SR order.
    pub fn render_71(&mut self, start: u64, output: &mut [i32; BLOCK * 8]) {
        self.channels::<8>(start, output);
    }

    fn channels<const N: usize>(&mut self, start: u64, output: &mut [i32]) {
        let hz = self.format.sample_rate;
        if self.target.is_none()
            && let Some(mix) = self.pending.take()
            && mix != self.mix
        {
            self.target = Some((mix, start));
            self.preview_bus.transition(&self.bus, start);
        }
        let mut audio = [[0.; BLOCK]; N];
        self.bus.render(&self.mix, hz, start, &mut audio);
        if let Some((mix, from)) = &self.target {
            let from = *from;
            let fade = u64::from(hz) * 90 / 1000;
            let mut next = [[0.; BLOCK]; N];
            self.preview_bus.render(mix, hz, start, &mut next);
            for i in 0..BLOCK {
                let w = smooth((start + i as u64).saturating_sub(from) as f64 / fade as f64);
                for ch in 0..N {
                    audio[ch][i] += (next[ch][i] - audio[ch][i]) * w;
                }
            }
            if start + BLOCK as u64 >= from + fade {
                self.mix = self.target.take().expect("transition").0;
                std::mem::swap(&mut self.bus, &mut self.preview_bus);
            }
        }
        let peak = ((1u64 << (self.format.bit_depth - 1)) - 1) as f64;
        for (i, pair) in output.as_chunks_mut::<N>().0.iter_mut().enumerate() {
            let fade = self.fade(start + i as u64) * peak;
            for ch in 0..N {
                pair[ch] = (limit(audio[ch][i]) * fade).round() as i32;
            }
        }
    }
}
