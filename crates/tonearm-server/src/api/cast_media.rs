//! A renderer can fetch exactly the current track. Original files and prepared
//! CUE cuts both support HEAD and byte ranges.
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path as Param, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use sqlx::SqlitePool;
use tempfile::NamedTempFile;
use tokio::sync::Mutex;
use tonearm_cast::upnp::{AudioOutput, Format, Limits, Policy};
use tonearm_cast::{Fetch, GainContext, SegmentKind, Video};
use tonearm_core::loudness::{AppliedGain, GainSource, Normalization, NormalizationMode};
use tower::ServiceExt;
use tower_http::services::ServeFile;
use utoipa::ToSchema;

use super::providers::{library as remote, receiver};
use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};

#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
struct Source {
    id: i64,
    title: String,
    artist: String,
    album: String,
    artwork_id: Option<i64>,
    path: String,
    mtime: i64,
    size: i64,
    duration_ms: i64,
    start_ms: i64,
    end_ms: Option<i64>,
    cut: bool,
    codec: String,
    chromecast: bool,
    #[sqlx(skip)]
    gain: Option<AppliedGain>,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    channels: Option<i64>,
}
impl Source {
    fn plan(&self, policy: &Policy) -> (String, AudioOutput) {
        let mime = tonearm_cast::representation::original_mime(Path::new(&self.path));
        let rate = self.sample_rate.and_then(|n| u32::try_from(n).ok());
        let bits = self.bit_depth.and_then(|n| u8::try_from(n).ok());
        let channels = self.channels.and_then(|n| u8::try_from(n).ok());
        let original = AudioOutput {
            normalization: None,
            codec: self.codec.clone(),
            sample_rate: rate,
            bit_depth: bits,
            channels,
            converted: false,
        };
        let limits = policy.limits;
        let format = if self.gain.is_some() && limits.format == Format::Original {
            // With a gain requested, negotiate an encodable representation.
            let mut adjusted = policy.clone();
            adjusted.limits.format = Format::Auto;
            adjusted.fallback()
        } else {
            policy.fallback()
        };
        let beyond = rate.zip(limits.max_rate).is_some_and(|(r, max)| r > max)
            || bits
                .zip(policy.max_depth_for(&mime))
                .is_some_and(|(d, max)| d > max)
            || channels.is_some_and(|c| c > policy.channel_limit(&mime));
        let convert = tonearm_cast::representation::needs_conversion(
            Path::new(&self.path),
            &self.codec,
            self.sample_rate,
            self.channels,
            self.cut,
            self.chromecast,
        );
        let compatible = match limits.format {
            Format::Original => channels.is_none_or(|c| c <= policy.channel_limit(&mime)),
            Format::Auto => policy.supports(&mime) && !beyond,
            Format::Flac => mime == "audio/flac" && !beyond,
            Format::Wav => mime == "audio/wav" && !beyond,
            Format::Mp3 => mime == "audio/mpeg" && !beyond,
        };
        if (self.gain.is_none() || format == Format::Original)
            && !convert
            && (compatible || format == Format::Original && !beyond)
        {
            return (policy.mime_for(&mime), original);
        }
        let (codec, mime) = match format {
            Format::Mp3 => ("MP3", "audio/mpeg"),
            Format::Wav => ("PCM", "audio/wav"),
            _ => ("FLAC", "audio/flac"),
        };
        let mp3 = format == Format::Mp3;
        let dsd = self.codec.eq_ignore_ascii_case("DSD") || rate.is_some_and(|r| r > 768_000);
        let max_rate = if self.chromecast && rate.is_some_and(|r| r > 96_000) {
            48000
        } else {
            limits
                .max_rate
                .unwrap_or(if dsd { 88200 } else { u32::MAX })
        }
        .min(if mp3 { 48000 } else { u32::MAX });
        let sample_rate = if dsd {
            Some(max_rate.min(176_400))
        } else {
            rate.map(|r| r.min(max_rate))
        };
        let bit_depth = (!mp3).then(|| {
            let bits = if dsd { 24 } else { bits.unwrap_or(24) };
            if bits.min(policy.max_depth_for(mime).unwrap_or(24)) <= 16 {
                16
            } else {
                24
            }
        });
        (
            policy.mime_for(mime),
            AudioOutput {
                normalization: self.gain,
                codec: codec.into(),
                sample_rate,
                bit_depth,
                channels: channels.map(|c| {
                    if self.chromecast || mp3 {
                        c.min(2)
                    } else {
                        c.min(policy.channel_limit(mime))
                    }
                }),
                converted: true,
            },
        )
    }

