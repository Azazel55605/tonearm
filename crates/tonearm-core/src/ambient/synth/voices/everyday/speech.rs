//! Talk without words. Each pulse of the vocal cords rings through a moving
//! throat and mouth, and syllables follow each other with consonants, stress
//! and a falling melody. Everything derives from the start of a turn, so a
//! seek lands on the same syllable.
use super::super::{Hit, Voice, balance, drift, pressure_band, roll, smooth};
use super::TAU;
use std::f64::consts::PI;

/// A pulse has faded below hearing after this many seconds.
const RING: f64 = 0.026;
/// The vocal cords take this long to open.
const OPEN: f64 = 0.0021;
/// The sound goes on bouncing around the room after a syllable.
pub(super) const ROOM: f64 = 0.42;
/// First three resonances of an adult's vowels in Hz, from "ee" to "er".
const VOWELS: [[f64; 3]; 10] = [
    [290., 2240., 2950.],
    [400., 1950., 2550.],
    [540., 1800., 2480.],
    [680., 1690., 2410.],
    [720., 1140., 2440.],
    [590., 900., 2500.],
    [450., 1060., 2280.],
    [320., 920., 2250.],
    [620., 1210., 2400.],
    [490., 1370., 1720.],
];
/// The relaxed mouth that hurried syllables drift towards.
const NEUTRAL: [f64; 3] = [500., 1480., 2480.];

/// One person at a table, the same for every turn.
#[derive(Clone, Copy)]
pub(super) struct Talker {
    pub key: u64,
    pub pitch: f64,
    pub pan: f64,
    /// 0 is the next table, 1 the far side of the room.
    pub distance: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum Onset {
    /// Silence, a puff and a late start, as in "t".
    Stop,
    /// A muffled hum behind closed lips, as in "b".
    Voiced,
    /// As in "s" or "f".
    Hiss,
    /// As in "m" or "l".
    Hum,
    Open,
}

struct Syllable {
    key: u64,
    at: f64,
    length: f64,
    /// Time taken by the consonant.
    onset: f64,
    kind: Onset,
    /// Where the mouth closes for the consonant, as its second resonance.
    place: f64,
    /// The place of the next consonant, and how much voice leads into it.
    next: Option<(f64, f64)>,
    vowel: [f64; 3],
    glide: [f64; 3],
    loud: f64,
    pitch: [f64; 2],
    /// Vocal cord cycles since the start of the turn.
    cycles: f64,
}

impl Syllable {
    /// Cycles completed `t` seconds into the syllable.
    fn cycle(&self, t: f64) -> f64 {
        let [from, to] = self.pitch;
        self.cycles + t * (from + 0.5 * (to - from) * t / self.length)
    }

    /// When a cycle completes, the inverse of `cycle`.
    fn time(&self, cycle: f64) -> f64 {
        let [from, to] = self.pitch;
        let c = cycle - self.cycles;
        let slope = (to - from) / self.length;
        2. * c / (from + (from * from + 2. * slope * c).max(0.).sqrt())
    }

    fn voice(&self, t: f64) -> f64 {
        let after = smooth((t - self.onset) / 0.022);
        let start = match self.kind {
            Onset::Stop | Onset::Hiss => after,
            Onset::Voiced => 0.13 + 0.87 * after,
            Onset::Hum => 0.42 + 0.58 * after,
            Onset::Open => smooth(t / 0.045),
        };
        let rest = self.next.map_or(0., |(_, rest)| rest);
        let fade = if self.next.is_some() { 0.04 } else { 0.11 };
        self.loud * start * (rest + (1. - rest) * smooth((self.length - t) / fade))
    }

