//! Optional, read-only enrichment of the server library. Album lookups are
//! separate from scanning. Lyric lookups are demand-driven.
pub(crate) mod acoustid;
mod albums;
pub(crate) mod archive;
mod http;
mod lyrics;
mod musicbrainz;
pub(crate) mod origins;
pub(crate) mod people;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use tokio::sync::{Mutex, Notify, broadcast};
use utoipa::ToSchema;

use crate::StartError;
use crate::error::ApiResult;
use crate::scanner::Scanner;
pub(crate) use albums::{AlbumMatch, MatchAction};
pub(crate) use lyrics::Song;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, FromRow, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OnlineSources {
    pub music_brainz: bool,
    pub cover_art: bool,
    pub lrclib: bool,
}

pub(crate) struct Enrichment {
    db: SqlitePool,
    sources: http::Sources,
    origins: origins::Origins,
    wake: Notify,
    recording_wake: Notify,
    config_dir: std::path::PathBuf,
    priority: Mutex<BTreeSet<i64>>,
    album_locks: [Mutex<()>; 32],
    lyric_locks: [Mutex<()>; 32],
    person_locks: [Mutex<()>; 32],
}

fn same(a: &str, b: &str) -> bool {
    fn normalize(s: &str) -> String {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    }
    !a.trim().is_empty() && normalize(a) == normalize(b)
}

impl Enrichment {
    fn new(db: SqlitePool, sources: http::Sources, config_dir: &std::path::Path) -> Self {
        Self {
            db,
            sources,
            origins: origins::Origins::default(),
            wake: Notify::new(),
            recording_wake: Notify::new(),
            config_dir: config_dir.to_owned(),
            priority: Mutex::new(BTreeSet::new()),
            album_locks: std::array::from_fn(|_| Mutex::new(())),
            lyric_locks: std::array::from_fn(|_| Mutex::new(())),
            person_locks: std::array::from_fn(|_| Mutex::new(())),
        }
    }

    pub(crate) fn start(
        db: SqlitePool,
        scanner: &Arc<Scanner>,
        config_dir: &std::path::Path,
    ) -> Result<Arc<Self>, StartError> {
        let service = Arc::new(Self::new(db, http::Sources::new()?, config_dir));
        service.watch(scanner);
        service.watch_recordings(scanner);
        service.watch_origins(scanner);
        Ok(service)
    }

    fn watch(self: &Arc<Self>, scanner: &Arc<Scanner>) {
        let worker = self.clone();
        let mut scans = scanner.subscribe();
        let weak = Arc::downgrade(scanner);
        tokio::spawn(async move {
            loop {
                if let Err(e) = worker.process_queue(&weak).await {
                    tracing::warn!(error=%e, "online library lookup paused");
                }
                // The subscription closes when the last scanner owner goes away.
                loop {
                    tokio::select! {
                        () = worker.wake.notified() => break,
                        () = tokio::time::sleep(Duration::from_mins(1)) => break,
                        event = scans.recv() => match event {
                            Ok(p) if p.phase == "done" => break,
                            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {},
                            Err(broadcast::error::RecvError::Closed) => return,
                        }
                    }
                }
            }
        });
    }

    pub async fn settings(&self) -> ApiResult<OnlineSources> {
        Ok(
            sqlx::query_as("SELECT * FROM enrichment_settings WHERE id=1")
                .fetch_one(&self.db)
                .await?,
        )
    }

    pub async fn configure(&self, options: OnlineSources) -> ApiResult<()> {
        sqlx::query(
            "UPDATE enrichment_settings SET music_brainz=?, cover_art=?, lrclib=? WHERE id=1",
        )
        .bind(options.music_brainz)
        .bind(options.cover_art)
        .bind(options.lrclib)
        .execute(&self.db)
        .await?;
        if !options.music_brainz {
            self.origins.clear().await;
        }
        self.wake.notify_one();
        Ok(())
    }
}
