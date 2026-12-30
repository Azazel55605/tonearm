use super::{ApiError, ApiResult, AppState, DbJson, Deserialize, Serialize, bad, now_ms};
use crate::{api::listening::ServerItems, auth::Role};
use tonearm_core::{
    radio::{Next, Station},
    scenes::Scene,
};
use tonearm_listening::{Request, Scope};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Selection {
    Album { id: i64 },
    Playlist { id: String },
    Station { id: String },
    Scene { id: String },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Info {
    pub kind: &'static str,
    pub title: String,
    pub subtitle: String,
    pub artwork_id: Option<i64>,
}

pub(super) enum Playback {
    Tracks(Vec<i64>),
    Radio(Station),
    Scene(Scene),
}

pub(super) async fn scenes(s: &AppState, user: i64) -> ApiResult<Vec<Scene>> {
    Ok(sqlx::query_scalar::<_, DbJson<Vec<Scene>>>(
        "SELECT scenes FROM listening_scenes WHERE user_id=?",
    )
    .bind(user)
    .fetch_optional(&s.db)
    .await?
    .map(|v| v.0)
    .unwrap_or_default())
}

pub(super) async fn scene(s: &AppState, user: i64, id: &str) -> ApiResult<Scene> {
    scenes(s, user)
        .await?
        .into_iter()
        .find(|x| x.id == id)
        .ok_or(ApiError::NotFound("synced scene"))
}

// Use the listening service's relinker. A saved station's seed can move
// between scans and must never be treated as a permanent SQLite row number.
async fn station(s: &AppState, user: i64, id: &str) -> ApiResult<(String, Station)> {
    let v = tonearm_listening::execute(
        &s.db,
        Scope::Server(user),
        &ServerItems(Role::User, user),
        Request::Station(id.into()),
        now_ms(),
    )
    .await?
    .ok_or(ApiError::NotFound("station"))?;
    if v["available"] != true {
        return Err(ApiError::Conflict(
            "The station's source is unavailable.".into(),
        ));
    }
    Ok((
        v["name"].as_str().unwrap_or_default().into(),
        serde_json::from_value(v["station"].clone()).map_err(|_| bad("Invalid saved station."))?,
    ))
}

impl Selection {
    pub fn album(&self) -> Option<i64> {
        if let Self::Album { id } = self {
            Some(*id)
        } else {
            None
        }
    }

    pub async fn info(&self, s: &AppState, user: i64) -> ApiResult<Info> {
        let (kind, title, subtitle, artwork_id) = match self {
            Self::Album { id } => {
                let (title, artist, art) = sqlx::query_as::<_, (String, String, Option<i64>)>(
                    "SELECT title,artist_name,artwork_id FROM album_summaries
                     WHERE id=? AND track_count>0",
                )
                .bind(id)
                .fetch_optional(&s.db)
                .await?
                .ok_or(ApiError::NotFound("album"))?;
                ("album", title, artist, art)
            }
            Self::Playlist { id } => {
                let (name, count, art) = sqlx::query_as::<_, (String, i64, Option<i64>)>(
                    "SELECT name,track_count,json_extract(artwork_ids,'$[0]')
                     FROM playlist_summaries WHERE id=? AND user_id=?",
                )
                .bind(id)
                .bind(user)
                .fetch_optional(&s.db)
                .await?
                .ok_or(ApiError::NotFound("playlist"))?;
                (
                    "playlist",
                    name,
                    if count == 1 {
                        "1 track".into()
                    } else {
                        format!("{count} tracks")
                    },
                    art,
                )
            }
            Self::Station { id } => {
                let (name, _) = station(s, user, id).await?;
                ("station", name, "Personal radio".into(), None)
            }
            Self::Scene { id } => (
                "scene",
                scene(s, user, id).await?.name,
                "Listening scene".into(),
                None,
            ),
        };
        Ok(Info {
            kind,
            title,
            subtitle,
            artwork_id,
        })
    }

    pub async fn resolve(&self, s: &AppState, owner: i64, batch: bool) -> ApiResult<Playback> {
        let ids = match self {
            Self::Album { id } => {
                sqlx::query_scalar(
                    "SELECT id FROM track_details WHERE album_id=?
                     ORDER BY coalesce(disc_number,1), coalesce(track_number,1000000),
                              start_ms, title COLLATE NOCASE, id LIMIT 10001",
                )
                .bind(id)
                .fetch_all(&s.db)
                .await?
            }
            Self::Playlist { id } => sqlx::query_scalar(
                "SELECT e.track_id FROM playlist_entries e JOIN playlists p ON p.id=e.playlist_id
                     WHERE p.id=? AND p.user_id=? AND e.track_id IS NOT NULL
                     ORDER BY e.position LIMIT 10001",
            )
            .bind(id)
            .bind(owner)
            .fetch_all(&s.db)
            .await?,
            Self::Station { id } => {
                let (_, st) = station(s, owner, id).await?;
                if !batch {
                    return Ok(Playback::Radio(st));
                }
                tonearm_listening::radio::ids(&s.db, Scope::Server(owner), &Next::start(st)).await?
            }
            Self::Scene { id } => return Ok(Playback::Scene(scene(s, owner, id).await?)),
        };
        if !tonearm_cast::connect::valid_tracks(&ids) {
            return Err(ApiError::Conflict(
                "Choose a selection with 1–10,000 available tracks.".into(),
            ));
        }
        Ok(Playback::Tracks(ids))
    }
}
