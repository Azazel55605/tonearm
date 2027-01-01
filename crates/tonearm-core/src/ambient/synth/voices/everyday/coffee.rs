use super::super::{Voice, pct, pressure_band, roll, smooth};
use super::speech::{ROOM, Talker, Turn};
use crate::ambient::catalogue::CoffeeShop;

impl Voice<'_> {
    fn conversation(&mut self, crowd: f64, chatter: f64) {
        if chatter == 0. || crowd == 0. {
            return;
        }
        // Many quiet conversations overlap. At each table one person talks
        // while the other listens, sometimes cutting in early.
        let people = 5. + 17. * crowd;
        // Leave headroom for several nearby voices hitting a stressed
        // syllable together. Set it from density alone so a loud table
        // never turns down another table, the counter or a separate layer.
        let overlap = 1. + 2.4 * crowd;
        let volume = 0.165 * chatter * smooth(crowd / 0.22) / (people * overlap).sqrt();
        let mut room = [0.; 2];
        let ends = [self.scene.start, self.scene.end];
        self.at_half_rate(|half| {
            for i in 0..people.ceil() as u64 {
                let seat = half.key(40 + i);
                let weight = (people - i as f64).min(1.);
                let side = (i % 2) as f64;
                let table = half.key(40 + i / 2 * 2);
                let high = roll(seat ^ 2) < 0.5;
                let talker = Talker {
                    key: seat,
                    pitch: if high { 172. } else { 94. } + 46. * roll(seat ^ 3),
                    pan: 1.5 * roll(table ^ 6) - 0.75 + 0.14 * (side - 0.5),
                    distance: 0.35 + 0.65 * roll(table ^ 7),
                };
                let period = 6.1 + 4.3 * roll(table ^ 4);
                let offset = period * (roll(table ^ 5) + 0.5 * side).fract();
                let tail = 0.64 * period + 0.5 + ROOM;
                half.events_after(70 + i, period, tail, 0.12, offset, |v, h| {
                    // Duration doesn't depend on the crowd. Keep existing
                    // talkers going while live edits crossfade in more seats.
                    let duration = period * (0.36 + 0.28 * h.draw(3));
                    let turn = Turn::new(talker, h, h.at + offset, duration);
                    let gain = volume * weight * (0.75 + 0.5 * h.draw(5));
                    v.say(&turn, gain);
                    for (power, t) in room.iter_mut().zip(ends) {
                        *power += gain.powi(2) * turn.room(t);
                    }
                });
            }
        });
        self.babble(room, 0.3 * volume * people.sqrt());
    }

    fn crockery(&mut self, amount: f64, crowd: f64) {
        if amount == 0. {
            return;
        }
        self.sporadic(10, 3.8 - crowd * 2.47, 1.6, |v, h| {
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
        let period = 105. - 60. * crowd;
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
        // The counter is nearer than the tables and has to cut through them.
        self.crockery(1.45 * pct(s.dishes), crowd);
        self.espresso(1.45 * pct(s.machine), crowd);
    }
}
