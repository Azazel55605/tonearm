//! Seekable, server-rendered Cast video. A grant owns its scene and at most
//! one short batch of segments. A distant seek starts directly at that time.
pub(super) mod dlna;
mod encoder;
mod scene;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tempfile::NamedTempFile;
use tokio::sync::{Mutex, mpsc};
use tonearm_cast::{Result, Video, VideoEncoder, VideoMode, VideoOutput};
use utoipa::ToSchema;

use super::{cast_media, library};
use crate::ArtworkStore;
use tonearm_cast::upnp::{Delivery, Limits};

// 96 frames at 30 fps, 192 at 60 fps, and exactly 150 AAC packets at 48 kHz.
// This keeps fresh encoders aligned on both sides of a batch boundary.
const SEGMENT_MS: u64 = 3200;
const BATCH_SIZE: u64 = 8;
const TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Display {
    pub mode: VideoMode,
    pub quality: Quality,
    pub encoder: Encoder,
    pub bitrate: Bitrate,
    pub glow: Glow,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upnp: Option<Options>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    pub audio: Limits,
    pub delivery: Option<Delivery>,
    pub preload: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum Quality {
    #[default]
    #[serde(rename = "720p30")]
    Hd,
    #[serde(rename = "1080p30")]
    FullHd,
    #[serde(rename = "1080p60")]
    FullHd60,
    #[serde(rename = "2160p60")]
    UltraHd60,
}

impl Quality {
    fn dimensions(self) -> (u32, u32, u32) {
        match self {
            Self::Hd => (1280, 720, 30),
            Self::FullHd => (1920, 1080, 30),
            Self::FullHd60 => (1920, 1080, 60),
            Self::UltraHd60 => (3840, 2160, 60),
        }
    }

    fn bitrate_kbps(self, bitrate: Bitrate) -> u32 {
        let (standard, high) = match self {
            Self::Hd => (2500, 4000),
            Self::FullHd => (4200, 8000),
            Self::FullHd60 => (6500, 12000),
            Self::UltraHd60 => (16000, 24000),
        };
        match bitrate {
            Bitrate::Standard => standard,
            Bitrate::High => high,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Bitrate {
    Standard,
    #[default]
    High,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Glow {
    Off,
    #[default]
    Subtle,
    Lively,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Encoder {
    #[default]
    Auto,
    Software,
}

pub(super) async fn prepare(
    db: &SqlitePool,
    artwork: &ArtworkStore,
    analysis: &mpsc::Sender<i64>,
    receiver: i64,
    id: i64,
    track: &cast_media::Prepared,
    settings: Display,
) -> Option<Arc<dyn Video>> {
    let desc = &track.description;
    // The subtitle clock has one hour digit. Unknown or excessive durations
    // should stay playable through the ordinary audio path.
    if settings.mode == VideoMode::AudioOnly || !(1..36_000_000).contains(&desc.duration_ms) {
        return None;
    }
    let cover = async {
        cast_media::artwork(db, artwork, desc.metadata.artwork_id?)
            .await
            .ok()
    };
    let lyrics = async {
        if settings.mode == VideoMode::ListeningRoom {
            library::track_lyrics(db, id).await.ok()
        } else {
            None
        }
    };
    let (cover, lyrics, analysis) =
        tokio::join!(cover, lyrics, library::track_analysis(db, analysis, id));
    let waveform = analysis
        .ok()
        .and_then(|a| serde_json::from_value(a["waveform"].clone()).ok())
        .unwrap_or_default();
    let scene = scene::Scene {
        title: desc.title.clone(),
        artist: desc.metadata.artist.clone(),
        album: desc.metadata.album.clone(),
        cover,
        waveform,
        lines: lyrics.map(|l| l.lines).unwrap_or_default(),
    };
    match Stream::start(settings, track, scene).await {
        Ok(stream) => {
            let output = stream.output();
            tracing::info!(
                receiver, mode=?settings.mode, width=output.width, height=output.height,
                fps=output.fps, encoder=?output.encoder, glow=?settings.glow,
                video_kbps=stream.settings.quality.bitrate_kbps(settings.bitrate),
                "Cast video ready"
            );
            Some(Arc::new(stream))
        }
        Err(error) => {
            tracing::warn!(receiver, %error, "Cast video unavailable, playing audio");
            None
        }
    }
}

#[derive(Debug)]
struct Stream {
    settings: Display,
    duration_ms: u64,
    input: PathBuf,
    // Keep converted FLACs alive even when evicted from the shared audio cache.
    _keep: Option<Arc<NamedTempFile>>,
    backend: encoder::Backend,
    current: Mutex<Option<encoder::Batch>>,
    assets: scene::Assets,
}

impl Stream {
    async fn start(
        settings: Display,
        track: &cast_media::Prepared,
        scene: scene::Scene,
    ) -> Result<Self> {
        let hardware = match settings.encoder {
            Encoder::Auto => encoder::Backend::hardware(),
            Encoder::Software => Vec::new(),
        };
        Self::start_with(settings, track, scene, hardware).await
    }

    async fn start_with(
        mut settings: Display,
        track: &cast_media::Prepared,
        scene: scene::Scene,
        hardware: Vec<encoder::Backend>,
    ) -> Result<Self> {
        let duration_ms = track.description.duration_ms;
        let auto_uhd = settings.quality == Quality::UltraHd60 && settings.encoder == Encoder::Auto;
        if auto_uhd && hardware.is_empty() {
            settings.quality = Quality::FullHd60;
        }
        let assets = tokio::task::spawn_blocking(move || scene.render(settings, duration_ms))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let mut stream = Self {
            settings,
            duration_ms,
            assets,
            input: tokio::fs::canonicalize(&track.path)
                .await
                .map_err(|e| e.to_string())?,
            _keep: track.keep.clone(),
            backend: encoder::Backend::Software,
            current: Mutex::default(),
        };
        // Prove the actual encoder, filters and source work before issuing LOAD.
        // An advertised GPU may be missing drivers or inaccessible in Docker.
        for hw in hardware {
            stream.backend = hw;
            match stream.fetch(0).await {
                Ok(_) => return Ok(stream),
                Err(error) => {
                    tracing::warn!(%error, encoder=?stream.backend, "Cast hardware encoding unavailable");
                }
            }
        }
        if auto_uhd {
            tracing::warn!("4K60 hardware encoding unavailable, using 1080p60 software encoding");
            stream.settings.quality = Quality::FullHd60;
        }
        stream.backend = encoder::Backend::Software;
        stream.fetch(0).await?;
        Ok(stream)
    }

    async fn fetch(&self, index: u64) -> Result<Vec<u8>> {
        if index >= self.segments() {
            return Err("Outside the video timeline.".into());
        }
        let mut current = self.current.lock().await;
        let can_serve = match current.as_ref() {
            Some(batch) => batch.contains(index).await,
            None => false,
        };
        if !can_serve {
            if let Some(mut old) = current.take() {
                old.stop().await;
            }
            *current =
                Some(encoder::Batch::start(self, &self.backend, index).map_err(|e| e.to_string())?);
        }
        let batch = current.as_mut().ok_or("Missing Cast encoder.")?;
        let result = tokio::time::timeout(TIMEOUT, batch.read(index))
            .await
            .unwrap_or_else(|_| Err("Timed out encoding Cast video.".into()));
        if result.is_err() {
            current.take();
        }
        result
    }
}

impl Video for Stream {
    fn output(&self) -> VideoOutput {
        let (width, height, fps) = self.settings.quality.dimensions();
        let encoder = match self.backend {
            encoder::Backend::Nvenc => VideoEncoder::Nvenc,
            encoder::Backend::Vaapi(_) => VideoEncoder::Vaapi,
            encoder::Backend::Software => VideoEncoder::Software,
        };
        VideoOutput {
            delivery: self.settings.upnp.and_then(|o| o.delivery),
            width,
            height,
            fps,
            encoder,
        }
    }

    fn duration_ms(&self) -> u64 {
        self.duration_ms
    }
    fn mode(&self) -> VideoMode {
        self.settings.mode
    }
    fn segments(&self) -> u64 {
        self.duration_ms.div_ceil(SEGMENT_MS)
    }

    fn playlist(&self) -> String {
        let mut list = String::from(
            "#EXTM3U\n#EXT-X-VERSION:6\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:4\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-INDEPENDENT-SEGMENTS\n",
        );
        for i in 0..self.segments() {
            let ms = (self.duration_ms - i * SEGMENT_MS).min(SEGMENT_MS);
            let _ = writeln!(list, "#EXTINF:{}.{:03},\n{i}.ts", ms / 1000, ms % 1000);
        }
        list.push_str("#EXT-X-ENDLIST\n");
        list
    }

    fn segment(
        &self,
        index: u64,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + '_>> {
        Box::pin(self.fetch(index))
    }
}

#[cfg(test)]
mod tests;
