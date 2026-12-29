//! Decoding files and streams to PCM with symphonia.
//!
//! Integer sources (FLAC, ALAC, WAV, AIFF) come out exactly as stored:
//! symphonia widens samples to 32 bits by shifting left, and this module
//! shifts them back, which is lossless because the low bits are zero. Lossy
//! codecs (MP3, AAC, Vorbis) come out as float. Encoder delay and padding are
//! trimmed so tracks join without gaps, and a track can be limited to a frame
//! range for CUE sheets.

pub mod loudness;
pub mod smart_fade;

use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

use symphonia::core::audio::GenericAudioBufferRef;
use symphonia::core::audio::sample::SampleFormat;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{TimeBase, Timestamp};
use tonearm_core::Error;
use tonearm_core::signal_path::{AudioFormat, SampleEncoding};

/// Codecs whose output only approximates the original recording.
const LOSSY: &[&str] = &["mp1", "mp2", "mp3", "aac", "vorbis", "opus"];

/// A seekable byte stream the decoder can read, such as a server file read
/// with HTTP Range requests.
pub trait StreamReader: Read + Seek + Send + Sync {
    /// Total length in bytes, if known. Needed for formats with trailing
    /// metadata and for seeking in some containers.
    fn byte_len(&self) -> Option<u64>;

    /// Live inputs cannot seek or probe the tail of the stream.
    fn is_seekable(&self) -> bool {
        true
    }

    /// Optional observation of contiguous downloaded bytes (end offset, total size).
    fn buffer_monitor(&self) -> Option<BufferMonitor> {
        None
    }
}

pub type BufferMonitor = Box<dyn Fn() -> Option<(u64, u64)> + Send + Sync>;

/// Opens a [`StreamReader`] when a queued track starts.
pub trait StreamOpener: Send + Sync {
    /// Opens the stream.
    ///
    /// # Errors
    /// Fails if the source can't be reached.
    fn open(&self) -> tonearm_core::Result<Box<dyn StreamReader>>;
    /// File extension hint, e.g. `flac`.
    fn extension(&self) -> Option<String>;
    /// Transport stage summary, e.g. `Streamed from nas.local · original file`.
    fn describe(&self) -> String;
    /// Local measurements may have arrived after the queue was built.
    /// Called only when opening a decoder. Never fetch over the network here.
    fn cached_loudness(&self) -> Option<tonearm_core::loudness::Loudness> {
        None
    }
    /// Look up the track's edges, or analyse a separate reader on the
    /// planning worker. Never seek the playback decoder for analysis.
    fn smart_fade_analysis(
        &self,
        _start_ms: u64,
        _end_ms: Option<u64>,
        _active: &dyn Fn() -> bool,
    ) -> Option<tonearm_core::smart_fade::Analysis> {
        None
    }
    /// Never pre-open a live station while the preceding song is playing.
    fn live(&self) -> bool {
        false
    }
    /// Server-generated soundscapes already contain the ambient layers.
    fn ambient(&self) -> bool {
        false
    }
    /// True if the current stream lost connectivity and an offline copy is ready.
    fn prefer_local(&self) -> bool {
        false
    }
    /// Can an outage skip this unopened entry? Device files and completed downloads remain playable.
    fn unavailable_offline(&self) -> bool {
        false
    }
    /// Optional work on a background worker beyond the gapless decoder.
    fn prefetch(&self, _active: &dyn Fn() -> bool) {}
    /// Server conversion used by the last successful open, if any.
    fn transcoding(&self) -> Option<String> {
        None
    }
    /// Whether the last successful open read a complete local original.
    fn local_original(&self) -> bool {
        false
    }
}

struct StreamSource(Box<dyn StreamReader>);

impl Read for StreamSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for StreamSource {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

impl MediaSource for StreamSource {
    fn is_seekable(&self) -> bool {
        self.0.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        self.0.byte_len()
    }
}

/// What a source is, as far as the decoder can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    /// Codec short name, e.g. `flac`, `alac`, `pcm_s24le`, `mp3`.
    pub codec: String,
    /// False for lossy codecs.
    pub lossless: bool,
    /// The format the decoder delivers.
    pub format: AudioFormat,
    /// Length in frames, if the container says.
    pub total_frames: Option<u64>,
}

