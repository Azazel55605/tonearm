use serde_json::{Value, json};
use sqlx::SqliteConnection;

use crate::favourites::catalog_items;
use crate::{Catalog, Error, Kind, NewPlay, Scope, invalid};

pub(crate) const BATCH_LIMIT: usize = 5_000;
const FUTURE_SLACK_MS: i64 = 5 * 60_000;

impl NewPlay {
    /// Apply the same clock tolerance before sending and on receipt.
    #[must_use]
    pub fn starts_in_future(&self, now: i64) -> bool {
        self.started_at > now.saturating_add(FUTURE_SLACK_MS)
    }
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn validate(plays: &[NewPlay]) -> Result<(), Error> {
    if plays.len() > BATCH_LIMIT {
        return Err(invalid("Send at most 5,000 plays at a time."));
    }
    for p in plays {
        if !valid_id(&p.id) {
            return Err(invalid(
                "Each play needs an id of letters, digits and dashes.",
            ));
        }
        if p.played_ms < 0 {
            return Err(invalid("A play can't last less than nothing."));
        }
    }
    Ok(())
}

// The outbox can span a device clock correction. Acknowledge valid IDs
// immediately and tell the sender exactly which timestamps to retry later.
pub(crate) async fn upload(
    db: &mut SqliteConnection,
    scope: Scope,
    plays: Vec<NewPlay>,
    now: i64,
) -> Result<Value, Error> {
    validate(&plays)?;
    let (ready, future): (Vec<_>, Vec<_>) =
        plays.into_iter().partition(|p| !p.starts_in_future(now));
    if ready.is_empty() && !future.is_empty() {
        return Err(invalid("A play can't start in the future."));
    }
    let recorded = insert(db, scope, ready).await?;
    let mut reply = json!({"recorded":recorded});
    if !future.is_empty() {
        reply["deferredIds"] = json!(future.into_iter().map(|p| p.id).collect::<Vec<_>>());
    }
    Ok(reply)
}

pub(crate) async fn record(
    db: &mut SqliteConnection,
    scope: Scope,
    plays: Vec<NewPlay>,
    now_ms: i64,
) -> Result<u64, Error> {
    validate(&plays)?;
    if plays.iter().any(|p| p.starts_in_future(now_ms)) {
        return Err(invalid("A play can't start in the future."));
    }
    insert(db, scope, plays).await
}

async fn insert(
    db: &mut SqliteConnection,
    scope: Scope,
    plays: Vec<NewPlay>,
) -> Result<u64, Error> {
    let mut recorded = 0;
    for p in plays {
        let track = scope.private(p.track_id);
        let known: Option<(i64, String, String, String, String)> = match track {
            Some(id) if matches!(scope, Scope::Server(_)) && tonearm_core::is_provider_id(id) => {
                sqlx::query_as("SELECT id,key,title,artist,album FROM provider_listening_tracks WHERE user_id=? AND id=?")
                    .bind(scope.owner()).bind(id).fetch_optional(&mut *db).await?
            }
            Some(id) => {
                sqlx::query_as("SELECT id,key,title,artist,album FROM listening_tracks WHERE id=?")
                    .bind(id)
                    .fetch_optional(&mut *db)
                    .await?
            }
            None => None,
        };
        let (track_id, key, title, artist, album) = match known {
            Some((id, key, title, artist, album)) => (Some(id), key, title, artist, album),
            None => (
                None,
                String::new(),
                p.title.unwrap_or_else(|| "Unknown track".into()),
                p.artist.unwrap_or_else(|| "Unknown artist".into()),
                p.album.unwrap_or_else(|| "Unknown album".into()),
            ),
        };
        let done = sqlx::query(
            "INSERT OR IGNORE INTO plays(id,user_id,track_id,track_key,started_at,played_ms,counted,title,artist,album)
             VALUES(?,?,?,?,?,?,?,?,?,?)",
        )
        .bind(&p.id)
        .bind(scope.owner())
        .bind(track_id)
        .bind(key)
        .bind(p.started_at)
        .bind(p.played_ms)
        .bind(p.counted)
        .bind(title)
        .bind(artist)
        .bind(album)
        .execute(&mut *db)
        .await?;
        recorded += done.rows_affected();
    }
    Ok(recorded)
}

type PlayRow = (String, Option<i64>, i64, i64, String, String, String, i64);

pub(crate) async fn list<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    before: Option<i64>,
    limit: Option<i64>,
) -> Result<Value, Error> {
    let limit = limit.unwrap_or(100).clamp(1, 200);
    // Ordinary cursors are millisecond timestamps. When two devices started in
    // the same millisecond, use the negative rowid of the first unread play.
    // This stays numeric and still works if the last visible play is removed.
    let before = before.unwrap_or(i64::MAX);
    let (time, row) = if before < 0 {
        let row = before.checked_neg().ok_or(Error::Route)?;
        let time: i64 = sqlx::query_scalar(
            "SELECT started_at FROM plays WHERE user_id=? AND rowid=? AND counted=1",
        )
        .bind(scope.owner())
        .bind(row)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(Error::Route)?;
        (time, row)
    } else {
        (before, 0)
    };
    let mut rows: Vec<PlayRow> = sqlx::query_as(
        "SELECT id,track_id,started_at,played_ms,title,artist,album,rowid FROM plays
         WHERE user_id=? AND counted=1 AND (started_at,rowid)<=(?,?)
         ORDER BY started_at DESC, rowid DESC LIMIT ?",
    )
    .bind(scope.owner())
    .bind(time)
    .bind(row)
    .bind(limit + 1)
    .fetch_all(&mut *db)
    .await?;
    let next = if rows.len() > usize::try_from(limit).unwrap_or_default() {
        let unread = rows.pop();
        rows.last()
            .zip(unread)
            .map(|(last, next)| if last.2 == next.2 { -next.7 } else { last.2 })
    } else {
        None
    };
    let ids: Vec<i64> = rows.iter().filter_map(|r| r.1).collect();
    let tracks = catalog_items(db, catalog, Kind::Track, &ids).await?;
    let plays: Vec<Value> = rows
        .into_iter()
        .map(
            |(id, track_id, started_at, played_ms, title, artist, album, _)| {
                let track = track_id.and_then(|t| tracks.get(&t).cloned());
                json!({
                    "id": id,
                    "trackId": track_id.filter(|_| track.is_some()).map(|t| scope.public(t)),
                    "track": track,
                    "startedAt": started_at,
                    "playedMs": played_ms,
                    "title": title,
                    "artist": artist,
                    "album": album,
                })
            },
        )
        .collect();
    Ok(json!({ "plays": plays, "next": next }))
}

