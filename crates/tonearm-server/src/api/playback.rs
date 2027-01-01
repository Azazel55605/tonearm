//! What apps are playing: they report it, admins see it as **Now streaming**.
//!
//! Apps read ahead, so stream requests alone don't show who is listening.
//! Instead each app reports its state when the track or state changes and
//! every few seconds while playing. Reports live in memory and expire.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tonearm_core::diagnostics::{Metric, Sample};
use utoipa::ToSchema;

use super::library::{track_dto, track_row};
use crate::AppState;
use crate::auth::{Principal, Role, Scope};
use crate::error::{ApiError, ApiResult, ErrorBody};

/// A playing stream is shown this long after its last report.
const PLAYING_TTL: Duration = Duration::from_secs(45);
/// A paused one this long.
const PAUSED_TTL: Duration = Duration::from_mins(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum PlayState {
    Playing,
    Paused,
    Stopped,
}

/// Representation used for browser audio. Existing clients send no format.
#[derive(Debug, Deserialize, Clone, Copy, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Representation {
    Original,
    Flac,
    Mp3,
}

/// Sent by an app.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackReport {
    pub trace_id: Option<String>,
    pub track_id: i64,
    pub position_ms: u64,
    pub state: PlayState,
    /// The app, e.g. `Tonearm for Linux`.
    pub app: Option<String>,
    /// The device's name, e.g. its host name.
    pub device: Option<String>,
    /// The output device, e.g. `USB DAC (direct)`.
    pub output: Option<String>,
    /// The overall Signal Path status the app shows.
    pub signal_path: Option<String>,
    pub format: Option<Representation>,
}

#[derive(Debug, Clone)]
struct Entry {
    /// A new admin control handle after each stop or expiry.
    id: String,
    trace_id: Option<String>,
    user_id: i64,
    user: String,
    app: String,
    device: String,
    address: Option<IpAddr>,
    track_id: i64,
    position_ms: u64,
    state: PlayState,
    format: Option<Representation>,
    output: Option<String>,
    signal_path: Option<String>,
    at: Instant,
    /// What an admin asked this app to do, delivered with its next report.
    pending: Option<RemoteCommand>,
}

/// Something an admin asks a listening app to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum RemoteCommand {
    Pause,
    Stop,
}

/// The server's answer to a report.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportReply {
    /// Do this now, if set.
    pub command: Option<RemoteCommand>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreamCommand {
    pub command: RemoteCommand,
}

/// Each login can have multiple instances. Older reporters without a trace
/// include the display name (a random per-tab name for the browser player).
#[derive(Debug, Eq, Hash, PartialEq)]
struct StreamKey {
    login: [u8; 32],
    instance: String,
}

#[derive(Debug, Default)]
pub struct Streams(Mutex<HashMap<StreamKey, Entry>>);

impl Streams {
    /// Expire abandoned reports before *any* access, including command
    /// delivery when the admin page hasn't been open to poll the list.
    fn active(&self) -> MutexGuard<'_, HashMap<StreamKey, Entry>> {
        let mut map = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.retain(|_, e| {
            e.at.elapsed()
                < match e.state {
                    PlayState::Playing => PLAYING_TTL,
                    _ => PAUSED_TTL,
                }
        });
        map
    }

    fn live(&self) -> Vec<Entry> {
        let mut v: Vec<_> = self.active().values().cloned().collect();
        v.sort_by(|a, b| (&a.user, &a.device, &a.id).cmp(&(&b.user, &b.device, &b.id)));
        v
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreamClient {
    pub app: String,
    pub device: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreamTrack {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
    pub duration_sec: f64,
}

/// How the server delivers the audio. A zero bitrate means unknown or variable.
#[derive(Debug, Serialize, ToSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Delivery {
    Original {
        format: String,
        bitrate_kbps: i64,
    },
    Transcoded {
        from: String,
        to: String,
        bitrate_kbps: i64,
        reason: String,
    },
}

/// One listener, in the shape the design system's Now streaming view takes.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreamSession {
    pub trace_id: Option<String>,
    pub id: String,
    pub user: String,
    pub client: StreamClient,
    /// `local` for private network addresses, otherwise `remote`.
    pub network: String,
    /// Shown to admins only.
    pub address: Option<String>,
    pub track: StreamTrack,
    pub position_sec: f64,
    pub state: PlayState,
    pub delivery: Delivery,
    /// Status of the Transport stage as the server sees it.
    pub transport: String,
    pub output: Option<String>,
    /// The overall Signal Path status reported by the app.
    pub signal_path: Option<String>,
}

fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => {
            v.is_loopback()
                || v.is_unique_local()
                || v.is_unicast_link_local()
                || v.to_ipv4_mapped()
                    .is_some_and(|m| m.is_private() || m.is_loopback())
        }
    }
}