    fn encode(output: &AudioOutput, cmd: &mut tokio::process::Command) {
        if let Some(rate) = output.sample_rate {
            cmd.arg("-ar").arg(rate.to_string());
        }
        if let Some(channels) = output.channels {
            cmd.arg("-ac").arg(channels.to_string());
        }
        cmd.args(["-map", "0:a:0", "-map_metadata", "-1"]);
        if let Some(gain) = output.normalization {
            cmd.arg("-af")
                .arg(format!("volume={:.3}dB:precision=double", gain.db()));
        }
        match output.codec.as_str() {
            "PCM" => cmd.args([
                "-c:a",
                if output.bit_depth == Some(16) {
                    "pcm_s16le"
                } else {
                    "pcm_s24le"
                },
                "-f",
                "wav",
            ]),
            "MP3" => cmd.args(["-c:a", "libmp3lame", "-b:a", "320k", "-f", "mp3"]),
            _ => cmd.args([
                "-c:a",
                "flac",
                "-sample_fmt",
                if output.bit_depth == Some(16) {
                    "s16"
                } else {
                    "s32"
                },
                "-bits_per_raw_sample",
                if output.bit_depth == Some(16) {
                    "16"
                } else {
                    "24"
                },
                "-f",
                "flac",
            ]),
        };
    }
}

type CacheEntry = (Source, AudioOutput, Arc<NamedTempFile>);
#[derive(Debug, Default)]
pub struct MediaCache(Mutex<VecDeque<CacheEntry>>, receiver::Inputs);
pub(super) enum Ready {
    File(Prepared),
    Live(Description),
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Description {
    pub live: bool,
    pub audio: AudioOutput,
    pub title: String,
    pub mime: String,
    pub duration_ms: u64,
    #[serde(flatten)]
    pub metadata: tonearm_cast::CastMetadata,
}

#[derive(Debug)]
pub(super) struct Prepared {
    pub(super) ambient: Option<Arc<tonearm_core::ambient::Mix>>,
    pub description: Description,
    pub(super) path: PathBuf,
    pub(super) keep: Option<Arc<NamedTempFile>>,
}

impl tonearm_cast::AudioFile for Prepared {
    fn path(&self) -> &Path {
        &self.path
    }
    fn mime(&self) -> &str {
        &self.description.mime
    }
    fn converted(&self) -> bool {
        self.description.audio.converted
    }
}

fn generated_format(
    mix: &tonearm_core::ambient::Mix,
    policy: &Policy,
    chromecast: bool,
) -> (tonearm_core::ambient::Format, u8) {
    mix.receiver_stream(
        policy.limits.max_rate,
        policy.max_depth_for("audio/wav"),
        chromecast,
        policy.wav_channels(),
    )
}

fn generated(
    t: super::dto::Track,
    mix: Arc<tonearm_core::ambient::Mix>,
    policy: &Policy,
    chromecast: bool,
) -> Ready {
    let (format, channels) = generated_format(&mix, policy, chromecast);
    Ready::File(Prepared {
        path: PathBuf::new(),
        keep: None,
        description: Description {
            live: false,
            title: t.title,
            duration_ms: mix.duration_ms(),
            mime: "audio/wav".into(),
            audio: AudioOutput {
                normalization: None,
                codec: "PCM".into(),
                sample_rate: Some(format.sample_rate),
                bit_depth: Some(format.bit_depth),
                channels: Some(channels),
                converted: channels != mix.channels(),
            },
            metadata: tonearm_cast::CastMetadata {
                artist: t.artist.name,
                album: t.album.name,
                artwork_id: None,
            },
        },
        ambient: Some(mix),
    })
}

impl MediaCache {
    pub(super) async fn staged(&self, id: i64) -> Option<Arc<receiver::File>> {
        self.1.staged(id).await
    }

