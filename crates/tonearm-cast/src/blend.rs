//! A seekable continuous WAV for a finite run of compatible tracks.
//! The plan and per-track gains are frozen before the receiver sees a URL.
//! Each HTTP range opens at most two decoders and starts at its own position.
mod http;
pub use http::serve;

use crate::{
    CastMetadata, Device, Grants, Media, MixPart, MixedMedia, Result,
    upnp::{AudioOutput, Format, Policy},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read},
    sync::Arc,
};
use tonearm_core::{
    loudness::{AppliedGain, Normalization},
    signal_path::{AudioFormat, SampleEncoding},
    smart_fade::{Analysis, plan},
    sound::Crossfade,
};
use utoipa::ToSchema;

pub const MAX_PARTS: usize = 32;
const MAX_MS: u64 = 6 * 60 * 60 * 1000;
pub const FRAME_BYTES: u64 = 4;
pub const HEADER: u64 = 44;

/// Open interleaved stereo f32le at the given output frame relative to the CUE cut.
pub type Open = Arc<dyn Fn(u64) -> io::Result<Box<dyn Read + Send>> + Send + Sync>;

#[allow(missing_debug_implementations)]
pub struct Clip {
    pub id: i64,
    pub album: Option<i64>,
    pub format: AudioFormat,
    pub duration_ms: u64,
    pub gain: Option<AppliedGain>,
    pub analysis: Option<Analysis>,
    pub open: Open,
}

struct Lane {
    start: u64,
    end: u64,
    fade_in: u64,
    fade_out: u64,
    gain: f64,
    open: Open,
}

pub struct Program {
    rate: u32,
    duration_ms: u64,
    parts: Vec<MixPart>,
    lanes: Vec<Lane>,
}
impl std::fmt::Debug for Program {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Program")
            .field("rate", &self.rate)
            .field("parts", &self.parts)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub enum Delivery {
    Local(Arc<Program>),
    /// Authenticated relay. The LAN receiver only sees its own opaque grant.
    Remote(String),
}
impl std::fmt::Debug for Delivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Mix")
    }
}

/// A renderer's explicit format preference takes precedence over mixing.
#[must_use]
pub fn rate(policy: &Policy) -> Option<u32> {
    (policy.limits.max_channels.is_none_or(|n| n >= 2)
        && policy.limits.max_depth.is_none_or(|n| n >= 16)
        && matches!(policy.limits.format, Format::Auto | Format::Wav)
        && (policy.sonos || policy.supports("audio/wav")))
    .then_some(policy.limits.max_rate.unwrap_or(48_000).min(48_000))
}

fn frames(ms: u64, rate: u32) -> u64 {
    ms * u64::from(rate) / 1000
}

/// Build incrementally so an album, protected format or unavailable item
/// stops lookahead before opening any more files.
#[allow(missing_debug_implementations)]
pub struct Builder {
    settings: Crossfade,
    previous: Option<Clip>,
    program: Program,
}
impl Builder {
    #[must_use]
    pub fn new(settings: Crossfade, rate: u32) -> Option<Self> {
        (settings.enabled && matches!(rate, 44_100 | 48_000)).then(|| Self {
            settings,
            previous: None,
            program: Program {
                rate,
                duration_ms: 0,
                parts: Vec::new(),
                lanes: Vec::new(),
            },
        })
    }

    /// False marks a protected boundary. Stop adding tracks at that point.
    pub fn push(&mut self, next: Clip) -> bool {
        let p = &mut self.program;
        let max = self.settings.seconds.clamp(1, 15) * 1000;
        if p.parts.len() >= MAX_PARTS
            || next.duration_ms < u64::from(max) * 2
            || next.duration_ms > MAX_MS - p.duration_ms
            || !matches!(
                next.format.encoding,
                SampleEncoding::PcmFloat | SampleEncoding::PcmInt
            )
            || !(1..=2).contains(&next.format.channels)
            || !(8_000..=768_000).contains(&next.format.sample_rate)
        {
            return false;
        }
        let mut overlap_ms = 0;
        let mut smart = false;
        if let Some(old) = &self.previous {
            if old.id == next.id
                || old.format != next.format
                || (old.album.is_some() && old.album == next.album)
            {
                return false;
            }
            overlap_ms = max;
            if self.settings.smart
                && let (Some(a), Some(b)) = (&old.analysis, &next.analysis)
                && a.duration_ms.abs_diff(old.duration_ms) <= 50
                && b.duration_ms.abs_diff(next.duration_ms) <= 50
                && let Some(t) = plan(a, b, max)
                // Use the detected beat position even with small differences
                // in duration rounding or transcoder padding.
                && let Ok(length) = u32::try_from(old.duration_ms.saturating_sub(t.start_ms))
                && (500..=max).contains(&length)
            {
                overlap_ms = length;
                smart = true;
            }
        }
        let start_ms = p.duration_ms - u64::from(overlap_ms);
        let first_frame = frames(start_ms, p.rate);
        let fade_in = frames(p.duration_ms, p.rate) - first_frame;
        if let Some(last) = p.lanes.last_mut() {
            last.fade_out = fade_in;
        }
        p.duration_ms = start_ms + next.duration_ms;
        p.parts.push(MixPart {
            id: next.id,
            duration_ms: next.duration_ms,
            overlap_ms,
            smart,
            normalization: next.gain,
        });
        p.lanes.push(Lane {
            start: first_frame,
            end: frames(p.duration_ms, p.rate),
            fade_in,
            fade_out: 0,
            gain: next.gain.map_or(1.0, AppliedGain::linear),
            open: next.open.clone(),
        });
        self.previous = Some(next);
        true
    }

