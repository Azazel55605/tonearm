//! Seekable, server-rendered Cast video. Each grant owns one scene and one
//! active encoder. Keep one previous batch for lagging requests during rollover.
mod ambient_glow;
mod dash;
pub(super) mod dlna;
mod encoder;
mod moving_cover;
mod mp4;
mod panel;
mod scene;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use tokio::sync::{Mutex, mpsc};
use tonearm_cast::{Result, SegmentKind, Video, VideoEncoder, VideoMode, VideoOutput};
use utoipa::ToSchema;

use super::{cast_media, library, providers::library as remote};
use tonearm_cast::upnp::{Delivery, Limits};

// 96 frames at 30 fps, 192 at 60 fps, and exactly 150 AAC packets at 48 kHz.
// This keeps fresh encoders aligned on both sides of a batch boundary.
const SEGMENT_MS: u64 = 3200;
/// Matches `-b:a` in the encoder.
const AUDIO_KBPS: u64 = 256;
const BATCH_SIZE: u64 = 8;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Display {
    pub mode: VideoMode,
    pub quality: Quality,
    pub encoder: Encoder,
    pub bitrate: Bitrate,
    pub glow: Glow,
    /// What the visualizer draws.
    pub visualizer: Style,
    /// How ambient sound looks.
    pub ambient: AmbientView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chromecast_4k: Option<Cast4k>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upnp: Option<Options>,
}

impl Display {
    // UPnP has its own delivery negotiation. Only change the Chromecast 4K path.
    fn fragmented(self) -> bool {
        self.upnp.is_none() && self.quality == Quality::UltraHd60
    }

