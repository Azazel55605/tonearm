//! Kicks and beats for lighting. Bass loudness alone follows a clean kick,
//! but a zaag or reverse bass keeps the low end loud between kicks, and dense
//! metal hides double kicks. A kick is a rise in the low bands together with a
//! click in the high bands, measured every 10 ms against its recent average.
//! A tempo and phase from the last 8 s of kicks then mark each beat, so lights
//! pulse once per beat instead of chasing every retrigger.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
use std::collections::VecDeque;

/// Crossovers of the five bands (sub, bass, low-mid, mid, high).
const EDGES: [f32; 5] = [60.0, 150.0, 400.0, 2000.0, 8000.0];
/// Measurement steps per second.
const HOPS: f32 = 100.0;
/// A kick must rise this far above its recent average…
const THRESHOLD: f32 = 1.5;
/// …and by this much more, so level wobbles in steady sound don't count.
/// Real kicks score 7–20 and zaags up to 100.
const MARGIN: f32 = 2.0;
/// The smallest strongest kick, so a quiet passage isn't stretched to full.
const FLOOR: f32 = 6.0;
/// Steps of kick history used for tempo and phase.
const WINDOW: usize = 800;
const PHASE: usize = 400;
/// Readings hold their peak this long, so 10 Hz lights never miss one.
const HOLD: usize = 10;
const SLOWEST: f32 = 80.0;
const FASTEST: f32 = 230.0;
/// Beats stop this many steps after the last real kick.
const QUIET: u64 = 200;
/// A gentle preference, in octaves, for tempos near the middle of dance
/// and metal, which keeps a busy pattern from locking to the wrong tempo.
const USUAL: f32 = 150.0;
const SPREAD: f32 = 1.0;
/// Tempo multiples compared with each candidate.
const MULTIPLES: usize = 4;

/// What happened in the last 100 ms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pulse {
    /// The strongest kick, 0…1, relative to the recent ones.
    pub hit: f32,
    /// A tracked beat fell in this time: 0.5…1 by confidence, else 0.
    pub beat: f32,
    /// How clearly the recent kicks repeat at one tempo, 0…1.
    pub confidence: f32,
}

#[derive(Debug, Clone, Copy, Default)]
struct Lowpass {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Lowpass {
    /// A second-order Butterworth low-pass.
    fn new(rate: u32, hz: f32) -> Self {
        let w = std::f32::consts::TAU * hz.min(rate as f32 * 0.45) / rate as f32;
        let alpha = w.sin() / std::f32::consts::SQRT_2;
        let cos = w.cos();
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - cos) / a0;
        Self {
            b: [b1 / 2.0, b1, b1 / 2.0],
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            ..Self::default()
        }
    }

    fn step(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

#[derive(Debug, Clone)]
pub struct Beats {
    rate: u32,
    filters: [Lowpass; 5],
    energy: [f32; 5],
    /// The previous step's energy, for overlapping windows.
    last: [f32; 5],
    filled: u32,
    hop: u32,
    /// Band levels two steps back, in dB.
    previous: VecDeque<[f32; 5]>,
    average: f32,
    peak: f32,
    hits: VecDeque<f32>,
    smooth: VecDeque<f32>,
    step: u64,
    period: Option<f32>,
    next: f32,
    confidence: f32,
    last_beat: Option<u64>,
    last_kick: Option<u64>,
}

impl Beats {
    #[must_use]
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            filters: EDGES.map(|hz| Lowpass::new(rate, hz)),
            energy: [0.0; 5],
            last: [0.0; 5],
            filled: 0,
            hop: (rate as f32 / HOPS).round().max(1.0) as u32,
            previous: VecDeque::with_capacity(3),
            average: 0.0,
            peak: FLOOR,
            hits: VecDeque::with_capacity(HOLD + 1),
            smooth: VecDeque::with_capacity(WINDOW + 1),
            step: 0,
            period: None,
            next: 0.0,
            confidence: 0.0,
            last_beat: None,
            last_kick: None,
        }
    }