    #[must_use]
    pub fn finish(self) -> Option<Arc<Program>> {
        (self.program.parts.len() > 1).then(|| Arc::new(self.program))
    }
}

/// Shared binding for server-hosted sessions and direct app relays.
/// # Errors
/// Returns an error when the grant cannot be issued.
pub fn bind(
    grants: &Arc<Grants>,
    receiver: &Device,
    base: &str,
    policy: Policy,
    parts: Vec<MixPart>,
    delivery: Delivery,
) -> Result<MixedMedia> {
    let id = parts.first().ok_or("Missing mix timeline.")?.id;
    let rate = rate(&policy).ok_or("WAV unavailable.")?;
    let mime = policy.mime_for("audio/wav");
    let grant = grants.for_device(id, receiver, &mime, CastMetadata::default(), None)?;
    let audio = AudioOutput {
        codec: "PCM".into(),
        converted: true,
        normalization: parts[0].normalization,
        sample_rate: Some(rate),
        bit_depth: Some(16),
        channels: Some(2),
    };
    grant.attach(Some(audio), policy, None, false);
    grant
        .program
        .set(delivery)
        .map_err(|_| "Mix already bound.")?;
    let duration_ms = parts
        .iter()
        .try_fold(0_u64, |sum, p| {
            sum.checked_add(p.duration_ms.checked_sub(u64::from(p.overlap_ms))?)
        })
        .filter(|n| *n <= MAX_MS)
        .ok_or("Invalid mix duration.")?;
    Ok(MixedMedia {
        media: Media {
            live: false,
            title: "Tonearm mix".into(),
            mime,
            url: grant.url(base),
            duration_ms,
            grant,
        },
        parts,
    })
}

impl Program {
    #[must_use]
    pub fn parts(&self) -> &[MixPart] {
        &self.parts
    }

    #[must_use]
    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    #[must_use]
    pub fn frames(&self) -> u64 {
        frames(self.duration_ms, self.rate)
    }

    /// Start at an arbitrary point, even inside the overlap.
    #[must_use]
    pub fn cursor(self: &Arc<Self>, frame: u64) -> Cursor {
        Cursor {
            program: self.clone(),
            frame,
            readers: Vec::new(),
            scratch: Vec::new(),
            accum: Vec::new(),
        }
    }
}

struct Reader {
    index: usize,
    source: Box<dyn Read + Send>,
}
#[allow(missing_debug_implementations)]
pub struct Cursor {
    program: Arc<Program>,
    frame: u64,
    readers: Vec<Reader>,
    scratch: Vec<u8>,
    accum: Vec<f64>,
}

#[allow(clippy::cast_precision_loss)]
fn envelope(lane: &Lane, at: u64) -> f64 {
    let n = at - lane.start;
    let left = lane.end - at;
    let phase = if n < lane.fade_in {
        n as f64 / lane.fade_in as f64
    } else if left < lane.fade_out {
        left as f64 / lane.fade_out as f64
    } else {
        return lane.gain;
    };
    lane.gain * (std::f64::consts::FRAC_PI_2 * phase).sin()
}

