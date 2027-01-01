//! Position stereo sources before summing. The two-speaker path projects
//! each source directly, so the surround mix never has to be decoded for
//! headphones, a stereo receiver, or a Listening Room video.
use super::{BLOCK, Mix, Plane, Scene, TAU, balance, drift, pct, roll, stereo, voices};
use crate::ambient::{Position, Positions, Room, Soundscape};

mod reflections;
mod timeline;
pub(super) use timeline::Bus;
use timeline::Motion;
#[cfg(test)]
mod tests;
use reflections::History;

#[derive(Debug, Default)]
struct Field {
    history: History,
    next_frame: Option<u64>,
    earliest: u64,
}

impl Field {
    pub fn reset(&mut self) {
        self.next_frame = None;
    }

    pub fn transition(&mut self, previous: &Self, start: u64) {
        // Start a live change with the room the listener has already
        // heard. Never re-render seconds of earlier music on a slider move.
        if previous.next_frame == Some(start) {
            self.history.copy_from(&previous.history);
        } else {
            self.history.clear();
        }
        self.next_frame = Some(start);
    }

    pub fn render<const N: usize>(
        &mut self,
        mix: &Mix,
        rate: u32,
        start: u64,
        out: &mut [Plane; N],
        motion: Motion<'_>,
    ) {
        // Adjacent fades can immediately reuse the slot of the outgoing
        // source. Never feed that old room into a different destination.
        if self.earliest != motion.earliest {
            self.earliest = motion.earliest;
            self.reset();
        }
        let config = &mix.settings.scene;
        let wet = config.room != Room::Dry && config.reverb > 0;
        if N == 2
            && motion.other.is_none()
            && !wet
            && config.evolution == 0
            && config.positions == Positions::default()
        {
            out.copy_from_slice(&stereo(mix, rate, start));
            self.reset();
            return;
        }
        let mut send = [0.; BLOCK];
        if N >= 6 || wet {
            let tail = self.history.prepare(rate, config, N >= 6);
            // Finite response. Only the input inside the longest delay
            // can affect this block, even six hours into a range request.
            if self.next_frame != Some(start) {
                self.history.clear();
                let mut frame = start
                    .saturating_sub(tail)
                    .max(motion.earliest / BLOCK as u64 * BLOCK as u64);
                while frame < start {
                    collect::<0>(mix, rate, frame, &mut [], &mut send, Motion::default());
                    self.history.feed(&send);
                    send.fill(0.);
                    frame += BLOCK as u64;
                }
            }
            collect(mix, rate, start, out, &mut send, motion);
            let diffuse =
                N >= 6 && mix.active_layers() == 1 && config.positions == Positions::default();
            self.history.apply(&send, out, pct(config.reverb), diffuse);
            self.next_frame = Some(start + BLOCK as u64);
        } else {
            collect(mix, rate, start, out, &mut send, motion);
            self.reset();
        }
    }
}