    fn mouth(&self, t: f64) -> [f64; 3] {
        let leave = 1. - smooth((t - self.onset + 0.012) / 0.062);
        let close = self
            .next
            .map_or(0., |_| 1. - smooth((self.length - t) / 0.058));
        let to = self.next.map_or(0., |(place, _)| place);
        let move_on = smooth((t / self.length - 0.25) / 0.6);
        std::array::from_fn(|i| {
            let open = self.vowel[i] + (self.glide[i] - self.vowel[i]) * move_on;
            let shut = |place: f64| [235., place, 2450.][i];
            let hz = open + (shut(self.place) - open) * leave * 0.85;
            hz + (shut(to) - hz) * close * 0.7
        })
    }
}

/// Everything someone says before the other person answers.
pub(super) struct Turn {
    talker: Talker,
    at: f64,
    tract: f64,
    syllables: Vec<Syllable>,
}

impl Turn {
    pub(super) fn new(talker: Talker, h: Hit, at: f64, duration: f64) -> Self {
        let mut n = 0_u64;
        let mut draw = || {
            n += 1;
            roll(h.key.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ n)
        };
        // Higher voices come from shorter throats.
        let tract = 0.98 + 0.17 * smooth((talker.pitch - 125.) / 80.) + 0.05 * draw();
        let tempo = 0.86 + 0.3 * roll(talker.key ^ 0xb);
        let mood = talker.pitch * (0.94 + 0.14 * draw());
        let mut syllables: Vec<Syllable> = Vec::new();
        let (mut time, mut cycles, mut last) = (0., 0., mood * 1.1);
        while time < duration - 0.25 {
            let count = 3 + (8. * draw()) as u32;
            let question = draw() < 0.2;
            for i in 0..count {
                // Cut in by the other person.
                if time > duration {
                    break;
                }
                let position = f64::from(i) / f64::from(count);
                let end = i + 1 == count;
                let stress = draw() < 0.4 || (end && draw() < 0.5);
                let mut length = tempo * if stress { 0.19 } else { 0.115 } * (0.8 + 0.5 * draw());
                if end {
                    length *= 1.5;
                }
                let (kind, onset) = match draw() {
                    x if x < 0.25 => (Onset::Stop, 0.075),
                    x if x < 0.43 => (Onset::Voiced, 0.045),
                    x if x < 0.61 => (Onset::Hiss, 0.085),
                    x if x < 0.9 => (Onset::Hum, 0.055),
                    _ => (Onset::Open, 0.),
                };
                let place = [880., 1720., 1780., 2050.][(4. * draw()) as usize];
                let onset = onset * (0.75 + 0.4 * draw());
                let length = length + 0.6 * onset;
                let vowel = VOWELS[(10. * draw()) as usize];
                let glide = VOWELS[(10. * draw()) as usize];
                let clear = if stress { 0.95 } else { 0.5 };
                let shift = if stress && draw() < 0.4 { 0.6 } else { 0.12 };
                let vowel = std::array::from_fn(|k| NEUTRAL[k] + clear * (vowel[k] - NEUTRAL[k]));
                let glide = std::array::from_fn(|k| vowel[k] + shift * (glide[k] - vowel[k]));
                let mut pitch = mood * (1.13 - 0.25 * position) * (0.97 + 0.06 * draw());
                if stress {
                    pitch *= 1.04 + 0.17 * draw();
                }
                if end {
                    pitch *= if question { 1.27 } else { 0.84 };
                }
                if let Some(before) = syllables.last_mut().filter(|_| i > 0) {
                    let rest = match kind {
                        Onset::Hum | Onset::Open => 0.42,
                        Onset::Voiced => 0.13,
                        _ => 0.,
                    };
                    before.next = Some((place, rest));
                }
                syllables.push(Syllable {
                    key: h.key ^ (syllables.len() as u64 + 1).wrapping_mul(0x632b_e59b_d9b4_e019),
                    at: time,
                    length,
                    onset,
                    kind,
                    place,
                    next: None,
                    vowel,
                    glide,
                    loud: if stress { 1. } else { 0.58 }
                        * (1.08 - 0.34 * position)
                        * (0.8 + 0.4 * draw()),
                    pitch: [last, pitch],
                    cycles,
                });
                cycles += length * 0.5 * (last + pitch);
                time += length;
                last = pitch;
            }
            // Breathe, or look for the next thought.
            time += 0.16 + 0.75 * draw().powi(2);
            last = mood * (1.02 + 0.14 * draw());
        }
        Self {
            talker,
            at,
            tract,
            syllables,
        }
    }

