//! Produce a bounded, deterministic neighbourhood from the Phase 21 profiles.
//! Stream the index once. Only the displayed points enter the pairwise pass.
use super::{Deserialize, Error, Json, Scope, SqliteConnection, Value, invalid, json, select};
use futures_util::TryStreamExt;
use sqlx::Row;
use std::collections::BTreeSet;
use tonearm_core::smart_fade::Profile;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    track_id: Option<i64>,
    limit: Option<u16>,
    seed: u32,
}

#[derive(sqlx::FromRow)]
struct Node {
    id: i64,
    artist_id: i64,
    album_id: i64,
    artwork_id: Option<i64>,
    title: String,
    artist: String,
    profile: Json<Profile>,
}

// Use the same threshold bonuses as a discovery mix. Break ties using
// distances within those bands, avoiding a preference for earlier imports.
fn distance(a: &Profile, b: &Profile) -> i64 {
    let mut bonus = 0;
    select::audio_similarity(a, b, |score, _| bonus += score);
    let delta = [
        (a.energy, b.energy),
        (a.rhythm, b.rhythm),
        (a.tonal, b.tonal),
        (a.bass, b.bass),
        (a.brightness, b.brightness),
        (a.midrange, b.midrange),
    ]
    .iter()
    .map(|(x, y)| i64::from(x.abs_diff(*y)))
    .sum::<i64>();
    // The maximum Phase 21 bonus is 18 + 14 + 10 + 10 + 15.
    (67 - bonus) * 10 + delta
}

fn scatter(id: i64, seed: u32) -> i64 {
    let mut h = u64::from_ne_bytes(id.to_ne_bytes()) ^ u64::from(seed).rotate_left(21);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    i64::from_ne_bytes((h ^ (h >> 31)).to_ne_bytes())
}

fn graph(nodes: &[Node], scope: Scope) -> (Vec<Value>, Vec<Value>) {
    let mut edges = Vec::new();
    let mut seen = BTreeSet::new();
    let mut points = Vec::with_capacity(nodes.len());
    // Stable axes even when the page, focus or library changes.
    let axis = |a: u8, b: u8| (f32::from(a) + f32::from(b)) / 100. - 1.;
    for node in nodes {
        let p = &node.profile;
        let mut nearest: Vec<_> = nodes
            .iter()
            .filter(|n| n.id != node.id)
            .map(|n| (distance(p, &n.profile), n.id))
            .collect();
        nearest.sort_unstable();
        for (cost, other) in nearest.into_iter().take(3) {
            let pair = (node.id.min(other), node.id.max(other));
            if seen.insert(pair) {
                edges.push(json!({
                    "from": scope.public(pair.0), "to": scope.public(pair.1), "distance": cost
                }));
            }
        }
        points.push(json!({
            "trackId": scope.public(node.id), "artistId": scope.public(node.artist_id),
            "albumId": scope.public(node.album_id),
            "artworkId": node.artwork_id.map(|id| scope.public(id)),
            "title": node.title, "artist": node.artist, "profile": p,
            "x": axis(p.energy, p.rhythm),
            "y": axis(p.brightness, 100_u8.saturating_sub(p.bass)),
            "z": axis(p.tonal, p.midrange)
        }));
    }
    (points, edges)
}

pub(super) async fn build(
    db: &mut SqliteConnection,
    scope: Scope,
    req: Request,
) -> Result<Value, Error> {
    let limit = usize::from(req.limit.unwrap_or(96));
    if !(1..=256).contains(&limit) {
        return Err(invalid("Choose 1–256 tracks to explore."));
    }
    let focus = if let Some(id) = req.track_id {
        let key = scope.private(id).ok_or(Error::NotFound("track"))?;
        let p: Json<Profile> = sqlx::query_scalar(
            "SELECT a.profile FROM discovery_audio a JOIN listening_tracks t ON t.id=a.track_id
            WHERE t.id=? AND t.duration_ms>0 AND t.id NOT IN (SELECT id FROM discovery_exclusions)
            AND nullif(a.profile,'null') IS NOT NULL",
        )
        .bind(key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::NotFound("analysed track"))?;
        Some((key, p))
    } else {
        None
    };
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM discovery_tracks WHERE duration_ms>0
         AND id NOT IN (SELECT id FROM discovery_exclusions)",
    )
    .fetch_one(&mut *db)
    .await?;
    // The seed only needs IDs. Decode profiles during selection only for
    // a focused search, and fetch full metadata only for the retained rows.
    let mut rows = sqlx::query(
        "SELECT a.track_id,CASE WHEN ? THEN a.profile END
         FROM discovery_audio a CROSS JOIN discovery_tracks t ON t.id=a.track_id
         WHERE a.profile IS NOT NULL AND a.profile<>'null' AND t.duration_ms>0
         AND t.id NOT IN (SELECT id FROM discovery_exclusions)",
    )
    .bind(focus.is_some())
    .fetch(&mut *db);
    let mut keep = BTreeSet::new();
    let mut analysed = 0_i64;
    while let Some(row) = rows.try_next().await? {
        analysed += 1;
        let id = row.try_get::<i64, _>(0)?;
        let priority = match &focus {
            None => scatter(id, req.seed),
            Some((key, _)) if *key == id => -1,
            Some((_, p)) => distance(p, &row.try_get::<Json<Profile>, _>(1)?.0),
        };
        let rank = (priority, id);
        if keep.len() < limit || keep.last().is_some_and(|key| rank < *key) {
            keep.insert(rank);
            if keep.len() > limit {
                keep.pop_last();
            }
        }
    }
    drop(rows);
    let ids: Vec<_> = keep.into_iter().map(|(_, id)| id).collect();
    let selected: Vec<Node> = sqlx::query_as(
        "SELECT t.id,t.title,t.artist,t.artist_id,t.album_id,t.artwork_id,a.profile
         FROM json_each(?) j CROSS JOIN listening_tracks t ON t.id=j.value
         JOIN discovery_audio a ON a.track_id=t.id
         WHERE a.profile IS NOT NULL AND a.profile<>'null' ORDER BY j.key",
    )
    .bind(Json(ids))
    .fetch_all(db)
    .await?;
    let (nodes, edges) = graph(&selected, scope);
    Ok(
        json!({"nodes":nodes,"edges":edges,"coverage":{"total":total,"analysed":analysed},"focus":req.track_id}),
    )
}