fn clip(s: Option<String>, max: usize) -> Option<String> {
    s.map(|v| v.trim().chars().take(max).collect::<String>())
        .filter(|v| !v.is_empty())
}

/// Reports what this app is playing. Send it when the track or state changes
/// and every few seconds while playing; `stopped` removes the entry. The
/// reply carries a command when an admin stopped or paused this stream.
#[utoipa::path(post, path = "/playback", tag = "playback", request_body = PlaybackReport,
    responses((status = 200, body = ReportReply), (status = 404, body = ErrorBody)),
    security(("bearer" = ["stream"]), ("cookie" = [])))]
pub async fn report(
    State(state): State<AppState>,
    p: Principal,
    connect: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(body): Json<PlaybackReport>,
) -> ApiResult<Json<ReportReply>> {
    p.require(Scope::Stream)?;
    // Unknown tracks are refused so the list only shows real music.
    if tonearm_core::is_provider_id(body.track_id) {
        super::providers::library::track(&state.db, p.user_id, body.track_id).await?;
    } else {
        track_row(&state, body.track_id).await?;
    }
    let trace_id = body
        .trace_id
        .filter(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    if let Some(id) = &trace_id {
        let trace = state.casting.diagnostics.trace(id.clone());
        trace.record(
            match body.state {
                PlayState::Playing => Metric::Playing,
                PlayState::Paused => Metric::Paused,
                PlayState::Stopped => Metric::Stopped,
            },
            0,
        );
        // The timeline folds repeated state markers, but each progress report
        // is a separate point on the playhead chart.
        if body.state != PlayState::Stopped {
            trace.record(Metric::PositionMs, body.position_ms);
        }
    }
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let device = clip(body.device, 80).unwrap_or_else(|| "Unknown device".into());
    let key = StreamKey {
        login: p.login_key,
        instance: trace_id
            .clone()
            .unwrap_or_else(|| format!("legacy:{device}")),
    };
    let mut map = state.streams.active();
    let previous = map.get(&key);
    let command = previous.and_then(|e| e.pending);
    if body.state == PlayState::Stopped || command == Some(RemoteCommand::Stop) {
        map.remove(&key);
    } else {
        let id = match previous {
            Some(entry) => entry.id.clone(),
            None => tonearm_cast::connect::incarnation().map_err(ApiError::Internal)?,
        };
        map.insert(
            key,
            Entry {
                id,
                trace_id,
                user_id: p.user_id,
                user: p.username.clone(),
                app: clip(body.app, 80)
                    .or_else(|| clip(user_agent, 80))
                    .unwrap_or_else(|| "Unknown app".into()),
                device,
                address: connect.map(|Extension(ConnectInfo(a))| a.ip()),
                track_id: body.track_id,
                position_ms: body.position_ms,
                state: body.state,
                format: body.format,
                output: clip(body.output, 120),
                signal_path: clip(body.signal_path, 20),
                at: Instant::now(),
                pending: None,
            },
        );
    }
    Ok(Json(ReportReply { command }))
}

/// Asks the app playing this stream to pause or stop. It happens with the
/// app's next report, within a few seconds.
#[utoipa::path(post, path = "/streams/{id}/command", tag = "playback",
    params(("id" = String, Path)), request_body = StreamCommand,
    responses((status = 202), (status = 404, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn command(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<String>,
    Json(body): Json<StreamCommand>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    let mut map = state.streams.active();
    let entry = map
        .values_mut()
        .find(|e| e.id == id)
        .ok_or(ApiError::NotFound("stream"))?;
    // Keep the last reported state and its original expiry until the player
    // acknowledges the command. A pending pause must not extend a dead stream.
    entry.pending = Some(body.command);
    Ok(StatusCode::ACCEPTED)
}

/// Everyone listening right now, with what and how.
#[utoipa::path(get, path = "/streams", tag = "playback",
    responses((status = 200, body = Vec<StreamSession>)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn list(
    State(state): State<AppState>,
    p: Principal,
) -> ApiResult<Json<Vec<StreamSession>>> {
    p.require(Scope::Admin)?;
    let admin = p.role == Role::Admin;
    let mut out = Vec::new();
    for e in state.streams.live() {
        let track = match if tonearm_core::is_provider_id(e.track_id) {
            super::providers::library::track(&state.db, e.user_id, e.track_id).await
        } else {
            track_row(&state, e.track_id)
                .await
                .map(|row| track_dto(row, admin))
        } {
            Ok(r) => r,
            Err(ApiError::NotFound(_)) => continue,
            Err(err) => return Err(err),
        };
        let elapsed = if e.state == PlayState::Playing {
            u64::try_from(e.at.elapsed().as_millis()).unwrap_or(0)
        } else {
            0
        };
        #[allow(clippy::cast_precision_loss)]
        let duration_sec = track.duration_ms as f64 / 1000.0;
        #[allow(clippy::cast_precision_loss)]
        let position_sec = ((e.position_ms + elapsed) as f64 / 1000.0).min(duration_sec);
        let fmt = &track.format;
        let format = match (fmt.bit_depth, fmt.sample_rate) {
            (Some(b), Some(r)) => format!("{} {b}/{}", fmt.codec.to_uppercase(), format_rate(r)),
            (_, Some(r)) => format!("{} {}", fmt.codec.to_uppercase(), format_rate(r)),
            _ => fmt.codec.to_uppercase(),
        };
        let bitrate_kbps = fmt.bitrate_kbps.unwrap_or_else(|| {
            if track.duration_ms > 0 {
                track.file_size * 8 / track.duration_ms
            } else {
                0
            }
        });
        let conversion = match e.format {
            Some(Representation::Flac) => Some(("FLAC", 0)),
            Some(Representation::Mp3) => Some(("MP3", 320)),
            _ => None,
        };
        out.push(StreamSession {
            trace_id: e.trace_id,
            id: e.id,
            user: e.user,
            client: StreamClient {
                app: e.app,
                device: e.device,
            },
            network: if e.address.is_none_or(is_local) {
                "local".into()
            } else {
                "remote".into()
            },
            address: e.address.map(|a| a.to_string()),
            track: StreamTrack {
                title: track.title,
                artist: track.artist.name,
                album: track.album.name,
                art_url: track
                    .artwork_id
                    .filter(|id| !tonearm_core::is_provider_id(*id) || p.user_id == e.user_id)
                    .map(|a| format!("/api/v1/artwork/{a}?size=256")),
                duration_sec,
            },
            position_sec,
            state: e.state,
            delivery: match conversion {
                Some((to, bitrate_kbps)) => Delivery::Transcoded {
                    from: format,
                    to: to.into(),
                    bitrate_kbps,
                    reason: "Browser playback format".into(),
                },
                None => Delivery::Original {
                    format,
                    bitrate_kbps,
                },
            },
            transport: if conversion.is_some() {
                "modified"
            } else if track.provider.is_some() {
                "stream"
            } else {
                "bitPerfect"
            }
            .into(),
            output: e.output,
            signal_path: e.signal_path,
        });
    }
    Ok(Json(out))
}

fn format_rate(hz: i64) -> String {
    if hz % 1000 == 0 {
        format!("{}", hz / 1000)
    } else {
        #[allow(clippy::cast_precision_loss)]
        let k = hz as f64 / 1000.0;
        format!("{k:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_commands_expire_without_a_stream_list_poll() {
        let streams = Streams::default();
        let key = StreamKey {
            login: [1; 32],
            instance: "phone".into(),
        };
        let entry = Entry {
            id: "original".into(),
            trace_id: None,
            user_id: 1,
            user: "listener".into(),
            app: "Tonearm".into(),
            device: "phone".into(),
            address: None,
            track_id: 1,
            position_ms: 10,
            state: PlayState::Playing,
            format: None,
            output: None,
            signal_path: None,
            at: Instant::now().checked_sub(PLAYING_TTL).unwrap(),
            pending: Some(RemoteCommand::Stop),
        };
        streams.0.lock().unwrap().insert(key, entry);
        assert!(streams.active().is_empty());
    }

    #[test]
    fn private_addresses_are_local() {
        assert!(is_local("192.168.1.20".parse().unwrap()));
        assert!(is_local("10.0.0.5".parse().unwrap()));
        assert!(is_local("::1".parse().unwrap()));
        assert!(is_local("::ffff:192.168.0.2".parse().unwrap()));
        assert!(!is_local("8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn rates_read_like_the_rest_of_the_ui() {
        assert_eq!(format_rate(96_000), "96");
        assert_eq!(format_rate(44_100), "44.1");
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct Mark {
    session: String,
}

#[utoipa::path(get,path="/diagnostics",tag="playback",responses((status=200,body=Vec<Sample>)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn diagnostics(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<Sample>>> {
    p.require(Scope::Admin)?;
    Ok(Json(s.casting.diagnostics.snapshot(0)))
}

#[utoipa::path(post,path="/diagnostics/mark",request_body=Mark,tag="playback",responses((status=200,body=Sample),(status=404,body=ErrorBody)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn mark(
    State(s): State<AppState>,
    p: Principal,
    Json(body): Json<Mark>,
) -> ApiResult<Json<Sample>> {
    p.require(Scope::Admin)?;
    s.casting
        .diagnostics
        .mark(&body.session)
        .map(Json)
        .ok_or(ApiError::NotFound("session"))
}
