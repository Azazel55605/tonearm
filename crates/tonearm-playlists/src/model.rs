use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Create {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub track_ids: Vec<i64>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    pub expected_updated_at: Option<i64>,
    pub name: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Tracks {
    pub expected_updated_at: Option<i64>,
    pub track_ids: Vec<i64>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Entries {
    pub expected_updated_at: Option<i64>,
    pub entry_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Order {
    pub entry_ids: Vec<String>,
    /// Version displayed when the user moved the entry.
    pub expected_updated_at: Option<i64>,
}

#[derive(Debug, Serialize, FromRow)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub track_count: i64,
    pub duration_ms: i64,
    #[sqlx(json)]
    pub artwork_ids: Vec<i64>,
    pub updated_at: i64,
    /// Only server playlists have account membership.
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_name: Option<String>,
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member_count: Option<i64>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Entry<T> {
    pub entry_id: String,
    /// Last known public track ID while this entry is unavailable.
    pub track_id: i64,
    pub track: Option<T>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Playlist<T> {
    #[serde(flatten)]
    pub summary: Summary,
    pub entries: Vec<Entry<T>>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AddResult<T> {
    pub playlist: Playlist<T>,
    pub added: u64,
    pub skipped: u64,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Reply<T> {
    List(Vec<Summary>),
    Playlist(Playlist<T>),
    Added(AddResult<T>),
    Deleted,
}