    /// Loudness of the talk around a moment, as the room smears it.
    pub(super) fn room(&self, time: f64) -> f64 {
        let energy = |t: f64| {
            self.syllables
                .iter()
                .find(|s| (s.at..s.at + s.length).contains(&t))
                .map_or(0., |s| s.voice(t - s.at).powi(2))
        };
        [
            (0.03, 0.26),
            (0.08, 0.22),
            (0.14, 0.18),
            (0.21, 0.14),
            (0.29, 0.11),
            (0.38, 0.09),
        ]
        .into_iter()
        .map(|(delay, share)| share * energy(time - self.at - delay))
        .sum()
    }
}

impl Voice<'_> {
    pub(super) fn say(&mut self, turn: &Turn, level: f64) {
        let Talker {
            key, pan, distance, ..
        } = turn.talker;
        // The straight path and three reflections off walls and tables. They
        // arrive at each ear at different times.
        let side = key ^ ((self.ch as u64 + 1) << 40);
        let lean = if self.ch == 0 { pan } else { -pan };
        let paths: [(f64, f64); 4] = std::array::from_fn(|i| {
            if i == 0 {
                let near = (1. - 0.62 * distance) * balance(self.ch, pan);
                return (0.0003 * (1. + lean), near);
            }
            let spread = roll(side ^ (i as u64));
            let delay = 0.004 + 0.013 * i as f64 * (0.45 + spread);
            (
                delay,
                (0.5 - 0.09 * i as f64) * (0.7 + 0.5 * roll(side ^ (8 + i as u64))),
            )
        });
        let (from, to) = (self.scene.start - turn.at, self.scene.end - turn.at);
        for s in &turn.syllables {
            if s.at >= to || s.at + s.length + 0.07 + RING <= from {
                continue;
            }
            self.consonant(turn, s, level * paths[0].1);
            let first = s.cycle((from - 0.07 - RING - s.at).max(0.)).ceil();
            let last = s.cycle((to - s.at).min(s.length));
            let mut cycle = first;
            while cycle < last {
                let t = s.time(cycle);
                let pulse = s.key.wrapping_add(cycle as u64);
                // No two cycles of a real voice have quite the same length
                // or strength.
                let wobble = (roll(pulse) - 0.5) * 0.016 / s.pitch[0];
                let amp = level * s.voice(t) * (0.9 + 0.2 * roll(pulse ^ 0x55));
                cycle += 1.;
                if amp < 1e-7 {
                    continue;
                }
                let at = turn.at + s.at + t + wobble;
                let mouth = s.mouth(t).map(|hz| hz * turn.tract);
                let air = 1. - 0.55 * distance;
                // The cords put out less at higher pitches.
                let second = 0.5 * (1050. / mouth[1]).min(1.);
                for (i, &(delay, gain)) in paths.iter().enumerate() {
                    let amp = amp * gain;
                    self.ring_out(at + delay, mouth[0], 84., amp);
                    self.ring_out(at + delay, mouth[1], 105., second * amp);
                    if i == 0 {
                        self.ring_out(at, mouth[2], 160., 0.24 * air * amp);
                        let fourth = 950. * turn.tract + mouth[2];
                        self.ring_out(at, fourth, 230., 0.13 * air * amp);
                    }
                }
            }
        }
    }

