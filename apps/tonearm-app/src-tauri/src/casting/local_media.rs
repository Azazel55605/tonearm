//! Granted, seekable device files. Receivers pull original bytes unless a CUE
//! boundary, normalization or receiver format restrictions require PCM.
mod mix;

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use crate::downloads::Downloads;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde_json::Value;
use tokio::sync::{OwnedSemaphorePermit, mpsc};
use tonearm_cast::{GainContext, Grant, representation};
use tonearm_core::ambient::{Format, Mix, Wave};
use tonearm_core::loudness::{AppliedGain, Normalization, NormalizationMode};
use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
use tonearm_engine::{Block, Decoder, process::Converter};

use super::Description;
use crate::device::Library;

enum Input {
    File(File),
    Generated(Box<Mix>, Format, u8),
}

impl Input {
    // Keep the generator and its acoustic history alive across HTTP chunks.
    // Each concurrent range gets an independent cursor.
    fn reader(&self, offset: u64) -> io::Result<Box<dyn Read + '_>> {
        match self {
            Self::Generated(mix, format, channels) => {
                let mut wave = Wave::with_channels((**mix).clone(), *format, *channels)
                    .map_err(io::Error::other)?;
                wave.seek(SeekFrom::Start(offset))?;
                Ok(Box::new(wave))
            }
            Self::File(file) => Ok(Box::new(FileRange { file, offset })),
        }
    }
}

struct FileRange<'a> {
    file: &'a File,
    offset: u64,
}

impl Read for FileRange<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::read_at(self.file, out, self.offset)?;
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_read(self.file, out, self.offset)?;
        self.offset += n as u64;
        Ok(n)
    }
}

pub(super) struct Asset {
    input: Input,
    len: u64,
    mime: String,
}
struct GrantedAsset {
    grant: Weak<Grant>,
    asset: Arc<Asset>,
}
pub(super) struct Source {
    library: Arc<Library>,
    assets: Mutex<HashMap<String, GrantedAsset>>,
}
impl Source {
    pub(super) fn mix(
        &self,
        req: &tonearm_cast::blend::Request,
        downloads: Option<&Arc<Downloads>>,
    ) -> Option<Arc<tonearm_cast::blend::Program>> {
        mix::build(self, req, downloads)
    }

    pub fn new(library: Arc<Library>) -> Self {
        Self {
            library,
            assets: Mutex::default(),
        }
    }
    pub fn contains(&self, key: &str) -> bool {
        self.assets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .is_some_and(|a| a.grant.strong_count() > 0)
    }

    fn metadata(&self, id: i64, downloads: Option<&Downloads>) -> Result<Value, String> {
        if id < 0 {
            return self
                .library
                .get(&format!("tracks/{id}"))
                .map_err(|e| e.to_string());
        }
        let d = downloads.ok_or("Download unavailable.")?;
        let mut track = d.metadata(id).ok_or("Download unavailable.")?;
        if d.saved(id).is_some_and(|(_, q)| q.kbps().is_some()) {
            track.file_name = "download.mp3".into();
        }
        serde_json::to_value(track).map_err(|e| e.to_string())
    }

    fn gain(
        &self,
        t: &Value,
        settings: Normalization,
        context: GainContext,
        downloads: Option<&Downloads>,
    ) -> Option<AppliedGain> {
        let neighbors = match context {
            GainContext::Retry(gain) => return gain,
            GainContext::Queue(neighbors) => neighbors,
        };
        if !settings.enabled()
            || t["format"]["codec"]
                .as_str()
                .is_some_and(|c| c.eq_ignore_ascii_case("DSD"))
        {
            return None;
        }
        let album_run = settings.mode == NormalizationMode::Auto
            && t["album"]["id"].as_i64().is_some_and(|album| {
                neighbors.into_iter().flatten().any(|id| {
                    self.metadata(id, downloads)
                        .is_ok_and(|v| v["album"]["id"] == album)
                })
            });
        settings.resolve(
            serde_json::from_value(t["loudness"].clone()).unwrap_or_default(),
            serde_json::from_value(t["replayGain"].clone()).unwrap_or_default(),
            album_run,
        )
    }

