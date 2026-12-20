//! ICY inserts a length byte and a padded metadata block between fixed
//! intervals of compressed audio. HTTP chunk boundaries are unrelated.
use serde::Serialize;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use utoipa::ToSchema;

#[derive(Clone, Default, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Playing {
    pub station: Option<String>,
    pub codec: Option<&'static str>,
    pub bitrate_kbps: Option<u32>,
    pub stream_title: Option<String>,
    pub artist: Option<String>,
    pub title: Option<String>,
    pub updated_at: Option<i64>,
}

type Readings = HashMap<String, (Instant, Playing)>;
#[derive(Clone, Default)]
pub(crate) struct NowPlaying(Arc<Mutex<Readings>>);

impl NowPlaying {
    pub fn get(&self, key: &str) -> Playing {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(90))
            .map(|(_, data)| data.clone())
            .unwrap_or_default()
    }

    pub fn update(&self, key: &str, data: &Playing) {
        let mut map = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if map.len() >= 256
            && !map.contains_key(key)
            && let Some(old) = map.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| k.clone())
        {
            map.remove(&old);
        }
        map.insert(key.to_owned(), (Instant::now(), data.clone()));
    }
}

pub(super) struct Icy {
    interval: usize,
    audio: usize,
    remaining: usize,
    metadata: Vec<u8>,
    pub info: Playing,
    pub changed: bool,
}
impl Icy {
    pub fn new(headers: &axum::http::HeaderMap, codec: &'static str) -> Self {
        let field = |k: &str| headers.get(k)?.to_str().ok();
        let interval = field("icy-metaint")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let info = Playing {
            station: field("icy-name").map(str::to_string),
            codec: Some(codec),
            bitrate_kbps: field("icy-br").and_then(|v| v.parse().ok()),
            updated_at: Some(tonearm_listening::now_ms()),
            ..Default::default()
        };
        Self {
            interval,
            audio: interval,
            remaining: 0,
            metadata: vec![],
            info,
            changed: false,
        }
    }
    fn finish(&mut self) {
        let data = std::str::from_utf8(&self.metadata).map_or_else(
            |_| self.metadata.iter().map(|b| char::from(*b)).collect(),
            str::to_owned,
        );
        self.metadata.clear();
        let Some((_, rest)) = data.split_once("StreamTitle='") else {
            return;
        };
        let Some((song, _)) = rest.split_once("';") else {
            return;
        };
        let song = song.trim();
        if song.chars().any(char::is_control) || self.info.stream_title.as_deref() == Some(song) {
            return;
        }
        self.changed = true;
        self.info.stream_title = (!song.is_empty()).then(|| song.to_owned());
        let (artist, title) = song
            .split_once(" - ")
            .map_or((None, song), |(a, b)| (Some(a.trim().to_owned()), b));
        self.info.artist = artist;
        self.info.title = (!title.is_empty()).then(|| title.trim().to_owned());
        self.info.updated_at = Some(tonearm_listening::now_ms());
    }
    pub fn audio(&mut self, mut bytes: &[u8]) -> Vec<u8> {
        if self.interval == 0 {
            return bytes.to_vec();
        }
        let mut out = Vec::with_capacity(bytes.len());
        while !bytes.is_empty() {
            if self.audio > 0 {
                let n = self.audio.min(bytes.len());
                out.extend_from_slice(&bytes[..n]);
                bytes = &bytes[n..];
                self.audio -= n;
            } else if self.remaining == 0 {
                self.remaining = usize::from(bytes[0]) * 16;
                bytes = &bytes[1..];
                if self.remaining == 0 {
                    self.audio = self.interval;
                }
            } else {
                let n = self.remaining.min(bytes.len());
                self.metadata.extend_from_slice(&bytes[..n]);
                bytes = &bytes[n..];
                self.remaining -= n;
                if self.remaining == 0 {
                    self.finish();
                    self.audio = self.interval;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn splits_at_every_byte_and_preserves_audio() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("icy-metaint", "3".parse().unwrap());
        let mut wire = b"abc\x02StreamTitle='One - Two';".to_vec();
        wire.resize(36, 0);
        wire.extend_from_slice(b"def\0ghi");
        for width in 1..=wire.len() {
            let mut reader = Icy::new(&headers, "MP3");
            let out: Vec<_> = wire.chunks(width).flat_map(|b| reader.audio(b)).collect();
            assert_eq!(out, b"abcdefghi");
            assert_eq!(reader.info.artist.as_deref(), Some("One"));
            assert_eq!(reader.info.title.as_deref(), Some("Two"));
        }
    }
}
