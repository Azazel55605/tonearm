//! Random-access soundscapes. The same seed, frame and mix produce the same
//! PCM for the local decoder, a receiver range and a video encoder batch.
//! No long sound files, looping samples or network are needed.
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Seek, SeekFrom};

pub mod catalogue;
pub mod cover;
pub mod look;
mod presets;
mod scene;
mod settings;
mod synth;
mod timeline;
pub mod weather;
pub use catalogue::{Layers, Positions, sounds};
pub use presets::layer_presets;
pub use scene::{Layout, Position, Room, Soundscape, soundscapes};
pub use settings::{
    DEPTHS, Environment, Format, Noise, Ocean, Quality, RATES, Rain, Settings, Surface, Wind,
};
pub use synth::Renderer;
pub use timeline::{Keyframe, timelines};

pub const RATE: u32 = 48_000;
pub const HEADER: u64 = 44;
pub const FRAME: u64 = 4;
pub const BLOCK: usize = 512;
/// Few enough that replaying a sound reuses its history entry and favourite.
pub const TAKES: u32 = 16;
const MASK: u64 = (1 << 51) - 1;
const LOCAL: i64 = 1 << 52;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Mix {
    pub white: u8,
    pub pink: u8,
    pub brown: u8,
    pub ocean: u8,
    pub rain: u8,
    pub wind: u8,
    pub minutes: u16,
    #[serde(skip_serializing_if = "Settings::is_default")]
    pub settings: Settings,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub timeline: Vec<Keyframe>,
}
impl Default for Mix {
    fn default() -> Self {
        Self {
            white: 0,
            pink: 0,
            brown: 0,
            ocean: 0,
            rain: 0,
            wind: 0,
            minutes: 60,
            settings: Settings::default(),
            timeline: Vec::new(),
        }
    }
}

impl Mix {
    fn levels(&self) -> [u8; 6] {
        [
            self.white, self.pink, self.brown, self.ocean, self.rain, self.wind,
        ]
    }

    #[must_use]
    pub fn active_layers(&self) -> usize {
        let mut count = self.levels().iter().filter(|&&level| level != 0).count();
        self.settings.layers.visit(|_, _, _| count += 1);
        count
    }

    fn has_layer(&self, id: &str) -> bool {
        match id {
            "white" => self.white > 0,
            "pink" => self.pink > 0,
            "brown" => self.brown > 0,
            "ocean" => self.ocean > 0,
            "rain" => self.rain > 0,
            "wind" => self.wind > 0,
            _ => {
                let mut found = false;
                self.settings.layers.visit(|key, _, _| found |= key == id);
                found
            }
        }
    }

    /// Every audible sound and its level, by wire key.
    #[must_use]
    pub fn layers(&self) -> Vec<(&'static str, u8)> {
        let mut out: Vec<_> = ["white", "pink", "brown", "ocean", "rain", "wind"]
            .into_iter()
            .zip(self.levels())
            .filter(|&(_, level)| level > 0)
            .collect();
        self.settings
            .layers
            .visit(|id, level, _| out.push((id, level)));
        out
    }

    #[must_use]
    pub fn total_level(&self) -> u16 {
        self.levels().into_iter().map(u16::from).sum::<u16>() + self.settings.layers.total()
    }

