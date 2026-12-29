//! Pin a bounded, seekable run of library tracks for a receiver or group.
//! The plan owns no decoders or temporary files. PCM is produced on demand.
use std::{
    collections::VecDeque,
    io::{self, Read},
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, State},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sqlx::{SqlitePool, types::Json as DbJson};
use tokio::{
    io::AsyncReadExt,
    process::{Child, ChildStdout, Command},
};
use tonearm_cast::{
    GainContext,
    blend::{self, Builder, Clip, Prepared, Program, Request},
};
use tonearm_core::{smart_fade::Analysis, sound::Crossfade};

use crate::{
    AppState,
    auth::{Principal, Scope},
    error::{ApiError, ApiResult},
};

pub(super) fn validate(value: Crossfade) -> ApiResult<()> {
    if !(1..=15).contains(&value.seconds) {
        return Err(ApiError::BadRequest(
            "Choose a crossfade length from 1 to 15 seconds.".into(),
        ));
    }
    Ok(())
}

#[utoipa::path(get,path="/cast/devices/{id}/crossfade",tag="casting",params(("id"=i64,Path)),
    responses((status=200,body=Crossfade)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn settings(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<Crossfade>> {
    p.require(Scope::Stream)?;
    let DbJson(value) =
        sqlx::query_scalar::<_, DbJson<Crossfade>>("SELECT crossfade FROM cast_devices WHERE id=?")
            .bind(id)
            .fetch_optional(&s.db)
            .await?
            .ok_or(ApiError::NotFound("receiver"))?;
    Ok(Json(value))
}

/// Running sessions retain the lengths and bytes used to open their streams.
#[utoipa::path(put,path="/cast/devices/{id}/crossfade",tag="casting",params(("id"=i64,Path)),request_body=Crossfade,
    responses((status=200,body=Crossfade)),security(("bearer"=["admin"]),("cookie"=[])))]
pub async fn set_settings(
    State(s): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
    Json(value): Json<Crossfade>,
) -> ApiResult<Json<Crossfade>> {
    p.require(Scope::Admin)?;
    validate(value)?;
    if sqlx::query("UPDATE cast_devices SET crossfade=? WHERE id=?")
        .bind(DbJson(value))
        .bind(id)
        .execute(&s.db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(ApiError::NotFound("receiver"));
    }
    Ok(Json(value))
}

#[derive(sqlx::FromRow)]
struct Input {
    path: String,
    start_ms: i64,
    end_ms: Option<i64>,
    duration_ms: i64,
    album_id: Option<i64>,
    codec: String,
    sample_rate: Option<u32>,
    bit_depth: Option<u8>,
    channels: Option<u8>,
    analysis: Option<String>,
}

// Each reader is owned by a blocking PCM pump, including the ones serving
// HTTP ranges. Closing a range stops even a slow child and releases its pipe.
struct Pipe {
    _child: Child,
    audio: ChildStdout,
}
impl Read for Pipe {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        tokio::runtime::Handle::current().block_on(async {
            tokio::time::timeout(Duration::from_secs(15), self.audio.read(out)).await?
        })
    }
}

fn open(path: &str, start_ms: u64, rate: u32, offset: u64) -> io::Result<Box<dyn Read + Send>> {
    // Seeking directly to an arbitrary output frame changes the phase
    // of a fractional resampler. Start on a whole second relative to the
    // CUE boundary and warm the decoder and filter before trimming PCM.
    let seconds = (offset / u64::from(rate)).saturating_sub(1);
    let micros = start_ms
        .saturating_mul(1000)
        .saturating_add(seconds * 1_000_000);
    let skip = offset - seconds * u64::from(rate);
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-ss",
        ])
        .arg(format!("{micros}us"))
        .arg("-i")
        .arg(path)
        .args(["-map", "0:a:0", "-vn", "-ac", "2", "-af"])
        .arg(format!(
            "aresample={rate}:osf=flt,atrim=start_sample={skip}"
        ))
        .args(["-f", "f32le", "pipe:1"])
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let audio = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Missing PCM output"))?;
    Ok(Box::new(Pipe {
        _child: child,
        audio,
    }))
}

