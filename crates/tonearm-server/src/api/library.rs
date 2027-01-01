//! Browsing, search and library folders.
//!
//! Reads go through the `*_summaries` / `track_details` views with queries
//! built at runtime (filters and sort orders vary); they are covered by the
//! API integration tests. Writes use compile-time-checked queries.

use std::collections::HashMap;
use std::path::PathBuf;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use sqlx::{FromRow, QueryBuilder, Sqlite};
use utoipa::IntoParams;

use super::dto::{
    Album, AlbumDetail, Artist, ArtistDetail, Artwork, AudioFormat, FormatSummary, LibraryExclude,
    LibraryRoot, LibraryStats, LyricLine, Lyrics, NameRef, NewRoot, Page, Paging, ReplayGain,
    SearchResults, Track, TrackFolder,
};
use super::folders::{last_name, relative_dir};
use crate::AppState;
use crate::auth::{Principal, Role, Scope};
use crate::db::now;
use crate::error::{ApiError, ApiResult, ErrorBody};

// Rows ------------------------------------------------------------------------

#[derive(FromRow)]
pub(crate) struct ArtistRow {
    id: i64,
    name: String,
    album_count: i64,
    track_count: i64,
    artwork_id: Option<i64>,
}

impl From<ArtistRow> for Artist {
    fn from(r: ArtistRow) -> Self {
        Self {
            id: r.id,
            name: r.name,
            album_count: r.album_count,
            track_count: r.track_count,
            artwork_id: r.artwork_id,
        }
    }
}

#[derive(FromRow)]
pub(crate) struct AlbumRow {
    id: i64,
    title: String,
    year: Option<i64>,
    genre: Option<String>,
    musicbrainz_release_id: Option<String>,
    created_at: i64,
    artist_id: i64,
    artist_name: String,
    artwork_id: Option<i64>,
    artwork_width: Option<i64>,
    artwork_height: Option<i64>,
    palette_dominant: Option<String>,
    palette_vibrant: Option<String>,
    track_count: i64,
    duration_ms: i64,
    best_codec: Option<String>,
    best_sample_rate: Option<i64>,
    best_bit_depth: Option<i64>,
    best_lossless: Option<i64>,
}

pub(crate) fn artwork_url(id: i64) -> String {
    format!("/api/v1/artwork/{id}")
}

impl From<AlbumRow> for Album {
    fn from(r: AlbumRow) -> Self {
        Self {
            id: r.id,
            title: r.title,
            artist: NameRef {
                id: r.artist_id,
                name: r.artist_name,
            },
            year: r.year,
            genre: r.genre,
            track_count: r.track_count,
            duration_ms: r.duration_ms,
            format: r.best_codec.map(|codec| FormatSummary {
                codec,
                sample_rate: r.best_sample_rate,
                bit_depth: r.best_bit_depth,
                lossless: r.best_lossless.unwrap_or(0) != 0,
            }),
            artwork: r.artwork_id.map(|id| Artwork {
                id,
                width: r.artwork_width.unwrap_or(0),
                height: r.artwork_height.unwrap_or(0),
                dominant: r.palette_dominant,
                vibrant: r.palette_vibrant,
                url: artwork_url(id),
            }),
            musicbrainz_release_id: r.musicbrainz_release_id,
            added_at: r.created_at,
        }
    }
}

#[derive(FromRow)]
#[allow(clippy::struct_field_names)]
pub(crate) struct TrackRow {
    pub id: i64,
    title: String,
    artist_id: i64,
    artist_name: String,
    album_id: i64,
    album_title: String,
    album_artist_id: i64,
    album_artist_name: String,
    track_number: Option<i64>,
    disc_number: Option<i64>,
    year: Option<i64>,
    genre: Option<String>,
    composer: Option<String>,
    duration_ms: i64,
    start_ms: i64,
    end_ms: Option<i64>,
    pub(super) codec: String,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    channels: Option<i64>,
    bitrate_kbps: Option<i64>,
    lossless: i64,
    musicbrainz_recording_id: Option<String>,
    musicbrainz_release_id: Option<String>,
    acoustid_id: Option<String>,
    has_acoustid_fingerprint: bool,
    recording_tags: Option<sqlx::types::Json<HashMap<String, String>>>,
    credits: Option<sqlx::types::Json<Vec<tonearm_library::credits::Credit>>>,
    identification_source: Option<String>,
    identified_artist: Option<String>,
    identified_title: Option<String>,
    loudness: sqlx::types::Json<tonearm_core::loudness::Loudness>,
    replaygain_track_gain: Option<f64>,
    replaygain_track_peak: Option<f64>,
    replaygain_album_gain: Option<f64>,
    replaygain_album_peak: Option<f64>,
    pub(crate) lyrics: Option<String>,
    cached_lyrics: bool,
    artwork_id: Option<i64>,
    pub path: String,
    file_size: i64,
    pub(super) file_digest: Option<String>,
    lyrics_revision: Option<String>,
    root_id: i64,
    dir: String,
    root_path: String,
}

