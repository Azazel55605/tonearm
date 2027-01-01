//! Response and request bodies. JSON uses camelCase.

use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::auth::{Role, Scope};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: i64,
    pub username: String,
    /// Shown instead of the username when set.
    pub display_name: Option<String>,
    pub role: Role,
    pub created_at: i64,
}

/// An account as admins see it in the user list.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserSummary {
    #[serde(flatten)]
    pub user: User,
    /// The last time any of the user's sessions or tokens was used.
    pub last_seen_at: Option<i64>,
    /// Signed-in sessions (browsers and apps).
    pub sessions: i64,
    /// API tokens.
    pub tokens: i64,
}

/// What a user may change about themselves.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProfileUpdate {
    /// Empty clears it.
    pub display_name: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    #[serde(flatten)]
    pub user: User,
    /// What the current session or token may do.
    pub scopes: Vec<Scope>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Credentials {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginResponse {
    /// Session token for `Authorization: Bearer`. Browsers also get a cookie.
    pub token: String,
    pub user: Me,
}

/// A page of results.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Page<T: ToSchema> {
    pub items: Vec<T>,
    pub total: i64,
    pub offset: i64,
    pub limit: i64,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Paging {
    /// Items to skip (default 0).
    pub offset: Option<i64>,
    /// Items to return, 1–500 (default 100).
    pub limit: Option<i64>,
}

impl Paging {
    #[must_use]
    pub fn resolve(&self) -> (i64, i64) {
        (
            self.offset.unwrap_or(0).max(0),
            self.limit.unwrap_or(100).clamp(1, 500),
        )
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NameRef {
    pub id: i64,
    pub name: String,
}

/// Album artwork with the colours the apps tint their glass with.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Artwork {
    pub id: i64,
    pub width: i64,
    pub height: i64,
    /// Most common colour, `#rrggbb`.
    pub dominant: Option<String>,
    /// Most colourful common colour, `#rrggbb`.
    pub vibrant: Option<String>,
    /// URL of the image; add `?size=256` for a thumbnail.
    pub url: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Artist {
    pub id: i64,
    pub name: String,
    pub album_count: i64,
    pub track_count: i64,
    /// A cover from one of the artist's albums, for tiles.
    pub artwork_id: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtistDetail {
    #[serde(flatten)]
    pub artist: Artist,
    pub albums: Vec<Album>,
}

/// The best quality among an album's tracks.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormatSummary {
    pub codec: String,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub lossless: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: i64,
    pub title: String,
    pub artist: NameRef,
    pub year: Option<i64>,
    pub genre: Option<String>,
    pub track_count: i64,
    pub duration_ms: i64,
    pub format: Option<FormatSummary>,
    pub artwork: Option<Artwork>,
    pub musicbrainz_release_id: Option<String>,
    pub added_at: i64,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDetail {
    #[serde(flatten)]
    pub album: Album,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioFormat {
    /// e.g. `FLAC`, `ALAC`, `MP3`.
    pub codec: String,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub channels: Option<i64>,
    pub bitrate_kbps: Option<i64>,
    pub lossless: bool,
}

pub use tonearm_core::loudness::ReplayGain;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<ProviderRef>,
    pub title: String,
    pub artist: NameRef,
    pub album: NameRef,
    pub album_artist: NameRef,
    pub track_number: Option<i64>,
    pub disc_number: Option<i64>,
    pub year: Option<i64>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub duration_ms: i64,
    /// Where the track starts in the streamed file (non-zero for CUE tracks).
    pub start_ms: i64,
    /// Where it ends in the file; absent means the end of the file.
    pub end_ms: Option<i64>,
    pub format: AudioFormat,
    /// Size of the whole file that is streamed.
    pub file_size: i64,
    /// SHA-256 of the original file at scan time, including for MP3 downloads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_digest: Option<String>,
    /// Changes when the indexed lyrics sidecar changes independently of audio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lyrics_revision: Option<String>,
    pub file_name: String,
    /// The library folder the file is in, without server paths.
    pub folder: TrackFolder,
    /// Full path on the server. Only shown to admins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub replay_gain: ReplayGain,
    pub loudness: tonearm_core::loudness::Loudness,
    pub musicbrainz_recording_id: Option<String>,
    pub musicbrainz_release_id: Option<String>,
    pub acoustid_id: Option<String>,
    pub has_acoustid_fingerprint: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording_tags: Option<std::collections::HashMap<String, String>>,
    #[schema(value_type = Vec<Object>)]
    pub credits: Vec<tonearm_library::credits::Credit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identification_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identified_artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identified_title: Option<String>,
    pub has_lyrics: bool,
    pub artwork_id: Option<i64>,
    /// Range-capable URL of the original file.
    pub stream_url: String,
}

/// Remote catalogue references, distinct from file library names and IDs.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRef {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Object)]
    pub ambient: Option<Box<tonearm_core::ambient::Mix>>,
    pub provider: String,
    pub id: String,
    pub live: bool,
    pub album_id: Option<String>,
    pub artist_id: Option<String>,
    pub explicit: Option<bool>,
    pub lyrics_available: Option<bool>,
}

/// Where a track's file is: its library folder and the path inside it.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrackFolder {
    pub root_id: i64,
    /// The library folder's name, as in the folder view.
    pub root_name: String,
    /// The folder inside the library folder, e.g. `Artist/Album`; empty at its top.
    pub path: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStats {
    pub artists: i64,
    pub albums: i64,
    pub tracks: i64,
    pub duration_ms: i64,
    pub size_bytes: i64,
    pub files_with_errors: i64,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRoot {
    pub id: i64,
    pub path: String,
    /// Whether the folder exists and can be read right now.
    pub available: bool,
    pub track_count: i64,
    pub created_at: i64,
    /// Subfolders that scans skip.
    pub excludes: Vec<LibraryExclude>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewRoot {
    pub path: String,
}

/// A subfolder of a library folder that scans skip.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LibraryExclude {
    pub id: i64,
    pub root_id: i64,
    pub path: String,
    pub created_at: i64,
}

/// A folder in the library, addressed by its library folder and a path
/// relative to it (`""` for the library folder itself).
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<FolderSettings>,
    pub root_id: i64,
    pub path: String,
    pub name: String,
    /// Tracks in this folder and every folder inside it.
    pub track_count: i64,
    /// A cover from the music inside: the folder's own album, or the first
    /// one below it. Fetch it from `/artwork/{id}`.
    pub artwork_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderSettings {
    pub root_id: i64,
    pub path: String,
    pub description: String,
    pub artwork_id: Option<i64>,
    pub play_order: String,
    pub recursive: bool,
    pub shuffle: bool,
    #[serde(rename = "excludedFromDiscovery")]
    pub excluded: bool,
}

/// A folder named in breadcrumbs.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FolderRef {
    pub root_id: i64,
    pub path: String,
    pub name: String,
}

/// One level of the folder view.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FolderListing {
    /// The folder shown, or none at the top level, which lists library folders.
    pub folder: Option<Folder>,
    /// The folders above this one, outermost first, for breadcrumbs.
    pub parents: Vec<FolderRef>,
    pub folders: Vec<Folder>,
    /// Tracks directly in this folder, in file order.
    pub tracks: Vec<Track>,
}

/// A folder on the server's disk, for choosing library folders.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerDir {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerDirListing {
    pub path: String,
    pub parent: Option<String>,
    pub dirs: Vec<ServerDir>,
    /// True when the list was cut short.
    pub truncated: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApiToken {
    pub id: i64,
    pub name: String,
    pub scopes: Vec<Scope>,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewApiToken {
    pub name: String,
    pub scopes: Vec<Scope>,
    /// Days until the token stops working; omit for no expiry.
    pub expires_in_days: Option<u32>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreatedApiToken {
    #[serde(flatten)]
    pub token: ApiToken,
    /// The token itself. Shown only now; store it somewhere safe.
    pub secret: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasswordChange {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewUser {
    pub username: String,
    pub password: String,
    pub role: Role,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserUpdate {
    pub role: Option<Role>,
    /// Sets a new password and signs the user out everywhere.
    pub password: Option<String>,
    /// Renames the account (the user signs in with the new name).
    pub username: Option<String>,
    /// Empty clears it.
    pub display_name: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    /// True until the first admin account exists.
    pub needed: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScanJob {
    pub id: i64,
    pub status: String,
    pub full_rescan: bool,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub files_found: i64,
    pub files_done: i64,
    pub added: i64,
    pub updated: i64,
    pub removed: i64,
    pub errors: i64,
    pub message: Option<String>,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StartScan {
    /// Limit a rescan to this root and optional relative subtree.
    pub root: Option<i64>,
    pub path: Option<String>,
    /// Re-read every file instead of only new and changed ones.
    #[serde(default)]
    pub full: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub status: &'static str,
    pub version: &'static str,
}

/// One line of lyrics.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    /// When the line starts, for synced lyrics.
    pub time_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    /// Where they came from, e.g. `Embedded in file` or `01 Track.lrc`.
    pub source: String,
    /// True when lines have times.
    pub synced: bool,
}