/// Interleaved samples on their way to an output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Samples<'a> {
    /// Integer PCM, each sample in the low bits of an `i32` (sign-extended),
    /// with the bit depth of the accepted format.
    Int(&'a [i32]),
    /// Float PCM in -1.0..=1.0, from lossy decoders.
    Float(&'a [f32]),
}

impl Samples<'_> {
    /// Split at an interleaved sample boundary.
    #[must_use]
    pub fn split_at(self, at: usize) -> (Self, Self) {
        match self {
            Self::Int(s) => {
                let (a, b) = s.split_at(at);
                (Self::Int(a), Self::Int(b))
            }
            Self::Float(s) => {
                let (a, b) = s.split_at(at);
                (Self::Float(a), Self::Float(b))
            }
        }
    }

    /// Number of samples (not frames).
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Int(s) => s.len(),
            Self::Float(s) => s.len(),
        }
    }

    /// True when there are no samples.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A run of decoded, interleaved samples.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Int(Vec<i32>),
    Float(Vec<f32>),
}

impl Block {
    /// Number of samples (not frames).
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Int(s) => s.len(),
            Self::Float(s) => s.len(),
        }
    }

    /// True when the block holds no samples.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Split at an interleaved sample boundary without changing the PCM representation.
    #[must_use]
    pub fn split_off(&mut self, at: usize) -> Self {
        match self {
            Self::Int(s) => Self::Int(s.split_off(at)),
            Self::Float(s) => Self::Float(s.split_off(at)),
        }
    }

    /// The samples, ready for an output.
    #[must_use]
    pub fn samples(&self) -> Samples<'_> {
        match self {
            Self::Int(s) => Samples::Int(s),
            Self::Float(s) => Samples::Float(s),
        }
    }
}

/// Decodes one audio track from a file or stream.
pub struct Decoder {
    reader: Box<dyn FormatReader>,
    codec: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    info: SourceInfo,
    channels: usize,
    /// Right shift that undoes symphonia's widening to 32 bits.
    shift: u32,
    float: bool,
    /// Frame index of the next frame to deliver.
    position: u64,
    /// After a seek: frames before this one are decoded and dropped.
    skip_to: Option<u64>,
    /// Frames from this one on are never delivered.
    end: Option<u64>,
    finished: bool,
    ints: Vec<i32>,
    floats: Vec<f32>,
}

impl std::fmt::Debug for Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decoder")
            .field("info", &self.info)
            .field("position", &self.position)
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}

fn decode_error(e: impl std::fmt::Display) -> Error {
    Error::Decode(e.to_string())
}

fn bits_of(format: SampleFormat) -> u8 {
    match format {
        SampleFormat::U8 | SampleFormat::S8 => 8,
        SampleFormat::U16 | SampleFormat::S16 => 16,
        SampleFormat::U24 | SampleFormat::S24 => 24,
        _ => 32,
    }
}

/// The bit depth in an ALAC magic cookie. The ALAC decoder reads it but
/// doesn't report it, and MP4 sample entries often say 16 regardless.
fn alac_bit_depth(mut cookie: &[u8]) -> Option<u8> {
    for atom in [b"frma", b"alac"] {
        if cookie.get(4..8) == Some(atom.as_slice()) {
            cookie = cookie.get(12..)?;
        }
    }
    // frameLength (4 bytes), compatibleVersion (1), bitDepth (1).
    if cookie.len() == 24 || cookie.len() == 48 {
        cookie.get(5).copied()
    } else {
        None
    }
}

impl Decoder {
    /// Opens a local file.
    ///
    /// # Errors
    /// Fails if the file can't be read or holds no supported audio track.
    pub fn open_file(path: &Path) -> tonearm_core::Result<Self> {
        let file =
            File::open(path).map_err(|e| Error::Decode(format!("{}: {e}", path.display())))?;
        let ext = path.extension().and_then(|e| e.to_str());
        Self::open(Box::new(file), ext)
    }

    /// Opens a [`StreamReader`].
    ///
    /// # Errors
    /// Fails if the stream holds no supported audio track.
    pub fn open_stream(
        reader: Box<dyn StreamReader>,
        extension: Option<&str>,
    ) -> tonearm_core::Result<Self> {
        Self::open(Box::new(StreamSource(reader)), extension)
    }

