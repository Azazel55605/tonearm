//! Same-account Connect endpoints for independent signed-in browser tabs.
use super::{ApiError, ApiResult, AppState, Principal, connect};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use tonearm_cast::{
    Repeat, Snapshot,
    connect::{Ack, Details, Poll, Report, Sound},
};

#[derive(Deserialize)]
pub(super) struct Current {
    pub tab: Option<String>,
}

// The session is server-derived. A tab can neither impersonate a native
// player nor replace a tab from another login by supplying its public ID.
pub(super) fn id(session: &str, tab: &str) -> ApiResult<String> {
    if tab.len() != 32 || !tab.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError::BadRequest("Invalid browser tab.".into()));
    }
    let digest = connect::public_id(format!("{session}:{tab}").as_bytes());
    Ok(format!("web-{}-", &digest[..38]))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TabReport {
    name: String,
    position_ms: u64,
    snapshot: Option<View>,
    ack: Option<Ack>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct View {
    revision: u64,
    queue: Vec<i64>,
    index: usize,
    state: tonearm_cast::State,
    repeat: Repeat,
    shuffle: bool,
    volume: Option<u8>,
    muted: Option<bool>,
    signal_path: Option<serde_json::Value>,
    error: Option<String>,
}

pub(super) async fn report(
    State(s): State<AppState>,
    p: Principal,
    Path(tab): Path<String>,
    Json(body): Json<TabReport>,
) -> ApiResult<Json<Poll>> {
    let session = connect::player_id(&s, &p).await?;
    let key = id(&session, &tab)?;
    let snapshot = body.snapshot.map(|v| Snapshot {
        session_id: tab,
        revision: v.revision,
        queue: v.queue,
        index: v.index,
        state: v.state,
        shuffle: v.shuffle,
        repeat: v.repeat,
        error: v.error,
        volume: v.volume.map(|v| v.min(100)),
        muted: v.muted,
        connect: Some(Box::new(Details {
            output: "Browser audio".into(),
            sound: Sound {
                bypass: true,
                crossfeed: "off".into(),
                ..Sound::default()
            },
            signal_path: v.signal_path,
            ..Details::default()
        })),
        ..Snapshot::default()
    });
    let report = Report {
        name: body.name,
        shared: false,
        snapshot,
        position_ms: body.position_ms,
        ack: body.ack,
    };
    connect::poll(&s, p.user_id, &key, report, Some(&session)).await
}

pub(super) async fn withdraw(
    State(s): State<AppState>,
    p: Principal,
    Path(tab): Path<String>,
) -> ApiResult<StatusCode> {
    let session = connect::player_id(&s, &p).await?;
    connect::remove_player(&s.connect, &id(&session, &tab)?);
    Ok(StatusCode::NO_CONTENT)
}
