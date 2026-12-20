use super::super::{Hit, TAU, Voice, balance, drift, pct, roll};
use crate::ambient::catalogue::{Speed, Vinyl};

impl Voice<'_> {
    /// The stylus lifts and drops back into the groove. A very short
    /// displacement excites both the cartridge and a softer, lower knock.
    fn stylus(&mut self, h: Hit, width: f64, amp: f64) {
        let peak = amp * h.gain;
        self.snap(h.at, width, peak);
        self.snap(h.at + width * 5.3, width * 1.62, -0.46 * peak);
        self.ring(h.at, 0.182 / width, 0.0011, peak * 0.24);
        self.ring(h.at, 235. + 95. * h.draw(4), 0.0039, peak * 0.27);
    }

    pub(in super::super) fn vinyl(&mut self, s: Vinyl) {
        let period = match s.speed {
            Speed::Lp => 1.8,
            Speed::Single => 4. / 3.,
            Speed::Shellac => 10. / 13.,
        };
        let key = self.key(1);
        let turn = |t: f64| (TAU * (t / period + roll(key))).sin();
        // Rumble through the spindle is common to both channels. The two
        // groove walls have a much quieter, independent rubbing sound.
        let friction = |t| pct(s.surface) * (0.72 + 0.14 * turn(t) + 0.38 * drift(t, 0.34, key));
        self.pressure(key, 54., |t| 0.031 * friction(t));
        let wall = self.key(8 + self.ch as u64);
        self.pressure(wall, 248., |t| 0.017 * friction(t));
        self.pressure(wall ^ 3, 1580., |t| 0.008 * friction(t));
        self.oscillator(|t| t * 50. + 0.023 * turn(t), |_| 0.033 * pct(s.hum));
        self.tone(100., 0.009 * pct(s.hum));

        // Short runs of fine ticks separated by cleaner patches of groove.
        if s.crackle > 0 {
            let wear = pct(s.crackle);
            self.events(2, period / (9. + 63. * wear), 0.069, 0.99, |v, h| {
                let sign = if h.draw(3) < 0.5 { -1. } else { 1. };
                let amp = sign * wear * (0.070 + 0.195 * h.draw(5).powi(2));
                v.stylus(h, 0.000_048 + 0.000_126 * h.draw(6), amp);
                for i in 0..(4. * h.draw(7).powi(2)) as u64 {
                    let fleck = h.detail(i, 0.001 + 0.039 * h.draw(8 + i).powi(2));
                    v.stylus(fleck, 0.00006 + 0.00008 * fleck.draw(6), -0.44 * amp);
                }
            });
        }
        if s.dust > 0 {
            // A mark on the record returns at the same angle and on the
            // same groove wall. Its depth varies over adjacent revolutions.
            let mark = self.key(3);
            let delay = roll(mark) * period;
            let position = balance(self.ch, roll(mark ^ 1) - 0.5);
            self.events_after(3, period, 0.058, 0., delay, |v, h| {
                let at = h.at + delay;
                let depth = drift(at.max(0.), 5.7 * period, mark ^ 2);
                let amp = pct(s.dust) * (0.22 + 0.21 * depth + 0.095 * h.draw(6));
                let hit = Hit {
                    at,
                    gain: position,
                    ..h
                };
                v.stylus(hit, 0.00019, amp);
                v.stylus(hit.detail(1, 0.0047), 0.00011, -0.37 * amp);
                if h.draw(7) < 0.42 {
                    v.stylus(
                        hit.detail(2, 0.017 + 0.014 * h.draw(8)),
                        0.000_074,
                        0.24 * amp,
                    );
                }
            });
        }
    }
}
