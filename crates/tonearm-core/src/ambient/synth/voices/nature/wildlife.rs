use super::{Hit, TAU, Voice, drift, noise_band, pct, pressure_band, smooth};
use crate::ambient::catalogue::{Daylight, Forest, Mountain, SummerNight};

impl Voice<'_> {
    /// Integrate a quadratic pitch contour so each syllable can bend back on
    /// itself. Independent tremor and breath vary within the note, including
    /// on the soft edges where a pure oscillator would sound like a whistle.
    fn call(&mut self, h: Hit, length: f64, hz: [f64; 3], amp: f64, rasp: f64) {
        let [start, bend, end] = hz;
        let mut tremor = noise_band(h.key, 95.);
        let mut breath = noise_band(h.key ^ 0x7d26, start * 4.);
        let vibrato = TAU * (13. + 24. * h.draw(4));
        let attack = 0.06 + 0.17 * h.draw(5);
        let release = 0.25 + 0.33 * h.draw(6);
        self.transient(h.at, length, amp * h.gain, |t| {
            let u = t / length;
            let cycles = t * (start + u * ((bend - start) + u * (start - 2. * bend + end) / 3.));
            let shake = tremor(t);
            let phase = TAU * cycles + rasp * (0.63 * (t * vibrato).sin() + 2.8 * shake);
            let envelope = smooth(u / attack) * smooth((1. - u) / release);
            let (fundamental, quadrature) = phase.sin_cos();
            let voice = fundamental * (0.79 + 0.26 * quadrature + 0.39 * shake);
            envelope * (voice + rasp * breath(t) * (0.61 - 0.4 * envelope))
        });
    }

    fn song(&mut self, h: Hit, pitch: f64, amp: f64) {
        // Related notes share a register, rhythm and articulation. Change the
        // phrase as a whole rather than picking two random pitches per chirp.
        let hz = pitch * (0.83 + h.draw(3) * 0.32);
        let tempo = 0.81 + h.draw(4) * 0.39;
        let mut note = |i, start, duration, contour: [f64; 3], gain| {
            let syllable = h.detail(i, start * tempo);
            let scale = hz * (0.976 + 0.048 * syllable.draw(3));
            self.call(
                syllable,
                duration * tempo,
                contour.map(|p| p * scale),
                amp * gain,
                0.54,
            );
        };
        match (h.draw(5) * 3.) as u8 {
            0 => {
                note(0, 0., 0.17, [0.87, 1.56, 1.04], 0.88);
                note(1, 0.206, 0.102, [1.12, 0.86, 1.27], 0.66);
                note(2, 0.36, 0.14, [1.24, 1.33, 0.76], 1.);
                if h.draw(6) > 0.35 {
                    note(3, 0.56, 0.072, [0.79, 1.05, 0.86], 0.51);
                }
            }
            1 => {
                note(0, 0., 0.127, [1.14, 1.45, 0.91], 0.83);
                note(1, 0.177, 0.093, [0.94, 1.46, 1.23], 1.);
                for i in 0..(3 + (4. * h.draw(6)) as u64) {
                    let n = i as f64;
                    note(
                        i + 2,
                        0.32 + n * (0.073 - 0.002 * n),
                        0.057,
                        [1.21 - 0.04 * n, 1.51, 0.91],
                        0.77 - 0.075 * n,
                    );
                }
            }
            _ => {
                note(0, 0., 0.068, [0.8, 0.93, 1.15], 0.51);
                note(1, 0.103, 0.193, [1.22, 0.88, 1.24], 0.93);
                note(2, 0.46, 0.082, [1.16, 1.47, 1.17], 0.67);
                note(3, 0.56, 0.143, [1.12, 0.92, 0.76], 0.74);
            }
        }
    }

    fn leaves(&mut self, level: f64, depth: f64, near: f64) {
        if level == 0. {
            return;
        }
        // Denser trees mean more overlapping rustles. Compensate for their
        // summed power and use the same distance loss as birds and insects.
        let spacing = 0.144 - 0.074 * depth;
        let gain = level * near * (spacing / 0.144).sqrt();
        // Movement travels through each side of the crown in a wave. Nearby
        // leaves turn together, then settle at slightly different times.
        let breeze = self.key(40);
        for branch in 0..2 {
            let key = self.key(41 + branch);
            let period = spacing * (1. + 0.28 * branch as f64);
            self.events(2 + branch, period, 0.38, 0.99, |v, h| {
                let time = h.at + 1.;
                let wave = drift(time + 0.64 * h.draw(1), 1.31, breeze);
                let movement = 0.56 * wave + 0.44 * drift(time, 0.34, key);
                if h.draw(3) > 0.40 + movement {
                    return;
                }
                let span = 0.087 + 0.167 * h.draw(4);
                let force = gain * h.gain * (0.15 + 0.67 * movement);

                // The lower flutter of a turning leaf is diffuse. Keep it
                // moving underneath the much shorter leaf-on-leaf contacts.
                let side = h.detail(12 + v.ch as u64, 0.);
                let mut flutter = pressure_band(side.key, 490. + 740. * h.draw(5));
                let mut ripple = noise_band(h.key, 54. + 63. * h.draw(6));
                v.transient(h.at, span, 0.044 * force, |t| {
                    let u = t / span;
                    let turn = smooth(u / 0.37) * smooth((1. - u) / 0.64);
                    turn * flutter(t) * (0.76 + 0.6 * ripple(t))
                });

                let count = 3 + (5. * h.draw(7)) as u64;
                for i in 0..count {
                    let x = h.draw(10 + i);
                    let leaf = h.detail(i, span * x);
                    let length = 0.016 + 0.071 * leaf.draw(3).powi(2);
                    let rate = (6800. + 5200. * near) * (0.72 + 0.94 * leaf.draw(4));
                    let mut contact = noise_band(leaf.key, rate);
                    let gain =
                        force * (0.24 + 0.76 * near) * (0.025 + 0.100 * leaf.draw(5).powi(2));
                    let touch = 0.09 + 0.29 * leaf.draw(6);
                    v.transient(leaf.at, length, gain, |t| {
                        let u = t / length;
                        let brush = smooth(u / touch) * smooth((1. - u) / (1. - touch));
                        contact(t) * brush
                    });
                }
            });
        }
    }

    pub(in super::super) fn forest(&mut self, s: Forest) {
        let depth = pct(s.density);
        let near = 1. - 0.8 * pct(s.distance);
        let (calls, insects, hz) = match s.time {
            Daylight::Dawn => (1.8, 0.34, 2470.),
            Daylight::Day => (1., 0.72, 1910.),
            Daylight::Dusk => (0.44, 1.2, 1460.),
        };
        self.leaves(pct(s.leaves), depth, near);
        let birds = pct(s.birds);
        if birds > 0. {
            self.sporadic(4, 1. / (0.06 + birds * 0.82 * calls), 1.26, |v, h| {
                let gain = 0.234 * birds * near;
                v.song(h, hz, gain);
                let reflection = Hit {
                    at: h.at + 0.035 + 0.061 * depth,
                    ..h
                };
                v.song(reflection, hz, gain * depth * 0.19);
            });
            self.sporadic(5, 2.1 / (birds * calls), 1.2, |v, h| {
                v.song(h, hz * 1.24, 0.081 * birds * near);
            });
        }
        self.insects(
            1.8 * pct(s.insects) * insects * near,
            1.6 * pct(s.insects) * insects * near,
        );
    }

    pub(in super::super) fn mountain(&mut self, s: Mountain) {
        let seed = self.key(1);
        let echo = pct(s.echo);
        let wind = pct(s.wind);
        self.texture(2, 48.0..269., |t| {
            0.122 * wind * (0.38 + drift(t, 2., seed))
        });
        self.texture(3, 94.0..442., |t| {
            0.056 * wind * echo * drift(t + 2., 2., seed)
        });
        if s.wildlife == 0 {
            return;
        }
        // A long, rough descending cry carries over the valley. Birds of prey
        // are rare. More wildlife brings them round a little more often.
        let period = 75. - 45. * pct(s.wildlife);
        self.sporadic(4, period, 3., |v, h| {
            let pitch = 975. + 448. * h.draw(3);
            let length = 0.41 + 0.38 * h.draw(4);
            for (delay, level) in [(0., 1.), (0.78, 0.36 * echo), (1.43, 0.19 * echo)] {
                let call = Hit {
                    at: h.at + delay,
                    ..h
                };
                let amp = 0.128 * pct(s.wildlife) * level;
                v.call(call, length, [pitch, pitch * 1.56, pitch * 0.61], amp, 1.1);
                if h.draw(5) > 0.6 {
                    v.call(
                        call.detail(1, length + 0.16),
                        0.25,
                        [pitch, pitch * 1.22, pitch * 0.74],
                        amp * 0.52,
                        0.87,
                    );
                }
            }
        });
    }

    fn insects(&mut self, crickets: f64, cicadas: f64) {
        for i in 0..3 {
            let key = self.key(22 + i);
            let hz = 3480. + 1190. * super::super::roll(key);
            if crickets > 0. {
                // A cricket closes its wings several times per chirp. The
                // cadence and individual pulse lengths differ by caller.
                self.events(28 + i, 0.54 + 0.27 * i as f64, 0.34, 0.68, |v, h| {
                    let step = 0.028 + 0.019 * h.draw(3);
                    let volume = crickets * h.gain * (0.008 + 0.029 * h.draw(4));
                    for n in 0..(2 + (h.draw(5) * 4.) as u64) {
                        let at = h.at + n as f64 * step + 0.003 * h.draw(6 + n);
                        let mut rasp = noise_band(h.key ^ n, 926.);
                        let length = step * (0.45 + 0.36 * h.draw(12 + n));
                        let pitch = hz * (0.98 + h.draw(18 + n) * 0.04);
                        v.transient(at, length, volume, |t| {
                            let u = t / length;
                            let tone = (TAU * pitch * t + 0.47 * rasp(t)).sin();
                            tone * smooth(6. * u) * smooth(1.7 * (1. - u))
                        });
                    }
                });
            }
            if cicadas > 0. {
                self.events(24 + i, 2.4 + i as f64 * 0.75, 2.2, 0.84, |v, h| {
                    let duration = 0.84 + 1.3 * h.draw(3);
                    let pulse = 14. + 8. * h.draw(4);
                    let mut buzz = noise_band(h.key, 1470.);
                    v.transient(h.at, duration, 0.055 * cicadas * h.gain, |t| {
                        let envelope = smooth(t / 0.37) * smooth((duration - t) / 0.32);
                        let wing = 0.59 + 0.41 * (TAU * pulse * t + (5. * t).sin()).cos();
                        envelope * wing * buzz(t) * (TAU * hz * t).sin()
                    });
                });
            }
        }
    }

    /// A train of uneven pressure pulses excites the throat and the vocal
    /// sac. Each pulse opens and damps separately as the call loses air.
    fn croak(&mut self, h: Hit, pitch: f64, count: u64, amp: f64) {
        let pace = 0.024 + 0.015 * h.draw(3);
        let mut at = h.at;
        for i in 0..count {
            let pulse = h.detail(i, at - h.at);
            let u = (i as f64 + 0.5) / count as f64;
            let open = smooth(u / 0.24) * smooth((1. - u) / 0.5);
            let strength = amp * h.gain * open * (0.63 + 0.6 * pulse.draw(3));
            let hz = pitch * (1.05 - 0.17 * u + 0.11 * pulse.draw(4));
            let decay = pace * (0.32 + 0.38 * pulse.draw(5));
            self.ring(at, hz, decay, strength * 0.74);
            self.ring(at, hz * (1.76 + 0.43 * open), decay * 0.68, strength);
            let mut throat = pressure_band(pulse.key, hz * 3.64);
            self.transient(at, pace * 1.55, strength * 0.72, |t| {
                let age = t / pace;
                smooth(age / 0.17) * smooth(1. - age / 1.55) * throat(t)
            });
            at += pace * (0.76 + 0.27 * pulse.draw(6) + 0.22 * u);
        }
    }

    fn frogs(&mut self, amount: f64) {
        if amount == 0. {
            return;
        }
        // Two callers with different sizes, locations and breathing rhythms.
        for (stream, pitch, period, pan) in [(2, 171., 2.67, -0.39), (10, 248., 4.12, 0.56)] {
            let position = super::super::balance(self.ch, pan);
            self.events(stream, period, 1.27, 0.89, |v, mut h| {
                h.gain = position * (0.57 + 0.39 * h.draw(2));
                let root = pitch * (0.94 + 0.12 * h.draw(4));
                let count = 6 + (6. * h.draw(5)) as u64;
                let gain = amount * if stream == 2 { 0.217 } else { 0.147 };
                v.croak(h, root, count, gain);
                if h.draw(6) < 0.63 {
                    let reply = h.detail(20, 0.44 + 0.19 * h.draw(7));
                    v.croak(reply, root * 1.13, 5, gain * 0.76);
                }
            });
        }
    }

    pub(in super::super) fn summer_night(&mut self, s: SummerNight) {
        let seed = self.key(1);
        self.texture(8, 118.0..450., |t| {
            pct(s.breeze) * (0.029 + 0.048 * drift(t, 3.2, seed) + 0.012 * drift(t, 0.46, seed ^ 9))
        });
        self.insects(2.66 * pct(s.crickets), 2.36 * pct(s.cicadas));
        self.frogs(pct(s.frogs));

        if s.owls > 0 {
            self.sporadic(3, 64. - 34. * pct(s.owls), 1.89, |v, h| {
                let amp = 0.232 * pct(s.owls);
                let hz = 322. + 88. * h.draw(3);
                v.call(h, 0.34, [hz, hz * 1.29, hz * 1.05], amp, 0.36);
                v.call(
                    h.detail(1, 0.55 + 0.19 * h.draw(4)),
                    0.79,
                    [hz * 1.02, hz * 1.1, hz * 0.86],
                    amp * 0.86,
                    0.32,
                );
            });
        }
    }
}