fn collect<const N: usize>(
    mix: &Mix,
    rate: u32,
    start: u64,
    out: &mut [Plane; N],
    send: &mut Plane,
    motion: Motion<'_>,
) {
    let clock = Scene::new(start, rate, mix.settings.seed);
    let s = &mix.settings;
    let norm = 100. / f64::from(mix.total_level().max(100));
    let mut add = |id: &str, samples: &[Plane; 2]| {
        // Binaural beats require complete interaural separation, including
        // when they are mixed with a reverberant or moving sound.
        if id == "binaural" {
            for (dst, src) in out.iter_mut().zip(samples) {
                for (d, x) in dst.iter_mut().zip(src) {
                    *d += x * norm;
                }
            }
            return;
        }
        let pos = s.scene.positions.get(id);
        let key = id.bytes().fold(clock.seed, |key, b| {
            (key ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        });
        let at = |t| location(&s.scene, pos, key, t);
        let [mut a, mut b] = [clock.start, clock.end].map(at);
        let offsets = motion.steer(id, pos.azimuth);
        a.0 += offsets[0];
        b.0 += offsets[1];
        let distance = pct(pos.distance);
        let direct = norm / (1. + 1.65 * distance);
        let wet = norm * 0.5 * (1. + 0.22 * distance);
        for (i, dst) in send.iter_mut().enumerate() {
            let w = i as f64 / BLOCK as f64;
            *dst += (samples[0][i] + samples[1][i]) * (a.1 + (b.1 - a.1) * w) * wet;
        }
        if N == 0 {
            return;
        }
        let gains = |(angle, level): (f64, f64)| {
            let mut matrix = [[0.; 2]; N];
            if N == 2 {
                let radians = angle * TAU / 360.;
                let pan = radians.sin();
                let rear = (1. - radians.cos()) * 0.5;
                let narrow = 0.25 * pan.abs() + 0.21 * rear + 0.16 * distance;
                for (ch, row) in matrix.iter_mut().enumerate() {
                    let gain = direct * level * balance(ch, pan) * (1. - 0.19 * rear);
                    row[ch] = gain * (1. - narrow);
                    row[1 - ch] = gain * narrow;
                }
            } else {
                // Treat the left/right planes as two nearby emitters. Keep
                // some width at the front rather than collapsing onto FC.
                let spread = 20. - 12. * distance;
                for (src, offset) in [-spread, spread].into_iter().enumerate() {
                    let weights = speakers(angle + offset, N);
                    for (row, gain) in matrix.iter_mut().zip(weights) {
                        row[src] = direct * level * gain * 0.85;
                    }
                }
            }
            matrix
        };
        let from = gains(a);
        let to = gains(b);
        for ((channel, left), right) in out.iter_mut().zip(from).zip(to) {
            if left.iter().chain(&right).all(|gain| *gain == 0.) {
                continue;
            }
            let step = [
                (right[0] - left[0]) / BLOCK as f64,
                (right[1] - left[1]) / BLOCK as f64,
            ];
            for (i, value) in channel.iter_mut().enumerate() {
                *value += samples[0][i] * (left[0] + step[0] * i as f64)
                    + samples[1][i] * (left[1] + step[1] * i as f64);
            }
        }
    };
    s.layers.visit(|id, level, sound| {
        let mut samples = [[0.; BLOCK]; 2];
        voices::render(&clock, &mut samples, id, pct(level), sound);
        add(id, &samples);
    });
    for (index, id, level, noise) in [
        (0, "white", mix.white, s.white),
        (1, "pink", mix.pink, s.pink),
        (2, "brown", mix.brown, s.brown),
    ] {
        if level > 0 {
            let mut samples = [[0.; BLOCK]; 2];
            clock.coloured(&mut samples, index, level, noise);
            add(id, &samples);
        }
    }
    for (id, level) in [("ocean", mix.ocean), ("rain", mix.rain), ("wind", mix.wind)] {
        if level == 0 {
            continue;
        }
        let mut samples = [[0.; BLOCK]; 2];
        for (ch, plane) in samples.iter_mut().enumerate() {
            match id {
                "ocean" => clock.ocean(plane, ch, pct(level), s.ocean),
                "rain" => clock.rain(plane, ch, pct(level), s.rain),
                _ => clock.wind(plane, ch, pct(level), s.wind),
            }
        }
        add(id, &samples);
    }
}

// Smooth independent swells bring different layers forward. There is no
// level detector, so transients cannot turn down the rest of the scene.
fn location(s: &Soundscape, pos: Position, seed: u64, time: f64) -> (f64, f64) {
    let cycle = time / f64::from(s.period);
    let phase = TAU * (cycle + roll(seed) + 0.18 * drift(cycle, 0.8, seed ^ 0x47));
    let swell = 0.5 + 0.34 * phase.sin() + 0.32 * (drift(cycle, 0.43, seed ^ 0x13) - 0.5);
    let angle = f64::from(pos.azimuth) + 100. * pct(pos.motion) * phase.cos();
    (angle, 1. - 0.82 * pct(s.evolution) * swell)
}

// Adjacent-speaker equal-power pan including the wrap across the back.
// A 7.1 ring has separate side (±90°) and back (±150°) speakers.
// Slot 3 is always reserved for the filtered low-frequency signal.
fn speakers(angle: f64, channels: usize) -> [f64; 8] {
    let ring: &[(f64, usize)] = if channels == 8 {
        &[
            (0., 2),
            (30., 1),
            (90., 7),
            (150., 5),
            (210., 4),
            (270., 6),
            (330., 0),
            (360., 2),
        ]
    } else {
        &[
            (0., 2),
            (30., 1),
            (110., 5),
            (250., 4),
            (330., 0),
            (360., 2),
        ]
    };
    let angle = angle.rem_euclid(360.);
    let mut gains = [0.; 8];
    for [(start, a), (end, b)] in ring.array_windows() {
        if angle < *end {
            let arc = (angle - start) / (end - start) * TAU / 4.;
            (gains[*b], gains[*a]) = arc.sin_cos();
            break;
        }
    }
    gains
}
