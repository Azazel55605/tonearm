//! Granted, seekable device files. Receivers pull original bytes unless a CUE
//! boundary or the receiver's format restrictions require a PCM representation.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde_json::Value;
use tokio::sync::{OwnedSemaphorePermit, mpsc};
use tonearm_cast::{Grant, representation};
use tonearm_core::ambient::{Format, Mix, Wave};
use tonearm_core::signal_path::{AudioFormat, SampleEncoding};
use tonearm_engine::{Block, Decoder, process::Converter};

use super::Description;
use crate::device::Library;

enum Input {
    File(File),
    Generated(Box<Mix>, Format),
}

impl Input {
    fn read_at(&self, out: &mut [u8], offset: u64) -> io::Result<usize> {
        match self {
            Self::Generated(mix, format) => {
                let mut wave = Wave::with_format(**mix, *format).map_err(io::Error::other)?;
                wave.seek(SeekFrom::Start(offset))?;
                wave.read(out)
            }
            #[cfg(unix)]
            Self::File(file) => std::os::unix::fs::FileExt::read_at(file, out, offset),
            #[cfg(windows)]
            Self::File(file) => std::os::windows::fs::FileExt::seek_read(file, out, offset),
        }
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
    pub fn new(library: Arc<Library>) -> Self {
        Self {
            library,
            assets: Mutex::default(),
        }
    }
    pub fn prepare(
        &self,
        id: i64,
        cast: bool,
        policy: &tonearm_cast::upnp::Policy,
    ) -> Result<(Description, Asset), String> {
        let t = self
            .library
            .get(&format!("tracks/{id}"))
            .map_err(|e| e.to_string())?;
        let mut audio = super::audio_format(&t["format"]);
        let asset = if let Some(value) = t.get("ambient") {
            let mix: Mix = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
            if !cast && !policy.sonos && !policy.supports("audio/wav") {
                return Err("This receiver does not support PCM WAV.".into());
            }
            let format = mix.receiver_format(
                policy.limits.max_rate,
                policy.max_depth_for("audio/wav"),
                cast,
            );
            audio.sample_rate = Some(format.sample_rate);
            audio.bit_depth = Some(format.bit_depth);
            Asset {
                input: Input::Generated(Box::new(mix), format),
                len: format.stream_len(mix.minutes),
                mime: "audio/wav".into(),
            }
        } else {
            self.file(id, &t, cast, policy, &mut audio)?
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
        id: i64,
        t: &Value,
        cast: bool,
        policy: &tonearm_cast::upnp::Policy,
        audio: &mut tonearm_cast::upnp::AudioOutput,
    ) -> Result<Asset, String> {
        let path = Path::new(t["fileName"].as_str().ok_or("Missing device file name.")?);
        let mut file = self.library.open_file(id).map_err(|e| e.to_string())?;
        let format = &t["format"];
        let cut = t["startMs"].as_u64().unwrap_or_default() > 0 || !t["endMs"].is_null();
        let original = representation::original_mime(path);
        let mime = if !policy.accepts_original(&original, audio)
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
            file = wave_file(
                &self.library.directory,
                file,
                path,
                t,
                limit,
                cast || policy.stereo,
            )
            .map_err(|e| e.to_string())?;
            audio.codec = "PCM".into();
            audio.converted = true;
            audio.bit_depth = Some(16);
            audio.sample_rate = audio.sample_rate.map(|r| r.min(limit));
            if (cast || policy.stereo) && audio.channels.is_some_and(|c| c > 2) {
                audio.channels = Some(1);
            }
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
    stereo: bool,
) -> Result<File, Box<dyn std::error::Error>> {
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
    let to = AudioFormat {
        sample_rate: rate,
        encoding: SampleEncoding::PcmInt,
        bit_depth: 16,
        ..from
    };
    let mut converter = (from != to).then(|| Converter::new(from, to)).transpose()?;
    let channels = if from.channels > 2 && stereo {
        1
    } else {
        from.channels
    };
    let mut out = tempfile::tempfile_in(dir)?;
    let mut writer = BufWriter::new(&mut out);
    writer.write_all(&[0; 44])?;
    while let Some(block) = dec.next_block()? {
        let pcm = if let Some(convert) = &mut converter {
            convert.process(&block)
        } else {
            block
        };
        write_pcm(&mut writer, pcm, from.channels, channels)?;
    }
    if let Some(convert) = &mut converter {
        write_pcm(&mut writer, convert.flush(), from.channels, channels)?;
    }
    writer.flush()?;
    drop(writer);
    let len = u32::try_from(out.stream_position()?.saturating_sub(44))?;
    let riff = len
        .checked_add(36)
        .ok_or("The receiver's WAV size limit was reached.")?;
    out.rewind()?;
    out.write_all(b"RIFF")?;
    out.write_all(&riff.to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16_u32.to_le_bytes())?;
    out.write_all(&1_u16.to_le_bytes())?;
    out.write_all(&channels.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * u32::from(channels) * 2).to_le_bytes())?;
    out.write_all(&(channels * 2).to_le_bytes())?;
    out.write_all(&16_u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&len.to_le_bytes())?;
    Ok(out)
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
            let mut offset = start;
            let mut buf = vec![0; 64 * 1024];
            while offset - start < count {
                let cap = usize::try_from((count - (offset - start)).min(buf.len() as u64))
                    .expect("bounded chunk");
                match asset.input.read_at(&mut buf[..cap], offset) {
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
                        offset += n as u64;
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
