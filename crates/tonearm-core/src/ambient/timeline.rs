//! A track owns its time base, format and layout. Each destination is a
//! complete, immutable mix. A cue cannot embed another timeline.
use super::{Mix, Preset, Settings};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Keyframe {
    /// Time at which this destination has been fully reached.
    pub at_sec: u16,
    /// Absent means morph over the entire interval, otherwise hold first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_sec: Option<u16>,
    #[serde(deserialize_with = "Destination::deserialize")]
    pub mix: Mix,
}

// A flat reader rejects recursion before allocating any nested destinations.
#[derive(Deserialize)]
#[serde(remote = "Mix", default = "Mix::default", deny_unknown_fields)]
struct Destination {
    white: u8,
    pink: u8,
    brown: u8,
    ocean: u8,
    rain: u8,
    wind: u8,
    minutes: u16,
    settings: Settings,
    #[serde(skip)]
    timeline: Vec<Keyframe>,
}

impl Mix {
    pub(super) fn validate_timeline(&self) -> Result<(), &'static str> {
        if self.timeline.len() > 24 {
            return Err("Use at most 24 changes in one soundscape.");
        }
        let mut last = 0;
        for key in &self.timeline {
            if key.at_sec <= last || key.at_sec > self.minutes * 60 {
                return Err("Place changes in order, after the start and within the soundscape.");
            }
            if key
                .fade_sec
                .is_some_and(|s| s == 0 || s > key.at_sec - last)
            {
                return Err(
                    "Use at least one second for a transition and keep it within its interval.",
                );
            }
            if !key.mix.timeline.is_empty() {
                return Err("A destination cannot include another timeline.");
            }
            key.mix.validate()?;
            last = key.at_sec;
        }
        Ok(())
    }
}
/// Editable journeys built from the same mixes as the static catalogue.
#[must_use]
pub fn timelines() -> Vec<Preset> {
    let scenes = super::soundscapes();
    let scene = |name| {
        scenes
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.mix.clone())
    };
    [
        (
            "A passing storm",
            1,
            "Low tide",
            [(24, 18, "Storm over the harbour"), (54, 22, "Low tide")],
        ),
        (
            "From dawn to dusk",
            30,
            "Forest at daybreak",
            [
                (780, 240, "Ridge above the falls"),
                (1560, 360, "Lanterns by the pond"),
            ],
        ),
        (
            "The last stop",
            60,
            "Night train",
            [(1500, 120, "Rain at the window"), (3180, 480, "Snowed in")],
        ),
    ]
    .into_iter()
    .filter_map(|(name, minutes, start, cues)| {
        let mut mix = scene(start)?;
        mix.minutes = minutes;
        for (at_sec, fade_sec, end) in cues {
            mix.timeline.push(Keyframe {
                at_sec,
                fade_sec: Some(fade_sec),
                mix: scene(end)?,
            });
        }
        Some(Preset {
            name: name.into(),
            mix,
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ambient::{BLOCK, Format, Renderer, Wave};
    use serde_json::json;
    use std::io::{Read, Seek, SeekFrom};

    #[test]
    fn timeline_starters_are_valid_flat_recipes() {
        let samples = timelines();
        assert_eq!(samples.len(), 3);
        for sample in samples {
            let item = sample.checked().unwrap();
            assert_eq!(item.mix.timeline.len(), 2);
            assert_eq!(
                serde_json::from_value::<Mix>(json!(item.mix)).unwrap(),
                item.mix
            );
        }
    }

    fn recipe() -> Mix {
        serde_json::from_value(json!({"minutes":1,"white":60,
            "settings":{"scene":{"positions":{"white":{"azimuth":-90}}}},
            "timeline":[
              {"atSec":4,"fadeSec":2,"mix":{"white":60,"settings":{"scene":{"positions":{"white":{"azimuth":90}}}}}},
              {"atSec":6,"mix":{"pink":60,"settings":{"scene":{"room":"studio","reverb":70}}}}
            ]})).unwrap()
    }
    #[test]
    fn rejects_nested_overlapping_or_out_of_range_changes() {
        let mut m = recipe();
        m.validate().unwrap();
        assert_eq!(serde_json::from_value::<Mix>(json!(m)).unwrap(), m);
        assert!(
            serde_json::from_value::<Mix>(json!({"white":50,"timeline":[{"atSec":9,"mix":m}]}))
                .is_err()
        );
        for t in [0, 3, 4, 61] {
            m.timeline[1].at_sec = t;
            assert!(m.validate().is_err());
        }
        m.timeline[1].at_sec = 6;
        for t in [0, 3] {
            m.timeline[1].fade_sec = Some(t);
            assert!(m.validate().is_err());
        }
        m.timeline = vec![m.timeline[0].clone(); 25];
        assert!(m.validate().is_err());
    }
    #[test]
    fn moving_layer_passes_through_centre_and_holds_before_fade() {
        let mut r = Renderer::new(recipe(), Format::STANDARD).unwrap();
        for (sec, loudest) in [(1, 6), (3, 2), (4, 7)] {
            let mut out = [0; BLOCK * 8];
            r.render_71(sec * 48_000, &mut out);
            let peak = |ch| {
                out.iter()
                    .skip(ch)
                    .step_by(8)
                    .map(|v| v.abs())
                    .max()
                    .unwrap()
            };
            assert_eq!((0..8).max_by_key(|&ch| peak(ch)), Some(loudest));
        }
    }
    #[test]
    fn ranges_match_linear_render_through_room_and_layer_changes() {
        let wave = || {
            Wave::with_channels(
                recipe(),
                Format {
                    sample_rate: 44_100,
                    bit_depth: 24,
                },
                6,
            )
            .unwrap()
        };
        let mut stream = wave();
        for second in [2, 3, 4, 5, 6, 7] {
            let point = 68 + second * 44_100 * 18 - 1353;
            let skip = point - stream.stream_position().unwrap();
            std::io::copy(&mut stream.by_ref().take(skip), &mut std::io::sink()).unwrap();
            let mut seq = [0; 7000];
            stream.read_exact(&mut seq).unwrap();
            let mut range = wave();
            range.seek(SeekFrom::Start(point)).unwrap();
            let mut sought = [0; 7000];
            range.read_exact(&mut sought).unwrap();
            assert!(seq == sought, "seek differed at {second} s");
        }
    }
}
