//! Crossfade: when to fade, and the equal-power mix of the outgoing and incoming track. Both
//! tracks share one format, so the mix happens before conversion and the sound chain.

use std::collections::VecDeque;
use std::f64::consts::FRAC_PI_2;

use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
use tonearm_core::smart_fade::Transition;

use crate::decode::Block;
use crate::process::to_f64;

/// What decides whether two tracks fade into each other.
#[derive(Debug, Clone, Copy)]
pub struct FadeCheck<'a> {
    /// Fade length, or `None` when crossfade is off.
    pub seconds: Option<u32>,
    pub repeat_one: bool,
    /// Album ids of the outgoing and incoming track.
    pub albums: (Option<&'a str>, Option<&'a str>),
    pub formats: (AudioFormat, AudioFormat),
    /// Track lengths in frames, when known.
    pub lengths: (Option<u64>, Option<u64>),
}

/// The fade length in frames, or `None` when these tracks change over without a fade.
#[must_use]
pub fn fade_frames(check: &FadeCheck<'_>) -> Option<u64> {
    let seconds = check.seconds?.clamp(1, 15);
    let (from, to) = check.formats;
    let pcm = matches!(
        from.encoding,
        SampleEncoding::PcmInt | SampleEncoding::PcmFloat
    );
    let same_album = matches!(check.albums, (Some(x), Some(y)) if x == y);
    if check.repeat_one || !pcm || from != to || same_album {
        return None;
    }
    let frames = u64::from(seconds) * u64::from(from.sample_rate);
    let (Some(out_len), Some(in_len)) = check.lengths else {
        return None;
    };
    (out_len >= 2 * frames && in_len >= 2 * frames).then_some(frames)
}

/// What actually plays, recorded for Signal Path even if the user changes
/// the settings while a transition is already running.
#[derive(Debug, Clone, Copy)]
pub enum Mode {
    Fixed,
    Fallback,
    Aligned(Transition),
}

/// Mixes the end of one track into the start of the next with cos/sin gains.
#[derive(Debug)]
pub struct FadeMix {
    pub mode: Mode,
    format: AudioFormat,
    channels: usize,
    total: u64,
    done: u64,
    pub gain: super::gain::Gain,
    outgoing: VecDeque<f64>,
    ended: bool,
    scratch: Vec<f64>,
}

impl FadeMix {
    /// A fade over `total` frames of `format`.
    #[must_use]
    pub fn new(format: AudioFormat, total: u64) -> Self {
        Self {
            mode: Mode::Fixed,
            format,
            channels: usize::from(format.channels.max(1)),
            total: total.max(1),
            done: 0,
            gain: super::gain::Gain::default(),
            outgoing: VecDeque::new(),
            ended: false,
            scratch: Vec::new(),
        }
    }

    /// True while fewer than `frames` outgoing frames are buffered and more can come.
    #[must_use]
    pub fn wants_outgoing(&self, frames: usize) -> bool {
        !self.ended && self.outgoing.len() < frames * self.channels
    }

    pub fn push_outgoing(&mut self, block: &Block) {
        self.scratch.clear();
        to_f64(block.samples(), self.format.bit_depth, &mut self.scratch);
        self.gain.apply(&mut self.scratch, self.channels);
        self.outgoing.extend(self.scratch.iter().copied());
    }

    /// The outgoing track has no more samples; the rest of the fade mixes against silence.
    pub fn outgoing_ended(&mut self) {
        self.ended = true;
    }

    /// Mixes one incoming block with the same number of outgoing frames.
    #[allow(clippy::cast_precision_loss)]
    pub fn mix(&mut self, incoming: &Block, gain: &mut super::gain::Gain) -> &mut [f64] {
        self.scratch.clear();
        to_f64(incoming.samples(), self.format.bit_depth, &mut self.scratch);
        gain.apply(&mut self.scratch, self.channels);
        for frame in self.scratch.chunks_exact_mut(self.channels) {
            let phase = self.done as f64 / self.total as f64 * FRAC_PI_2;
            let (fade_in, fade_out) = phase.sin_cos();
            for v in frame {
                *v = *v * fade_in + self.outgoing.pop_front().unwrap_or(0.0) * fade_out;
            }
            self.done += 1;
        }
        &mut self.scratch
    }