    pub fn prepare(
        &self,
        id: i64,
        cast: bool,
        policy: &tonearm_cast::upnp::Policy,
        settings: Normalization,
        context: GainContext,
        downloads: Option<&Downloads>,
    ) -> Result<(Description, Asset), String> {
        let t = self.metadata(id, downloads)?;
        let mut audio = super::audio_format(&t["format"]);
        let asset = if let Some(value) = t.get("ambient") {
            let mix: Mix = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            if !cast && !policy.sonos && !policy.supports("audio/wav") {
                return Err("This receiver does not support PCM WAV.".into());
            }
            let (format, channels) = mix.receiver_stream(
                policy.limits.max_rate,
                policy.max_depth_for("audio/wav"),
                cast,
                policy.wav_channels(),
            );
            audio.sample_rate = Some(format.sample_rate);
            audio.bit_depth = Some(format.bit_depth);
            audio.channels = Some(channels);
            audio.converted = channels != mix.channels();
            Asset {
                input: Input::Generated(Box::new(mix.clone()), format, channels),
                len: format.stream_len_for(mix.minutes, channels),
                mime: "audio/wav".into(),
            }
        } else {
            // The offline relay encodes PCM. Keep playable originals on
            // renderers that explicitly reject WAV, without reporting gain.
            if cast || policy.sonos || policy.supports("audio/wav") {
                audio.normalization = self.gain(&t, settings, context, downloads);
            }
            let file = if id < 0 {
                self.library.open_file(id).map_err(|e| e.to_string())?
            } else {
                File::open(
                    downloads
                        .and_then(|d| d.file(id))
                        .ok_or("Download unavailable.")?,
                )
                .map_err(|e| e.to_string())?
            };
            self.file(file, &t, cast, policy, &mut audio)?
        };
        let desc = Description {
            live: false,
            audio: Some(audio),
            title: t["title"].as_str().unwrap_or_default().into(),
            mime: asset.mime.clone(),
            duration_ms: t["durationMs"].as_u64().unwrap_or_default(),
            metadata: super::metadata(t.as_object().ok_or("Missing device track metadata.")?),
        };
        Ok((desc, asset))
    }

    fn file(
        &self,
        mut file: File,
        t: &Value,
        cast: bool,
        policy: &tonearm_cast::upnp::Policy,
        audio: &mut tonearm_cast::upnp::AudioOutput,
    ) -> Result<Asset, String> {
        let path = Path::new(t["fileName"].as_str().ok_or("Missing device file name.")?);

        let format = &t["format"];
        let cut = t["startMs"].as_u64().unwrap_or_default() > 0 || !t["endMs"].is_null();
        let original = representation::original_mime(path);
        let mime = if audio.normalization.is_some()
            || !policy.accepts_original(&original, audio)
            || representation::needs_conversion(
                path,
                format["codec"].as_str().unwrap_or_default(),
                format["sampleRate"].as_i64(),
                format["channels"].as_i64(),
                cut,
                cast,
            ) {
            if !cast && !policy.sonos && !policy.supports("audio/wav") {
                return Err(
                    "This receiver cannot play the original or a PCM WAV. Try a server track."
                        .into(),
                );
            }
            let limit = if cast {
                48000
            } else {
                policy.limits.max_rate.unwrap_or(u32::MAX)
            };
            let max_channels = if cast { 2 } else { policy.wav_channels() };
            let (wave, channels) = wave_file(
                &self.library.directory,
                file,
                path,
                t,
                limit,
                max_channels,
                audio.normalization,
            )
            .map_err(|e| e.to_string())?;
            file = wave;
            audio.channels = Some(channels);
            audio.codec = "PCM".into();
            audio.converted = true;
            audio.bit_depth = Some(16);
            audio.sample_rate = audio.sample_rate.map(|r| r.min(limit));
            "audio/wav".to_owned()
        } else {
            original
        };
        let len = file.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        Ok(Asset {
            input: Input::File(file),
            len,
            mime,
        })
    }

    pub fn attach(&self, grant: &Arc<Grant>, asset: Asset) {
        let mut assets = self.assets.lock().unwrap_or_else(PoisonError::into_inner);
        assets.retain(|_, entry| entry.grant.strong_count() > 0);
        assets.insert(
            grant.key().to_owned(),
            GrantedAsset {
                grant: Arc::downgrade(grant),
                asset: Arc::new(asset),
            },
        );
    }

