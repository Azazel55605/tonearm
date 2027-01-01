//! Only the two neighbouring scenes run. Each owns a finite, independent
//! impulse response so room changes, layer swaps and seeks are reproducible.
use super::{BLOCK, Field, Mix, Plane};
use crate::ambient::synth::smooth;

#[derive(Debug, Default)]
pub(in crate::ambient::synth) struct Bus {
    fields: [Field; 2],
}

#[derive(Clone, Copy, Default)]
pub(super) struct Motion<'a> {
    pub earliest: u64,
    pub other: Option<&'a Mix>,
    pub weights: [f64; 2],
    pub incoming: bool,
}

impl Motion<'_> {
    // A shared emitter travels through the intervening speakers, including
    // across the rear seam. Layers fading to silence keep their own pan.
    pub fn steer(self, id: &str, azimuth: i16) -> [f64; 2] {
        let Some(other) = self.other.filter(|m| m.has_layer(id)) else {
            return [0.; 2];
        };
        let delta = other.settings.scene.positions.get(id).azimuth - azimuth;
        let shortest = if delta.abs() > 180 {
            delta - 360 * delta.signum()
        } else {
            delta
        };
        self.weights
            .map(|w| f64::from(shortest) * if self.incoming { 1. - w } else { w })
    }
}

impl Bus {
    pub fn reset(&mut self) {
        for field in &mut self.fields {
            field.reset();
        }
    }

    pub fn transition(&mut self, previous: &Self, start: u64) {
        for (next, old) in self.fields.iter_mut().zip(&previous.fields) {
            next.transition(old, start);
        }
    }

    pub fn render<const N: usize>(
        &mut self,
        mix: &Mix,
        rate: u32,
        start: u64,
        out: &mut [Plane; N],
    ) {
        let keys = &mix.timeline;
        let frame = |sec: u16| u64::from(sec) * u64::from(rate);
        let begin = |index: usize| {
            let cue = &keys[index];
            let sec = cue.fade_sec.map_or_else(
                || {
                    if index == 0 {
                        0
                    } else {
                        keys[index - 1].at_sec
                    }
                },
                |s| cue.at_sec - s,
            );
            frame(sec)
        };
        // The block straddling a shared boundary still belongs to the
        // preceding fade. Start both history reconstruction and live playback
        // of the next room at exactly the same block.
        let first_block = |i: usize| {
            let at = begin(i);
            if i > 0 && frame(keys[i - 1].at_sec) == at {
                at.next_multiple_of(BLOCK as u64)
            } else {
                at
            }
        };
        let index = keys.partition_point(|k| frame(k.at_sec) <= start);
        let (source, earliest) = if index == 0 {
            (mix, 0)
        } else {
            (&keys[index - 1].mix, first_block(index - 1))
        };
        let slot = index % 2;
        let end = start + BLOCK as u64;
        let mut motion = Motion {
            earliest,
            ..Motion::default()
        };
        if let Some(key) = keys.get(index).filter(|_| begin(index) < end) {
            let from = begin(index);
            let span = (frame(key.at_sec) - from) as f64;
            let weight = |at: u64| smooth(at.saturating_sub(from) as f64 / span);
            motion.other = Some(&key.mix);
            motion.weights = [weight(start), weight(end)];
            self.fields[slot].render(source, rate, start, out, motion);
            let mut next = [[0.; BLOCK]; N];
            let incoming = Motion {
                earliest: first_block(index),
                other: Some(source),
                incoming: true,
                ..motion
            };
            self.fields[1 - slot].render(&key.mix, rate, start, &mut next, incoming);
            for i in 0..BLOCK {
                let w = weight(start + i as u64);
                for ch in 0..N {
                    out[ch][i] += (next[ch][i] - out[ch][i]) * w;
                }
            }
        } else {
            self.fields[slot].render(source, rate, start, out, motion);
        }
    }
}