    /// # Errors
    /// Reject silent or invalid mixes.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=360).contains(&self.minutes) {
            return Err("Choose a length from 1 to 360 minutes.");
        }
        if self.levels().iter().any(|v| *v > 100) || self.total_level() == 0 {
            return Err("Set a level from 0 to 100 for each sound and turn at least one up.");
        }
        self.settings.validate()?;
        self.validate_timeline()
    }
    #[must_use]
    pub fn duration_ms(&self) -> u64 {
        u64::from(self.minutes) * 60_000
    }

    /// Seeds up to [`TAKES`] are picked by the app on each play, so a sound
    /// doesn't always start the same way. Higher ones are a chosen variation
    /// and stay, in this mix and its timeline. Take 0 clears earlier picks.
    #[must_use]
    pub fn with_take(mut self, take: u32) -> Self {
        for mix in std::iter::once(&mut self.settings)
            .chain(self.timeline.iter_mut().map(|key| &mut key.mix.settings))
        {
            if mix.seed <= TAKES {
                mix.seed = take;
            }
        }
        self
    }

    // Legacy v1 only. Advanced mixes use persistent snapshots.
    // 6 x 7 bits for gains, 9 bits for minutes. Queue handles retain a full
    // immutable snapshot even if a named preset is edited or removed later.
    fn packed(&self) -> u64 {
        self.levels()
            .into_iter()
            .fold(u64::from(self.minutes), |acc, n| (acc << 7) | u64::from(n))
    }
    fn unpack(mut value: u64) -> Option<Self> {
        if value > MASK {
            return None;
        }
        let mut next = || {
            let n = u8::try_from(value & 127).ok()?;
            value >>= 7;
            Some(n)
        };
        let mix = Self {
            wind: next()?,
            rain: next()?,
            ocean: next()?,
            brown: next()?,
            pink: next()?,
            white: next()?,
            minutes: u16::try_from(value).ok()?,
            settings: Settings::default(),
            timeline: Vec::new(),
        };
        mix.validate().ok().map(|()| mix)
    }
    #[must_use]
    pub fn key(&self) -> String {
        format!("mix-{:x}", self.packed())
    }
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        let mix = Self::unpack(u64::from_str_radix(key.strip_prefix("mix-")?, 16).ok()?)?;
        (key == mix.key()).then_some(mix)
    }
    #[must_use]
    pub fn local_id(&self) -> i64 {
        -LOCAL - i64::try_from(self.packed()).unwrap_or_default()
    }
    #[must_use]
    pub fn from_local_id(id: i64) -> Option<Self> {
        Self::unpack(u64::try_from(id.checked_neg()?.checked_sub(LOCAL)?).ok()?)
    }
    #[must_use]
    pub fn presets() -> [(&'static str, Self); 6] {
        [
            (
                "White noise",
                Self {
                    white: 60,
                    ..Self::default()
                },
            ),
            (
                "Pink noise",
                Self {
                    pink: 75,
                    ..Self::default()
                },
            ),
            (
                "Brown noise",
                Self {
                    brown: 75,
                    ..Self::default()
                },
            ),
            (
                "Ocean waves",
                Self {
                    ocean: 80,
                    ..Self::default()
                },
            ),
            (
                "Rain",
                Self {
                    rain: 70,
                    ..Self::default()
                },
            ),
            (
                "Wind",
                Self {
                    wind: 75,
                    ..Self::default()
                },
            ),
        ]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    pub mix: Mix,
}
impl Preset {
    /// # Errors
    /// Reject empty names, control characters and invalid levels.
    pub fn checked(mut self) -> Result<Self, String> {
        self.name = self.name.trim().to_owned();
        if self.name.is_empty()
            || self.name.chars().count() > 64
            || self.name.chars().any(char::is_control)
        {
            return Err("Choose a sound name of 1 to 64 characters.".into());
        }
        self.mix.validate()?;
        Ok(self)
    }
}

/// The upper negative-ID range is separate from the packed v1 handles.
pub const SNAPSHOT_BASE: i64 = -LOCAL - (1 << 51);
#[must_use]
pub fn is_local(id: i64) -> bool {
    (-(1_i64 << 53)..SNAPSHOT_BASE).contains(&id) || Mix::from_local_id(id).is_some()
}

/// Interleaved WAV for receivers, CAF for long high-rate streams in the
/// native apps. The latter uses a 64-bit length for the PCM payload.
#[derive(Debug)]
pub struct Wave {
    renderer: Renderer,
    format: Format,
    channels: u8,
    pos: u64,
    length: u64,
    header: Vec<u8>,
    pcm: Vec<u8>,
    cached: Option<u64>,
}

impl Wave {
    // WAVE and CAF order FL FR FC LFE BL BR [SL SR].
    fn speaker_mask(channels: u8) -> u32 {
        if channels == 8 { 0x63f } else { 0x3f }
    }

    /// Standard audio used by the video encoder.
    /// # Errors
    /// The mix must have valid settings.
    pub fn new(mix: Mix) -> Result<Self, &'static str> {
        Self::with_format(mix, Format::STANDARD)
    }
    /// # Errors
    /// The mix and the selected stereo PCM format must be valid.
    pub fn with_format(mix: Mix, format: Format) -> Result<Self, &'static str> {
        Self::with_channels(mix, format, 2)
    }

    /// Render for a negotiated layout. Video and legacy callers explicitly
    /// retain stereo, even for a recipe that requests surround playback.
    /// # Errors
    /// The mix and PCM format must be valid, with two, six or eight channels.
    pub fn with_channels(mix: Mix, format: Format, channels: u8) -> Result<Self, &'static str> {
        if !matches!(channels, 2 | 6 | 8) {
            return Err("Choose stereo, 5.1 or 7.1 for ambient playback.");
        }
        let minutes = mix.minutes;
        let renderer = Renderer::new(mix, format)?;
        let length = format.stream_len_for(minutes, channels);
        let size = format.frames(minutes) * format.frame_bytes_for(channels);
        let width = u16::from(format.bit_depth / 8) * u16::from(channels);
        let rate = format.sample_rate;
        let mut h = Vec::with_capacity(92);
        if format.fits_wav_for(minutes, channels) {
            let n = u32::try_from(size).map_err(|_| "Invalid WAV length.")?;
            h.extend_from_slice(b"RIFF");
            h.extend_from_slice(
                &u32::try_from(length - 8)
                    .map_err(|_| "Invalid WAV length.")?
                    .to_le_bytes(),
            );
            h.extend_from_slice(b"WAVEfmt ");
            if channels >= 6 {
                h.extend_from_slice(&40u32.to_le_bytes());
                h.extend_from_slice(&0xfffeu16.to_le_bytes()); // WAVE_FORMAT_EXTENSIBLE
            } else {
                h.extend_from_slice(&16u32.to_le_bytes());
                h.extend_from_slice(&1u16.to_le_bytes()); // WAVE_FORMAT_PCM
            }
            h.extend_from_slice(&u16::from(channels).to_le_bytes());
            h.extend_from_slice(&rate.to_le_bytes());
            h.extend_from_slice(&(rate * u32::from(width)).to_le_bytes());
            h.extend_from_slice(&width.to_le_bytes());
            h.extend_from_slice(&u16::from(format.bit_depth).to_le_bytes());
            if channels >= 6 {
                h.extend_from_slice(&22u16.to_le_bytes());
                h.extend_from_slice(&u16::from(format.bit_depth).to_le_bytes());
                h.extend_from_slice(&Self::speaker_mask(channels).to_le_bytes());
                // KSDATAFORMAT_SUBTYPE_PCM, with little-endian GUID fields.
                h.extend_from_slice(b"\x01\0\0\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71");
            }
            h.extend_from_slice(b"data");
            h.extend_from_slice(&n.to_le_bytes());
        } else {
            h.extend_from_slice(b"caff\0\x01\0\0desc");
            h.extend_from_slice(&32u64.to_be_bytes());
            h.extend_from_slice(&f64::from(rate).to_be_bytes());
            h.extend_from_slice(b"lpcm");
            for field in [
                2,
                u32::from(width),
                1,
                u32::from(channels),
                u32::from(format.bit_depth),
            ] {
                h.extend_from_slice(&field.to_be_bytes());
            }
            if channels >= 6 {
                h.extend_from_slice(b"chan");
                h.extend_from_slice(&12u64.to_be_bytes());
                h.extend_from_slice(&(1u32 << 16).to_be_bytes()); // UseChannelBitmap
                h.extend_from_slice(&Self::speaker_mask(channels).to_be_bytes());
                h.extend_from_slice(&0u32.to_be_bytes());
            }
            h.extend_from_slice(b"data");
            h.extend_from_slice(&(size + 4).to_be_bytes());
            h.extend_from_slice(&0u32.to_be_bytes());
        }
        debug_assert_eq!(length, size + h.len() as u64);
        Ok(Self {
            renderer,
            format,
            channels,
            pos: 0,
            length,
            header: h,
            pcm: vec![0; BLOCK * usize::from(width)],
            cached: None,
        })
    }
    #[must_use]
    pub fn byte_len(&self) -> u64 {
        self.length
    }
    #[must_use]
    pub fn is_caf(&self) -> bool {
        self.header.starts_with(b"caff")
    }

    fn fill(&mut self, index: u64) {
        if self.cached == Some(index) {
            return;
        }
        let start = index * BLOCK as u64;
        if self.channels == 8 {
            let mut block = [0; BLOCK * 8];
            self.renderer.render_71(start, &mut block);
            self.pack(&block);
        } else if self.channels == 6 {
            let mut block = [0; BLOCK * 6];
            self.renderer.render_surround(start, &mut block);
            self.pack(&block);
        } else {
            let mut block = [0; BLOCK * 2];
            self.renderer.render(start, &mut block);
            self.pack(&block);
        }
        self.cached = Some(index);
    }

    fn pack(&mut self, block: &[i32]) {
        let width = usize::from(self.format.bit_depth / 8);
        for (frame, x) in self.pcm.chunks_exact_mut(width).zip(block) {
            frame.copy_from_slice(&x.to_le_bytes()[..width]);
        }
    }
}
impl Read for Wave {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut written = 0;
        let header = self.header.len() as u64;
        while written < buf.len() && self.pos < self.length {
            let bytes = if self.pos < header {
                &self.header[usize::try_from(self.pos).map_err(io::Error::other)?..]
            } else {
                let pos = self.pos - header;
                let width = self.pcm.len() as u64;
                self.fill(pos / width);
                &self.pcm[usize::try_from(pos % width).map_err(io::Error::other)?..]
            };
            let n = bytes
                .len()
                .min(buf.len() - written)
                .min(usize::try_from(self.length - self.pos).unwrap_or(usize::MAX));
            buf[written..written + n].copy_from_slice(&bytes[..n]);
            written += n;
            self.pos += n as u64;
        }
        Ok(written)
    }
}