impl Cursor {
    /// Append at most 8192 frames of stereo s16le to the output.
    /// # Errors
    /// A decoder failed to open or ended before the expected track boundary.
    #[allow(clippy::cast_possible_truncation)]
    pub fn read_pcm(&mut self, frames: usize, out: &mut Vec<u8>) -> io::Result<usize> {
        let p = &self.program;
        let n = frames
            .min(8192)
            .min(usize::try_from(p.frames().saturating_sub(self.frame)).unwrap_or(usize::MAX));
        if n == 0 {
            return Ok(0);
        }
        let end = self.frame + n as u64;
        self.readers.retain(|r| p.lanes[r.index].end > self.frame);
        self.accum.clear();
        self.accum.resize(n * 2, 0.);
        for (index, lane) in p.lanes.iter().enumerate() {
            if lane.end <= self.frame || lane.start >= end {
                continue;
            }
            let start = lane.start.max(self.frame);
            let stop = lane.end.min(end);
            let reader = if let Some(r) = self.readers.iter_mut().find(|r| r.index == index) {
                r
            } else {
                self.readers.push(Reader {
                    index,
                    source: (lane.open)(start - lane.start)?,
                });
                self.readers
                    .last_mut()
                    .ok_or_else(|| io::Error::other("Missing decoder"))?
            };
            let count = (stop - start) as usize;
            self.scratch.resize(count * 8, 0);
            let mut used = 0;
            while used < self.scratch.len() {
                match reader.source.read(&mut self.scratch[used..])? {
                    // Container duration can round up by a packet.
                    0 if lane.end - start - (used / 8) as u64 <= u64::from(p.rate) / 10 => {
                        self.scratch[used..].fill(0);
                        break;
                    }
                    0 => {
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "Incomplete mix source",
                        ));
                    }
                    k => used += k,
                }
            }
            let offset = (start - self.frame) as usize * 2;
            for (j, pair) in self.scratch.as_chunks::<8>().0.iter().enumerate() {
                let scale = envelope(lane, start + j as u64);
                for ch in 0..2 {
                    let i = ch * 4;
                    let bytes = [pair[i], pair[i + 1], pair[i + 2], pair[i + 3]];
                    self.accum[offset + j * 2 + ch] += f64::from(f32::from_le_bytes(bytes)) * scale;
                }
            }
        }
        for &v in &self.accum {
            let sample = (v * 32768.).round().clamp(-32768., 32767.) as i16;
            out.extend_from_slice(&sample.to_le_bytes());
        }
        self.frame = end;
        Ok(n)
    }
}

/// Bounded lookahead plus the two outside neighbours for album gain.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = CastMixRequest)]
pub struct Request {
    pub ids: Vec<i64>,
    pub previous: Option<i64>,
    pub next: Option<i64>,
    pub shuffled: bool,
    pub crossfade: Crossfade,
    pub normalization: Normalization,
    pub rate: u32,
}

impl Request {
    #[must_use]
    pub fn from_queue(
        ids: &[i64],
        index: usize,
        shuffled: bool,
        crossfade: Crossfade,
        normalization: Normalization,
        rate: u32,
    ) -> Self {
        let tracks = ids.get(index..).unwrap_or_default();
        Self {
            ids: tracks.iter().take(MAX_PARTS).copied().collect(),
            previous: index.checked_sub(1).and_then(|i| ids.get(i)).copied(),
            next: tracks.get(MAX_PARTS).copied(),
            shuffled,
            crossfade,
            normalization,
            rate,
        }
    }
    #[must_use]
    pub fn neighbors(&self, index: usize) -> [Option<i64>; 2] {
        if self.shuffled {
            return [None; 2];
        }
        [
            index
                .checked_sub(1)
                .and_then(|i| self.ids.get(i).copied())
                .or(self.previous),
            self.ids.get(index.saturating_add(1)).copied().or(self.next),
        ]
    }
}

/// Server-side plans are retrieved over the existing authenticated audio relay.
#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = CastMixPlan)]
pub struct Prepared {
    pub key: String,
    pub parts: Vec<MixPart>,
}

/// Compare the source formats before applying any receiver conversions.
#[must_use]
pub fn source_format(
    codec: &str,
    sample_rate: Option<u32>,
    bit_depth: Option<u8>,
    channels: Option<u8>,
) -> Option<AudioFormat> {
    if codec.trim().is_empty()
        || matches!(
            codec.to_ascii_lowercase().as_str(),
            "unknown" | "dsd" | "dop" | "dsf" | "dff"
        )
        || bit_depth == Some(1)
    {
        return None;
    }
    Some(AudioFormat {
        sample_rate: sample_rate?,
        channels: u16::from(channels?),
        bit_depth: bit_depth.unwrap_or(32),
        encoding: if bit_depth.is_some() {
            SampleEncoding::PcmInt
        } else {
            SampleEncoding::PcmFloat
        },
    })
}

#[cfg(test)]
mod tests;
