use super::{Hit, TAU, Voice, drift, noise_band, pct, pressure_band, smooth};
use crate::ambient::catalogue::{Daylight, Forest, Mountain, SummerNight};

/// One sung syllable.
#[derive(Clone, Copy, Default)]
struct Note {
    length: f64,
    /// The pitch at the start, where it bends and at the end.
    hz: [f64; 3],
    amp: f64,
    /// Level of the second and third harmonic.
    overtones: [f64; 2],
    /// A regular wobble: times per second and share of the pitch.
    quaver: [f64; 2],
    /// Irregular roughness of the voice.
    rough: f64,
    /// How much of the surroundings comes back.
    air: f64,
}

/// How loud a bird is here, and how much of the forest answers.
#[derive(Clone, Copy)]
struct Song {
    amp: f64,
    air: f64,
}

impl Song {
    fn note(self, length: f64, hz: [f64; 3], gain: f64) -> Note {
        Note {
            length,
            hz,
            amp: self.amp * gain,
            air: self.air,
            ..Note::default()
        }
    }
}

#[derive(Clone, Copy)]
enum Species {
    Blackbird,
    Robin,
    Chaffinch,
    GreatTit,
    WoodPigeon,
    Woodpecker,
}

#[derive(Clone, Copy)]
struct Frog {
    /// Seconds from one croak to the next, and between its throat pulses.
    pace: f64,
    pulse: f64,
    pulses: u64,
    /// Pitch, ringing time and level of each resonance.
    formants: [(f64, f64, f64); 3],
}