pub(crate) fn track_dto(r: TrackRow, admin: bool) -> Track {
    let file_name = std::path::Path::new(&r.path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Track {
        provider: None,
        id: r.id,
        title: r.title,
        artist: NameRef {
            id: r.artist_id,
            name: r.artist_name,
        },
        album: NameRef {
            id: r.album_id,
            name: r.album_title,
        },
        album_artist: NameRef {
            id: r.album_artist_id,
            name: r.album_artist_name,
        },
        track_number: r.track_number,
        disc_number: r.disc_number,
        year: r.year,
        genre: r.genre,
        composer: r.composer,
        duration_ms: r.duration_ms,
        start_ms: r.start_ms,
        end_ms: r.end_ms,
        format: AudioFormat {
            codec: r.codec,
            sample_rate: r.sample_rate,
            bit_depth: r.bit_depth,
            channels: r.channels,
            bitrate_kbps: r.bitrate_kbps,
            lossless: r.lossless != 0,
        },
        file_size: r.file_size,
        file_digest: r.file_digest,
        lyrics_revision: r.lyrics_revision,
        file_name,
        folder: TrackFolder {
            root_id: r.root_id,
            root_name: last_name(&r.root_path),
            path: relative_dir(&r.dir, &r.root_path),
        },
        path: admin.then_some(r.path),
        loudness: r.loudness.0,
        replay_gain: ReplayGain {
            track_gain: r.replaygain_track_gain,
            track_peak: r.replaygain_track_peak,
            album_gain: r.replaygain_album_gain,
            album_peak: r.replaygain_album_peak,
        },
        musicbrainz_recording_id: r.musicbrainz_recording_id,
        musicbrainz_release_id: r.musicbrainz_release_id,
        acoustid_id: r.acoustid_id,
        has_acoustid_fingerprint: r.has_acoustid_fingerprint,
        recording_tags: r.recording_tags.map(|v| v.0).filter(|m| !m.is_empty()),
        credits: r.credits.map(|v| v.0).unwrap_or_default(),
        identification_source: r.identification_source,
        identified_artist: r.identified_artist,
        identified_title: r.identified_title,
        has_lyrics: r.lyrics.is_some() || r.cached_lyrics,
        artwork_id: r.artwork_id,
        stream_url: format!("/api/v1/tracks/{}/stream", r.id),
    }
}

macro_rules! track_order {
    () => {
        " ORDER BY album_title COLLATE NOCASE, album_id, COALESCE(disc_number, 1), \
         COALESCE(track_number, 1000000), start_ms, title COLLATE NOCASE"
    };
}

pub(crate) async fn track_row(state: &AppState, id: i64) -> ApiResult<TrackRow> {
    load_track(&state.db, id).await
}

pub(super) async fn load_track(db: &sqlx::SqlitePool, id: i64) -> ApiResult<TrackRow> {
    sqlx::query_as::<_, TrackRow>("SELECT * FROM track_details WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound("track"))
}

async fn albums_by_ids(state: &AppState, ids: &[i64]) -> ApiResult<Vec<Album>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut q = QueryBuilder::<Sqlite>::new("SELECT * FROM album_summaries WHERE id IN (");
    let mut sep = q.separated(", ");
    for id in ids {
        sep.push_bind(id);
    }
    q.push(")");
    let rows: Vec<AlbumRow> = q.build_query_as().fetch_all(&state.db).await?;
    // Keep the caller's order (search relevance).
    let mut by_id: HashMap<i64, Album> = rows.into_iter().map(|r| (r.id, Album::from(r))).collect();
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}

// Artists ---------------------------------------------------------------------

/// Artists, A–Z.
#[utoipa::path(get, path = "/artists", tag = "library", params(Paging),
    responses((status = 200, body = Page<Artist>)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn list_artists(
    State(state): State<AppState>,
    p: Principal,
    Query(paging): Query<Paging>,
) -> ApiResult<Json<Page<Artist>>> {
    p.require(Scope::Read)?;
    let (offset, limit) = paging.resolve();
    // Only artists with albums of their own are listed; track-only guests are
    // reachable through search.
    let total: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM artist_summaries WHERE album_count > 0")
            .fetch_one(&state.db)
            .await?;
    let rows: Vec<ArtistRow> = sqlx::query_as(
        "SELECT * FROM artist_summaries WHERE album_count > 0 ORDER BY name COLLATE NOCASE LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Page {
        items: rows.into_iter().map(Artist::from).collect(),
        total,
        offset,
        limit,
    }))
}

