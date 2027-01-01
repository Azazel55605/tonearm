use super::super::{Hit, Voice, balance, noise_band, pct, pressure_band, smooth};
use crate::ambient::catalogue::Library;

impl Voice<'_> {
    /// A short, uneven scrape across the fibres. The roughness follows the
    /// finger, with faster, finer contacts where the sheets slide together.
    fn paper_rub(&mut self, h: Hit, span: f64, speed: f64, force: f64) {
        let mut grain = noise_band(h.key, 12400. * speed);
        let mut paper = pressure_band(h.key ^ 0x9fe, 1460. * speed);
        let mut ridges = noise_band(h.key ^ 0x326, 115. * speed);
        self.transient(h.at, span, h.gain * force, |t| {
            let u = t / span;
            let grip = smooth(u * 5.) * smooth((1. - u) * 1.65);
            grip * (0.78 + 0.53 * ridges(t)) * (0.62 * grain(t) + paper(t))
        });
    }

    /// The small folds that let go as a page bends produce clusters of
    /// dry, short clicks. Each one excites a different patch of the sheet.
    fn paper_flex(&mut self, h: Hit, force: f64) {
        for i in 0..(3 + (5. * h.draw(3)) as u64) {
            let fold = h.detail(i, 0.052 * h.draw(4 + i).powi(2));
            let size = fold.draw(3);
            let span = 0.008 + 0.021 * size;
            let mut bend = pressure_band(fold.key, 1520. - 938. * size);
            let mut edge = noise_band(fold.key ^ 0xf6, 13200.);
            let amp = force * h.gain * (0.31 + 0.68 * fold.draw(4));
            self.transient(fold.at, span, amp, |t| {
                let left = 1. - t / span;
                smooth(t / 0.0007) * left.powi(2) * (bend(t) + 0.59 * left * edge(t))
            });
        }
    }

    fn page_turn(&mut self, h: Hit, level: f64) {
        let ch = self.ch;
        let direction = if h.draw(4) < 0.84 { 1. } else { -1. };
        let grip = level * (0.67 + 0.43 * h.draw(2));
        let span = 0.47 + 0.47 * h.draw(3);
        let page = |i, delay, across: f64| Hit {
            gain: grip * balance(ch, direction * (0.39 - 0.78 * across)),
            ..h.detail(i, delay)
        };

        // Find the edge, separate the top sheet and lift the corner.
        let lift = 0.12 + 0.09 * h.draw(5);
        self.paper_rub(page(0, 0., 0.), lift, 0.81, 0.063);
        self.paper_rub(page(1, lift * 0.61, 0.), 0.13, 1.13, 0.044);
        self.paper_flex(page(2, lift, 0.03), 0.077);

        // Only the edges touch between the lift and the landing. Scatter
        // small flexes across the arc, leaving air between contacts.
        for i in 0..5 {
            let pos = (i as f64 + h.draw(6 + i)) / 5.;
            let contact = page(3 + i, lift + span * pos, pos);
            self.paper_flex(contact, 0.032 + 0.052 * h.draw(11 + i));
            let drag = 0.019 + 0.026 * h.draw(16 + i);
            self.paper_rub(contact.detail(9, 0.014), 0.16, 0.71, drag);
        }

        // The sheet brushes the opposite stack and slides flat. Spread the
        // contact from the binding out to the free edge.
        let land = lift + span;
        self.paper_rub(page(8, land - 0.093, 0.81), 0.18, 0.79, 0.069);
        self.paper_flex(page(9, land, 0.93), 0.109);
        self.paper_flex(page(10, land + 0.046, 1.), 0.052);
        self.paper_rub(page(11, land + 0.032, 1.), 0.197, 0.91, 0.084);
    }

    /// A plastic stop excites several short, inharmonic modes of the same
    /// keyboard. The downstroke and the release share the cap and plate.
    fn key_stop(&mut self, h: Hit, force: f64, space: bool, release: bool) {
        let amp = force * h.gain;
        let body = if release { 0.32 } else { 1. };
        let cap = if space { 0.75 } else { 1. };
        let mut contact = noise_band(h.key, 15200.);
        // The case has a repeatable response. Adjacent keys excite a few
        // different rows, with small changes in the contact on each press.
        let mut case = pressure_band(self.key(11), if space { 620. } else { 935. });
        let mut shell = pressure_band(self.key(12 + (h.key & 3)), 2130. * cap);
        self.transient(h.at, 0.032, amp, |t| {
            let click = smooth(t / 0.000_18) * smooth(1. - t / 0.005);
            let stop = smooth(t / 0.0006) * smooth(1. - t / 0.015);
            let plate = smooth(t / 0.0014) * (1. - t / 0.032).powi(3);
            0.104 * click * contact(t) + 0.108 * stop * shell(t) + body * 0.167 * plate * case(t)
        });
        self.ring(h.at, 487., 0.0045, amp * body * 0.051);
        self.ring(h.at, 1285. * cap, 0.0024, amp * 0.039);
        self.ring(h.at, 2760. * cap, 0.0016, amp * 0.028);
    }

    fn key_press(&mut self, h: Hit, force: f64, space: bool) {
        let bottom = 0.009 + 0.012 * h.draw(4);
        let up = bottom + 0.046 + 0.057 * h.draw(5);
        // Finger on keycap, switch bottoming out, then the lighter top-out
        // on release. The space bar has two stabilisers a few ms apart.
        self.snap(h.at, 0.000_105, 0.028 * force * h.gain);
        self.key_stop(h.detail(0, bottom), force, space, false);
        if space {
            self.key_stop(h.detail(1, bottom + 0.0038), force * 0.59, true, false);
        }
        self.key_stop(h.detail(2, up), force * 0.52, space, true);
    }

    pub(in super::super) fn library(&mut self, s: Library) {
        self.texture(1, 69.0..141., |_| 0.024 * pct(s.room));
        self.tone(100., 0.006 * pct(s.room));
        self.pressure(self.key(20 + self.ch as u64), 310., |_| 0.006 * pct(s.room));
        if s.pages > 0 {
            // More pages also turn more often.
            self.sporadic(2, 34. - 20. * pct(s.pages), 1.43, |v, h| {
                v.page_turn(h, pct(s.pages));
            });
        }
        if s.typing > 0 {
            // Short words with rests between them and an occasional longer
            // pause to read. Keep both hands at one desk between words.
            // Leave at least 1.29 s between starts so even the longest
            // word fits before the next one.
            self.events(5, 1.73, 1.47, 0.25, |v, h| {
                if h.draw(3) < 0.18 {
                    return;
                }
                let count = 3 + (6. * h.draw(4)) as u64;
                let pace = 0.093 + 0.036 * h.draw(5);
                let mut time = 0.;
                for i in 0..=count {
                    let mut key = h.detail(i, time);
                    key.gain = balance(v.ch, 0.18 + 0.32 * key.draw(6));
                    let force = pct(s.typing) * (0.43 + 0.7 * key.draw(7));
                    v.key_press(key, force, i == count);
                    time += pace * (0.66 + 0.58 * key.draw(8));
                }
            });
        }
    }
}