    pub(super) async fn prepare(
        &self,
        ctx: &remote::Context,
        user: Option<i64>,
        id: i64,
        chromecast: bool,
        policy: &Policy,
        gain: Option<AppliedGain>,
    ) -> ApiResult<Ready> {
        let db = &ctx.db;
        if tonearm_core::is_provider_id(id) {
            // None only on the shared receiver host, after queue admission.
            let shared = user.is_none();
            let user = match user {
                Some(u) => u,
                None => remote::queue_owner(db, id).await?,
            };
            let mut t = remote::track(db, user, id).await?;
            if t.provider.as_ref().is_some_and(|r| r.live) {
                let res = remote::stream(ctx, user, id, &axum::http::HeaderMap::new()).await?;
                let mime = res.headers()[header::CONTENT_TYPE]
                    .to_str()
                    .unwrap_or("audio/mpeg")
                    .to_owned();
                return Ok(Ready::Live(Description {
                    live: true,
                    title: t.title,
                    duration_ms: 0,
                    audio: AudioOutput {
                        normalization: None,
                        codec: if mime == "audio/mpeg" { "MP3" } else { "AAC" }.into(),
                        sample_rate: None,
                        bit_depth: None,
                        channels: None,
                        converted: false,
                    },
                    metadata: tonearm_cast::CastMetadata {
                        artist: t.artist.name,
                        album: t.album.name,
                        artwork_id: t.artwork_id,
                    },
                    mime,
                }));
            }
            if let Some(reference) = t.provider.as_mut().filter(|r| r.provider == "ambient") {
                if !shared {
                    remote::queue_owner(db, id).await?;
                }
                let mix = reference.ambient.take().ok_or(ApiError::NotFound("mix"))?;
                return Ok(generated(t, mix.into(), policy, chromecast));
            }
            let input = self.1.get(ctx, user, id).await?;
            let row = Source {
                gain: None,
                id,
                title: t.title,
                artist: t.artist.name,
                album: t.album.name,
                artwork_id: t.artwork_id,
                path: input.temp.path().to_string_lossy().into_owned(),
                mtime: 0,
                size: input.size,
                duration_ms: t.duration_ms,
                start_ms: 0,
                end_ms: None,
                cut: false,
                codec: t.format.codec,
                chromecast,
                sample_rate: input.rate,
                bit_depth: None,
                channels: Some(2),
            };
            return self
                .prepare_file(row, policy, Some(input.temp.clone()))
                .await
                .map(Ready::File);
        }
        let mut row:Source=sqlx::query_as(
            "SELECT t.id,t.title,ar.name AS artist,al.title AS album,al.artwork_id,
                    f.path,f.mtime,f.size,t.duration_ms,t.start_ms,t.end_ms,
                    t.cue_file_id IS NOT NULL AS cut,t.codec,t.sample_rate,t.bit_depth,t.channels,? AS chromecast
             FROM tracks t JOIN files f ON f.id=t.file_id
             JOIN artists ar ON ar.id=t.artist_id JOIN albums al ON al.id=t.album_id WHERE t.id=?")
            .bind(chromecast).bind(id).fetch_optional(db).await?.ok_or(ApiError::NotFound("track"))?;
        if !row.codec.eq_ignore_ascii_case("DSD") && row.sample_rate.is_none_or(|r| r <= 768_000) {
            row.gain = gain;
        }
        if !tokio::fs::metadata(&row.path)
            .await
            .is_ok_and(|m| m.is_file())
        {
            return Err(ApiError::NotFound("audio file"));
        }
        self.prepare_file(row, policy, None).await.map(Ready::File)
    }

    async fn prepare_file(
        &self,
        row: Source,
        policy: &Policy,
        keep: Option<Arc<NamedTempFile>>,
    ) -> ApiResult<Prepared> {
        let (mime, audio) = row.plan(policy);
        let description = Description {
            live: false,
            audio,
            title: row.title.clone(),
            mime,
            duration_ms: u64::try_from(row.duration_ms).unwrap_or_default(),
            metadata: tonearm_cast::CastMetadata {
                artist: row.artist.clone(),
                album: row.album.clone(),
                artwork_id: row.artwork_id,
            },
        };
        if !description.audio.converted {
            return Ok(Prepared {
                ambient: None,
                description,
                path: row.path.into(),
                keep,
            });
        }
        // Serialize preparation so simultaneous HEAD/Range requests share the same cut.
        let mut cache = self.0.lock().await;
        let file = if let Some((_, _, file)) = cache
            .iter()
            .find(|(key, output, _)| key == &row && output == &description.audio)
        {
            file.clone()
        } else {
            let file = Arc::new(NamedTempFile::new()?);
            let mut cmd = tokio::process::Command::new("ffmpeg");
            cmd.kill_on_drop(true)
                .args(["-nostdin", "-v", "error", "-y"]);
            if row.start_ms > 0 {
                cmd.arg("-ss").arg(format!("{}ms", row.start_ms));
            }
            cmd.arg("-i").arg(&row.path);
            if let Some(end) = row.end_ms {
                cmd.arg("-t")
                    .arg(format!("{}ms", end.saturating_sub(row.start_ms)));
            }
            Source::encode(&description.audio, &mut cmd);
            cmd.arg(file.path())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let status = tokio::time::timeout(Duration::from_secs(120), cmd.status())
                .await
                .map_err(|_| ApiError::BadRequest("Preparing the track took too long.".into()))?
                .map_err(|_| {
                    ApiError::BadRequest(
                        "This track needs ffmpeg on the server to prepare a compatible file."
                            .into(),
                    )
                })?;
            if !status.success() {
                return Err(ApiError::BadRequest(
                    "ffmpeg could not prepare this track.".into(),
                ));
            }
            if cache.len() >= 8 {
                cache.pop_front();
            }
            cache.push_back((row, description.audio.clone(), file.clone()));
            file
        };
        Ok(Prepared {
            ambient: None,
            description,
            path: file.path().into(),
            keep: Some(file),
        })
    }
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
pub struct Profile {
    /// Opaque direct-relay plan. Valid only for its owner and first track.
    mix: Option<String>,
    #[serde(default)]
    chromecast: bool,
    #[serde(rename = "maxRate")]
    max_rate: Option<u32>,
    #[serde(rename = "maxDepth")]
    max_depth: Option<u8>,
    #[serde(rename = "maxChannels")]
    max_channels: Option<u8>,
    #[serde(rename = "wavChannels")]
    wav_channels: Option<u8>,
    #[serde(default)]
    stereo: bool,
    #[serde(default)]
    sonos: bool,
    accepts: Option<String>,
    /// Per-load preferences from a direct app. Shared receivers use their saved profile.
    #[serde(default)]
    mode: NormalizationMode,
    #[serde(default)]
    source: GainSource,
    target: Option<i16>,
    protect: Option<bool>,
    previous: Option<i64>,
    next: Option<i64>,
    /// Direct range requests pin the decision from the description.
    #[serde(rename = "gainMilliDb")]
    gain_milli_db: Option<i32>,
    limited: Option<bool>,
}
impl Profile {
    fn policy(&self) -> ApiResult<Policy> {
        let limits = Limits {
            max_rate: self.max_rate,
            max_depth: self.max_depth,
            max_channels: self.max_channels,
            ..Limits::default()
        };
        if !limits.valid()
            || !matches!(self.wav_channels, None | Some(2 | 6 | 8))
            || self.accepts.as_ref().is_some_and(|s| s.len() > 4096)
        {
            return Err(ApiError::BadRequest(
                "Invalid receiver audio profile.".into(),
            ));
        }
        if self.chromecast {
            return Ok(Policy::default());
        }
        let accepts = self
            .accepts
            .iter()
            .flat_map(|s| s.split(','))
            .take(100)
            .map(str::to_owned)
            .collect();
        Ok(Policy {
            limits,
            stereo: self.stereo,
            sonos: self.sonos,
            wav_channels: self.wav_channels,
            accepts,
        })
    }
}

pub(super) async fn gain(
    db: &SqlitePool,
    id: i64,
    settings: Normalization,
    context: GainContext,
) -> ApiResult<Option<AppliedGain>> {
    let neighbors = match context {
        GainContext::Queue(neighbors) => neighbors,
        GainContext::Retry(value) => return Ok(value),
    };
    if !settings.enabled() || tonearm_core::is_provider_id(id) {
        return Ok(None);
    }
    let track = super::library::load_track(db, id).await?;
    let track = super::library::track_dto(track, false);
    let album_run: bool = if settings.mode == NormalizationMode::Auto {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM tracks WHERE album_id=? AND id!=? AND id IN (?,?))",
        )
        .bind(track.album.id)
        .bind(id)
        .bind(neighbors[0])
        .bind(neighbors[1])
        .fetch_one(db)
        .await?
    } else {
        false
    };
    Ok(settings.resolve(track.loudness, track.replay_gain, album_run))
}

impl Profile {
    fn preferences(&self) -> Normalization {
        Normalization {
            mode: self.mode,
            source: self.source,
            target_lufs: self.target.unwrap_or(-18),
            peak_protection: self.protect.unwrap_or(true),
        }
        .clamped()
    }

