//! Exact-edition scans. Fetch only the manifest when opening a collection,
//! then cache each requested page. Never follow URLs supplied in the manifest.
use super::Enrichment;
use crate::{
    db::now,
    error::{ApiError, ApiResult},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::types::Json;
use std::path::Path;
use tonearm_library::{
    artwork,
    materials::{self, Item, Kind},
    tags::valid_id,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Page {
    number: u64,
    pub item: Item,
}

fn pages(release: &str, value: &Value) -> ApiResult<Vec<Page>> {
    let bad = ApiError::Provider("Cover Art Archive returned an invalid edition.");
    if let Some(url) = value["release"].as_str()
        && !url
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .is_some_and(|id| id.eq_ignore_ascii_case(release))
    {
        return Err(bad);
    }
    let mut result = Vec::new();
    for image in value["images"].as_array().ok_or(bad)? {
        let Some(number) = image["id"].as_u64().filter(|n| *n > 0) else {
            continue;
        };
        if image["approved"] == false || result.iter().any(|page: &Page| page.number == number) {
            continue;
        }
        let has = |kind: &str| {
            image["types"]
                .as_array()
                .is_some_and(|types| types.iter().any(|v| v == kind))
        };
        let (kind, label) = if has("Back") || image["back"] == true {
            (Kind::Back, "Back cover")
        } else if has("Medium") {
            (Kind::Disc, "Disc")
        } else if has("Booklet") {
            (Kind::Booklet, "Booklet")
        } else if has("Liner") || has("Spine") || has("Tray") {
            (Kind::Scan, "Scan")
        } else {
            continue;
        };
        let url = format!("https://coverartarchive.org/release/{release}/{number}");
        let comment = image["comment"].as_str().unwrap_or("").trim();
        let label = if comment.is_empty() {
            label.to_owned()
        } else {
            format!(
                "{label} · {}",
                comment.chars().take(120).collect::<String>()
            )
        };
        result.push(Page {
            number,
            item: Item {
                id: materials::key(&url),
                kind,
                label,
                mime: "image/jpeg".into(),
                bytes: None,
                source: "coverArtArchive".into(),
                source_url: Some(url),
            },
        });
        if result.len() >= materials::MAX_ITEMS {
            break;
        }
    }
    Ok(result)
}

impl Enrichment {
    pub(crate) async fn edition(&self, album: i64) -> ApiResult<Option<String>> {
        let id: Option<String> = sqlx::query_scalar(
            "SELECT CASE WHEN m.status='ignored' THEN NULL
             ELSE coalesce(nullif(m.release_id,''),a.musicbrainz_release_id) END
             FROM albums a LEFT JOIN album_matches m ON m.album_id=a.id WHERE a.id=?",
        )
        .bind(album)
        .fetch_optional(&self.db)
        .await?
        .ok_or(ApiError::NotFound("album"))?;
        Ok(id.filter(|v| valid_id(v)).map(|v| v.to_ascii_lowercase()))
    }

    pub(crate) async fn scans(
        &self,
        album: i64,
        release: &str,
    ) -> ApiResult<(&'static str, Vec<Page>)> {
        let _lock = self.album_lock(album).lock().await;
        if !self.settings().await?.cover_art {
            return Ok(("disabled", vec![]));
        }
        if self.edition(album).await?.as_deref() != Some(release) {
            return Ok(("unmatched", vec![]));
        }
        let cached: Option<(Json<Vec<Page>>, i64)> =
            sqlx::query_as("SELECT images,retry_at FROM edition_images WHERE release_id=?")
                .bind(release)
                .fetch_optional(&self.db)
                .await?;
        if let Some((images, until)) = &cached
            && *until > now()
        {
            return Ok((
                if images.0.is_empty() {
                    "missing"
                } else {
                    "available"
                },
                images.0.clone(),
            ));
        }
        let response = self
            .sources
            .art
            .json::<Value>(&format!("/release/{release}"), &[])
            .await
            .and_then(|v| v.map_or_else(|| Ok(vec![]), |value| pages(release, &value)));
        let Ok(found) = response else {
            return Ok(cached.map_or(("unavailable", vec![]), |(v, _)| ("stale", v.0)));
        };
        sqlx::query(
            "INSERT OR REPLACE INTO edition_images(release_id,images,retry_at) VALUES(?,?,?)",
        )
        .bind(release)
        .bind(Json(&found))
        .bind(now() + 7 * 86400)
        .execute(&self.db)
        .await?;
        if !self.settings().await?.cover_art
            || self.edition(album).await?.as_deref() != Some(release)
        {
            return Ok(("unmatched", vec![]));
        }
        Ok((
            if found.is_empty() {
                "missing"
            } else {
                "available"
            },
            found,
        ))
    }

    pub(crate) async fn page_bytes(
        &self,
        album: i64,
        release: &str,
        page: &Page,
        cache: &Path,
    ) -> ApiResult<Vec<u8>> {
        let _lock = self.album_lock(album).lock().await;
        let unavailable = || ApiError::NotFound("album material");
        if !self.settings().await?.cover_art
            || self.edition(album).await?.as_deref() != Some(release)
        {
            return Err(unavailable());
        }
        let dir = cache.join("edition-images");
        let dest = dir.join(materials::key(&format!("{release}/{}", page.number)));
        if let Ok(bytes) = tokio::fs::read(&dest).await
            && page.item.valid(&bytes)
        {
            return Ok(bytes);
        }
        let path = format!("/release/{release}/{}", page.number);
        let source = &self.sources.art;
        let bytes = match source
            .get(&format!("{path}-1200"), &[], 8 * 1024 * 1024)
            .await?
        {
            Some(bytes) => bytes,
            None => source
                .get(&path, &[], 16 * 1024 * 1024)
                .await?
                .ok_or_else(unavailable)?,
        };
        let jpeg = tokio::task::spawn_blocking(move || {
            let bad = ApiError::Provider("Cover Art Archive returned an invalid page.");
            let Some(mime) = materials::image_mime(&bytes) else {
                return Err(bad);
            };
            if mime == "image/jpeg" {
                Ok(bytes)
            } else {
                artwork::thumbnail(&bytes, 2400).map_err(|_| bad)
            }
        })
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))??;
        if !self.settings().await?.cover_art
            || self.edition(album).await?.as_deref() != Some(release)
        {
            return Err(unavailable());
        }
        if tokio::fs::create_dir_all(dir).await.is_ok() {
            let tmp = dest.with_extension(format!("{album}.tmp"));
            if tokio::fs::write(&tmp, &jpeg).await.is_ok() {
                let _ = tokio::fs::rename(tmp, dest).await;
            }
        }
        Ok(jpeg)
    }
}
