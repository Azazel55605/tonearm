use super::super::{Hit, Voice, balance, drift, pct, pressure_band, roll, smooth};
use crate::ambient::catalogue::CoffeeShop;

/// One instant of distant speech. Each talker keeps a continuous source
/// through a phrase, even as the mouth closes between syllables.
#[derive(Clone, Copy)]
struct Speech {
    phase: f64,
    partials: [f64; 9],
    room: f64,
    breath: f64,
}

fn speech(h: Hit, age: f64, duration: f64, pitch: f64) -> Speech {
    let t = age.max(0.);
    let shape = smooth(t / 0.083) * smooth((duration - t) / 0.17);
    let voice = h.detail(0, 0.).key;
    // A phrase tends to fall away, with occasional rising answers. Small
    // deviations at two time scales break up steady pitched notes.
    let slope = 0.165 * h.draw(6) - 0.048;
    let phase = pitch
        * (age * (1. + slope * (1. - age / duration))
            + 0.016 * drift(t, 0.23, voice)
            + 0.0015 * drift(t, 0.052, voice ^ 0x25));

    let tempo = 3.85 + 2.26 * h.draw(7);
    let beat = t * tempo + 0.48 * drift(t, 0.28, voice ^ 0x51);
    // Not every syllable carries pitch. Leave gaps between groups of
    // words, and let softer consonants interrupt the voiced sound.
    let stress = drift(beat, 1.19, voice ^ 0x44);
    let word = smooth(4.7 * drift(beat, 1.72, voice ^ 0x91));
    let voiced = smooth(3.1 * drift(beat, 0.79, voice ^ 0xb5));
    let open = smooth(beat.fract() / 0.29) * smooth((1. - beat.fract()) / 0.58);
    let energy = shape * (0.39 + 0.58 * stress);
    let level = energy * word * voiced * (0.23 + 0.71 * open);
    // Soften the direct voice above the lower vowel resonance. Roll off
    // each partial in Hz so the same muffling survives seeks and changes
    // of output rate without carrying filter state between blocks.
    let low = 270. + 440. * drift(beat, 1.17, voice ^ 0x32) * (0.44 + 0.56 * open);
    let high = 845. + 1130. * drift(beat, 0.91, voice ^ 0x13);
    let partials = std::array::from_fn(|i| {
        let hz = (i + 1) as f64 * pitch;
        let resonance = |centre: f64, width: f64| 1. / (1. + ((hz - centre) / width).powi(2));
        let distance = 0.78 / (1. + (hz / 520.).powi(2));
        level
            * distance
            * (0.22 * resonance(150., 165.)
                + 0.69 * resonance(low, 128.)
                + 0.14 * resonance(high, 214.))
    });
    Speech {
        phase,
        partials,
        room: energy * (0.18 + 0.82 * word) * (0.59 + 0.41 * open),
        breath: energy * word * (1. - open * voiced) * drift(beat, 0.78, voice ^ 0x76),
    }
}