/// An artist and their albums.
#[utoipa::path(get, path = "/artists/{id}", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = ArtistDetail), (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn get_artist(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<ArtistDetail>> {
    p.require(Scope::Read)?;
    let artist: ArtistRow = sqlx::query_as("SELECT * FROM artist_summaries WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("artist"))?;
    let albums: Vec<AlbumRow> = sqlx::query_as(
        "SELECT * FROM album_summaries WHERE artist_id = ? ORDER BY year, title COLLATE NOCASE",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(ArtistDetail {
        artist: artist.into(),
        albums: albums.into_iter().map(Album::from).collect(),
    }))
}

/// All of an artist's tracks, album by album (oldest first), for playing or
/// queueing everything by them.
#[utoipa::path(get, path = "/artists/{id}/tracks", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = Vec<Track>), (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn artist_tracks(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<Track>>> {
    p.require(Scope::Read)?;
    sqlx::query_scalar::<_, i64>("SELECT id FROM artists WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound("artist"))?;
    let rows: Vec<TrackRow> = sqlx::query_as(
        "SELECT td.* FROM track_details td JOIN albums al ON al.id = td.album_id
         WHERE al.artist_id = ?
         ORDER BY al.year, al.title COLLATE NOCASE, al.id, COALESCE(td.disc_number, 1),
                  COALESCE(td.track_number, 1000000), td.start_ms, td.title COLLATE NOCASE",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let admin = p.role == Role::Admin;
    Ok(Json(
        rows.into_iter().map(|t| track_dto(t, admin)).collect(),
    ))
}

// Albums ----------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase")]
pub struct AlbumQuery {
    /// `title` (default), `artist`, `year` or `added` (newest first).
    pub sort: Option<String>,
    /// Only this artist's albums.
    pub artist_id: Option<i64>,
    pub offset: Option<i64>,
    pub limit: Option<i64>,
}

/// Albums.
#[utoipa::path(get, path = "/albums", tag = "library", params(AlbumQuery),
    responses((status = 200, body = Page<Album>), (status = 400, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn list_albums(
    State(state): State<AppState>,
    p: Principal,
    Query(q): Query<AlbumQuery>,
) -> ApiResult<Json<Page<Album>>> {
    p.require(Scope::Read)?;
    let (offset, limit) = Paging {
        offset: q.offset,
        limit: q.limit,
    }
    .resolve();
    let order = match q.sort.as_deref().unwrap_or("title") {
        "title" => "title COLLATE NOCASE, artist_name COLLATE NOCASE",
        "artist" => "artist_name COLLATE NOCASE, year, title COLLATE NOCASE",
        "year" => "year DESC, artist_name COLLATE NOCASE, title COLLATE NOCASE",
        "added" => "created_at DESC, id DESC",
        other => {
            return Err(ApiError::BadRequest(format!(
                "Unknown sort {other:?}. Use title, artist, year or added."
            )));
        }
    };

    let mut count = QueryBuilder::<Sqlite>::new("SELECT COUNT(*) FROM albums");
    let mut rows = QueryBuilder::<Sqlite>::new("SELECT * FROM album_summaries");
    if let Some(a) = q.artist_id {
        count.push(" WHERE artist_id = ").push_bind(a);
        rows.push(" WHERE artist_id = ").push_bind(a);
    }
    let total: i64 = count.build_query_scalar().fetch_one(&state.db).await?;
    rows.push(format_args!(" ORDER BY {order} LIMIT "))
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset);
    let items: Vec<AlbumRow> = rows.build_query_as().fetch_all(&state.db).await?;
    Ok(Json(Page {
        items: items.into_iter().map(Album::from).collect(),
        total,
        offset,
        limit,
    }))
}

/// An album and its tracks in play order.
#[utoipa::path(get, path = "/albums/{id}", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = AlbumDetail), (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn get_album(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<AlbumDetail>> {
    p.require(Scope::Read)?;
    let album = albums_by_ids(&state, &[id])
        .await?
        .pop()
        .ok_or(ApiError::NotFound("album"))?;
    let tracks: Vec<TrackRow> = sqlx::query_as(concat!(
        "SELECT * FROM track_details WHERE album_id = ?",
        track_order!()
    ))
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let admin = p.role == Role::Admin;
    Ok(Json(AlbumDetail {
        album,
        tracks: tracks.into_iter().map(|t| track_dto(t, admin)).collect(),
    }))
}

/// One track.
#[utoipa::path(get, path = "/tracks/{id}", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = Track), (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn get_track(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<Track>> {
    p.require(Scope::Read)?;
    if tonearm_core::is_provider_id(id) {
        return super::providers::library::track(&state.db, p.user_id, id)
            .await
            .map(Json);
    }
    Ok(Json(track_dto(
        track_row(&state, id).await?,
        p.role == Role::Admin,
    )))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RandomQuery {
    /// How many tracks, 1–500 (default 200).
    pub limit: Option<i64>,
}

/// Tracks from the whole library in random order, for shuffling everything.
#[utoipa::path(get, path = "/tracks/random", tag = "library", params(RandomQuery),
    responses((status = 200, body = Vec<Track>)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn random_tracks(
    State(state): State<AppState>,
    p: Principal,
    Query(q): Query<RandomQuery>,
) -> ApiResult<Json<Vec<Track>>> {
    p.require(Scope::Read)?;
    let limit = q.limit.unwrap_or(200).clamp(1, 500);
    let rows: Vec<TrackRow> =
        sqlx::query_as("SELECT * FROM track_details WHERE id NOT IN (SELECT id FROM discovery_exclusions) ORDER BY random() LIMIT ?")
            .bind(limit)
            .fetch_all(&state.db)
            .await?;
    let admin = p.role == Role::Admin;
    Ok(Json(
        rows.into_iter().map(|t| track_dto(t, admin)).collect(),
    ))
}

pub fn parse_lyrics(text: &str) -> Vec<LyricLine> {
    tonearm_library::lyrics::parse(text)
        .into_iter()
        .map(|(time_ms, text)| LyricLine { time_ms, text })
        .collect()
}

/// Embedded and adjacent lyrics take priority over optional LRCLIB results.
#[utoipa::path(get, path = "/tracks/{id}/lyrics", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, body = Lyrics), (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn get_lyrics(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<Lyrics>> {
    p.require(Scope::Read)?;
    if tonearm_core::is_provider_id(id) {
        return super::providers::library::lyrics(
            &super::providers::library::Context::from(&state),
            p.user_id,
            id,
        )
        .await
        .map(Json);
    }
    track_lyrics(&state.db, &state.enrichment, id)
        .await
        .map(Json)
}

pub(crate) async fn track_lyrics(
    db: &sqlx::SqlitePool,
    enrichment: &crate::enrichment::Enrichment,
    id: i64,
) -> ApiResult<Lyrics> {
    let row = load_track(db, id).await?;
    if let Some(lyrics) = row
        .lyrics
        .as_deref()
        .and_then(|text| lyric_result(text, "Embedded in file"))
    {
        return Ok(lyrics);
    }
    let path = std::path::Path::new(&row.path);
    for extension in tonearm_library::lyrics::SIDECAR_EXTENSIONS {
        let lrc = path.with_extension(extension);
        if tokio::fs::symlink_metadata(&lrc)
            .await
            .is_ok_and(|m| m.is_file())
            && let Ok(bytes) = tokio::fs::read(&lrc).await
            && let Some(lyrics) = lyric_result(
                &String::from_utf8_lossy(&bytes),
                &lrc.file_name().unwrap_or_default().to_string_lossy(),
            )
        {
            return Ok(lyrics);
        }
    }
    let song = crate::enrichment::Song {
        id,
        artist: &row.artist_name,
        album: &row.album_title,
        title: &row.title,
        duration_ms: row.duration_ms,
    };
    enrichment
        .lyrics(song)
        .await?
        .as_deref()
        .and_then(|text| lyric_result(text, "LRCLIB"))
        .ok_or(ApiError::NotFound("lyrics"))
}

fn lyric_result(text: &str, source: &str) -> Option<Lyrics> {
    let lines = parse_lyrics(text.trim_start_matches('\u{feff}'));
    lines
        .iter()
        .any(|line| !line.text.trim().is_empty())
        .then(|| Lyrics {
            synced: lines.iter().any(|l| l.time_ms.is_some()),
            lines,
            source: source.to_owned(),
        })
}

// Search ----------------------------------------------------------------------

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
    /// Words to look for; each matches the start of a word, accents ignored.
    pub q: String,
    /// Results per kind, 1–100 (default 20).
    pub limit: Option<i64>,
}

