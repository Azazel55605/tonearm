use serde_json::{Value, json};
use sqlx::SqliteConnection;

use crate::favourites::catalog_items;
use crate::{Catalog, Error, Kind, Period, Scope};

const TOP: i64 = 10;

/// `group` is a fixed column of `listening_tracks`, never user input.
async fn top<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    kind: Kind,
    group: &'static str,
    since: i64,
) -> Result<Vec<Value>, Error> {
    let rows: Vec<(i64, i64)> = sqlx::QueryBuilder::new("SELECT t.")
    .push(group)
    .push(", count(*) AS n FROM plays p JOIN listening_tracks t ON t.id=p.track_id WHERE p.user_id=")
    .push_bind(scope.owner())
    .push(" AND p.counted=1 AND p.started_at>=")
    .push_bind(since)
    .push(" GROUP BY 1 ORDER BY n DESC, max(p.started_at) DESC, 1 LIMIT ")
    .push_bind(TOP)
    .build_query_as()
    .fetch_all(&mut *db)
    .await?;
    let ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let items = catalog_items(db, catalog, kind, &ids).await?;
    let field = kind.as_str();
    Ok(rows
        .into_iter()
        .filter_map(|(id, n)| {
            items
                .get(&id)
                .map(|item| json!({ field: item, "plays": n }))
        })
        .collect())
}

pub(crate) async fn stats<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    period: Period,
    now_ms: i64,
) -> Result<Value, Error> {
    let since = period.since(now_ms);
    let (listened, plays): (i64, i64) = sqlx::query_as(
        "SELECT coalesce(sum(played_ms),0), count(*) FROM plays
         WHERE user_id=? AND counted=1 AND started_at>=?",
    )
    .bind(scope.owner())
    .bind(since)
    .fetch_one(&mut *db)
    .await?;
    let artists = top(db, scope, catalog, Kind::Artist, "artist_id", since).await?;
    let albums = top(db, scope, catalog, Kind::Album, "album_id", since).await?;
    let tracks = top(db, scope, catalog, Kind::Track, "id", since).await?;
    Ok(json!({
        "period": period,
        "listenedMs": listened,
        "plays": plays,
        "artists": artists,
        "albums": albums,
        "tracks": tracks,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DAY_MS;
    use crate::testing::{self, TestCatalog, Track};

    #[tokio::test]
    async fn ranks_within_the_period() {
        let pool = testing::db().await;
        let mut a = Track::new(1, "A1");
        a.artist = "Ann";
        a.album_artist = "Ann";
        a.album = "First";
        testing::add(&pool, &a).await;
        let mut b = Track::new(2, "B1");
        b.artist = "Bob";
        b.album_artist = "Bob";
        b.album = "Second";
        testing::add(&pool, &b).await;
        let now = 400 * DAY_MS;
        testing::play(&pool, 1, 1, &[now - DAY_MS, now - 2 * DAY_MS], true).await;
        testing::play(
            &pool,
            1,
            2,
            &[now - DAY_MS, now - 20 * DAY_MS, now - 21 * DAY_MS],
            true,
        )
        .await;
        testing::play(&pool, 1, 2, &[now - DAY_MS], false).await; // a skip: not counted
        let mut db = pool.acquire().await.unwrap();
        let week = stats(&mut db, Scope::Server(1), &TestCatalog, Period::Week, now)
            .await
            .unwrap();
        assert_eq!(week["plays"], 3);
        assert_eq!(week["listenedMs"], 360_000);
        assert_eq!(week["tracks"][0]["track"]["title"], "A1");
        assert_eq!(week["tracks"][0]["plays"], 2);
        assert_eq!(week["artists"][0]["artist"]["name"], "Ann");
        let month = stats(&mut db, Scope::Server(1), &TestCatalog, Period::Month, now)
            .await
            .unwrap();
        assert_eq!(month["tracks"][0]["track"]["title"], "B1");
        assert_eq!(month["albums"][0]["album"]["title"], "Second");
        assert_eq!(month["period"], "month");
        let other = stats(&mut db, Scope::Server(2), &TestCatalog, Period::All, now)
            .await
            .unwrap();
        assert_eq!(other["plays"], 0);
    }
}