    /// One resonance answering one pulse. Opening over two milliseconds
    /// takes off the edge, as the vocal cords do.
    fn ring_out(&mut self, at: f64, hz: f64, width: f64, amp: f64) {
        let rate = self.scene.rate;
        let begin = ((at - self.scene.start) * rate).ceil().max(0.) as usize;
        // Gone by 52 dB. Wider resonances stop sooner.
        let ring = (6. / (PI * width)).min(RING);
        let end = ((at + ring - self.scene.start) * rate).ceil().max(0.) as usize;
        let Some(out) = self.out.get_mut(begin..end.min(super::super::BLOCK)) else {
            return;
        };
        let mut t = self.scene.start - at + begin as f64 / rate;
        let now = amp * self.level * (-PI * width * t).exp();
        let (sin, cos) = (TAU * hz * t).sin_cos();
        let (mut y, mut x) = (now * sin, now * cos);
        let fade = (-PI * width / rate).exp();
        let (sin, cos) = (TAU * hz / rate).sin_cos();
        let (mut sin, mut cos) = (fade * sin, fade * cos);
        // Four samples at a time, each four steps on from its last value.
        let (mut ys, mut xs) = ([0.; 4], [0.; 4]);
        for (lane_y, lane_x) in ys.iter_mut().zip(&mut xs) {
            (*lane_y, *lane_x) = (y, x);
            (x, y) = (x * cos - y * sin, y * cos + x * sin);
        }
        for _ in 0..2 {
            (cos, sin) = (cos * cos - sin * sin, 2. * sin * cos);
        }
        let step = 1. / rate;
        for four in out.chunks_mut(4) {
            let opening = t < OPEN;
            for (i, sample) in four.iter_mut().enumerate() {
                let gain = if opening {
                    smooth((t + i as f64 * step) / OPEN)
                } else {
                    1.
                };
                *sample += gain * ys[i];
            }
            for (y, x) in ys.iter_mut().zip(&mut xs) {
                (*x, *y) = (*x * cos - *y * sin, *y * cos + *x * sin);
            }
            t += 4. * step;
        }
    }

    fn consonant(&mut self, turn: &Turn, s: &Syllable, level: f64) {
        let at = turn.at + s.at;
        let level = level * (0.6 + 0.4 * s.loud) * (1. - 0.5 * turn.talker.distance);
        match s.kind {
            Onset::Stop => {
                let mut puff = pressure_band(s.key, 1.5 * s.place);
                let mut breath = pressure_band(s.key ^ 5, 1650.);
                let open = 0.5 * s.onset;
                self.transient(at + open, s.onset, level, |t| {
                    0.5 * smooth(t / 0.001) * (-t / 0.006).exp() * puff(t)
                        + 0.1 * smooth(t / 0.01) * smooth((s.onset - t) / 0.03) * breath(t)
                });
            }
            Onset::Hiss => {
                // "f" is weak, "sh" lower and "s" the sharpest.
                let (hz, gain) =
                    [(2100., 0.05), (2900., 0.17), (5200., 0.15)][(3. * roll(s.key ^ 9)) as usize];
                let mut hiss = pressure_band(s.key, hz);
                let length = s.onset + 0.02;
                self.transient(at, length, gain * level, |t| {
                    smooth(t / 0.03) * smooth((length - t) / 0.03) * hiss(t)
                });
            }
            _ => {}
        }
    }

    /// Everyone's talk after it has crossed the room a few times, where
    /// single voices blur into each other.
    pub(super) fn babble(&mut self, room: [f64; 2], far: f64) {
        let key = self.key(20 + self.ch as u64);
        let time = self.scene.start;
        for (i, (hz, share)) in [
            (170., 0.42),
            (420., 0.34),
            (860., 0.15),
            (1750., 0.075),
            (3400., 0.04),
        ]
        .into_iter()
        .enumerate()
        {
            // The far side of the room never stops, but swells and ebbs.
            let swell = |t| 0.7 + 0.6 * drift(t, 1.7, key ^ (40 + i as u64));
            let gain = |power: f64, t| share * (power + (far * swell(t)).powi(2)).sqrt();
            self.pressure_block(
                key ^ (3 * i as u64),
                hz,
                [gain(room[0], time), gain(room[1], self.scene.end)],
            );
        }
    }
}