    fn pinned(&self) -> ApiResult<Option<AppliedGain>> {
        let Some(gain_milli_db) = self.gain_milli_db else {
            return Ok(None);
        };
        if !(-80_000..=12_000).contains(&gain_milli_db)
            || !matches!(
                self.mode,
                NormalizationMode::Track | NormalizationMode::Album
            )
        {
            return Err(ApiError::BadRequest("Invalid receiver gain.".into()));
        }
        Ok((gain_milli_db != 0).then_some(AppliedGain {
            mode: self.mode,
            source: self.source,
            gain_milli_db,
            peak_limited: self.limited.unwrap_or(false),
        }))
    }
}

/// Metadata and actual representation that a direct sender will relay.
#[utoipa::path(get,path="/cast/tracks/{id}",tag="casting",params(("id"=i64,Path),Profile),responses((status=200,body=Description)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn description(
    State(s): State<AppState>,
    p: Principal,
    Param(id): Param<i64>,
    axum::extract::Query(profile): axum::extract::Query<Profile>,
) -> ApiResult<Json<Description>> {
    p.require(Scope::Stream)?;
    let level = match profile.pinned()? {
        Some(gain) => Some(gain),
        None => {
            gain(
                &s.db,
                id,
                profile.preferences(),
                GainContext::Queue([profile.previous, profile.next]),
            )
            .await?
        }
    };
    let ready = s
        .casting
        .cache
        .prepare(
            &remote::Context::from(&s),
            Some(p.user_id),
            id,
            profile.chromecast,
            &profile.policy()?,
            level,
        )
        .await?;
    Ok(Json(match ready {
        Ready::File(file) => file.description,
        Ready::Live(desc) => desc,
    }))
}