impl Voice<'_> {
    /// One syllable on a single breath. The pitch follows a quadratic curve
    /// through three points, integrated so it stays smooth. Trees or slopes
    /// around it answer with a soft blur of the pitches it passed.
    fn sing(&mut self, h: Hit, note: Note) {
        let Note {
            length,
            hz: [from, bend, to],
            amp,
            ..
        } = note;
        let amp = amp * h.gain;
        let attack = (0.012 / length).clamp(0.05, 0.3) + 0.10 * h.draw(5);
        let release = 0.35 + 0.25 * h.draw(6);
        let [speed, depth] = note.quaver;
        // The swing of a pitch wobble, as an angle.
        let swing = if speed > 0. { depth * bend / speed } else { 0. };
        let [second, third] = note.overtones;
        let mut tremor = noise_band(h.key, 95.);
        self.transient(h.at, length, amp, |t| {
            let u = t / length;
            let cycles = t * (from + u * ((bend - from) + u * (from - 2. * bend + to) / 3.));
            let shake = tremor(t);
            let (wobble, pulse) = (TAU * speed * t).sin_cos();
            let (sin, cos) = (TAU * cycles + swing * wobble + 2. * note.rough * shake).sin_cos();
            let envelope = smooth(u / attack) * smooth((1. - u) / release);
            let voice = sin + 2. * second * sin * cos + third * sin * (3. - 4. * sin * sin);
            envelope * voice * (1. + 0.16 * shake + 3. * depth * pulse)
        });
        if note.air <= 0. {
            return;
        }
        let ch = self.ch as u64;
        let fade = 0.07 + 0.16 * note.air;
        for (i, (u, hz)) in [(0.3, f64::midpoint(from, bend)), (0.65, bend), (1., to)]
            .into_iter()
            .enumerate()
        {
            // Every path is a little different, so the level of each pitch
            // flickers on its way out, separately in both ears.
            let path = h.detail(40 + 2 * i as u64 + ch, 0.);
            let mut flicker = noise_band(path.key, 23.);
            let at = h.at + u * length + 0.012 + 0.022 * path.draw(1);
            let hz = hz * (0.994 + 0.012 * path.draw(2));
            self.transient(at, 5. * fade, 0.22 * note.air * amp, |t| {
                let envelope = smooth(t / 0.02) * (-t / fade).exp();
                envelope * (0.35 + 1.3 * flicker(t)) * (TAU * hz * t).sin()
            });
        }
    }

    /// Sing a row of notes, each after a pause. Returns when it ends.
    fn phrase(&mut self, h: Hit, notes: impl Iterator<Item = (f64, Note)>) -> f64 {
        let mut at = 0.;
        for (i, (pause, note)) in notes.enumerate() {
            at += pause;
            let mut syllable = h.detail(i as u64, at);
            // Nobody repeats a phrase exactly.
            let pitch = 0.995 + 0.01 * syllable.draw(3);
            syllable.gain *= 0.9 + 0.2 * syllable.draw(4);
            self.sing(
                syllable,
                Note {
                    hz: note.hz.map(|hz| hz * pitch),
                    ..note
                },
            );
            at += note.length;
        }
        at
    }

    /// A bird on its own branch. It keeps its place and a few phrases of its
    /// own, and comes back to them.
    fn bird(&mut self, i: u64, species: Species, period: f64, amp: f64, air: f64) {
        let bird = self.key(60 + i);
        let pan = super::super::noise(bird) * 0.8;
        let position = super::super::balance(self.ch, pan);
        self.sporadic(50 + i, period, 6.5, |v, mut h| {
            h.gain = position * (0.7 + 0.3 * h.draw(2));
            let tune = Hit {
                key: bird ^ (1 + (3. * h.draw(7)) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15),
                ..h
            };
            v.birdsong(h, tune, species, Song { amp, air });
        });
    }

    /// `tune` holds what this bird always sings, `h` this one time.
    fn birdsong(&mut self, h: Hit, tune: Hit, species: Species, song: Song) {
        match species {
            Species::Blackbird => self.blackbird(h, tune, song),
            Species::Robin => self.robin(h, tune, song),
            Species::Chaffinch => self.chaffinch(h, tune, song),
            Species::GreatTit => self.great_tit(h, tune, song),
            Species::WoodPigeon => self.wood_pigeon(h, tune, song),
            Species::Woodpecker => self.woodpecker(h, tune, song),
        }
    }

    /// Slow, fluted notes, then a thin twitter that dies away.
    fn blackbird(&mut self, h: Hit, tune: Hit, song: Song) {
        let count = 3 + (4. * tune.draw(1)) as u64;
        let base = 1720. + 380. * tune.draw(2);
        let end = self.phrase(
            h,
            (0..count).map(|i| {
                let n = tune.detail(i, 0.);
                let hz = base * (0.86 + 0.5 * n.draw(1));
                let bend = hz * (0.88 + 0.3 * n.draw(2));
                let to = hz * (0.84 + 0.34 * n.draw(3));
                let mut flute = song.note(0.09 + 0.19 * n.draw(4), [hz, bend, to], 0.66);
                flute.overtones = [0.07, 0.025];
                if n.draw(5) > 0.7 {
                    flute.quaver = [24. + 14. * n.draw(6), 0.05];
                }
                (0.025 + 0.07 * n.draw(7), flute)
            }),
        );
        let count = (6. * h.draw(8)) as u64;
        self.phrase(
            h.detail(90, end + 0.05),
            (0..count).map(|i| {
                let n = tune.detail(20 + i, 0.);
                let hz = 4300. + 2300. * n.draw(1);
                let gain = 0.2 - 0.02 * i as f64;
                let bend = hz * (0.8 + 0.4 * n.draw(2));
                (
                    0.018,
                    song.note(0.03 + 0.035 * n.draw(3), [hz, bend, hz * 0.84], gain),
                )
            }),
        );
    }

    /// Thin, quick and glassy, sliding over more than an octave.
    fn robin(&mut self, h: Hit, tune: Hit, song: Song) {
        let count = 7 + (6. * tune.draw(1)) as u64;
        self.phrase(
            h,
            (0..count).map(|i| {
                let n = tune.detail(i, 0.);
                let hz = 2900. + 3300. * n.draw(1);
                let bend = 2700. + 3900. * n.draw(2);
                let to = bend * (0.68 + 0.5 * n.draw(3));
                let length = 0.035 + 0.13 * n.draw(4).powi(2);
                let mut glass = song.note(length, [hz, bend, to], 0.45 + 0.35 * n.draw(5));
                if n.draw(6) > 0.72 {
                    glass.length += 0.1;
                    glass.quaver = [32. + 12. * n.draw(7), 0.07];
                }
                (0.014 + 0.085 * n.draw(8).powi(2), glass)
            }),
        );
    }

    /// A rattle of falling notes that speeds up into a flourish.
    fn chaffinch(&mut self, h: Hit, tune: Hit, song: Song) {
        let count = 9 + (4. * tune.draw(1)) as u64;
        let top = 4300. + 500. * tune.draw(2);
        let end = self.phrase(
            h,
            (0..count).map(|i| {
                let u = i as f64 / count as f64;
                // Three short runs, each lower than the last.
                let hz = top * (1. - 0.16 * (3. * u).floor());
                let fall = [1.22 * hz, 0.98 * hz, 0.72 * hz];
                let gain = 0.45 + 0.45 * u;
                (0.052 - 0.022 * u, song.note(0.082 - 0.03 * u, fall, gain))
            }),
        );
        let turn = [0.6 * top, 0.52 * top, 1.02 * top];
        let close = [0.95 * top, 0.8 * top, 0.45 * top];
        let end = h.detail(60, end + 0.03);
        self.phrase(
            end,
            [
                (0., song.note(0.1, turn, 0.9)),
                (0.014, song.note(0.15, close, 1.)),
            ]
            .into_iter(),
        );
    }

    /// Two notes, over and over, like a squeaky pump.
    fn great_tit(&mut self, h: Hit, tune: Hit, song: Song) {
        let high = 4250. + 500. * tune.draw(1);
        let low = high * (0.7 + 0.1 * tune.draw(2));
        let pairs = 3 + (4. * h.draw(8)) as u64;
        self.phrase(
            h,
            (0..2 * pairs).map(|i| {
                if i % 2 == 0 {
                    (
                        0.062,
                        song.note(0.088, [high, high * 1.02, high * 0.97], 0.72),
                    )
                } else {
                    (0.03, song.note(0.13, [low * 1.05, low, low * 0.99], 0.8))
                }
            }),
        );
    }

    /// Five soft, throaty coos.
    fn wood_pigeon(&mut self, h: Hit, tune: Hit, song: Song) {
        let hz = 440. + 50. * tune.draw(1);
        let coos = [
            (0., 0.26, 0.94, 0.7),
            (0.06, 0.58, 1.08, 1.),
            (0.09, 0.44, 1.04, 0.9),
            (0.2, 0.22, 0.98, 0.7),
            (0.06, 0.28, 0.92, 0.66),
        ];
        self.phrase(
            h,
            coos.into_iter().map(|(pause, length, pitch, gain)| {
                let hz = hz * pitch;
                let coo = Note {
                    overtones: [0.12, 0.05],
                    quaver: [27., 0.012],
                    rough: 0.12,
                    ..song.note(length, [0.92 * hz, 1.04 * hz, 0.95 * hz], gain)
                };
                (pause, coo)
            }),
        );
    }

    /// A short roll on dry wood.
    fn woodpecker(&mut self, h: Hit, tune: Hit, song: Song) {
        let wood = 820. + 620. * tune.draw(1);
        let count = 9 + (6. * h.draw(8)) as u64;
        let mut at = h.at;
        for i in 0..count {
            let knock = h.detail(i, 0.);
            let u = i as f64 / count as f64;
            let force = song.amp * h.gain * (1. - 0.7 * u) * (0.8 + 0.4 * knock.draw(3));
            self.ring(at, wood, 0.011, 1.3 * force);
            self.ring(at, wood * 2.37, 0.005, 0.8 * force);
            self.ring(at + 0.004, wood * 0.61, 0.03 + 0.05 * song.air, 0.5 * force);
            at += 0.056 - 0.014 * u + 0.003 * knock.draw(4);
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
        // Who sings changes with the light: thrushes and robins at both ends
        // of the day, finches, tits and pigeons in between.
        let (calls, insects, [first, second, third, fourth]) = match s.time {
            Daylight::Dawn => (
                1.5,
                0.34,
                [
                    Species::Blackbird,
                    Species::Robin,
                    Species::Chaffinch,
                    Species::WoodPigeon,
                ],
            ),
            Daylight::Day => (
                1.,
                0.72,
                [
                    Species::Chaffinch,
                    Species::GreatTit,
                    Species::WoodPigeon,
                    Species::Woodpecker,
                ],
            ),
            Daylight::Dusk => (
                0.6,
                1.2,
                [
                    Species::Blackbird,
                    Species::Robin,
                    Species::Blackbird,
                    Species::WoodPigeon,
                ],
            ),
        };
        self.leaves(pct(s.leaves), depth, near);
        let birds = pct(s.birds);
        if birds > 0. {
            let calls = calls * (0.05 + 0.95 * birds);
            let gain = 0.135 * (0.3 + 0.7 * birds) * near;
            let air = 0.3 + 0.5 * depth + 0.3 * pct(s.distance);
            self.bird(0, first, 2.9 / calls, gain, 0.6 * air);
            self.bird(1, second, 3.6 / calls, 0.7 * gain, air);
            self.bird(2, third, 4.9 / calls, 0.5 * gain, 1.3 * air);
            self.bird(3, fourth, 11. / calls, 0.5 * gain, air);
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
        self.sporadic(4, period, 6.5, |v, h| {
            let pitch = 1850. + 420. * h.draw(3);
            let cries = 1 + (2.4 * h.draw(5)) as u64;
            for (delay, level) in [(0., 1.), (0.78, 0.36 * echo), (1.43, 0.19 * echo)] {
                // The far side of the valley returns less of the treble.
                let clear = if delay == 0. { 1. } else { 0.3 };
                let from = Hit {
                    at: h.at + delay,
                    ..h
                };
                v.phrase(
                    from,
                    (0..cries).map(|i| {
                        let hz = pitch * (1. - 0.05 * i as f64);
                        let cry = Note {
                            length: 0.62 + 0.3 * h.draw(4) - 0.14 * i as f64,
                            hz: [hz * 0.96, hz * 1.2, hz * 0.62],
                            amp: 0.088 * pct(s.wildlife) * level * 0.8_f64.powi(i as i32),
                            overtones: [0.42 * clear, 0.3 * clear],
                            rough: 0.34,
                            quaver: [41., 0.012],
                            air: 0.5 + 0.5 * echo,
                        };
                        (0.3 * i as f64, cry)
                    }),
                );
            }
        });
    }

    fn insects(&mut self, crickets: f64, cicadas: f64) {
        for i in 0..3 {
            let key = self.key(22 + i);
            let hz = 3480. + 1190. * super::super::roll(key);
            let position = super::super::balance(self.ch, [-0.62, 0.48, 0.06][i as usize]);
            if crickets > 0. {
                // A cricket closes its wings three or four times per chirp, as
                // steady as a clock. It keeps its place, pitch and pace, and
                // stops for a while now and then.
                let pace = 0.37 + 0.09 * i as f64 + 0.06 * super::super::roll(key ^ 1);
                let strokes = 3 + (key >> 7) % 2;
                let step = 0.031 + 0.007 * super::super::roll(key ^ 2);
                let hz = 4150. + 760. * super::super::roll(key ^ 3);
                let loud = [0.031, 0.022, 0.013][i as usize];
                self.events(28 + i, pace, 0.2, 0.03, |v, h| {
                    let mood = drift(h.at, 7.3, key ^ 4);
                    if mood < 0.28 {
                        return;
                    }
                    let volume = crickets * position * loud * smooth(8. * (mood - 0.28));
                    let pitch = hz * (0.998 + 0.004 * h.draw(3));
                    for n in 0..strokes {
                        let length = 0.66 * step;
                        let rise = [0.5, 0.82, 1., 0.94][n as usize];
                        v.transient(h.at + n as f64 * step, length, volume * rise, |t| {
                            let u = t / length;
                            let (sin, cos) = (TAU * pitch * (t - 0.9 * t * t)).sin_cos();
                            (sin + 0.12 * sin * cos) * smooth(4. * u) * smooth(2.4 * (1. - u))
                        });
                    }
                });
            }
            if cicadas > 0. {
                self.events(24 + i, 2.4 + i as f64 * 0.75, 2.2, 0.84, |v, h| {
                    let duration = 0.84 + 1.3 * h.draw(3);
                    let pulse = 14. + 8. * h.draw(4);
                    let mut buzz = noise_band(h.key, 1470.);
                    v.transient(h.at, duration, 0.042 * cicadas * position, |t| {
                        let envelope = smooth(t / 0.37) * smooth((duration - t) / 0.32);
                        let wing = 0.59 + 0.41 * (TAU * pulse * t + (5. * t).sin()).cos();
                        envelope * wing * buzz(t) * (TAU * hz * t).sin()
                    });
                });
            }
        }
    }

    /// A run of croaks. Every croak is a burst of throat pulses too quick to
    /// count, ringing in the head and in the blown-up vocal sac.
    fn croaks(&mut self, h: Hit, frog: Frog, count: u64, amp: f64) {
        let mut at = h.at;
        for i in 0..count {
            let croak = h.detail(i, 0.);
            let u = (i as f64 + 0.5) / count as f64;
            // It starts softly, and runs out of air at the end.
            let breath = smooth(0.35 + u / 0.3) * smooth(0.3 + (1. - u) / 0.3);
            let strength = amp * h.gain * breath * (0.85 + 0.3 * croak.draw(1));
            let pitch = 0.97 + 0.06 * croak.draw(2);
            let mut pulse = at;
            for n in 0..frog.pulses {
                let x = (n as f64 + 0.5) / frog.pulses as f64;
                let force = strength * smooth(2.8 * x) * smooth(3.2 * (1. - x) + 0.1);
                let open = pitch * (0.93 + 0.14 * x);
                let flaw = croak.detail(n, 0.);
                let force = force * (0.85 + 0.3 * flaw.draw(1));
                for (hz, ring, level) in frog.formants {
                    self.ring(pulse, hz * open, ring, level * force);
                }
                pulse += frog.pulse * (0.97 + 0.06 * flaw.draw(2));
            }
            at += frog.pace * (0.94 + 0.12 * croak.draw(3));
        }
    }

    fn frogs(&mut self, amount: f64) {
        if amount == 0. {
            return;
        }
        // A water frog laughs on one side of the pond. A small tree frog
        // across from it barks at a steady pace. Both have their own spot.
        let laugh = Frog {
            pace: 0.092,
            pulse: 0.0118,
            pulses: 5,
            formants: [
                (640., 0.0052, 0.62),
                (1720., 0.0031, 0.8),
                (2500., 0.002, 0.3),
            ],
        };
        let bark = Frog {
            pace: 0.205,
            pulse: 0.0094,
            pulses: 8,
            formants: [
                (930., 0.0048, 0.7),
                (1950., 0.0024, 0.4),
                (2740., 0.002, 0.55),
            ],
        };
        let side = |v: &Self, pan| super::super::balance(v.ch, pan);
        let near = side(self, -0.5);
        self.events(2, 3.3, 1.3, 0.8, |v, mut h| {
            h.gain = near * (0.6 + 0.4 * h.draw(2));
            let count = 5 + (6. * h.draw(5)) as u64;
            v.croaks(h, laugh, count, 0.2 * amount);
        });
        let far = side(self, 0.6);
        self.events(10, 4.9, 1.9, 0.8, |v, mut h| {
            h.gain = far * (0.6 + 0.4 * h.draw(2));
            let count = 3 + (5. * h.draw(5)) as u64;
            v.croaks(h, bark, count, 0.155 * amount);
        });
    }

    pub(in super::super) fn summer_night(&mut self, s: SummerNight) {
        let seed = self.key(1);
        self.texture(8, 118.0..450., |t| {
            pct(s.breeze) * (0.029 + 0.048 * drift(t, 3.2, seed) + 0.012 * drift(t, 0.46, seed ^ 9))
        });
        self.insects(2.66 * pct(s.crickets), 2.36 * pct(s.cicadas));
        self.frogs(pct(s.frogs));

        if s.owls > 0 {
            self.sporadic(3, 64. - 34. * pct(s.owls), 7.5, |v, h| {
                v.owl(h, 0.13 * pct(s.owls));
            });
        }
    }

    /// A tawny owl: one long hoot, a pause, then a hoot that trembles before
    /// it steadies. Sometimes its partner answers with a sharp call.
    fn owl(&mut self, h: Hit, amp: f64) {
        let hz = 690. + 90. * h.draw(3);
        let hoot = |length, [from, bend, to]: [f64; 3], gain: f64| Note {
            length,
            hz: [from * hz, bend * hz, to * hz],
            amp: amp * gain,
            overtones: [0.05, 0.07],
            rough: 0.05,
            air: 0.8,
            ..Note::default()
        };
        let mut rest = 1.5 + 0.9 * h.draw(4);
        let quiver = (0..6).map(|i| {
            let gain = 0.3 + 0.08 * f64::from(i);
            (0.022, hoot(0.062, [0.9, 0.98, 0.92], gain))
        });
        let end = self.phrase(
            h,
            [(0., hoot(0.72, [0.92, 1.08, 0.98], 0.9))]
                .into_iter()
                .chain([(rest, hoot(0.1, [0.88, 0.95, 0.88], 0.34))])
                .chain([(0.28, hoot(0.05, [0.9, 0.96, 0.92], 0.22))])
                .chain(quiver)
                .chain([(0.015, hoot(0.95, [0.95, 1.1, 0.93], 1.))]),
        );
        if h.draw(5) > 0.6 {
            rest = end + 0.35;
            let mut answer = h.detail(70, rest);
            answer.gain *= 0.5;
            let sharp = |length, hz, gain: f64| Note {
                length,
                hz,
                amp: amp * gain,
                overtones: [0.3, 0.2],
                rough: 0.16,
                air: 1.,
                ..Note::default()
            };
            self.phrase(
                answer,
                [
                    (0., sharp(0.09, [1050., 1350., 1250.], 0.5)),
                    (0.05, sharp(0.24, [1300., 2150., 1480.], 0.8)),
                ]
                .into_iter(),
            );
        }
    }
}
