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
    position: u64,
    end: Option<u64>,
}

impl Generated {
    fn new(mix: Mix, f: Format) -> Result<Self> {
        let renderer = Renderer::new(mix, f).map_err(|why| Error::InvalidInput(why.into()))?;
        Ok(Self {
            renderer,
            original: mix,
            latest: mix,
            position: 0,
            end: None,
            info: SourceInfo {
                codec: format!("pcm_s{}le", f.bit_depth),
                lossless: true,
                format: AudioFormat {
                    sample_rate: f.sample_rate,
                    bit_depth: f.bit_depth,
                    channels: 2,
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
        let mut pcm = [0; BLOCK * 2];
        self.renderer
            .render(self.position - offset as u64, &mut pcm);
        self.position += n as u64;
        Some(Block::Int(pcm[offset * 2..(offset + n) * 2].to_vec()))
    }
}

impl Input {
    pub fn generated(mix: Mix) -> Result<Self> {
        Ok(Self::Generated(Box::new(Generated::new(
            mix,
            mix.settings.format(Format::HIGH),
        )?)))
    }
    pub fn automatic(&self) -> bool {
        matches!(self, Self::Generated(g) if g.original.settings.quality==Quality::Auto)
    }
    /// Output negotiation can change the sample rate. Rebuild only the
    /// synthesis clock, retaining the current time and preview.
    pub fn adapt(&mut self, accepted: AudioFormat) -> Result<()> {
        let Self::Generated(g) = self else {
            return Ok(());
        };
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
        let mut new = Generated::new(g.latest, f)?;
        new.original = g.original;
        new.position = convert(g.position);
        new.end = g.end.map(convert);
        **g = new;
        Ok(())
    }
    pub fn preview(&mut self, mix: Option<Mix>) {
        if let Self::Generated(g) = self {
            let mut sound = mix.unwrap_or(g.original);
            sound.minutes = g.original.minutes;
            if g.renderer.preview(sound).is_ok() {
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