    pub fn cover(&self, id: i64) -> Option<Vec<u8>> {
        self.library
            .artwork(id, Some(1024))
            .ok()
            .map(|(bytes, _)| bytes)
    }
}

fn wave_file(
    dir: &Path,
    file: File,
    path: &Path,
    track: &Value,
    limit: u32,
    max_channels: u8,
    gain: Option<AppliedGain>,
) -> Result<(File, u8), Box<dyn std::error::Error>> {
    let mut dec = Decoder::open_stream(
        Box::new(crate::server::LocalFile::new(file)?),
        path.extension().and_then(|e| e.to_str()),
    )?;
    let from = dec.info().format;
    let frames = |ms: u64| ms.saturating_mul(u64::from(from.sample_rate)) / 1000;
    let start = frames(track["startMs"].as_u64().unwrap_or_default());
    if start != 0 {
        dec.seek(start)?;
    }
    dec.set_end(track["endMs"].as_u64().map(frames));
    let rate = from.sample_rate.min(limit);
    let channels = match from.channels {
        6 | 8 => from.channels.min(u16::from(max_channels)),
        n if n > 2 => 1,
        n => n,
    };
    let to = AudioFormat {
        sample_rate: rate,
        encoding: SampleEncoding::PcmInt,
        bit_depth: 16,
        channels: if channels == 1 {
            from.channels
        } else {
            channels
        },
    };
    let mut converter = (from != to || gain.is_some())
        .then(|| Converter::new(from, to))
        .transpose()?;
    let wide = channels > 2;
    let header = if wide { 68_u32 } else { 44 };
    let mut out = tempfile::tempfile_in(dir)?;
    let mut writer = BufWriter::new(&mut out);
    writer.write_all(&[0; 68][..header as usize])?;
    while let Some(block) = dec.next_block()? {
        let pcm = if let Some(convert) = &mut converter {
            if let Some(level) = gain {
                convert.process_with_gain(&block, level)
            } else {
                convert.process(&block)
            }
        } else {
            block
        };
        write_pcm(&mut writer, pcm, to.channels, channels)?;
    }
    if let Some(convert) = &mut converter {
        write_pcm(&mut writer, convert.flush(), to.channels, channels)?;
    }
    writer.flush()?;
    drop(writer);
    let len = u32::try_from(out.stream_position()?.saturating_sub(u64::from(header)))?;
    let riff = len
        .checked_add(header - 8)
        .ok_or("The receiver's WAV size limit was reached.")?;
    out.rewind()?;
    out.write_all(b"RIFF")?;
    out.write_all(&riff.to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&(if wide { 40_u32 } else { 16 }).to_le_bytes())?;
    out.write_all(&(if wide { 0xfffe_u16 } else { 1 }).to_le_bytes())?;
    out.write_all(&channels.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * u32::from(channels) * 2).to_le_bytes())?;
    out.write_all(&(channels * 2).to_le_bytes())?;
    out.write_all(&16_u16.to_le_bytes())?;
    if wide {
        out.write_all(&22_u16.to_le_bytes())?;
        out.write_all(&16_u16.to_le_bytes())?;
        out.write_all(&(if channels == 8 { 0x63f_u32 } else { 0x3f }).to_le_bytes())?;
        out.write_all(b"\x01\0\0\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71")?;
    }
    out.write_all(b"data")?;
    out.write_all(&len.to_le_bytes())?;
    Ok((out, u8::try_from(channels)?))
}

fn write_pcm(writer: &mut impl Write, block: Block, from: u16, to: u16) -> io::Result<()> {
    let Block::Int(samples) = block else {
        return Err(io::Error::other("Expected integer PCM."));
    };
    if from == to {
        for s in samples {
            writer.write_all(&i16::try_from(s).map_err(io::Error::other)?.to_le_bytes())?;
        }
    } else {
        for frame in samples.chunks_exact(usize::from(from)) {
            let mono = frame.iter().map(|&s| i64::from(s)).sum::<i64>() / i64::from(from);
            writer.write_all(&i16::try_from(mono).map_err(io::Error::other)?.to_le_bytes())?;
        }
    }
    Ok(())
}

