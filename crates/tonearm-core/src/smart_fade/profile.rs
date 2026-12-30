//! Statistics over the entire recording. Keep one block of onsets and a vote
//! per plausible tempo. The first and last 32 s still belong to the fade planner.
use super::music::tempo;
use serde::{Deserialize, Serialize};

/// Relative descriptors on 0–100 scales, independent of the playback DSP.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub bpm: Option<u16>,
    pub key: Option<String>,
    pub energy: u8,
    pub rhythm: u8,
    pub bass: u8,
    pub brightness: u8,
    pub tonal: u8,
    pub midrange: u8,
}

pub(super) struct Summary {
    onsets: Vec<f32>,
    votes: [u32; 201],
    power: f64,
    attacks: f64,
    frames: u64,
    bands: [f64; 4],
}

impl Summary {
    pub fn new() -> Self {
        Self {
            onsets: Vec::with_capacity(2_000),
            votes: [0; 201],
            power: 0.,
            attacks: 0.,
            frames: 0,
            bands: [0.; 4],
        }
    }

    pub fn level(&mut self, rms: f32, onset: f32) {
        self.power += f64::from(rms).powi(2);
        self.attacks += f64::from(onset).powi(2);
        self.frames += 1;
        self.onsets.push(onset);
        if self.onsets.len() == 2_000 {
            Self::vote(&mut self.votes, &self.onsets);
            self.onsets.clear();
        }
    }

    fn vote(votes: &mut [u32; 201], onsets: &[f32]) {
        if let Some(bpm) = tempo(onsets) {
            votes[usize::from(bpm)] += onsets.len() as u32;
        }
    }

    pub fn bin(&mut self, hz: f32, magnitude: f32, peak: bool) {
        if !(35.0..=4_000.0).contains(&hz) {
            return;
        }
        let power = f64::from(magnitude).powi(2);
        let band = if hz < 180. {
            0
        } else if hz < 2_000. {
            1
        } else {
            2
        };
        self.bands[band] += power;
        if peak {
            self.bands[3] += power;
        }
    }

    pub fn finish(&self, key: Option<String>) -> Option<Profile> {
        let rms = self.power / self.frames.max(1) as f64;
        if rms < 1e-10 || !rms.is_finite() {
            return None;
        }
        let mut votes = self.votes;
        Self::vote(&mut votes, &self.onsets);
        let bpm = votes
            .iter()
            .enumerate()
            .filter(|(_, n)| **n > 0)
            .max_by_key(|(_, n)| **n)
            .map(|(i, _)| i as u16);
        let total = self.bands[..3].iter().sum::<f64>().max(1e-12);
        let score = |x: f64| (100. * x.clamp(0., 1.)).round() as u8;
        let rhythm = (self.attacks / self.power).sqrt().min(0.5) * 2.;
        let level = ((10. * rms.log10() + 42.) / 36.).clamp(0., 1.);
        Some(Profile {
            bpm,
            key,
            energy: score(0.75 * level + 0.25 * rhythm),
            rhythm: score(rhythm),
            bass: score(self.bands[0] / total),
            brightness: score(self.bands[2] / total),
            midrange: score(self.bands[1] / total),
            tonal: score(self.bands[3] / total),
        })
    }
}
