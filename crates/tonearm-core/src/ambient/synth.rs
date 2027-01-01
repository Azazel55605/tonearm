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

mod spatial;
mod voices;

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
fn band(out: &mut Plane, frame: u64, period: usize, seed: u64, gain: f64, high_pass: bool) {
    if gain.abs() < 1e-10 {
        return;
    }
    let mut at = 0;
    while at < BLOCK {
        let f = frame + at as u64;
        let index = (f / period as u64).wrapping_add(seed);
        let offset = (f % period as u64) as usize;
        let count = (period - offset).min(BLOCK - at);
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
    start: f64,
    end: f64,
    seed: u64,
    octaves: u32,
}

impl Scene {
    fn new(frame: u64, rate: u32, seed: u32) -> Self {
        let hz = f64::from(rate);
        Self {
            frame,
            rate: hz,
            start: frame as f64 / hz,
            end: (frame + BLOCK as u64) as f64 / hz,
            seed: u64::from(seed) << 28,
            octaves: (rate / 40).ilog2(),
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
        let mut temp = [0.; BLOCK];
        for i in 0..=self.octaves {
            let period = 1 << i;
            let freq = self.rate / (4. * period as f64);
            let (gain, high_pass) = spectrum(freq);
            band(
                &mut temp,
                self.frame,
                period,
                seed ^ (u64::from(i) << 48),
                gain,
                high_pass,
            );
        }
        let step = (late - early) / BLOCK as f64;
        for (i, (x, y)) in out.iter_mut().zip(temp).enumerate() {
            *x += y * (early + step * i as f64);
        }
    }

    fn coloured(&self, stereo: &mut [Plane; 2], index: u8, level: u8, noise: Noise) {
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
            let freq = self.rate / (4. * f64::from(1u32 << i));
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
        let gain = 0.235 * pct(level) / power.sqrt().max(0.12);
        for (ch, buf) in channels.iter_mut().enumerate() {
            for i in 0..=self.octaves {
                band(
                    buf,
                    self.frame,
                    1 << i,
                    self.key(u64::from(index), ch) ^ (u64::from(i) << 48),
                    gains[i as usize] * gain,
                    noise.low_cut_hz > 0,
                );
            }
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

    fn ocean(&self, out: &mut Plane, channel: usize, level: f64, o: Ocean) {
        let seed = self.key(4, 0);
        let interval = f64::from(o.interval);
        let duration = f64::from(o.duration);
        let variation = pct(o.irregularity);
        let distance = pct(o.distance);
        let strength = pct(o.strength);
        let waves = |time: f64| {
            let mut env = [0.06, 0., 0.];
            // Start the beach in motion, with the preceding waves still receding.
            let t = time + 32.;
            let n = (t / interval) as u64;
            for k in n.saturating_sub((duration / interval).ceil() as u64 + 1)..=n + 1 {
                let key = seed ^ (k * 8);
                let onset = (k as f64 + noise(key) * variation * 0.36) * interval;
                let x = (t - onset) / duration;
                if !(0.0..1.0).contains(&x) {
                    continue;
                }
                let pan = noise(key + 1) * (x * 2. - 1.) * pct(o.movement);
                let amp = (1. + noise(key + 2) * variation * 0.42) * balance(channel, pan);
                let crest = 0.28 + 0.12 * noise(key + 3) * variation;
                let rise = smooth(x / crest);
                env[0] += amp * rise * smooth((1. - x) / 0.70);
                env[1] += amp * smooth((x - crest + 0.07) / 0.10) * smooth((1. - x) / 0.61);
                env[2] += amp * smooth((x - 0.44) / 0.28) * smooth((1. - x) / 0.25);
            }
            env
        };
        let a = waves(self.start);
        let b = waves(self.end);
        let scale = level * strength.sqrt() / (duration / interval).max(1.).sqrt();
        let body = |f: f64| {
            if f < 700. {
                0.081
            } else {
                0.021 * (1. - distance) * (1200. / f).min(1.)
            }
        };
        let foam = |f: f64| if f >= 750. { 0.11 } else { 0. };
        let pull = |f: f64| if f < 200. { 0.14 } else { 0. };
        for (i, shape, gain) in [
            (0, &body as &dyn Fn(f64) -> f64, 1.),
            (1, &foam, pct(o.foam) * (1. - distance * 0.94)),
            (2, &pull, pct(o.undertow)),
        ] {
            self.weather(
                out,
                self.key(5 + i as u64, channel),
                &shape,
                a[i] * gain * scale,
                b[i] * gain * scale,
            );
        }
    }

    fn wind(&self, out: &mut Plane, channel: usize, level: f64, w: Wind) {
        let seed = self.key(8, 0);
        let gust = |t: f64| {
            let t = t + 33.;
            let gap = f64::from(w.interval);
            let span = f64::from(w.duration);
            let slot = (t / gap) as u64;
            let mut peak: f64 = 0.;
            for k in slot.saturating_sub((span / gap).ceil() as u64 + 1)..=slot + 1 {
                let key = seed ^ (k * 4);
                let x = (t - (k as f64 + 0.25 * noise(key)) * gap) / span;
                let ramp = 0.05 + 0.45 * pct(w.swell);
                let strength =
                    smooth(x / ramp) * smooth((1. - x) / ramp) * (0.42 + 0.58 * roll(key + 1));
                peak = peak.max(strength);
            }
            let movement = pct(w.movement) * (drift(t, 2.4, seed ^ 0x5678) * 2. - 1.);
            let turbulence = 1. + pct(w.turbulence) * (drift(t, 0.12, seed ^ 0x9843) - 0.5);
            let volume = 0.74 * pct(w.strength) + pct(w.gust_strength) * peak;
            level * volume * balance(channel, movement) * turbulence
        };
        let a = gust(self.start);
        let b = gust(self.end);
        let (bass, leaves, tone) = match w.environment {
            Environment::Open => (0.12, 0.015, 350.),
            Environment::Trees => (0.086, 0.064, 525.),
            Environment::Mountain => (0.13, 0.042, 720.),
            Environment::Buildings => (0.115, 0.025, 220.),
        };
        self.weather(
            out,
            self.key(9, channel),
            &|f| {
                if f < 340. {
                    bass
                } else {
                    leaves * (1150. / f).min(1.)
                }
            },
            a,
            b,
        );
        if w.whistling > 0 {
            let gain = 0.10 * pct(w.whistling);
            let phase = |t: f64| {
                TAU * tone * t + 36. * (t * 1.7 + roll(seed)).sin() + 19. * (t * 0.57).sin()
            };
            let mut angle = phase(self.start);
            let inc = (phase(self.end) - angle) / BLOCK as f64;
            for (i, y) in out.iter_mut().enumerate() {
                *y += gain * (a + (b - a) * i as f64 / BLOCK as f64) * angle.sin();
                angle += inc;
            }
        }
    }

    fn rain_variation(&self, time: f64, variation: u8) -> f64 {
        1. + pct(variation) * (drift(time, 3.8, self.key(10, 0) ^ 0x2367) * 1.8 - 0.9)
    }

    fn rain(&self, out: &mut Plane, channel: usize, level: f64, r: Rain) {
        let seed = self.key(10, 0);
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
                if f > 700. {
                    hiss * near
                } else {
                    body * (0.45 + size)
                }
            },
            wet(self.start),
            wet(self.end),
        );
        if r.thunder > 0 {
            let thunder = |t: f64| {
                let t = t + 8.;
                let slot = (t / 46.) as u64;
                let x = t - 46. * slot as f64 - 10. - 22. * roll(seed ^ slot);
                level
                    * pct(r.thunder)
                    * smooth(x / 0.55)
                    * smooth((8. - x) / 6.)
                    * (0.35 + 0.65 * drift(t, 0.48, seed ^ 0xc327))
            };
            self.weather(
                out,
                self.key(12, channel),
                &|f| {
                    if f < 115. {
                        0.18
                    } else if f < 380. {
                        0.035
                    } else {
                        0.
                    }
                },
                thunder(self.start),
                thunder(self.end),
            );
        }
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

fn balance(ch: usize, pan: f64) -> f64 {
    (1. + if ch == 0 { -pan } else { pan }).sqrt()
}

fn stereo(m: &Mix, hz: u32, start: u64) -> [Plane; 2] {
    let scene = Scene::new(start, hz, m.settings.seed);
    let s = &m.settings;
    let mut out = [[0.; BLOCK]; 2];
    let total = m.total_level();
    let norm = f64::from(total.max(100)) / 100.;
    s.layers
        .visit(|id, level, sound| voices::render(&scene, &mut out, id, pct(level), sound));
    for (i, level, n) in [
        (0, m.white, s.white),
        (1, m.pink, s.pink),
        (2, m.brown, s.brown),
    ] {
        if level > 0 {
            scene.coloured(&mut out, i, level, n);
        }
    }
    for (ch, plane) in out.iter_mut().enumerate() {
        if m.ocean > 0 {
            scene.ocean(plane, ch, pct(m.ocean), s.ocean);
        }
        if m.rain > 0 {
            scene.rain(plane, ch, pct(m.rain), s.rain);
        }
        if m.wind > 0 {
            scene.wind(plane, ch, pct(m.wind), s.wind);
        }
        for v in plane.iter_mut() {
            *v /= norm;
        }
    }
    out
}

/// Settings change at block boundaries with a 90 ms crossfade. Coalesce
/// rapid slider movements into one pending change, keeping work bounded.
#[derive(Debug)]
pub struct Renderer {
    mix: Mix,
    format: Format,
    target: Option<(Mix, u64)>,
    pending: Option<Mix>,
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
        Ok(Self {
            mix,
            format,
            target: None,
            pending: None,
            bus: spatial::Bus::default(),
            preview_bus: spatial::Bus::default(),
        })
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
            for ch in 0..N {
                pair[ch] = (audio[ch][i].clamp(-1., 1.) * peak).round() as i32;
            }
        }
    }
}
