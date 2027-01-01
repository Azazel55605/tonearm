//! Stable, private handles for items seen in the remote catalogues. Only
//! metadata is persisted. Account and stream resolution always happen at use.
use axum::{
    http::{HeaderMap, HeaderValue, header},
    response::Response,
};
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool, types::Json};
use tonearm_core::{
    ambient::{Format, Mix},
    is_provider_id,
};

use super::{
    Provider, ProviderPage, ambient, archive, check_enabled, http, radio, replay, ytmusic,
};
use crate::{
    AppState, ArtworkStore,
    api::dto::{AudioFormat, Lyrics, NameRef, ProviderRef, ReplayGain, Track, TrackFolder},
    error::{ApiError, ApiResult},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Details {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ambient: Option<Box<Mix>>,
    #[serde(skip)] // Stored in the column shared with listening history.
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub artist_id: Option<String>,
    pub explicit: Option<bool>,
    pub lyrics_available: Option<bool>,
    pub year: Option<i64>,
    pub number: Option<i64>,
    pub genre: Option<String>,
    pub bitrate: Option<i64>,
    pub codec: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    provider: String,
    remote_id: String,
    title: String,
    artist: Option<String>,
    album: Option<String>,
    duration_ms: Option<i64>,
    artwork_id: Option<i64>,
    details: Json<Details>,
}

// Group tracks from the same remote album for gapless playback. Use the
// track itself as the fallback so unrelated unknown albums never coalesce.
fn name_id(remote: Option<&str>, fallback: i64) -> i64 {
    remote.map_or(fallback, |key| {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(key.as_bytes());
        let hash = digest[..7]
            .iter()
            .fold(0_i64, |acc, &b| (acc << 8) | i64::from(b));
        (1 << 52) | (hash & ((1 << 52) - 1))
    })
}

fn extension(codec: &str, caf: bool) -> &'static str {
    match codec {
        "PCM" if caf => "caf",
        "FLAC" => "flac",
        "PCM" => "wav",
        "MP3" => "mp3",
        "Ogg" => "ogg",
        "Radio" => "radio",
        _ => "m4a",
    }
}

impl Row {
    fn track(self) -> Track {
        let provider = Provider::parse(&self.provider).unwrap_or(Provider::Ytmusic);
        let live = provider.live(&self.remote_id);
        let label = provider.label();
        let d = self.details.0;
        let codec = d
            .codec
            .unwrap_or_else(|| if live { "Radio" } else { "AAC" }.into());
        let mix = (provider == Provider::Ambient)
            .then(|| {
                d.ambient
                    .or_else(|| ambient::snapshot(&self.remote_id).map(Box::new))
            })
            .flatten();
        let generated = mix
            .as_deref()
            .map(|sound| sound.settings.format(Format::STANDARD));
        let layout = mix.as_deref().map(|m| (m.minutes, m.channels()));
        let caf = layout
            .zip(generated)
            .is_some_and(|((minutes, channels), f)| !f.fits_wav_for(minutes, channels));
        let ext = extension(&codec, caf);
        let artist = self.artist.unwrap_or_else(|| label.to_owned());
        let artist_id = name_id(d.artist_id.as_deref(), self.id);
        Track {
            id: self.id,
            credits: Vec::new(),
            title: self.title,
            artist: NameRef {
                id: artist_id,
                name: artist.clone(),
            },
            album_artist: NameRef {
                id: artist_id,
                name: artist,
            },
            album: NameRef {
                id: name_id(d.album_id.as_deref(), self.id),
                name: self.album.unwrap_or_default(),
            },
            provider: Some(ProviderRef {
                ambient: mix,
                provider: self.provider,
                id: self.remote_id,
                live,
                album_id: d.album_id,
                artist_id: d.artist_id,
                explicit: d.explicit,
                lyrics_available: if provider == Provider::Ytmusic {
                    d.lyrics_available
                } else {
                    Some(false)
                },
            }),
            track_number: d.number,
            disc_number: None,
            year: d.year,
            genre: d.genre,
            composer: None,
            duration_ms: self.duration_ms.unwrap_or_default(),
            start_ms: 0,
            end_ms: None,
            format: AudioFormat {
                codec,
                sample_rate: generated.map(|f| i64::from(f.sample_rate)),
                bit_depth: generated.map(|f| i64::from(f.bit_depth)),
                channels: layout.map(|(_, channels)| i64::from(channels)),
                bitrate_kbps: d.bitrate,
                lossless: matches!(ext, "wav" | "flac" | "caf"),
            },
            file_size: layout.zip(generated).map_or(0, |((minutes, channels), f)| {
                i64::try_from(f.stream_len_for(minutes, channels)).unwrap_or_default()
            }),
            file_name: format!("{}.{ext}", self.id),
            file_digest: None,
            lyrics_revision: None,
            folder: TrackFolder {
                root_id: 0,
                root_name: label.into(),
                path: String::new(),
            },
            path: None,
            replay_gain: ReplayGain::default(),
            loudness: tonearm_core::loudness::Loudness::default(),
            musicbrainz_recording_id: None,
            musicbrainz_release_id: None,
            acoustid_id: None,
            has_acoustid_fingerprint: false,
            recording_tags: None,
            identification_source: None,
            identified_artist: None,
            identified_title: None,
            has_lyrics: d.lyrics_available.unwrap_or(false),
            artwork_id: self.artwork_id,
            stream_url: format!("/api/v1/tracks/{}/stream", self.id),
        }
    }
}

