//! Version two keeps the original six level keys. Unspecified parameters
//! inherit the same defaults in the app, the relay and the server.
use super::{Layers, Mix, Soundscape};
use serde::{Deserialize, Serialize};

pub const RATES: &[u32] = &[
    44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000,
];
pub const DEPTHS: &[u8] = &[16, 24, 32];

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    #[default]
    Auto,
    Standard,
    High,
    HiRes,
    Ultra,
    Custom,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Surface {
    #[default]
    Water,
    Leaves,
    Window,
    Roof,
    Pavement,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Environment {
    #[default]
    Open,
    Trees,
    Mountain,
    Buildings,
}

macro_rules! options {
    ($name:ident { $($(#[$attr:meta])* $field:ident: $ty:ty = $value:expr),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(default, rename_all="camelCase", deny_unknown_fields)]
        pub struct $name { $($(#[$attr])* pub $field: $ty,)+ }
        impl Default for $name {
            fn default() -> Self { Self { $($field: $value,)+ } }
        }
    };
}

options!(Ocean {
    interval: u8 = 10,
    strength: u8 = 58,
    irregularity: u8 = 36,
    duration: u8 = 9,
    foam: u8 = 45,
    undertow: u8 = 48,
    distance: u8 = 24,
    movement: u8 = 35,
});
options!(Rain {
    intensity: u8 = 54,
    drop_size: u8 = 42,
    variation: u8 = 30,
    surface: Surface = Surface::Water,
    droplets: u8 = 46,
    drips: u8 = 0,
    drip_interval: u8 = 8,
    distance: u8 = 22,
    thunder: u8 = 0,
});
options!(Wind {
    strength: u8 = 38,
    gust_strength: u8 = 65,
    interval: u8 = 9,
    duration: u8 = 6,
    swell: u8 = 56,
    turbulence: u8 = 30,
    whistling: u8 = 0,
    movement: u8 = 32,
    environment: Environment = Environment::Open,
});
options!(Noise {
    colour: Option<u8> = None, low_cut_hz: u16 = 0, high_cut_hz: u16 = 0,
    width: u8 = 100, modulation: u8 = 0, period: u8 = 12,
});
options!(Settings {
    version: u8 = 2,
    quality: Quality = Quality::Auto,
    sample_rate: u32 = 96_000,
    bit_depth: u8 = 24,
    seed: u32 = 0,
    white: Noise = Noise::default(),
    pink: Noise = Noise::default(),
    brown: Noise = Noise::default(),
    ocean: Ocean = Ocean::default(),
    rain: Rain = Rain::default(),
    wind: Wind = Wind::default(),
    #[serde(skip_serializing_if = "Layers::is_empty")]
    layers: Layers = Layers::default(),
    #[serde(skip_serializing_if = "Soundscape::is_default")]
    scene: Soundscape = Soundscape::default(),
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Format {
    pub sample_rate: u32,
    pub bit_depth: u8,
}

impl Format {
    pub const STANDARD: Self = Self {
        sample_rate: 48_000,
        bit_depth: 16,
    };
    pub const HIGH: Self = Self {
        sample_rate: 48_000,
        bit_depth: 24,
    };

    #[must_use]
    pub fn valid(self) -> bool {
        RATES.contains(&self.sample_rate) && DEPTHS.contains(&self.bit_depth)
    }
    #[must_use]
    pub fn frame_bytes(self) -> u64 {
        self.frame_bytes_for(2)
    }
    #[must_use]
    pub fn frame_bytes_for(self, channels: u8) -> u64 {
        u64::from(self.bit_depth / 8) * u64::from(channels)
    }
    #[must_use]
    pub fn kbps(self) -> u32 {
        self.kbps_for(2)
    }
    #[must_use]
    pub fn kbps_for(self, channels: u8) -> u32 {
        self.sample_rate * u32::from(channels) * u32::from(self.bit_depth) / 1000
    }
    #[must_use]
    pub fn frames(self, minutes: u16) -> u64 {
        u64::from(minutes) * 60 * u64::from(self.sample_rate)
    }
    #[must_use]
    pub fn stream_len(self, minutes: u16) -> u64 {
        self.stream_len_for(minutes, 2)
    }
    #[must_use]
    pub fn stream_len_for(self, minutes: u16, channels: u8) -> u64 {
        let header = if self.fits_wav_for(minutes, channels) {
            Self::wav_header(channels)
        } else if channels >= 6 {
            92 // CAF with a channel layout chunk
        } else {
            68
        };
        self.frames(minutes) * self.frame_bytes_for(channels) + header
    }
    #[must_use]
    pub fn fits_wav(self, minutes: u16) -> bool {
        self.fits_wav_for(minutes, 2)
    }
    #[must_use]
    pub fn fits_wav_for(self, minutes: u16, channels: u8) -> bool {
        let data = self.frames(minutes) * self.frame_bytes_for(channels);
        u32::try_from(data + Self::wav_header(channels) - 8).is_ok()
    }
    fn wav_header(channels: u8) -> u64 {
        if channels >= 6 { 68 } else { super::HEADER }
    }
}

impl Settings {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn validate(self) -> Result<(), &'static str> {
        self.layers.validate()?;
        self.scene.validate()?;
        if self.version != 2 {
            return Err("Unknown ambient mix version.");
        }
        if !RATES.contains(&self.sample_rate) || !DEPTHS.contains(&self.bit_depth) {
            return Err("Use a supported sample rate and 16, 24 or 32 bits.");
        }
        let o = self.ocean;
        let r = self.rain;
        let w = self.wind;
        if !(3..=30).contains(&o.interval) || !(1..=15).contains(&o.duration) {
            return Err("Wave intervals must be 3–30 seconds and durations 1–15 seconds.");
        }
        if !(1..=60).contains(&r.drip_interval) {
            return Err("Drip intervals must be 1–60 seconds.");
        }
        if !(2..=60).contains(&w.interval) || !(1..=20).contains(&w.duration) {
            return Err("Gust intervals must be 2–60 seconds and durations 1–20 seconds.");
        }
        if [
            o.strength,
            o.irregularity,
            o.foam,
            o.undertow,
            o.distance,
            o.movement,
            r.intensity,
            r.drop_size,
            r.variation,
            r.droplets,
            r.drips,
            r.distance,
            r.thunder,
            w.strength,
            w.gust_strength,
            w.swell,
            w.turbulence,
            w.whistling,
            w.movement,
        ]
        .iter()
        .any(|&v| v > 100)
        {
            return Err("Sound parameters must be between 0 and 100.");
        }
        for n in [self.white, self.pink, self.brown] {
            if n.colour.is_some_and(|v| v > 100)
                || n.width > 100
                || n.modulation > 100
                || !(1..=60).contains(&n.period)
            {
                return Err("Use 0–100 for noise settings and 1–60 seconds for modulation.");
            }
            if [n.low_cut_hz, n.high_cut_hz]
                .into_iter()
                .any(|v| v != 0 && !(20..=20_000).contains(&v))
                || (n.high_cut_hz != 0 && n.low_cut_hz >= n.high_cut_hz)
            {
                return Err(
                    "Cutoffs must be 20–20000 Hz or off (0). Low cut must be below high cut.",
                );
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn format(self, automatic: Format) -> Format {
        match self.quality {
            Quality::Auto => automatic,
            Quality::Standard => Format::STANDARD,
            Quality::High => Format::HIGH,
            Quality::HiRes => Format {
                sample_rate: 96_000,
                bit_depth: 24,
            },
            Quality::Ultra => Format {
                sample_rate: 192_000,
                bit_depth: 24,
            },
            Quality::Custom => Format {
                sample_rate: self.sample_rate,
                bit_depth: self.bit_depth,
            },
        }
    }
}

impl Mix {
    /// Assume stereo when the receiver has not advertised its channel layout.
    #[must_use]
    pub fn receiver_format(
        &self,
        max_rate: Option<u32>,
        max_depth: Option<u8>,
        cast: bool,
    ) -> Format {
        self.receiver_stream(max_rate, max_depth, cast, 2).0
    }

    /// Receivers need a single seekable WAV. Preserve the requested duration
    /// first, then the channel layout, then rate and precision. A long mix
    /// may fit in stereo only, even at the lowest supported rate and depth.
    #[must_use]
    pub fn receiver_stream(
        &self,
        max_rate: Option<u32>,
        max_depth: Option<u8>,
        cast: bool,
        wav_channels: u8,
    ) -> (Format, u8) {
        let ceiling = max_rate
            .unwrap_or(48_000)
            .min(if cast { 48_000 } else { 384_000 });
        let depth = max_depth.unwrap_or(16).min(if cast { 16 } else { 32 });
        let requested = self.settings.format(Format {
            sample_rate: ceiling,
            bit_depth: depth,
        });
        for channels in [8, 6, 2] {
            if channels > 2 && (cast || channels > wav_channels.min(self.channels())) {
                continue;
            }
            for &rate in RATES.iter().rev() {
                if rate > ceiling.min(requested.sample_rate) {
                    continue;
                }
                for &bits in DEPTHS.iter().rev() {
                    let f = Format {
                        sample_rate: rate,
                        bit_depth: bits,
                    };
                    if bits <= depth.min(requested.bit_depth)
                        && f.fits_wav_for(self.minutes, channels)
                    {
                        return (f, channels);
                    }
                }
            }
        }
        (Format::STANDARD, 2)
    }
}