    #[must_use]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Feeds consecutive samples and reports the last 100 ms.
    pub fn feed(&mut self, left: &[f32], right: &[f32]) -> Pulse {
        for (&l, &r) in left.iter().zip(right) {
            let mono = f32::midpoint(l, r);
            let mut below = 0.0;
            for (k, filter) in self.filters.iter_mut().enumerate() {
                let low = filter.step(mono);
                let band = low - below;
                below = low;
                self.energy[k] += band * band;
            }
            self.filled += 1;
            if self.filled == self.hop {
                self.finish_step();
            }
        }
        self.reading()
    }

    fn finish_step(&mut self) {
        // Measure over 20 ms, overlapping by one step: 10 ms is shorter than
        // a cycle of the sub band, so its level would flicker with the phase.
        let count = (self.filled * 2) as f32;
        let db: [f32; 5] = std::array::from_fn(|k| {
            10.0 * ((self.energy[k] + self.last[k]) / count + 1e-12).log10()
        });
        self.last = self.energy;
        self.energy = [0.0; 5];
        self.filled = 0;
        let rise = if self.previous.len() == 2 {
            let before = self.previous[0];
            let up: [f32; 5] = std::array::from_fn(|k| (db[k] - before[k]).max(0.0));
            2.0 * ((up[0] + up[1]) * (up[3] + up[4])).sqrt()
        } else {
            0.0
        };
        if self.previous.len() == 2 {
            self.previous.pop_front();
        }
        self.previous.push_back(db);

        let excess = (rise - THRESHOLD * self.average - MARGIN).max(0.0);
        self.average += (rise - self.average) * (1.0 - (-1.0 / (HOPS * 0.5)).exp());
        self.peak = excess
            .max(self.peak * (-1.0 / (HOPS * 3.0)).exp())
            .max(FLOOR);
        let hit = (excess / self.peak).min(1.0);
        if hit >= 0.3 {
            self.last_kick = Some(self.step);
        }
        self.hits.push_back(hit);
        if self.hits.len() > HOLD {
            self.hits.pop_front();
        }
        // A centred 50 ms smoothing, two steps behind, tolerates kicks a
        // step early or late when looking for the tempo and phase.
        if self.hits.len() >= 5 {
            let h = |back: usize| self.hits[self.hits.len() - 1 - back];
            let s = 0.25 * h(4) + 0.5 * h(3) + h(2) + 0.5 * h(1) + 0.25 * h(0);
            self.smooth.push_back(s);
            if self.smooth.len() > WINDOW {
                self.smooth.pop_front();
            }
        }
        self.step += 1;
        if self.step.is_multiple_of(50) && self.smooth.len() >= 300 {
            self.track();
        }
        if let Some(period) = self.period
            && self.step as f32 >= self.next
        {
            // A tempo found in steady sound or a breakdown has no kicks to follow.
            if self.last_kick.is_some_and(|at| self.step - at <= QUIET) {
                self.last_beat = Some(self.step);
            }
            self.next += period;
        }
    }