pub(super) async fn register(
    s: &AppState,
    user: i64,
    mut page: ProviderPage,
) -> ApiResult<ProviderPage> {
    if page.items.is_empty() {
        return Ok(page);
    }
    let mut tx = s.db.begin().await?;
    for item in &mut page.items {
        if item.provider == Provider::Tidal {
            continue;
        }
        if let Some(url) = item.artwork.as_ref().filter(|url| url.len() <= 4096) {
            item.artwork_id = Some(
                sqlx::query_scalar(
                    "INSERT INTO provider_artwork(user_id,provider,url) VALUES(?,?,?)
                 ON CONFLICT(user_id,provider,url) DO UPDATE SET url=excluded.url RETURNING id",
                )
                .bind(user)
                .bind(item.provider.key())
                .bind(url)
                .fetch_one(&mut *tx)
                .await?,
            );
        }
        if item.stream.is_none() {
            continue;
        }
        // Preserve richer album metadata if the same song appears in a
        // sparse playlist. json_patch removes nulls in the inner merge.
        let row: Row = sqlx::query_as(
            "INSERT INTO provider_tracks(
                user_id, provider, remote_id, title, artist, album, duration_ms, artwork_id, details
             ) VALUES(?,?,?,?,?,?,?,?,json_patch('{}',?))
             ON CONFLICT(user_id,provider,remote_id) DO UPDATE SET
               title=excluded.title,
               artist=coalesce(excluded.artist,artist),
               album=coalesce(excluded.album,album),
               duration_ms=coalesce(excluded.duration_ms,duration_ms),
               artwork_id=coalesce(excluded.artwork_id,artwork_id),
               details=json_patch(details,excluded.details)
             RETURNING *",
        )
        .bind(user)
        .bind(item.provider.key())
        .bind(&item.id)
        .bind(&item.title)
        .bind(&item.subtitle)
        .bind(&item.details.album)
        .bind(item.duration_ms.and_then(|ms| i64::try_from(ms).ok()))
        .bind(item.artwork_id)
        .bind(Json(&item.details))
        .fetch_one(&mut *tx)
        .await?;
        item.artwork_id = row.artwork_id;
        item.track = Some(row.track());
    }
    tx.commit().await?;
    Ok(page)
}

pub(crate) async fn tracks(
    db: &mut SqliteConnection,
    user: i64,
    ids: &[i64],
) -> sqlx::Result<Vec<Track>> {
    if !ids.iter().copied().any(is_provider_id) {
        return Ok(vec![]);
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT * FROM provider_tracks WHERE user_id=? AND id IN (SELECT value FROM json_each(?))",
    )
    .bind(user)
    .bind(Json(ids))
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Row::track).collect())
}

pub(crate) async fn track(db: &SqlitePool, user: i64, id: i64) -> ApiResult<Track> {
    sqlx::query_as::<_, Row>("SELECT * FROM provider_tracks WHERE user_id=? AND id=?")
        .bind(user)
        .bind(id)
        .fetch_optional(db)
        .await?
        .map(Row::track)
        .ok_or(ApiError::NotFound("track"))
}

/// Owned by a receiver host. Keeping the full `AppState` here would keep
/// the host itself alive through the receiver registry.
pub(crate) struct Context {
    pub db: SqlitePool,
    pub enrichment: std::sync::Arc<crate::enrichment::Enrichment>,
    pub artwork: ArtworkStore,
    pub(super) settings: std::sync::Arc<crate::config::Settings>,
    pub(super) providers: std::sync::Arc<super::Providers>,
}

impl From<&AppState> for Context {
    fn from(s: &AppState) -> Self {
        Self {
            db: s.db.clone(),
            enrichment: s.enrichment.clone(),
            artwork: s.artwork.clone(),
            settings: s.settings.clone(),
            providers: s.providers.clone(),
        }
    }
}