/// Turns user input into an FTS5 query: every word must match as a prefix.
#[must_use]
pub fn fts_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|t| t.trim_matches('\''))
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"*", t.replace('"', "\"\"")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

// Rank the prefix matches once. Each kind keeps its own top results even
// when another kind accounts for every high-scoring row in the library.
const SEARCH: &str = "
    WITH hits AS MATERIALIZED (
        SELECT kind, ref_id, bm25(search, 0, 0, 10, 1) AS score
        FROM search WHERE search MATCH ?1
    )
    SELECT kind, ref_id FROM (SELECT * FROM hits WHERE kind='artist' ORDER BY score LIMIT ?2)
    UNION ALL SELECT kind, ref_id FROM (SELECT * FROM hits WHERE kind='album' ORDER BY score LIMIT ?2)
    UNION ALL SELECT kind, ref_id FROM (SELECT * FROM hits WHERE kind='track' ORDER BY score LIMIT ?2)";

/// Searches artists, albums and tracks.
#[utoipa::path(get, path = "/search", tag = "library", params(SearchQuery),
    responses((status = 200, body = SearchResults)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn search(
    State(state): State<AppState>,
    p: Principal,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<SearchResults>> {
    p.require(Scope::Read)?;
    let limit = q.limit.unwrap_or(20).clamp(1, 100);
    let Some(fts) = fts_query(&q.q) else {
        return Ok(Json(SearchResults {
            artists: Vec::new(),
            albums: Vec::new(),
            tracks: Vec::new(),
        }));
    };

    let hits: Vec<(String, i64)> = sqlx::query_as(SEARCH)
        .bind(fts)
        .bind(limit)
        .fetch_all(&state.db)
        .await?;
    let ids = |kind: &str| {
        hits.iter()
            .filter(|(k, _)| k == kind)
            .map(|(_, id)| *id)
            .collect::<Vec<_>>()
    };
    let artists: Vec<ArtistRow> = sqlx::query_as(
        "SELECT a.* FROM json_each(?) j CROSS JOIN artist_summaries a ON a.id=j.value ORDER BY j.key",
    )
    .bind(sqlx::types::Json(ids("artist")))
    .fetch_all(&state.db)
    .await?;
    let artists = artists.into_iter().map(Artist::from).collect();
    let albums = albums_by_ids(&state, &ids("album")).await?;
    let admin = p.role == Role::Admin;
    let tracks: Vec<TrackRow> = sqlx::query_as(
        "SELECT t.* FROM json_each(?) j CROSS JOIN track_details t ON t.id=j.value ORDER BY j.key",
    )
    .bind(sqlx::types::Json(ids("track")))
    .fetch_all(&state.db)
    .await?;
    let tracks = tracks.into_iter().map(|t| track_dto(t, admin)).collect();
    Ok(Json(SearchResults {
        artists,
        albums,
        tracks,
    }))
}

// Stats and folders -----------------------------------------------------------

/// Library totals.
#[utoipa::path(get, path = "/library/stats", tag = "library",
    responses((status = 200, body = LibraryStats)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn stats(State(state): State<AppState>, p: Principal) -> ApiResult<Json<LibraryStats>> {
    p.require(Scope::Read)?;
    let r = sqlx::query!(
        r#"SELECT
            (SELECT COUNT(*) FROM artist_summaries WHERE album_count > 0) AS "artists!: i64",
            (SELECT COUNT(*) FROM albums) AS "albums!: i64",
            (SELECT COUNT(*) FROM tracks) AS "tracks!: i64",
            (SELECT COALESCE(SUM(duration_ms), 0) FROM tracks) AS "duration_ms!: i64",
            (SELECT COALESCE(SUM(size), 0) FROM files WHERE kind = 'audio') AS "size_bytes!: i64",
            (SELECT COUNT(*) FROM files WHERE error IS NOT NULL) AS "errors!: i64""#
    )
    .fetch_one(&state.db)
    .await?;
    Ok(Json(LibraryStats {
        artists: r.artists,
        albums: r.albums,
        tracks: r.tracks,
        duration_ms: r.duration_ms,
        size_bytes: r.size_bytes,
        files_with_errors: r.errors,
    }))
}

/// Folders scanned for music.
#[utoipa::path(get, path = "/library/roots", tag = "library",
    responses((status = 200, body = Vec<LibraryRoot>)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn list_roots(
    State(state): State<AppState>,
    p: Principal,
) -> ApiResult<Json<Vec<LibraryRoot>>> {
    p.require(Scope::Admin)?;
    let rows = sqlx::query!(
        r#"SELECT r.id AS "id!", r.path, r.created_at,
             (SELECT COUNT(*) FROM tracks t JOIN files f ON f.id = t.file_id WHERE f.root_id = r.id) AS "tracks!: i64"
           FROM library_roots r ORDER BY r.path"#
    )
    .fetch_all(&state.db)
    .await?;
    let mut excludes: HashMap<i64, Vec<LibraryExclude>> = HashMap::new();
    for e in sqlx::query_as!(
        LibraryExclude,
        r#"SELECT id AS "id!", root_id, path, created_at FROM library_excludes ORDER BY path"#
    )
    .fetch_all(&state.db)
    .await?
    {
        excludes.entry(e.root_id).or_default().push(e);
    }
    Ok(Json(
        rows.into_iter()
            .map(|r| LibraryRoot {
                available: std::fs::read_dir(&r.path).is_ok(),
                excludes: excludes.remove(&r.id).unwrap_or_default(),
                id: r.id,
                path: r.path,
                track_count: r.tracks,
                created_at: r.created_at,
            })
            .collect(),
    ))
}

/// Adds a folder to the library. Start a scan to index it.
#[utoipa::path(post, path = "/library/roots", tag = "library", request_body = NewRoot,
    responses((status = 201, body = LibraryRoot), (status = 400, body = ErrorBody),
              (status = 409, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn add_root(
    State(state): State<AppState>,
    p: Principal,
    Json(body): Json<NewRoot>,
) -> ApiResult<(StatusCode, Json<LibraryRoot>)> {
    p.require(Scope::Admin)?;
    let root = add_root_path(&state, &body.path).await?;
    Ok((StatusCode::CREATED, Json(root)))
}

/// Adds a library folder; shared by the API and startup configuration.
///
/// # Errors
/// Bad request if the path isn't an absolute, readable folder; conflict if it
/// overlaps an existing library folder.
pub async fn add_root_path(state: &AppState, path: &str) -> ApiResult<LibraryRoot> {
    let raw = PathBuf::from(path.trim());
    if !raw.is_absolute() {
        return Err(ApiError::BadRequest(
            "Use a full path, starting with /.".into(),
        ));
    }
    let path = tokio::fs::canonicalize(&raw).await.map_err(|_| {
        ApiError::BadRequest(format!(
            "{} doesn't exist or can't be read by the server.",
            raw.display()
        ))
    })?;
    if !path.is_dir() {
        return Err(ApiError::BadRequest(format!(
            "{} isn't a folder.",
            path.display()
        )));
    }
    let path_str = path
        .to_str()
        .ok_or_else(|| ApiError::BadRequest("The folder name isn't valid UTF-8.".into()))?
        .to_owned();
    let existing = sqlx::query_scalar!("SELECT path FROM library_roots")
        .fetch_all(&state.db)
        .await?;
    for e in existing {
        let e = PathBuf::from(e);
        if e == path {
            return Err(ApiError::Conflict(format!(
                "{} is already in the library.",
                path.display()
            )));
        }
        if path.starts_with(&e) || e.starts_with(&path) {
            return Err(ApiError::Conflict(format!(
                "{} overlaps {}, which is already in the library.",
                path.display(),
                e.display()
            )));
        }
    }
    let now = now();
    let id = sqlx::query_scalar!(
        r#"INSERT INTO library_roots (path, created_at) VALUES (?, ?) RETURNING id AS "id!""#,
        path_str,
        now
    )
    .fetch_one(&state.db)
    .await?;
    Ok(LibraryRoot {
        id,
        path: path_str,
        available: true,
        track_count: 0,
        created_at: now,
        excludes: Vec::new(),
    })
}

/// Removes a folder and everything indexed from it. Files on disk are not touched.
#[utoipa::path(delete, path = "/library/roots/{id}", tag = "library", params(("id" = i64, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)),
    security(("bearer" = ["admin"]), ("cookie" = [])))]
pub async fn delete_root(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    if state.scanner.running().await.is_some() {
        return Err(ApiError::Conflict(
            "Wait for the scan to finish, then try again.".into(),
        ));
    }
    let n = sqlx::query!("DELETE FROM library_roots WHERE id = ?", id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("library folder"));
    }
    // Albums, artists and artwork left without tracks are removed by the next
    // scan's clean-up; run it now so browsing is consistent immediately.
    state.scanner.clean_up_now().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::fts_query;

    #[test]
    fn parses_synced_and_plain_lyrics() {
        let lrc = "[ar:Lena Osk]\n[00:12.50]First line\n[01:02.3][00:05.00]Chorus\n\n[00:20]Last";
        let lines = super::parse_lyrics(lrc);
        let got: Vec<_> = lines.iter().map(|l| (l.time_ms, l.text.as_str())).collect();
        assert_eq!(
            got,
            [
                (Some(5_000), "Chorus"),
                (Some(12_500), "First line"),
                (Some(20_000), "Last"),
                (Some(62_300), "Chorus"),
            ]
        );
        let plain = super::parse_lyrics("One\n\nTwo");
        assert_eq!(plain.len(), 2);
        assert_eq!(plain[0].time_ms, None);
    }

    #[test]
    fn builds_prefix_queries_safely() {
        assert_eq!(
            fts_query("copper wi").as_deref(),
            Some("\"copper\"* \"wi\"*")
        );
        assert_eq!(fts_query("  \"); DROP --").as_deref(), Some("\"DROP\"*"));
        assert_eq!(fts_query("don't").as_deref(), Some("\"don't\"*"));
        assert_eq!(fts_query("—").as_deref(), None);
    }
}

/// Returns pending, unavailable, or ready with 512 linear waveform peaks
/// (0–255), estimated bpm/key, integrated LUFS, dBTP, PLR, loudness range
/// and smartFade intro/outro timing when available.
#[utoipa::path(get, path = "/tracks/{id}/analysis", tag = "library", params(("id" = i64, Path)),
    responses((status = 200, description = "Track analysis and status"), (status = 404, body = ErrorBody)),
    security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn analysis(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    p.require(Scope::Read)?;
    track_analysis(&state.db, &state.analysis, id)
        .await
        .map(Json)
}

pub(super) async fn track_analysis(
    db: &sqlx::SqlitePool,
    analysis: &tokio::sync::mpsc::Sender<i64>,
    id: i64,
) -> ApiResult<serde_json::Value> {
    #[derive(FromRow)]
    struct Measured {
        result: Option<sqlx::types::Json<serde_json::Value>>,
        pending: bool,
        lyrics: bool,
        instrumental: bool,
    }
    let row = sqlx::query_as::<_,Measured>(
        "SELECT json_set(x.result,'$.albumLufs',al.lufs,'$.albumPeakDb',al.peak_db,'$.profile',json(x.profile)) AS result,
            (x.profile IS NULL OR x.fade_version=0) AS pending,
            (length(trim(coalesce(t.lyrics,'')))>=32 OR EXISTS(
                SELECT 1 FROM lyric_cache WHERE track_id=t.id AND length(trim(text))>=32)) AS lyrics,
            (lower(trim(coalesce(t.genre,'')))='instrumental' OR lower(t.title) LIKE '%(instrumental)%'
             OR lower(t.title) LIKE '%[instrumental]%') AS instrumental
            FROM track_analysis x JOIN tracks t ON t.id=x.track_id
            LEFT JOIN album_loudness al ON al.album_id=t.album_id WHERE x.track_id=?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(ApiError::NotFound("track"))?;
    if let Some(sqlx::types::Json(mut result)) = row.result {
        if result["status"] == "ready" && row.pending {
            let _ = analysis.try_send(id);
        }
        if let Ok(profile) = serde_json::from_value(result["profile"].clone()) {
            result["textureHints"] =
                crate::analysis::texture::hints(&profile, row.lyrics, row.instrumental);
        }
        return Ok(result);
    }
    let _ = analysis.try_send(id);
    Ok(serde_json::json!({"status":"pending"}))
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct FolderMove {
    revision: i64,
    from_root: i64,
    from_path: String,
    to_root: i64,
    to_path: String,
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct FileMove {
    revision: i64,
    track_id: i64,
    start_ms: i64,
    size: i64,
    from_root: i64,
    from_file: String,
    to_root: i64,
    to_name: String,
    to_file: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in=Query)]
pub struct MoveQuery {
    /// Return relative download relocations newer than this catalog revision.
    pub since: Option<i64>,
}

/// Lightweight change tokens for offline collections. A client reading multiple
/// pages must check the token again before replacing its saved membership.
#[derive(Debug, serde::Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct Changes {
    instance: String,
    revision: i64,
    playlists: i64,
    favourites: i64,
    mixes: i64,
    day: i64,
    scanning: bool,
    #[sqlx(skip)]
    #[serde(rename = "folderMoves", skip_serializing_if = "Vec::is_empty")]
    folder_moves: Vec<FolderMove>,
    #[sqlx(skip)]
    #[serde(rename = "fileMoves", skip_serializing_if = "Vec::is_empty")]
    file_moves: Vec<FileMove>,
}

#[utoipa::path(get, path = "/library/changes", tag = "library",params(MoveQuery),
    responses((status = 200, body = Changes)), security(("bearer" = ["read"]), ("cookie" = [])))]
pub async fn changes(
    State(s): State<AppState>,
    p: Principal,
    Query(q): Query<MoveQuery>,
) -> ApiResult<Json<Changes>> {
    p.require(Scope::Read)?;
    let mut row:Changes = sqlx::query_as(
        "SELECT instance, revision, coalesce(playlists,0) AS playlists,
                coalesce(favourites,0) AS favourites, coalesce(mixes,0) AS mixes,
                unixepoch()/86400 AS day, EXISTS(SELECT 1 FROM scan_jobs WHERE status='running') AS scanning
         FROM download_revision LEFT JOIN download_account_revision ON user_id=? WHERE id=1",
    ).bind(p.user_id).fetch_one(&s.db).await?;
    if let Some(since) = q.since.filter(|r| !row.scanning && *r < row.revision) {
        row.folder_moves = sqlx::query_as(
            "SELECT * FROM folder_moves WHERE revision>? AND revision<=? ORDER BY revision",
        )
        .bind(since)
        .bind(row.revision)
        .fetch_all(&s.db)
        .await?;
        row.file_moves=sqlx::query_as("SELECT m.revision,t.id track_id,t.start_ms,f.size,m.from_root,m.from_file,m.to_root,m.to_name,m.to_file
            FROM file_moves m JOIN files f ON f.id=m.file_id JOIN file_facts x ON x.file_id=f.id AND x.digest=m.digest
            JOIN tracks t ON t.file_id=f.id WHERE m.revision>? AND m.revision<=? ORDER BY m.revision")
            .bind(since).bind(row.revision).fetch_all(&s.db).await?;
    }
    Ok(Json(row))
}
/// Embedded chapter starts relative to this track or CUE segment.
#[utoipa::path(get,path="/tracks/{id}/chapters",tag="library",params(("id"=i64,Path)),
    responses((status=200,description="Chapter titles and positions in milliseconds")),security(("bearer"=["read"]),("cookie"=[])))]
pub async fn chapters(
    State(state): State<AppState>,
    p: Principal,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    p.require(Scope::Read)?;
    let row = track_row(&state, id).await?;
    tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(row.path).map_err(|_| ApiError::NotFound("file"))?;
        Ok(Json(serde_json::json!(tonearm_library::chapters::read(
            file,
            row.start_ms,
            row.duration_ms
        ))))
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))?
}
