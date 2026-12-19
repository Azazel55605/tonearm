//! Only queried on demand after the file and adjacent LRC have been checked.
use std::time::Duration;

use serde::Deserialize;
use tokio::time::timeout;

use super::{Enrichment, same};
use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::scanner::{UNKNOWN_ALBUM, UNKNOWN_ARTIST};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResultRow {
    track_name: String,
    artist_name: String,
    duration: f64,
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

pub(crate) struct Song<'a> {
    pub id: i64,
    pub artist: &'a str,
    pub album: &'a str,
    pub title: &'a str,
    pub duration_ms: i64,
}

impl Song<'_> {
    fn choose(&self, row: ResultRow) -> Option<String> {
        if row.instrumental
            || !same(self.title, &row.track_name)
            || !same(self.artist, &row.artist_name)
            || (row.duration - f64::from(self.seconds()?)).abs() > 2.0
        {
            return None;
        }
        let usable = |text: &str, timed: bool| {
            text.len() <= 256 * 1024
                && tonearm_library::lyrics::parse(text)
                    .iter()
                    .any(|(stamp, line)| (!timed || stamp.is_some()) && !line.trim().is_empty())
        };
        row.synced_lyrics
            .filter(|s| usable(s, true))
            .or_else(|| row.plain_lyrics.filter(|s| usable(s, false)))
    }

    fn seconds(&self) -> Option<u32> {
        let s = u32::try_from(self.duration_ms.saturating_add(500) / 1000).ok()?;
        (1..=3600).contains(&s).then_some(s)
    }
}

impl Enrichment {
    pub(crate) async fn lyrics(&self, song: Song<'_>) -> ApiResult<Option<String>> {
        let Some(seconds) = song.seconds() else {
            return Ok(None);
        };
        if song.artist == UNKNOWN_ARTIST
            || song.title.trim().is_empty()
            || [song.artist, song.album, song.title]
                .iter()
                .any(|s| s.len() > 512)
        {
            return Ok(None);
        }
        // Coalesce requests from the player, downloads and a receiver. Bound
        // the number of locks independently of the size of the library.
        let _guard = self.lyric_locks
            [usize::try_from(song.id).unwrap_or_default() % self.lyric_locks.len()]
        .lock()
        .await;
        let cached: Option<(Option<String>,)> = sqlx::query_as(
            "SELECT text FROM lyric_cache WHERE track_id=? AND (text IS NOT NULL OR retry_after>?)",
        )
        .bind(song.id)
        .bind(now())
        .fetch_optional(&self.db)
        .await?;
        if let Some((text,)) = cached {
            return Ok(text);
        }
        if !self.settings().await?.lrclib {
            return Ok(None);
        }
        let seconds = seconds.to_string();
        let mut query = vec![
            ("track_name", song.title),
            ("artist_name", song.artist),
            ("duration", &seconds),
        ];
        if song.album != UNKNOWN_ALBUM && !song.album.is_empty() {
            query.push(("album_name", song.album));
        }
        let response = timeout(
            Duration::from_secs(6),
            self.sources.lyrics.json::<ResultRow>("/get", &query),
        )
        .await;
        let (text, retry) = match response {
            Ok(Ok(row)) => (row.and_then(|r| song.choose(r)), 86_400),
            _ => (None, 300),
        };
        // A rescan during the request may have removed or retagged this track.
        let changed = sqlx::query("INSERT INTO lyric_cache(track_id,text,retry_after)
            SELECT id,?,? FROM track_details WHERE id=? AND title=? AND artist_name=? AND album_title=? AND duration_ms=?
            ON CONFLICT(track_id) DO UPDATE SET text=excluded.text,retry_after=excluded.retry_after")
            .bind(&text).bind(now()+retry).bind(song.id).bind(song.title).bind(song.artist)
            .bind(song.album).bind(song.duration_ms).execute(&self.db).await?;
        if changed.rows_affected() == 0 {
            return Err(ApiError::NotFound("lyrics"));
        }
        Ok(text)
    }
}