    /// Finds the tempo and the next beat from the recent kicks.
    fn track(&mut self) {
        let n = self.smooth.len();
        let mean = self.smooth.iter().sum::<f32>() / n as f32;
        let centred: Vec<f32> = self.smooth.iter().map(|v| v - mean).collect();
        let longest = (HOPS * 60.0 / SLOWEST) as usize * MULTIPLES + 2;
        let ac: Vec<f32> = (0..=longest.min(n - 1))
            .map(|lag| {
                centred[lag..]
                    .iter()
                    .zip(&centred)
                    .map(|(a, b)| a * b)
                    .sum()
            })
            .collect();
        if ac[0] <= 0.0 {
            return;
        }
        let at = |lag: f32| {
            let i = lag.floor() as usize;
            let f = lag - i as f32;
            ac.get(i).copied().unwrap_or(0.0) * (1.0 - f)
                + ac.get(i + 1).copied().unwrap_or(0.0) * f
        };
        let norm: f32 = (1..=MULTIPLES).map(|m| 1.0 / (m as f32).sqrt()).sum();
        let mut best = (f32::MIN, 0.0);
        let mut fit_of_best = 0.0;
        let mut bpm = SLOWEST;
        while bpm < FASTEST {
            let lag = HOPS * 60.0 / bpm;
            if lag * MULTIPLES as f32 >= (ac.len() - 1) as f32 {
                bpm += 0.5;
                continue;
            }
            let fit: f32 = (1..=MULTIPLES)
                .map(|m| at(lag * m as f32) / (m as f32).sqrt())
                .sum();
            let score = fit * (-0.5 * ((bpm / USUAL).log2() / SPREAD).powi(2)).exp();
            if score > best.0 {
                best = (score, lag);
                fit_of_best = fit;
            }
            bpm += 0.5;
        }
        if best.1 <= 0.0 {
            return;
        }
        let period = best.1;
        self.confidence = (fit_of_best / (norm * ac[0])).clamp(0.0, 1.0);
        // The phase whose beats land on the most recent kicks.
        let recent: Vec<f32> = self
            .smooth
            .iter()
            .skip(n.saturating_sub(PHASE))
            .copied()
            .collect();
        let mut phase = (f32::MIN, 0.0);
        let mut p = 0.0;
        while p < period {
            let mut score = 0.0;
            let mut t = p;
            while (t.round() as usize) < recent.len() {
                score += recent[t.round() as usize];
                t += period;
            }
            if score > phase.0 {
                phase = (score, p);
            }
            p += 0.5;
        }
        // Smoothed values trail the current step by two.
        let start = self.step as f32 - 2.0 - recent.len() as f32 + phase.1;
        // The first grid point not yet played; one due this step still plays.
        let mut next = start + ((self.step as f32 - 1.0 - start) / period).ceil() * period;
        if let Some(at) = self.last_beat
            && next - (at as f32) < period * 0.5
        {
            next += period;
        }
        self.period = Some(period);
        self.next = next;
    }

    fn reading(&self) -> Pulse {
        let hit = self.hits.iter().copied().fold(0.0, f32::max);
        let beat = match self.last_beat {
            Some(at) if self.step - at < HOLD as u64 => {
                0.5 + 0.5 * (self.confidence * 2.0).min(1.0)
            }
            _ => 0.0,
        };
        Pulse {
            hit,
            beat,
            confidence: self.confidence,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 150 BPM: a kick (falling 55 Hz thump with a click) on every beat over a
    /// saw bass that never stops, like a zaag or reverse bass.
    fn hard_dance(seconds: f32) -> Vec<f32> {
        let rate = 48_000.0;
        let mut noise = 0x1234_5678_u32;
        (0..(seconds * rate) as usize)
            .map(|i| {
                let t = i as f32 / rate;
                let beat = t % 0.4;
                let thump = (std::f32::consts::TAU * (55.0 + 120.0 * (-beat * 30.0).exp()) * beat)
                    .sin()
                    * (-beat * 9.0).exp();
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let click = (noise as f32 / u32::MAX as f32 - 0.5) * (-beat * 400.0).exp();
                let saw = ((t * 110.0) % 1.0 - 0.5) * 0.5;
                0.5 * thump + 0.6 * click + saw
            })
            .collect()
    }

    fn run(samples: &[f32]) -> Vec<Pulse> {
        let mut beats = Beats::new(48_000);
        samples.chunks(4800).map(|c| beats.feed(c, c)).collect()
    }

    #[test]
    fn beats_lock_to_kicks_under_a_continuous_bass() {
        let readings = run(&hard_dance(16.0));
        // After the first eight seconds, one beat every 400 ms.
        let late = &readings[80..];
        let beats: Vec<usize> = (0..late.len()).filter(|&i| late[i].beat > 0.0).collect();
        assert!(
            (19..=21).contains(&beats.len()),
            "{} beats in 8 s",
            beats.len()
        );
        assert!(late.iter().all(|p| p.confidence > 0.3), "{:?}", late[0]);
        // Each beat lands on a kick: in the same reading or the next one.
        for &i in &beats {
            let near = late[i].hit.max(late.get(i + 1).map_or(0.0, |p| p.hit));
            assert!(near > 0.5, "beat {i} is off the kicks: {:?}", &late[i..]);
        }
    }

    #[test]
    fn steady_sound_has_no_kicks() {
        let saw: Vec<f32> = (0..48_000 * 6)
            .map(|i| ((i as f32 / 48_000.0 * 110.0) % 1.0 - 0.5) * 0.5)
            .collect();
        let readings = run(&saw);
        assert!(readings[20..].iter().all(|p| p.hit < 0.05 && p.beat == 0.0));
    }
}