async fn serve(
    s: &AppState,
    user: i64,
    id: i64,
    profile: Profile,
    req: Request,
) -> ApiResult<Response> {
    let ctx = remote::Context::from(s);
    if tonearm_core::is_provider_id(id) {
        let item = remote::track(&s.db, user, id)
            .await?
            .provider
            .ok_or(ApiError::NotFound("track"))?;
        if item.live {
            // Probing live audio here would open the upstream connection twice.
            return remote::stream(&ctx, user, id, req.headers()).await;
        }
        if item.provider == "ambient" {
            // Reuse the owner-scoped snapshot already read for this range.
            // Recheck the provider in case it was disabled after preparation.
            remote::queue_owner(&s.db, id).await?;
            let mix = item.ambient.as_deref().ok_or(ApiError::NotFound("mix"))?;
            let (format, channels) = generated_format(mix, &profile.policy()?, profile.chromecast);
            return super::providers::ambient::stream(
                &s.providers,
                user,
                mix,
                format,
                channels,
                req.headers(),
            );
        }
    }
    let file = s
        .casting
        .cache
        .prepare(
            &ctx,
            Some(user),
            id,
            profile.chromecast,
            &profile.policy()?,
            profile.pinned()?,
        )
        .await?;
    let Ready::File(file) = file else {
        return Err(ApiError::NotFound("track"));
    };
    serve_file(&file, req).await
}

