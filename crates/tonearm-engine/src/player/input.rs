//! Files keep using the normal decoder. Local soundscapes render straight
//! into the engine with a 64-bit frame clock and no container or read-ahead.
use super::{Block, Decoder};
use crate::SourceInfo;
use tonearm_core::ambient::{BLOCK, Format, Mix, Quality, Renderer};
use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
use tonearm_core::{Error, Result};

pub(super) enum Input {
    File(Box<Decoder>),
    Generated(Box<Generated>),
}

pub(super) struct Generated {
    info: SourceInfo,
    renderer: Renderer,
    original: Mix,
    latest: Mix,
    negotiated: bool,
    position: u64,
    end: Option<u64>,
}

impl Generated {
    fn new(mix: &Mix, f: Format) -> Result<Self> {
        let renderer =
            Renderer::new(mix.clone(), f).map_err(|why| Error::InvalidInput(why.into()))?;
        Ok(Self {
            renderer,
            original: mix.clone(),
            latest: mix.clone(),
            negotiated: false,
            position: 0,
            end: None,
            info: SourceInfo {
                codec: format!("pcm_s{}le", f.bit_depth),
                lossless: true,
                format: AudioFormat {
                    sample_rate: f.sample_rate,
                    bit_depth: f.bit_depth,
                    channels: u16::from(mix.channels()),
                    encoding: SampleEncoding::PcmInt,
                },
                total_frames: Some(f.frames(mix.minutes)),
            },
        })
    }

    fn next(&mut self) -> Option<Block> {
        let total = self.info.total_frames?;
        let remain = self
            .end
            .unwrap_or(total)
            .min(total)
            .checked_sub(self.position)?;
        if remain == 0 {
            return None;
        }
        let offset = usize::try_from(self.position % BLOCK as u64).ok()?;
        let n = (BLOCK - offset).min(usize::try_from(remain).unwrap_or(usize::MAX));
        let start = self.position - offset as u64;
        self.position += n as u64;
        Some(Block::Int(if self.info.format.channels == 8 {
            let mut pcm = [0; BLOCK * 8];
            self.renderer.render_71(start, &mut pcm);
            pcm[offset * 8..(offset + n) * 8].to_vec()
        } else if self.info.format.channels == 6 {
            let mut pcm = [0; BLOCK * 6];
            self.renderer.render_surround(start, &mut pcm);
            pcm[offset * 6..(offset + n) * 6].to_vec()
        } else {
            let mut pcm = [0; BLOCK * 2];
            self.renderer.render(start, &mut pcm);
            pcm[offset * 2..(offset + n) * 2].to_vec()
        }))
    }
}

impl Input {
    pub fn generated(mix: &Mix) -> Result<Self> {
        Ok(Self::Generated(Box::new(Generated::new(
            mix,
            mix.settings.format(Format::HIGH),
        )?)))
    }
    /// Ask again only on a new route or a layout edit, never on every
    /// block after a successful stereo fallback.
    pub fn ambient_request(&self, reset: bool) -> Option<AudioFormat> {
        let Self::Generated(g) = self else {
            return None;
        };
        if g.negotiated && !reset {
            return None;
        }
        let f = g.original.settings.format(Format::HIGH);
        Some(AudioFormat {
            sample_rate: f.sample_rate,
            bit_depth: f.bit_depth,
            channels: u16::from(g.latest.channels()),
            encoding: SampleEncoding::PcmInt,
        })
    }

    pub fn ambient_channels(&self) -> Option<u16> {
        match self {
            Self::Generated(g) => Some(u16::from(g.latest.channels())),
            Self::File(_) => None,
        }
    }
    /// Output negotiation can change the sample rate. Rebuild only the
    /// synthesis clock, retaining the current time and preview.
    pub fn adapt(&mut self, accepted: AudioFormat) -> Result<()> {
        let Self::Generated(g) = self else {
            return Ok(());
        };
        g.negotiated = true;
        // On two speakers, render every requested channel and let the sink
        // fold them, exactly like a server stream of the same scene. The
        // surround render adds the room around the direct sound, which the
        // two-speaker projection leaves out.
        let channels = if accepted.channels == 2 {
            u16::from(g.latest.channels())
        } else {
            accepted.channels
        };
        g.info.format.channels = channels;
        if g.original.settings.quality != Quality::Auto {
            return Ok(());
        }
        let f = Format {
            sample_rate: accepted.sample_rate,
            bit_depth: if accepted.encoding == SampleEncoding::PcmFloat {
                24
            } else {
                accepted.bit_depth
            },
        };
        let old = g.info.format;
        if !f.valid() || (f.sample_rate == old.sample_rate && f.bit_depth == old.bit_depth) {
            return Ok(());
        }
        let convert = |n: u64| (n * u64::from(f.sample_rate)).div_ceil(u64::from(old.sample_rate));
        let mut new = Generated::new(&g.latest, f)?;
        new.original = g.original.clone();
        new.info.format.channels = channels;
        new.negotiated = true;
        new.position = convert(g.position);
        new.end = g.end.map(convert);
        **g = new;
        Ok(())
    }
    pub fn preview(&mut self, mix: Option<&Mix>) {
        if let Self::Generated(g) = self {
            let mut sound = mix.unwrap_or(&g.original).clone();
            sound.minutes = g.original.minutes;
            if g.renderer.preview(sound.clone()).is_ok() {
                if g.latest.channels() != sound.channels() {
                    g.negotiated = false;
                }
                g.latest = sound;
            }
        }
    }
    pub fn info(&self) -> &SourceInfo {
        match self {
            Self::File(d) => d.info(),
            Self::Generated(g) => &g.info,
        }
    }
    pub fn position(&self) -> u64 {
        match self {
            Self::File(d) => d.position(),
            Self::Generated(g) => g.position,
        }
    }
    pub fn end(&self) -> Option<u64> {
        match self {
            Self::File(d) => d.end(),
            Self::Generated(g) => g.end,
        }
    }
    pub fn set_end(&mut self, n: Option<u64>) {
        match self {
            Self::File(d) => d.set_end(n),
            Self::Generated(g) => g.end = n,
        }
    }
    pub fn seek(&mut self, to: u64) -> Result<()> {
        match self {
            Self::File(d) => d.seek(to),
            Self::Generated(g) => {
                g.position = to.min(g.info.total_frames.unwrap_or(0));
                g.renderer.finish_transition();
                Ok(())
            }
        }
    }
    pub fn next_block(&mut self) -> Result<Option<Block>> {
        match self {
            Self::File(d) => d.next_block(),
            Self::Generated(g) => Ok(g.next()),
        }
    }
}