#[test]
fn local_surround_mix_adapts_to_the_receiver_and_preserves_range_offsets() {
    use tonearm_cast::upnp::{Limits, UpnpInfo};
    use tonearm_core::ambient::{Layout, Preset};
    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path(), || {}).unwrap();
    let mut mix = Mix::presets()[3].1.clone();
    mix.settings.scene.layout = Layout::Auto;
    let id = library
        .remember_ambient(&Preset {
            name: "Coast".into(),
            mix: mix.clone(),
        })
        .unwrap();
    let source = Source::new(library);
    let mut info = UpnpInfo {
        audio: vec!["audio/wav".into()],
        ..UpnpInfo::default()
    };
    for (cast, advertised, max_channels, channels) in [
        (false, Some(8), None, 8),
        (false, Some(8), Some(6), 6),
        (false, Some(6), None, 6),
        (false, None, None, 2),
        (true, Some(8), None, 2),
    ] {
        info.wav_channels = advertised;
        let (desc, asset) = source
            .prepare(
                id,
                cast,
                &info.policy(Limits {
                    max_channels,
                    ..Limits::default()
                }),
                Normalization::default(),
                GainContext::Queue([None, None]),
                None,
            )
            .unwrap();
        assert_eq!(desc.audio.unwrap().channels, Some(channels));
        let mut wave = Wave::with_channels(mix.clone(), Format::STANDARD, channels).unwrap();
        assert_eq!(asset.len, wave.byte_len());
        let mut expected = [0; 512];
        let mut actual = [0; 512];
        for offset in [0, 100_001, asset.len - 512] {
            wave.seek(SeekFrom::Start(offset)).unwrap();
            wave.read_exact(&mut expected).unwrap();
            let mut reader = asset.input.reader(offset).unwrap();
            reader.read_exact(&mut actual[..175]).unwrap();
            reader.read_exact(&mut actual[175..]).unwrap();
            assert_eq!(actual, expected);
        }
    }
}

pub(super) fn serve(
    source: Arc<Source>,
    key: &str,
    method: Method,
    headers: HeaderMap,
    permit: OwnedSemaphorePermit,
) -> Response {
    let asset = source
        .assets
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(key)
        .map(|entry| entry.asset.clone());
    let Some(asset) = asset else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let len = asset.len;
    let mut res = Response::builder()
        .header(header::CONTENT_TYPE, &asset.mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, no-store")
        .header("transfermode.dlna.org", "Streaming");
    let (start, count) = if let Some(range) = headers.get(header::RANGE) {
        let ranges = range
            .to_str()
            .ok()
            .and_then(|s| http_range_header::parse_range_header(s).ok())
            .and_then(|r| r.validate(len).ok());
        let Some([r]) = ranges.as_deref() else {
            return res
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(Body::empty())
                .expect("range response");
        };
        res = res.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{len}", r.start(), r.end()),
        );
        (*r.start(), r.end() - r.start() + 1)
    } else {
        (0, len)
    };
    let body = if method == Method::HEAD {
        Body::empty()
    } else {
        let (tx, rx) = mpsc::channel(4);
        tokio::task::spawn_blocking(move || {
            let _slot = permit;
            let mut reader = match asset.input.reader(start) {
                Ok(reader) => reader.take(count),
                Err(e) => {
                    let _ = tx.blocking_send(Err(e));
                    return;
                }
            };
            let mut buf = vec![0; 64 * 1024];
            while reader.limit() > 0 {
                match reader.read(&mut buf) {
                    Ok(0) => {
                        let _ =
                            tx.blocking_send(Err(io::Error::from(io::ErrorKind::UnexpectedEof)));
                        break;
                    }
                    Ok(n) => {
                        if tx
                            .blocking_send(Ok(Bytes::copy_from_slice(&buf[..n])))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.blocking_send(Err(e));
                        break;
                    }
                }
            }
        });
        Body::from_stream(stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|c| (c, rx))
        }))
    };
    res.header(header::CONTENT_LENGTH, count)
        .body(body)
        .expect("audio response")
}