pub(super) async fn build(db: &SqlitePool, req: &Request) -> ApiResult<Option<Arc<Program>>> {
    let rate = req.rate;
    let Some(mut builder) = Builder::new(req.crossfade, rate) else {
        return Ok(None);
    };
    for (index, &id) in req.ids.iter().take(blend::MAX_PARTS).enumerate() {
        if id <= 0 || tonearm_core::is_provider_id(id) {
            break;
        }
        let row = sqlx::query_as::<_, Input>(
            "SELECT f.path,t.album_id,t.start_ms,t.end_ms,t.duration_ms,t.codec,
                    t.sample_rate,t.bit_depth,t.channels,
                    CASE WHEN ? THEN json_extract(x.result,'$.smartFade') END AS analysis
             FROM tracks t JOIN files f ON f.id=t.file_id
             LEFT JOIN track_analysis x ON x.track_id=t.id WHERE t.id=?",
        )
        .bind(req.crossfade.smart)
        .bind(id)
        .fetch_optional(db)
        .await?;
        let Some(row) = row else { break };
        let Some(format) =
            blend::source_format(&row.codec, row.sample_rate, row.bit_depth, row.channels)
        else {
            break;
        };
        if !tokio::fs::metadata(&row.path)
            .await
            .is_ok_and(|m| m.is_file())
        {
            break;
        }
        let gain = super::cast_media::gain(
            db,
            id,
            req.normalization,
            GainContext::Queue(req.neighbors(index)),
        )
        .await?;
        let analysis = row
            .analysis
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Analysis>(raw).ok());
        let start = u64::try_from(row.start_ms).unwrap_or_default();
        let duration_ms = u64::try_from(row.end_ms.map_or(row.duration_ms, |end| {
            row.duration_ms.min(end.saturating_sub(row.start_ms))
        }))
        .unwrap_or_default();
        if !builder.push(Clip {
            id,
            album: row.album_id,
            format,
            duration_ms,
            analysis,
            gain,
            open: Arc::new(move |offset| open(&row.path, start, rate, offset)),
        }) {
            break;
        }
    }
    Ok(builder.finish())
}

#[derive(Debug)]
struct Entry {
    user: i64,
    key: String,
    program: Arc<Program>,
    last: Instant,
}

/// The direct app relay needs a stable representation across repeated HTTP
/// requests. Bound abandoned plans and never grant access by key alone.
#[derive(Debug, Default)]
pub(super) struct Cache(Mutex<VecDeque<Entry>>);
impl Cache {
    fn save(&self, user: i64, program: Arc<Program>) -> ApiResult<Prepared> {
        let mut bytes = [0; 24];
        getrandom::fill(&mut bytes).map_err(|e| ApiError::Internal(e.to_string()))?;
        let key = URL_SAFE_NO_PAD.encode(bytes);
        let prepared = Prepared {
            key: key.clone(),
            parts: program.parts().to_owned(),
        };
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if entries.len() >= 64 {
            entries.pop_front();
        }
        entries.push_back(Entry {
            user,
            key,
            program,
            last: Instant::now(),
        });
        Ok(prepared)
    }
    pub(super) fn lookup(&self, user: i64, id: i64, key: &str) -> ApiResult<Arc<Program>> {
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        entries.retain(|e| e.last.elapsed() < Duration::from_hours(6));
        let index = entries
            .iter()
            .position(|e| e.user == user && e.key == key && e.program.parts()[0].id == id);
        let mut entry = index
            .and_then(|i| entries.remove(i))
            .ok_or(ApiError::NotFound("cast mix"))?;
        let program = entry.program.clone();
        entry.last = Instant::now();
        entries.push_back(entry);
        Ok(program)
    }
}

/// A null result asks the relay to use its ordinary single-track delivery.
#[utoipa::path(post,path="/cast/mixes",tag="casting",request_body=Request,
    responses((status=200,body=Option<Prepared>)),security(("bearer"=["stream"]),("cookie"=[])))]
pub async fn prepare(
    State(s): State<AppState>,
    p: Principal,
    Json(req): Json<Request>,
) -> ApiResult<Json<Option<Prepared>>> {
    p.require(Scope::Stream)?;
    validate(req.crossfade)?;
    if !(2..=blend::MAX_PARTS).contains(&req.ids.len())
        || !matches!(req.rate, 44_100 | 48_000)
        || req.normalization != req.normalization.clamped()
    {
        return Err(ApiError::BadRequest("Invalid cast mix parameters.".into()));
    }
    let program = build(&s.db, &req).await?;
    Ok(Json(
        program
            .map(|program| s.casting.mixes.save(p.user_id, program))
            .transpose()?,
    ))
}