/// Only for IDs already admitted to a shared queue or its active media grant.
pub(crate) async fn queue_owner(db: &SqlitePool, id: i64) -> ApiResult<i64> {
    sqlx::query_scalar("SELECT t.user_id FROM provider_tracks t JOIN providers p ON p.provider=t.provider
        WHERE t.id=? AND p.enabled AND (t.provider IN ('tunein','sunshine','orf','ard','archive','ambient','podcasts') OR EXISTS(
           SELECT 1 FROM provider_accounts a WHERE a.provider=t.provider AND a.user_id=t.user_id AND a.credentials IS NOT NULL))")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound("track"))
}

pub(crate) async fn stream(
    s: &Context,
    user: i64,
    id: i64,
    headers: &HeaderMap,
) -> ApiResult<Response> {
    stream_as(s, user, id, headers, None).await
}

pub(crate) async fn stream_as(
    s: &Context,
    user: i64,
    id: i64,
    headers: &HeaderMap,
    receiver: Option<&tonearm_cast::upnp::AudioOutput>,
) -> ApiResult<Response> {
    let item = track(&s.db, user, id)
        .await?
        .provider
        .ok_or(ApiError::NotFound("track"))?;
    let provider = Provider::parse(&item.provider)?;
    check_enabled(&s.db, &s.providers, provider).await?;
    let mut res = match provider {
        Provider::Ytmusic => ytmusic::stream(s, user, &item.id, headers).await?,
        Provider::Podcasts => super::podcasts::stream(s, user, &item.id, headers).await?,
        Provider::Archive => archive::stream(&s.providers, &item.id, headers).await?,
        Provider::Ambient => {
            let mix = item.ambient.as_deref().ok_or(ApiError::NotFound("mix"))?;
            // A grant's byte offsets depend on its exact negotiated format.
            let (format, channels) = if let Some(audio) = receiver {
                let (Some(sample_rate), Some(bit_depth), Some(channels)) =
                    (audio.sample_rate, audio.bit_depth, audio.channels)
                else {
                    return Err(ApiError::NotFound("cast stream"));
                };
                (
                    Format {
                        sample_rate,
                        bit_depth,
                    },
                    channels,
                )
            } else {
                (mix.settings.format(Format::STANDARD), mix.channels())
            };
            ambient::stream(&s.providers, user, mix, format, channels, headers)?
        }
        Provider::Tidal => return Err(super::invalid()),
        Provider::Orf | Provider::Ard if !item.live => {
            replay::stream(&s.providers, provider, &item.id, headers).await?
        }
        _ => radio::stream(&s.providers, provider, &item.id, true).await?,
    };
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store, no-transform"),
    );
    Ok(res)
}

pub(crate) async fn lyrics(s: &Context, user: i64, id: i64) -> ApiResult<Lyrics> {
    let item = track(&s.db, user, id)
        .await?
        .provider
        .filter(|r| r.provider == "ytmusic")
        .ok_or(ApiError::NotFound("lyrics"))?;
    check_enabled(&s.db, &s.providers, Provider::Ytmusic).await?;
    let result = ytmusic::lyrics(s, user, &item.id).await;
    if matches!(result, Ok(_) | Err(ApiError::NotFound(_))) {
        // Keep only availability, never a copy of the lyrics.
        sqlx::query(
            "UPDATE provider_tracks SET details=json_set(details,'$.lyrics_available',json(?))
             WHERE user_id=? AND id=?",
        )
        .bind(if result.is_ok() { "true" } else { "false" })
        .bind(user)
        .bind(id)
        .execute(&s.db)
        .await?;
    }
    result
}

pub(crate) async fn artwork(
    s: &Context,
    user: i64,
    id: i64,
    size: Option<u32>,
) -> ApiResult<Vec<u8>> {
    let _guard = s.providers.covers[usize::from(id.to_le_bytes()[0]) % s.providers.covers.len()]
        .lock()
        .await;
    let (url, hash, provider): (String, Option<String>, String) =
        sqlx::query_as("SELECT url,hash,provider FROM provider_artwork WHERE user_id=? AND id=?")
            .bind(user)
            .bind(id)
            .fetch_optional(&s.db)
            .await?
            .ok_or(ApiError::NotFound("artwork"))?;
    check_enabled(&s.db, &s.providers, Provider::parse(&provider)?).await?;
    let size = Some(size.unwrap_or(1024));
    if let Some(hash) = hash
        && let Ok(data) = s.artwork.read(&hash, size).await
    {
        return Ok(data);
    }
    let url = if provider == "podcasts" {
        super::podcasts::cover(s, user, &url).await?
    } else {
        url
    };
    let mut response = s.providers.http.open(&url, false, None).await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| http::unreachable())? {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return Err(http::malformed());
        }
        bytes.extend_from_slice(&chunk);
    }
    let store = s.artwork.clone();
    let hash = tokio::task::spawn_blocking(move || -> ApiResult<_> {
        let (w, h) = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|_| http::malformed())?
            .into_dimensions()
            .map_err(|_| http::malformed())?;
        if w.saturating_mul(h) > 16_777_216 || w.max(h) > 8192 {
            return Err(http::malformed());
        }
        let jpeg =
            tonearm_library::artwork::thumbnail(&bytes, 1024).map_err(|_| http::malformed())?;
        let hash = ArtworkStore::hash(&jpeg);
        store.put(&hash, &jpeg)?;
        Ok(hash)
    })
    .await
    .map_err(|_| http::malformed())??;
    sqlx::query("UPDATE provider_artwork SET hash=? WHERE id=?")
        .bind(&hash)
        .bind(id)
        .execute(&s.db)
        .await?;
    s.artwork.read(&hash, size).await
}