pub(crate) async fn remove(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<(), Error> {
    let done = sqlx::query("DELETE FROM plays WHERE id=? AND user_id=?")
        .bind(id)
        .bind(scope.owner())
        .execute(db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound("play"));
    }
    Ok(())
}

pub(crate) async fn clear(db: &mut SqliteConnection, scope: Scope) -> Result<(), Error> {
    sqlx::query("DELETE FROM plays WHERE user_id=?")
        .bind(scope.owner())
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, TestCatalog, Track};

    fn new(id: &str, track: i64, at: i64, counted: bool) -> NewPlay {
        NewPlay {
            id: id.into(),
            track_id: track,
            started_at: at,
            played_ms: 120_000,
            counted,
            title: Some("Sent title".into()),
            artist: Some("Sent artist".into()),
            album: Some("Sent album".into()),
        }
    }

    #[tokio::test]
    async fn records_once_lists_counted_newest_first_and_pages() {
        let pool = testing::db().await;
        testing::add(&pool, &Track::new(1, "One")).await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        let batch = vec![
            new("a", 1, 1_000, true),
            new("b", 1, 2_000, false),
            new("c", 1, 3_000, true),
        ];
        assert_eq!(record(&mut db, me, batch.clone(), 10_000).await.unwrap(), 3);
        assert_eq!(
            record(&mut db, me, batch, 10_000).await.unwrap(),
            0,
            "a batch sent twice"
        );
        let page = list(&mut db, me, &TestCatalog, None, Some(1))
            .await
            .unwrap();
        assert_eq!(page["plays"][0]["id"], "c");
        assert_eq!(
            page["plays"][0]["title"], "One",
            "library text wins over sent text"
        );
        assert_eq!(page["plays"][0]["track"]["title"], "One");
        assert_eq!(page["next"], 3_000);
        let rest = list(&mut db, me, &TestCatalog, Some(3_000), Some(1))
            .await
            .unwrap();
        assert_eq!(rest["plays"][0]["id"], "a", "skips aren't listed");
        let end = list(&mut db, me, &TestCatalog, Some(1_000), Some(1))
            .await
            .unwrap();
        assert_eq!(end["plays"], serde_json::json!([]));
        assert_eq!(end["next"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn tied_times_page_without_loss_and_duplicate_ids_are_scoped_by_owner() {
        let pool = testing::db().await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        let batch = vec![new("a", 1, 1000, true), new("b", 1, 1000, true)];
        assert_eq!(record(&mut db, me, batch.clone(), 2000).await.unwrap(), 2);
        let other = Scope::Server(2);
        assert_eq!(record(&mut db, other, batch, 2000).await.unwrap(), 2);
        let first = list(&mut db, me, &TestCatalog, None, Some(1))
            .await
            .unwrap();
        let cursor = first["next"].as_i64().unwrap();
        remove(&mut db, me, first["plays"][0]["id"].as_str().unwrap())
            .await
            .unwrap();
        assert!(
            list(&mut db, other, &TestCatalog, Some(cursor), Some(1))
                .await
                .is_err()
        );
        let next = list(&mut db, me, &TestCatalog, Some(cursor), Some(1))
            .await
            .unwrap();
        assert_eq!(next["plays"].as_array().unwrap().len(), 1);
        assert_ne!(next["plays"][0]["id"], first["plays"][0]["id"]);
        assert!(next["next"].is_null());
    }

    #[tokio::test]
    async fn missing_tracks_keep_the_sent_text_and_bad_plays_are_refused() {
        let pool = testing::db().await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        record(&mut db, me, vec![new("gone", 99, 1_000, true)], 10_000)
            .await
            .unwrap();
        let page = list(&mut db, me, &TestCatalog, None, None).await.unwrap();
        assert_eq!(page["plays"][0]["trackId"], serde_json::Value::Null);
        assert_eq!(page["plays"][0]["track"], serde_json::Value::Null);
        assert_eq!(page["plays"][0]["artist"], "Sent artist");
        let future = record(&mut db, me, vec![new("f", 99, 400_000, true)], 10_000).await;
        assert!(
            matches!(future, Err(Error::Invalid(m)) if m == "A play can't start in the future.")
        );
        let bad = record(&mut db, me, vec![new("no spaces", 99, 1, true)], 10_000).await;
        assert!(matches!(bad, Err(Error::Invalid(_))));
        let many = (0..5_001)
            .map(|n| new(&format!("m{n}"), 99, 1, true))
            .collect();
        assert!(matches!(
            record(&mut db, me, many, 10_000).await,
            Err(Error::Invalid(_))
        ));
    }

    #[tokio::test]
    async fn remove_and_clear_only_touch_the_owner() {
        let pool = testing::db().await;
        let mut db = pool.acquire().await.unwrap();
        record(
            &mut db,
            Scope::Server(1),
            vec![new("a", 1, 1, true), new("b", 1, 2, true)],
            10,
        )
        .await
        .unwrap();
        record(&mut db, Scope::Server(2), vec![new("x", 1, 1, true)], 10)
            .await
            .unwrap();
        assert!(matches!(
            remove(&mut db, Scope::Server(2), "a").await,
            Err(Error::NotFound("play"))
        ));
        remove(&mut db, Scope::Server(1), "a").await.unwrap();
        clear(&mut db, Scope::Server(1)).await.unwrap();
        let mine = list(&mut db, Scope::Server(1), &TestCatalog, None, None)
            .await
            .unwrap();
        assert_eq!(mine["plays"], serde_json::json!([]));
        let theirs = list(&mut db, Scope::Server(2), &TestCatalog, None, None)
            .await
            .unwrap();
        assert_eq!(theirs["plays"][0]["id"], "x");
    }
}
