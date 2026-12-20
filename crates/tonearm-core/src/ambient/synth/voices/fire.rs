use super::{Hit, Voice, drift, pct};
use crate::ambient::catalogue::{Fireplace, Wood};

impl Voice<'_> {
    pub(super) fn flame(&mut self, heat: f64) {
        let seed = self.key(31);
        let flicker = |t| {
            heat * (0.25 + 0.88 * drift(t, 0.66, seed).powi(2))
                * (0.62 + 0.8 * drift(t, 0.092, seed ^ 0x22))
        };
        self.texture(32, 70.0..210., |t| 0.117 * flicker(t));
        self.texture(33, 280.0..580., |t| 0.044 * flicker(t).powi(2));
    }

    /// A pressure pulse with a compression and a rarefaction. Scaling its
    /// width changes the size of the snap without a sustained pitched note.
    fn snap(&mut self, at: f64, width: f64, amp: f64) {
        self.transient(at, 10. * width, amp, |t| {
            let x = (t / width - 5.).powi(2);
            (1. - x) * (-0.5 * x).exp()
        });
    }

    /// One fracture, followed by smaller splinters and a short, duller
    /// scatter from the surrounding wood. Reconstruct from the hit's clock
    /// so a seek into the middle of the scatter preserves the whole tail.
    fn fracture(&mut self, h: Hit, amp: f64, size: f64) {
        let width = (0.000_082 + 0.000_19 * h.draw(3)) * size;
        self.snap(h.at, width, amp * h.gain);
        self.burst(h, 0.009 * size, 15300. / size, 0.66 * amp);
        for i in 0..3 {
            let offset = 0.001 + 0.014 * h.draw(4 + i).powi(2) * size;
            let scale = 0.23 + 0.62 * h.draw(7 + i);
            self.snap(h.at + offset, width * scale, -amp * h.gain * scale * 0.49);
        }
        let scatter = Hit {
            at: h.at + 0.003,
            key: h.key ^ 0x45dd,
            ..h
        };
        self.burst(scatter, 0.055 * size, 5100. / size, 0.53 * amp);
    }

    pub(super) fn crackles(&mut self, amount: f64, size: f64, resin: f64) {
        if amount == 0. {
            return;
        }
        // Splits propagate along the grain in short, irregular runs. Gaps
        // inside a run are much shorter than those between separate logs.
        self.events(34, 1. / (5.6 * amount * resin), 0.64, 0.99, |v, h| {
            let count = 1 + (h.draw(3) * 6.) as u64;
            let strength = amount.sqrt() * (0.072 + 0.21 * h.draw(4).powi(2));
            let mut at = h.at;
            for i in 0..count {
                let split = Hit {
                    at,
                    key: h.key ^ (i + 1).wrapping_mul(0x632b_e59b),
                    ..h
                };
                let amp = strength * (0.4 + 0.6 * split.draw(10));
                v.fracture(split, amp, size * (0.74 + 0.65 * split.draw(11)));
                at += 0.009 + 0.089 * split.draw(12).powi(2);
            }
        });
    }

    pub(super) fn fireplace(&mut self, s: Fireplace) {
        let (size, resin) = match s.wood {
            Wood::Oak => (1.36, 0.75),
            Wood::Pine => (0.96, 1.6),
            Wood::Birch => (0.78, 1.1),
        };
        self.flame(pct(s.intensity));
        self.crackles(pct(s.crackle), size, resin);

        let ash = pct(s.embers);
        if ash > 0. {
            self.events(35, 0.49 / ash, 0.42, 0.98, |v, h| {
                for tick in 0..(2 + (h.draw(3) * 7.) as u64) {
                    let at = h.at + h.draw(4 + tick) * 0.39;
                    let amp = ash * (0.017 + 0.095 * h.draw(16 + tick));
                    let spark = Hit {
                        at,
                        key: h.key ^ (32 + tick),
                        ..h
                    };
                    v.snap(at, 0.000_09 * size, amp * h.gain);
                    v.burst(spark, 0.014, 11900., amp);
                }
            });
        }
        if s.pops > 0 {
            self.events(36, 1. / (1.25 * pct(s.pops) * resin), 0.21, 0.98, |v, h| {
                let amp = 0.17 + 0.14 * h.draw(10);
                v.fracture(h, amp, 1.65 * size);
                v.snap(h.at + 0.002, size * 0.0012, amp * h.gain * 0.55);
                v.burst(h, 0.14, 1470. / size, amp * 0.45);
            });
        }
    }
}