impl Voice<'_> {
    fn conversation(&mut self, crowd: f64, chatter: f64) {
        if chatter == 0. || crowd == 0. {
            return;
        }
        // Overlap many quieter conversations. Stagger starts around the
        // room so a seek, including the start of playback, lands mid-chat.
        let mut room = [0.; 2];
        let mut breath = [0.; 2];
        let people = 4. + 14. * crowd;
        // Leave headroom for several nearby voices hitting a stressed
        // syllable together. Set it from density alone so a loud table
        // never turns down another table, the counter or a separate layer.
        let overlap = 1. + 2.4 * crowd;
        let volume = 0.15 * chatter * smooth(crowd / 0.22) / (people * overlap).sqrt();
        for i in 0..people.ceil() as u64 {
            let seat = self.key(40 + i);
            let weight = (people - i as f64).min(1.);
            let pan = 1.36 * roll(seat) - 0.68;
            // Stagger the two sides of each conversation by half a turn.
            // Independent clocks let every table stop or start together.
            let side = (i % 2) as f64;
            let table = self.key(40 + i / 2 * 2);
            let pitch = 98. + 55. * side + 49. * roll(seat ^ 3);
            let period = 2.53 + 1.26 * roll(table ^ 4);
            let offset = period * (roll(table ^ 5) + 0.5 * side).fract();
            self.events_after(70 + i, period, period, 0.10, offset, |v, h| {
                // Duration controls pitch phase. Keep existing talkers in
                // phase while live density edits crossfade in more seats.
                let duration = period * (0.52 + 0.15 * h.draw(3));
                let onset = h.at + offset;
                if onset + duration <= v.scene.start {
                    return;
                }
                let hz = pitch * (0.95 + 0.11 * h.draw(4));
                let gain = volume * weight * (0.71 + 0.45 * h.draw(5));
                let frames =
                    [v.scene.start, v.scene.end].map(|t| speech(h, t - onset, duration, hz));
                // Keep the seat fixed. Short paths reflected off the tables
                // colour the harmonics differently at each ear.
                let direct = gain * balance(v.ch, pan);
                for n in 0..frames[0].partials.len() {
                    let path = roll(seat.wrapping_add(10 + n as u64));
                    let phase = path + v.ch as f64 * (0.08 + 0.027 * n as f64) * (path - 0.5);
                    v.oscillator_block(
                        frames.map(|f| f.phase * (n + 1) as f64 + phase),
                        frames.map(|f| direct * f.partials[n]),
                    );
                }
                for (j, f) in frames.iter().enumerate() {
                    room[j] += (gain * f.room).powi(2);
                    breath[j] += (gain * f.breath).powi(2);
                }
            });
        }
        // The lower, diffuse murmur carries across the room. Keep just a
        // trace of breath and consonants behind it. Cups and the espresso
        // machine have their own paths and remain close to the listener.
        let key = self.key(20 + self.ch as u64);
        self.pressure_block(key, 278., room.map(|p| 0.88 * p.sqrt()));
        self.pressure_block(key ^ 3, 530., room.map(|p| 0.32 * p.sqrt()));
        self.pressure_block(key ^ 6, 1070., breath.map(|p| 0.16 * p.sqrt()));
    }

    fn crockery(&mut self, amount: f64, crowd: f64) {
        if amount == 0. {
            return;
        }
        self.events(10, 3.8 - crowd * 2.47, 1.6, 0.98, |v, h| {
            let amp = amount * h.gain * (0.54 + 0.46 * h.draw(3));
            let rim = 1420. + 1060. * h.draw(4);
            // Put down a saucer, then a cup. The table damps the ringing.
            v.ring(h.at, 204. + 87. * h.draw(5), 0.032, 0.128 * amp);
            v.burst(h, 0.082, 2540., 0.095 * amount);
            let cup = h.at + 0.082 + 0.27 * h.draw(6);
            for (multiple, decay, level) in [
                (1., 0.037, 0.093),
                (1.61, 0.022, 0.052),
                (2.78, 0.013, 0.023),
            ] {
                v.ring(cup, rim * multiple, decay, level * amp);
            }
            v.ring(cup + 0.013, rim * 1.04, 0.017, 0.035 * amp);
            v.ring(cup, 346., 0.021, 0.089 * amp);
            if h.draw(7) < 0.48 {
                let mut at = cup + 0.12;
                for i in 0..(2 + (3. * h.draw(8)) as u64) {
                    let tap = amp * (0.018 + 0.048 * h.draw(9 + i));
                    v.ring(at, rim, 0.026, tap);
                    v.ring(at, rim * 2.13, 0.012, tap * 0.51);
                    at += 0.107 + 0.126 * h.draw(14 + i);
                }
            }
        });
    }

    fn espresso(&mut self, amount: f64, crowd: f64) {
        if amount == 0. {
            return;
        }
        // Even the longest shot plus steam release must finish before the
        // next start. Otherwise two copies of the 99 Hz pump can cancel.
        let period = 16. - 6. * crowd;
        let cycle = 8.3;
        self.events(11, period, cycle, 1. - cycle / period, |v, h| {
            let amp = amount * h.gain;
            let stop = 2.92 + 1.78 * h.draw(4);
            // Portafilter locks, pump spins up under load, then the pressure
            // releases. The wand only runs for some drinks.
            for (t, gain) in [(0., 0.9), (0.18, 1.), (stop, 0.56)] {
                v.ring(h.at + t, 217., 0.036, amp * gain * 0.118);
                v.ring(h.at + t, 780., 0.014, amp * gain * 0.072);
                v.burst(h.detail(1, t), 0.038, 4520., amount * gain * 0.138);
            }
            let mut pump = pressure_band(h.key, 234.);
            v.transient(h.at + 0.29, stop - 0.29, 0.72 * amp, |t| {
                let on = smooth(t / 0.12) * smooth((stop - 0.29 - t) / 0.18);
                let phase = super::TAU * (t * 99.3 + 0.51 * smooth(t / 0.38));
                let (s, c) = phase.sin_cos();
                on * (0.053 * s + 0.029 * c * s + 0.054 * pump(t) * (1. + 0.45 * c))
            });
            let duration = if h.draw(5) < 0.68 {
                1.35 + 1.72 * h.draw(6)
            } else {
                0.34
            };
            let mut steam = pressure_band(h.key ^ 0xa2, 1340.);
            let mut foam = pressure_band(h.key ^ 0x5d, 376.);
            v.transient(h.at + stop + 0.42, duration, 0.72 * amp, |t| {
                let jet = smooth(t / 0.084) * smooth((duration - t) / 0.29);
                let immersed = smooth(t / 0.39) * smooth((duration - t) / 0.63);
                jet * (0.082 * (1. - immersed * 0.68) * steam(t) + 0.097 * immersed * foam(t))
            });
        });
    }

    pub(in super::super) fn coffee_shop(&mut self, s: CoffeeShop) {
        let crowd = pct(s.crowd);
        self.conversation(crowd, pct(s.chatter));
        self.crockery(pct(s.dishes), crowd);
        self.espresso(pct(s.machine), crowd);
    }
}