    pub fn remaining(&self) -> u64 {
        self.total.saturating_sub(self.done)
    }

    /// True once the fade has run its full length.
    #[must_use]
    pub fn finished(&self) -> bool {
        self.done >= self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::signal_path::SampleEncoding;

    const CD: AudioFormat = AudioFormat {
        sample_rate: 44_100,
        bit_depth: 16,
        channels: 2,
        encoding: SampleEncoding::PcmInt,
    };

    fn check() -> FadeCheck<'static> {
        FadeCheck {
            seconds: Some(5),
            repeat_one: false,
            albums: (Some("1"), Some("2")),
            formats: (CD, CD),
            lengths: (Some(44_100 * 60), Some(44_100 * 60)),
        }
    }

    #[test]
    fn fades_between_different_albums_in_the_same_format() {
        assert_eq!(fade_frames(&check()), Some(44_100 * 5));
        assert_eq!(
            fade_frames(&FadeCheck {
                albums: (None, None),
                ..check()
            }),
            Some(44_100 * 5)
        );
    }

    #[test]
    fn never_fades_where_the_spec_says_not_to() {
        let hi = AudioFormat {
            sample_rate: 96_000,
            ..CD
        };
        let deep = AudioFormat {
            bit_depth: 24,
            ..CD
        };
        let dsd = AudioFormat {
            encoding: SampleEncoding::Dop,
            ..CD
        };
        for c in [
            FadeCheck {
                seconds: None,
                ..check()
            },
            FadeCheck {
                repeat_one: true,
                ..check()
            },
            FadeCheck {
                albums: (Some("1"), Some("1")),
                ..check()
            },
            FadeCheck {
                formats: (CD, hi),
                ..check()
            },
            FadeCheck {
                formats: (CD, deep),
                ..check()
            },
            FadeCheck {
                formats: (dsd, dsd),
                ..check()
            },
            FadeCheck {
                lengths: (Some(44_100 * 9), Some(44_100 * 60)),
                ..check()
            },
            FadeCheck {
                lengths: (Some(44_100 * 60), None),
                ..check()
            },
        ] {
            assert_eq!(fade_frames(&c), None, "{c:?}");
        }
    }

    #[test]
    fn the_mix_is_equal_power() {
        let fmt = AudioFormat {
            encoding: SampleEncoding::PcmFloat,
            bit_depth: 32,
            channels: 1,
            ..CD
        };
        let mut mix = FadeMix::new(fmt, 4);
        assert!(mix.wants_outgoing(4));
        mix.push_outgoing(&Block::Float(vec![1.0; 4]));
        assert!(!mix.wants_outgoing(4));
        let out = mix.mix(
            &Block::Float(vec![1.0; 4]),
            &mut crate::sound::gain::Gain::default(),
        );
        let half = std::f64::consts::FRAC_PI_4;
        assert!((out[0] - 1.0).abs() < 1e-6);
        assert!((out[2] - (half.cos() + half.sin())).abs() < 1e-6);
        assert!(mix.finished());
    }

    #[test]
    fn a_short_outgoing_track_fades_in_against_silence() {
        let fmt = AudioFormat {
            encoding: SampleEncoding::PcmFloat,
            bit_depth: 32,
            channels: 1,
            ..CD
        };
        let mut mix = FadeMix::new(fmt, 4);
        mix.outgoing_ended();
        assert!(!mix.wants_outgoing(4));
        let out = mix.mix(
            &Block::Float(vec![1.0; 2]),
            &mut crate::sound::gain::Gain::default(),
        );
        assert!(out[0].abs() < 1e-6);
        assert!(!mix.finished());
    }
}