/// Only a kiosk's current server-library item. Reuse receiver preparation
/// so a CUE cut cannot expose the remainder of the source file.
pub(super) async fn kiosk_file(s: &AppState, id: i64, req: Request) -> ApiResult<Response> {
    if tonearm_core::is_provider_id(id) {
        return Err(ApiError::Forbidden);
    }
    let ctx = remote::Context::from(s);
    let Ready::File(file) = s
        .casting
        .cache
        .prepare(&ctx, None, id, true, &Policy::default(), None)
        .await?
    else {
        return Err(ApiError::NotFound("track"));
    };
    serve_file(&file, req).await
}

async fn serve_file(file: &dyn tonearm_cast::AudioFile, req: Request) -> ApiResult<Response> {
    let Ok(response) = ServeFile::new(file.path()).oneshot(req).await;
    let mut res = response.map(Body::new);
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(file.mime()).map_err(|e| ApiError::Internal(e.to_string()))?,
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, no-transform"),
    );
    h.insert(
        "transfermode.dlna.org",
        HeaderValue::from_static("Streaming"),
    );
    h.insert(
        "contentfeatures.dlna.org",
        HeaderValue::from_static(if file.converted() {
            "DLNA.ORG_OP=01;DLNA.ORG_CI=1;DLNA.ORG_FLAGS=01700000000000000000000000000000"
        } else {
            "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000"
        }),
    );
    Ok(res)
}

/// Range-capable audio for an authenticated native relay.
#[utoipa::path(get,path="/cast/tracks/{id}/audio",tag="casting",params(("id"=i64,Path),Profile),responses((status=200),(status=206)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn direct(
    State(s): State<AppState>,
    p: Principal,
    Param(id): Param<i64>,
    axum::extract::Query(profile): axum::extract::Query<Profile>,
    req: Request,
) -> ApiResult<Response> {
    p.require(Scope::Stream)?;
    if let Some(key) = profile.mix.as_deref() {
        let program = s.casting.mixes.lookup(p.user_id, id, key)?;
        return Ok(tonearm_cast::blend::serve(
            program,
            req.method(),
            req.headers(),
            "audio/wav",
        ));
    }
    serve(&s, p.user_id, id, profile, req).await
}