    fn segment_ms(self) -> u64 {
        // 96 frames and 75 AAC packets at 4K60. Keep the first download
        // small enough to start quickly even at the higher bitrate.
        if self.fragmented() {
            SEGMENT_MS / 2
        } else {
            SEGMENT_MS
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Cast4k {
    Hls,
    Dash,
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
        // Keep existing Standard and High selections stable. HEVC Main
        // tier level 5.1 tops out at 40 Mbps.
        let rates = match self {
            Self::Hd => [1500, 2500, 4000, 6000, 8000],
            Self::FullHd => [3000, 4200, 8000, 12000, 20000],
            Self::FullHd60 => [4500, 6500, 12000, 18000, 30000],
            Self::UltraHd60 => [12000, 16000, 24000, 32000, 40000],
        };
        rates[bitrate as usize]
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Bitrate {
    Low,
    Standard,
    #[default]
    High,
    Ultra,
    Maximum,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Glow {
    Off,
    #[default]
    Subtle,
    Lively,
}

/// The apps' visualizer styles.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = CastVisualizerStyle)]
pub enum Style {
    #[default]
    Bars,
    Curve,
    Segments,
    Spectrogram,
    MeterBars,
    Needles,
    Waveform,
    Stereo,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum AmbientView {
    /// Its cover, in the chosen video mode.
    #[default]
    Cover,
    /// Its picture across the whole screen, whichever video mode is chosen.
    Screen,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Encoder {
    #[default]
    Auto,
    Software,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare(
    journal: tonearm_core::diagnostics::Trace,
    sources: &remote::Context,
    analysis: &mpsc::Sender<i64>,
    receiver: i64,
    id: i64,
    track: &cast_media::Prepared,
    settings: Display,
    segment_timeout: Duration,
) -> Option<Arc<dyn Video>> {
    let desc = &track.description;
    // The subtitle clock has one hour digit. Unknown or excessive durations
    // should stay playable through the ordinary audio path.
    if settings.mode == VideoMode::AudioOnly || !(1..36_000_000).contains(&desc.duration_ms) {
        return None;
    }
    let db = &sources.db;
    let owner = if tonearm_core::is_provider_id(id) {
        Some(remote::queue_owner(db, id).await.ok()?)
    } else {
        None
    };
    let cover = async {
        if let Some(user) = owner {
            return tokio::time::timeout(
                std::time::Duration::from_secs(5),
                remote::artwork(sources, user, desc.metadata.artwork_id?, Some(1024)),
            )
            .await
            .ok()?
            .ok();
        }
        cast_media::artwork(db, &sources.artwork, desc.metadata.artwork_id?)
            .await
            .ok()
    };
    let lyrics = async {
        if settings.mode == VideoMode::ListeningRoom {
            if let Some(user) = owner {
                return tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    remote::lyrics(sources, user, id),
                )
                .await
                .ok()?
                .ok();
            }
            tokio::time::timeout(
                std::time::Duration::from_secs(3),
                library::track_lyrics(db, &sources.enrichment, id),
            )
            .await
            .ok()?
            .ok()
        } else {
            None
        }
    };
    let analysis = async {
        if owner.is_some() {
            None
        } else {
            library::track_analysis(db, analysis, id).await.ok()
        }
    };
    let (cover, lyrics, analysis) = tokio::join!(cover, lyrics, analysis);
    // The apps draw ambient covers from the mix; paint the same one here.
    let cover = match (cover, &track.ambient) {
        (None, Some(mix)) => {
            let mix = mix.clone();
            tokio::task::spawn_blocking(move || scene::ambient_cover(&mix))
                .await
                .ok()
                .flatten()
        }
        (cover, _) => cover,
    };
    let waveform = analysis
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
    match Stream::start(settings, track, scene, segment_timeout, Some(journal)).await {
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

#[derive(Debug, Clone)]
enum Input {
    File(PathBuf),
    Ambient(Arc<tonearm_core::ambient::Mix>),
}

#[derive(Debug)]
struct Stream {
    trace: Option<tonearm_core::diagnostics::Trace>,
    settings: Display,
    segment_timeout: Duration,
    duration_ms: u64,
    input: Input,
    // Keep converted FLACs alive even when evicted from the shared audio cache.
    keep: Option<Arc<NamedTempFile>>,
    backend: encoder::Backend,
    batches: Mutex<Batches>,
    assets: Arc<scene::Assets>,
    // Ambient sound's moving cover, overlaid once it is ready.
    cover: Option<Arc<moving_cover::Pending>>,
    /// Whether a batch already showed the moving picture across the screen.
    moved: std::sync::atomic::AtomicBool,
    presentation: Option<dash::Presentation>,
    /// The header of the MP4 file a UPnP receiver gets.
    mp4_head: Option<Vec<u8>>,
}

#[derive(Debug, Default)]
struct Batches {
    current: Option<encoder::Batch>,
    // Serve lagging split tracks, retries and the tail of a prefetched batch
    // without restarting the current encoder.
    previous: Option<encoder::Batch>,
}

impl Stream {
    async fn start(
        settings: Display,
        track: &cast_media::Prepared,
        scene: scene::Scene,
        segment_timeout: Duration,
        journal: Option<tonearm_core::diagnostics::Trace>,
    ) -> Result<Self> {
        let hardware = match settings.encoder {
            Encoder::Auto => encoder::Backend::hardware(),
            Encoder::Software => Vec::new(),
        };
        Self::start_with(settings, track, scene, hardware, segment_timeout, journal).await
    }

    async fn start_with(
        mut settings: Display,
        track: &cast_media::Prepared,
        scene: scene::Scene,
        hardware: Vec<encoder::Backend>,
        segment_timeout: Duration,
        journal: Option<tonearm_core::diagnostics::Trace>,
    ) -> Result<Self> {
        let duration_ms = track.description.duration_ms;
        let auto_uhd = settings.quality == Quality::UltraHd60 && settings.encoder == Encoder::Auto;
        if auto_uhd && hardware.is_empty() {
            settings.quality = Quality::FullHd60;
        }
        let screen = track
            .ambient
            .clone()
            .filter(|_| settings.ambient == AmbientView::Screen);
        if screen.is_some() {
            // The picture is all there is: no halo, lyrics or visualizer.
            settings.mode = VideoMode::ListeningRoom;
            settings.glow = Glow::Off;
        }
        let picture = screen.clone();
        let assets = tokio::task::spawn_blocking(move || {
            scene.render(settings, duration_ms, picture.as_deref())
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        let cover = track.ambient.as_ref().map(|mix| {
            let width = settings.quality.dimensions().0;
            if screen.is_some() {
                return moving_cover::prepare_screen(mix, width);
            }
            let (_, _, size, radius) = assets.cover_area(width);
            moving_cover::prepare(mix, size, radius)
        });
        let mut stream = Self {
            trace: journal,
            settings,
            segment_timeout,
            duration_ms,
            assets: Arc::new(assets),
            cover,
            moved: false.into(),
            input: if let Some(mix) = &track.ambient {
                Input::Ambient(mix.clone())
            } else {
                Input::File(
                    tokio::fs::canonicalize(&track.path)
                        .await
                        .map_err(|e| e.to_string())?,
                )
            },
            keep: track.keep.clone(),
            backend: encoder::Backend::Software,
            batches: Mutex::default(),
            presentation: None,
            mp4_head: None,
        };
        // Prove the actual encoder, filters and source work before issuing LOAD.
        // An advertised GPU may be missing drivers or inaccessible in Docker.
        for hw in hardware {
            stream.backend = hw;
            match stream.prime().await {
                Ok(()) => return Ok(stream),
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
        if let Err(error) = stream.prime().await {
            if !stream.settings.fragmented() {
                return Err(error);
            }
            tracing::warn!(%error, "Cannot encode Chromecast HEVC, trying 1080p60");
            stream.settings.quality = Quality::FullHd60;
            stream.prime().await?;
        }
        Ok(stream)
    }

    async fn prime(&mut self) -> Result<()> {
        *self.batches.get_mut() = Batches::default();
        let first = self.fetch(0, SegmentKind::Video).await?;
        if self.settings.fragmented() {
            self.fetch(0, SegmentKind::Audio).await?;
            let batch = self
                .batches
                .get_mut()
                .current
                .as_ref()
                .ok_or("Missing DASH batch.")?;
            self.presentation = Some(batch.presentation(self.settings, self.duration_ms).await?);
        }
        self.mp4_head = None;
        if let Some(delivery) = self.output().delivery.filter(|d| d.mp4()) {
            let (head, _) = mp4::remux(&first, delivery.hevc())
                .await
                .map_err(|e| e.to_string())?;
            self.mp4_head = Some(head);
        }
        Ok(())
    }

    async fn fetch(&self, index: u64, kind: SegmentKind) -> Result<Vec<u8>> {
        if index >= self.segments() {
            return Err("Outside the video timeline.".into());
        }
        let mut batches = self.batches.lock().await;
        let Batches { current, previous } = &mut *batches;
        let can_serve = match current.as_ref() {
            Some(batch) => batch.contains(index, kind).await,
            None => false,
        };
        if !can_serve {
            if let Some(old) = previous.as_mut()
                && old.ready(index, kind).await
            {
                return old.read(index, kind).await;
            }
            if let Some(mut old) = current.take() {
                old.stop().await;
                if self.settings.fragmented() || old.end() == index {
                    *previous = Some(old);
                } else {
                    *previous = None;
                }
            }
            *current = Some(
                encoder::Batch::start(self, &self.backend, index)
                    .await
                    .map_err(|e| e.to_string())?,
            );
        }
        let batch = current.as_mut().ok_or("Missing Cast encoder.")?;
        let result = tokio::time::timeout(self.segment_timeout, batch.read(index, kind))
            .await
            .unwrap_or_else(|_| Err("Timed out encoding Cast video.".into()));
        if result.is_err() {
            current.take();
        } else if batch.can_prefetch(index, self.segments())
            && batch.ready(batch.end() - 1, kind).await
        {
            let first = batch.end();
            match encoder::Batch::start(self, &self.backend, first).await {
                Ok(next) => *previous = current.replace(next),
                Err(error) => {
                    // The current segment is good. Retry on demand at the boundary.
                    tracing::warn!(first, %error, "Cannot prefetch Cast video");
                }
            }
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
            dash: self.settings.fragmented() && self.settings.chromecast_4k == Some(Cast4k::Dash),
            hls_fmp4: self.settings.fragmented()
                && self.settings.chromecast_4k != Some(Cast4k::Dash),
            width,
            height,
            fps,
            encoder,
        }
    }

    fn duration_ms(&self) -> u64 {
        self.duration_ms
    }
    fn padded_segment(&self) -> Option<u64> {
        let rate = u64::from(self.settings.quality.bitrate_kbps(self.settings.bitrate));
        let kbits = if self
            .output()
            .delivery
            .is_some_and(tonearm_cast::upnp::Delivery::mp4)
        {
            // An MP4 segment can't borrow room from the next one, so leave
            // space for the largest the encoder's two-second buffer allows.
            rate * (SEGMENT_MS + 2000) + AUDIO_KBPS * SEGMENT_MS
        } else {
            // A segment can exceed this briefly, but the encoder's rate limit
            // evens it out.
            (rate + AUDIO_KBPS) * SEGMENT_MS
        };
        // A tenth to spare for the container.
        Some((kbits / 8 * 11 / 10).next_multiple_of(188))
    }
    fn mode(&self) -> VideoMode {
        self.settings.mode
    }
    fn segments(&self) -> u64 {
        self.duration_ms.div_ceil(self.settings.segment_ms())
    }

    fn playlist(&self) -> String {
        if let Some(presentation) = &self.presentation {
            return presentation.manifest.clone();
        }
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

    fn rendition(&self, kind: SegmentKind) -> Option<String> {
        self.output()
            .hls_fmp4
            .then(|| dash::rendition(kind, self.duration_ms, self.settings.segment_ms()))
    }

    fn initialization(&self, kind: SegmentKind) -> Option<&[u8]> {
        if let Some(head) = &self.mp4_head {
            return Some(head);
        }
        let dash = self.presentation.as_ref()?;
        Some(match kind {
            SegmentKind::Video => &dash.video_init,
            SegmentKind::Audio => &dash.audio_init,
        })
    }

    fn fallback(&self) -> Option<Arc<dyn Video>> {
        if !self.settings.fragmented() {
            return None;
        }
        tracing::warn!("Chromecast could not start 4K60, retrying in 1080p60 HLS");
        Some(Arc::new(Self {
            trace: self.trace.clone(),
            segment_timeout: self.segment_timeout,
            settings: Display {
                quality: Quality::FullHd60,
                ..self.settings
            },
            duration_ms: self.duration_ms,
            input: self.input.clone(),
            keep: self.keep.clone(),
            backend: self.backend.clone(),
            assets: self.assets.clone(),
            cover: self.cover.clone(),
            moved: false.into(),
            batches: Mutex::default(),
            presentation: None,
            mp4_head: None,
        }))
    }

    fn fragment(
        &self,
        index: u64,
        kind: SegmentKind,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<u8>>> + Send + '_>> {
        Box::pin(async move {
            // Time the receiver's wait, including contention with other requests.
            // Priming goes straight to fetch and isn't playback starvation.
            let start = std::time::Instant::now();
            let result = self.fetch(index, kind).await;
            let wait_ms = start.elapsed().as_millis();
            let segment_ms = self.settings.segment_ms();
            if wait_ms >= u128::from(segment_ms) {
                tracing::warn!(
                    index, ?kind, wait_ms, segment_ms, encoder = ?self.backend,
                    quality = ?self.settings.quality, glow = ?self.settings.glow,
                    "Slow Cast video segment"
                );
            }
            result
        })
    }
}

#[cfg(test)]
mod tests;
