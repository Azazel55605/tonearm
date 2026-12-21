//! Source-level gain. Apply it before resampling or mixing so that a buffered
//! tail always belongs to its original track, even across a gapless join.
use tonearm_core::loudness::AppliedGain;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Gain {
    applied: Option<AppliedGain>,
    scale: f64,
    target: f64,
    remaining: u32,
}

impl Default for Gain {
    fn default() -> Self {
        Self {
            applied: None,
            scale: 1.0,
            target: 1.0,
            remaining: 0,
        }
    }
}

impl Gain {
    pub fn set(&mut self, gain: Option<AppliedGain>, ramp: u32) {
        if ramp != 0 && self.applied == gain {
            return;
        }
        self.applied = gain;
        self.target = gain.map_or(1.0, AppliedGain::linear);
        self.remaining = ramp;
        if ramp == 0 {
            self.scale = self.target;
        }
    }

    pub fn reset(&mut self) {
        self.remaining = 0;
        self.scale = self.target;
    }

    pub fn frames(self) -> usize {
        if self.applied.is_some() {
            usize::MAX
        } else {
            self.remaining as usize
        }
    }

    pub fn applied(self) -> Option<AppliedGain> {
        self.applied
    }

    pub fn describe(self) -> Option<String> {
        self.applied.map(AppliedGain::summary).or_else(|| {
            (self.remaining > 0).then(|| "Normalization: returning to unity".to_owned())
        })
    }

    pub fn apply(&mut self, pcm: &mut [f64], channels: usize) -> bool {
        let was_active = self.frames() != 0;
        if !was_active {
            return false;
        }
        for frame in pcm.chunks_exact_mut(channels) {
            if self.remaining > 0 {
                self.scale += (self.target - self.scale) / f64::from(self.remaining);
                self.remaining -= 1;
            }
            for sample in frame {
                *sample *= self.scale;
            }
        }
        self.frames() == 0
    }
}