pub async fn granted(
    State(s): State<AppState>,
    Param(key): Param<String>,
    req: Request,
) -> ApiResult<Response> {
    let grants = &s.casting.grants;
    let provider = if let Some(id) = grants
        .lookup(&key)
        .filter(|id| tonearm_core::is_provider_id(*id))
    {
        Some((id, remote::queue_owner(&s.db, id).await?))
    } else {
        None
    };
    if req.method() == axum::http::Method::GET {
        s.casting.grants.fetched(&key, Fetch::Audio);
    }
    let mut res = if let Some(tonearm_cast::blend::Delivery::Local(program)) = grants.program(&key)
    {
        let (_, policy) = grants
            .relay_profile(&key)
            .ok_or(ApiError::NotFound("cast stream"))?;
        tonearm_cast::blend::serve(
            program,
            req.method(),
            req.headers(),
            &policy.mime_for("audio/wav"),
        )
    } else if let Some(file) = grants.file(&key) {
        serve_file(file.as_ref(), req).await?
    } else {
        let (id, user) = provider.ok_or(ApiError::NotFound("cast stream"))?;
        let audio = grants
            .audio(&key)
            .ok_or(ApiError::NotFound("cast stream"))?;
        remote::stream_as(
            &remote::Context::from(&s),
            user,
            id,
            req.headers(),
            Some(&audio),
        )
        .await?
    };
    cors(&mut res);
    Ok(res)
}

fn private_display(mut res: Response) -> Response {
    cors(&mut res);
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    res
}

pub async fn cover(State(s): State<AppState>, Param(key): Param<String>) -> ApiResult<Response> {
    let id = s
        .casting
        .grants
        .cover(&key)
        .ok_or(ApiError::NotFound("cast artwork"))?;
    let jpeg = if tonearm_core::is_provider_id(id) {
        let track = s
            .casting
            .grants
            .lookup(&key)
            .ok_or(ApiError::NotFound("cast stream"))?;
        let user = remote::queue_owner(&s.db, track).await?;
        remote::artwork(&remote::Context::from(&s), user, id, Some(1024)).await?
    } else {
        artwork(&s.db, &s.artwork, id).await?
    };
    Ok(private_display(
        ([(header::CONTENT_TYPE, "image/jpeg")], jpeg).into_response(),
    ))
}