    /// Opens any seekable or streaming source. `extension` helps pick the
    /// container format when the content alone is ambiguous.
    ///
    /// # Errors
    /// Fails if the source holds no supported audio track.
    pub fn open(
        source: Box<dyn MediaSource>,
        extension: Option<&str>,
    ) -> tonearm_core::Result<Self> {
        let stream = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        if let Some(ext) = extension {
            hint.with_extension(ext);
        }
        let reader = symphonia::default::get_probe()
            .probe(
                &hint,
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|e| Error::UnsupportedFormat(e.to_string()))?;
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or_else(|| Error::UnsupportedFormat("no audio track".into()))?;
        let track_params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| Error::UnsupportedFormat("no audio codec parameters".into()))?
            .clone();
        let track_id = track.id;
        let time_base = track.time_base;
        let total_frames = track.num_frames;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&track_params, &AudioDecoderOptions::default())
            .map_err(|e| Error::UnsupportedFormat(e.to_string()))?;

        // The decoder's parameters include what it read from the codec's own
        // header (e.g. ALAC's bit depth), which the container may get wrong.
        let params = decoder.codec_params().clone();
        let codec = decoder.codec_info().short_name.to_owned();
        let lossy = LOSSY.contains(&codec.as_str());
        let float = lossy
            || matches!(
                params.sample_format,
                Some(SampleFormat::F32 | SampleFormat::F64)
            );
        let sample_rate = params
            .sample_rate
            .ok_or_else(|| Error::UnsupportedFormat("unknown sample rate".into()))?;
        let channels = params
            .channels
            .as_ref()
            .map(symphonia::core::audio::Channels::count)
            .ok_or_else(|| Error::UnsupportedFormat("unknown channel layout".into()))?;
        let bits = if float {
            32
        } else if codec == "alac"
            && let Some(bits) = params.extra_data.as_deref().and_then(alac_bit_depth)
        {
            bits
        } else {
            params
                .bits_per_sample
                .and_then(|b| u8::try_from(b).ok())
                .or_else(|| params.sample_format.map(bits_of))
                .unwrap_or(16)
        };
        if !(1..=32).contains(&bits) {
            return Err(Error::UnsupportedFormat(format!("{bits}-bit samples")));
        }
        let info = SourceInfo {
            codec,
            lossless: !lossy,
            format: AudioFormat {
                sample_rate,
                bit_depth: bits,
                channels: u16::try_from(channels)
                    .map_err(|_| Error::UnsupportedFormat("too many channels".into()))?,
                encoding: if float {
                    SampleEncoding::PcmFloat
                } else {
                    SampleEncoding::PcmInt
                },
            },
            total_frames,
        };
        Ok(Self {
            reader,
            codec: decoder,
            track_id,
            time_base,
            info,
            channels,
            shift: 32 - u32::from(bits),
            float,
            position: 0,
            skip_to: None,
            end: None,
            finished: false,
            ints: Vec::new(),
            floats: Vec::new(),
        })
    }

    /// What is being decoded.
    #[must_use]
    pub fn info(&self) -> &SourceInfo {
        &self.info
    }

    /// Frame index of the next frame [`Self::next_block`] returns.
    #[must_use]
    pub fn position(&self) -> u64 {
        self.skip_to.unwrap_or(self.position)
    }

    /// Where the track stops, if it has an end (CUE ranges).
    #[must_use]
    pub fn end(&self) -> Option<u64> {
        self.end
    }

    /// Stops delivering frames at `end` (exclusive), e.g. the next CUE track's start.
    pub fn set_end(&mut self, end: Option<u64>) {
        self.end = end;
    }

    /// Converts a timestamp in the track's time base to a frame index.
    fn to_frames(&self, ts: u64) -> u64 {
        match self.time_base {
            Some(tb) => {
                let rate = u128::from(self.info.format.sample_rate);
                let v =
                    u128::from(ts) * u128::from(tb.numer.get()) * rate / u128::from(tb.denom.get());
                u64::try_from(v).unwrap_or(u64::MAX)
            }
            None => ts,
        }
    }

    /// Converts a frame index to a timestamp in the track's time base.
    fn to_timestamp(&self, frame: u64) -> i64 {
        let v = match self.time_base {
            Some(tb) => {
                u128::from(frame) * u128::from(tb.denom.get())
                    / (u128::from(tb.numer.get()) * u128::from(self.info.format.sample_rate))
            }
            None => u128::from(frame),
        };
        i64::try_from(v).unwrap_or(i64::MAX)
    }

    /// Moves to `frame` exactly: the container seeks to a point at or
    /// before it and the frames in between are decoded and dropped.
    ///
    /// # Errors
    /// Fails if the source can't seek.
    pub fn seek(&mut self, frame: u64) -> tonearm_core::Result<()> {
        if self.info.total_frames.is_some_and(|total| frame >= total) {
            self.position = frame;
            self.skip_to = None;
            self.finished = true;
            return Ok(());
        }
        let seeked = self
            .reader
            .seek(
                SeekMode::Accurate,
                SeekTo::Timestamp {
                    ts: Timestamp::new(self.to_timestamp(frame)),
                    track_id: self.track_id,
                },
            )
            .map_err(decode_error)?;
        self.codec.reset();
        self.position = self.to_frames(u64::try_from(seeked.actual_ts.get()).unwrap_or(0));
        self.skip_to = Some(frame);
        self.finished = false;
        Ok(())
    }

    /// Decodes the next run of frames. `None` at the end of the track or range.
    ///
    /// # Errors
    /// Fails on unreadable data that isn't a recoverable decode error.
    pub fn next_block(&mut self) -> tonearm_core::Result<Option<Block>> {
        loop {
            if self.finished || self.end.is_some_and(|end| self.position >= end) {
                self.finished = true;
                return Ok(None);
            }
            let packet = match self.reader.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => {
                    self.finished = true;
                    return Ok(None);
                }
                Err(SymphoniaError::IoError(e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    self.finished = true;
                    return Ok(None);
                }
                Err(e) => return Err(decode_error(e)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            // Decoders drop encoder delay and padding themselves; `pts` is the
            // packet's untrimmed start, so its first delivered frame is
            // `pts + trim_start` (zero for the first packet of an MP3).
            let first_ts = packet
                .pts
                .get()
                .saturating_add(i64::try_from(packet.trim_start.get()).unwrap_or(0));
            let first = self.to_frames(u64::try_from(first_ts).unwrap_or(0));

            let buf = match self.codec.decode(&packet) {
                Ok(b) => b,
                Err(SymphoniaError::DecodeError(e)) => {
                    tracing::warn!(error = e, "skipping a damaged packet");
                    continue;
                }
                Err(e) => return Err(decode_error(e)),
            };
            let frames = buf.frames();
            let float = matches!(
                buf,
                GenericAudioBufferRef::F32(_) | GenericAudioBufferRef::F64(_)
            );
            if float != self.float {
                return Err(Error::Decode(
                    "the decoder changed sample type mid-track".into(),
                ));
            }
            if float {
                buf.copy_to_vec_interleaved(&mut self.floats);
            } else {
                buf.copy_to_vec_interleaved(&mut self.ints);
            }

            let mut lo = 0;
            let mut hi = frames;
            let mut start = first;
            if let Some(target) = self.skip_to {
                let len = (hi - lo) as u64;
                if start + len <= target {
                    self.position = start + len;
                    continue;
                }
                if start < target {
                    lo += usize::try_from(target - start).unwrap_or(usize::MAX);
                    start = target;
                }
                self.skip_to = None;
            }
            if let Some(end) = self.end {
                let room = usize::try_from(end.saturating_sub(start)).unwrap_or(usize::MAX);
                hi = hi.min(lo.saturating_add(room));
            }
            self.position = start + (hi - lo) as u64;
            if hi == lo {
                continue;
            }
            let (a, b) = (lo * self.channels, hi * self.channels);
            return Ok(Some(if float {
                Block::Float(self.floats[a..b].to_vec())
            } else {
                let shift = self.shift;
                Block::Int(self.ints[a..b].iter().map(|s| s >> shift).collect())
            }));
        }
    }
}