impl Seek for Wave {
    fn seek(&mut self, where_: SeekFrom) -> io::Result<u64> {
        self.pos = match where_ {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.length.checked_add_signed(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
        }
        .ok_or_else(|| io::Error::other("Invalid ambient seek."))?;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod wave_tests;

#[cfg(test)]
mod legacy_tests {
    use super::*;
    #[test]
    fn coloured_noise_rolls_off_high_frequencies_and_the_layers_mix() {
        // A first difference emphasises high frequencies. Normalise by the
        // signal power to compare the three spectral profiles at any gain.
        let brightness = |mix| {
            let mut wav = Wave::new(mix).unwrap();
            wav.seek(SeekFrom::Start(HEADER)).unwrap();
            let mut data = vec![0; 48_000 * 4];
            wav.read_exact(&mut data).unwrap();
            let mut power = 0.0;
            let mut difference = 0.0;
            let mut prev = 0.0;
            for frame in data.as_chunks::<4>().0 {
                let x = f64::from(i16::from_le_bytes([frame[0], frame[1]]));
                power += x * x;
                difference += (x - prev).powi(2);
                prev = x;
            }
            difference / power
        };
        let white = brightness(Mix {
            white: 100,
            ..Mix::default()
        });
        let pink = brightness(Mix {
            pink: 100,
            ..Mix::default()
        });
        let brown = brightness(Mix {
            brown: 100,
            ..Mix::default()
        });
        let blend = brightness(Mix {
            brown: 65,
            white: 35,
            ..Mix::default()
        });
        assert!((1.9..2.1).contains(&white));
        assert!(white > pink && pink > brown && brown > 0.0);
        assert!(white > blend && blend > brown);
    }

    #[test]
    fn stable_seek_and_queue_ids() {
        for (_, mix) in Mix::presets() {
            assert_eq!(Mix::from_key(&mix.key()), Some(mix.clone()));
            assert_eq!(Mix::from_local_id(mix.local_id()), Some(mix.clone()));
            let mut wav = Wave::new(mix).unwrap();
            let mut bytes = [0; 16000];
            wav.read_exact(&mut bytes).unwrap();
            assert_eq!(&bytes[8..12], b"WAVE");
            assert!(bytes[44..].iter().any(|&v| v != 0));
            wav.seek(SeekFrom::Start(2049)).unwrap();
            let mut tail = [0; 5001];
            wav.read_exact(&mut tail).unwrap();
            assert_eq!(&tail, &bytes[2049..7050]);
        }
        assert!(Wave::new(Mix::default()).is_err());
        assert_eq!(Mix::from_local_id(-23), None);
        assert!(Mix::from_key("mix-ffffffffffffff").is_none());
    }
}