pub(super) async fn artwork(
    db: &SqlitePool,
    store: &crate::ArtworkStore,
    id: i64,
) -> ApiResult<Vec<u8>> {
    let hash: String = sqlx::query_scalar("SELECT hash FROM artwork WHERE id=?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound("artwork"))?;
    store.read(&hash, Some(1024)).await
}

/// Public only for the lifetime of this track's random grant. Never use a
/// receiver-provided filename as a path on the server.
pub async fn video(
    State(s): State<AppState>,
    Param((key, file)): Param<(String, String)>,
    req: Request,
) -> ApiResult<Response> {
    if let Some(id) = s
        .casting
        .grants
        .lookup(&key)
        .filter(|id| tonearm_core::is_provider_id(*id))
    {
        remote::queue_owner(&s.db, id).await?;
    }
    let video = s
        .casting
        .grants
        .video(&key)
        .ok_or(ApiError::NotFound("cast video"))?;
    let res = if let Some(delivery) = video.output().delivery {
        if file != delivery.file() {
            return Err(ApiError::NotFound("cast video"));
        }
        super::cast_video::dlna::response(&video, delivery, &req)?
    } else if video.output().dash || video.output().hls_fmp4 {
        fragmented_response(video.as_ref(), &file, req.headers().get(header::RANGE)).await?
    } else if file == "index.m3u8" {
        (
            [(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")],
            video.playlist(),
        )
            .into_response()
    } else {
        let index = file
            .strip_suffix(".ts")
            .and_then(|n| n.parse::<u64>().ok())
            .filter(|&n| file == format!("{n}.ts") && n < video.segments())
            .ok_or(ApiError::NotFound("video segment"))?;
        let bytes = video.segment(index).await.map_err(ApiError::Internal)?;
        ([(header::CONTENT_TYPE, "video/mp2t")], bytes).into_response()
    };
    if req.method() == axum::http::Method::GET && res.status().is_success() {
        let part = match file.as_str() {
            "manifest.mpd" | "master.m3u8" | "index.m3u8" | "audio.m3u8" | "video.m3u8" => {
                Fetch::Playlist
            }
            "audio.mp4" | "video.mp4" => Fetch::Initialization,
            name if name.starts_with("audio-") => Fetch::Audio,
            _ => Fetch::Video,
        };
        s.casting.grants.fetched(&key, part);
    }
    Ok(private_display(res))
}

async fn fragmented_response(
    video: &dyn Video,
    file: &str,
    range: Option<&HeaderValue>,
) -> ApiResult<Response> {
    if video.output().hls_fmp4
        && let Some(playlist) = (match file {
            "master.m3u8" => Some(video.playlist()),
            "video.m3u8" => video.rendition(SegmentKind::Video),
            "audio.m3u8" => video.rendition(SegmentKind::Audio),
            _ => None,
        })
    {
        return Ok((
            [(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")],
            playlist,
        )
            .into_response());
    }
    if video.output().dash && file == "manifest.mpd" {
        return Ok((
            [(header::CONTENT_TYPE, "application/dash+xml")],
            video.playlist(),
        )
            .into_response());
    }
    let (kind, mime, suffix) = if let Some(suffix) = file.strip_prefix("video") {
        (SegmentKind::Video, "video/mp4", suffix)
    } else if let Some(suffix) = file.strip_prefix("audio") {
        (SegmentKind::Audio, "audio/mp4", suffix)
    } else {
        return Err(ApiError::NotFound("cast video"));
    };
    let bytes = if suffix == ".mp4" {
        video
            .initialization(kind)
            .ok_or(ApiError::NotFound("Cast initialization"))?
            .to_vec()
    } else {
        let number = suffix
            .strip_prefix('-')
            .and_then(|s| s.strip_suffix(".m4s"))
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&n| (1..=video.segments()).contains(&n) && suffix == format!("-{n}.m4s"))
            .ok_or(ApiError::NotFound("Cast fragment"))?;
        video
            .fragment(number - 1, kind)
            .await
            .map_err(ApiError::Internal)?
    };
    Ok(fragment_response(range, mime, bytes))
}

// A receiver can probe the MP4 initialization or resume a single fragment
// with a byte range. Never apply the offset to the rest of the track.
fn fragment_response(range: Option<&HeaderValue>, mime: &'static str, bytes: Vec<u8>) -> Response {
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::ACCEPT_RANGES, "bytes"),
    ];
    let Some(range) = range else {
        return (headers, bytes).into_response();
    };
    let len = bytes.len() as u64;
    let ranges = range
        .to_str()
        .ok()
        .and_then(|s| http_range_header::parse_range_header(s).ok())
        .and_then(|r| r.validate(len).ok());
    let Some([span]) = ranges.as_deref() else {
        return (
            StatusCode::RANGE_NOT_SATISFIABLE,
            headers,
            [(header::CONTENT_RANGE, format!("bytes */{len}"))],
        )
            .into_response();
    };
    let start = usize::try_from(*span.start()).expect("validated fragment start");
    let end = usize::try_from(*span.end()).expect("validated fragment end");
    let part = axum::body::Bytes::from(bytes).slice(start..=end);
    (
        StatusCode::PARTIAL_CONTENT,
        headers,
        [(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"))],
        part,
    )
        .into_response()
}

fn cors(res: &mut Response) {
    let h = res.headers_mut();
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, HEAD, OPTIONS"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static(
            "Range, Content-Type, getcontentFeatures.dlna.org, transferMode.dlna.org",
        ),
    );
    h.insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("Accept-Ranges, Content-Length, Content-Range"),
    );
}

pub async fn preflight() -> Response {
    let mut res = StatusCode::NO_CONTENT.into_response();
    cors(&mut res);
    res
}
