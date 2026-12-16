use std::collections::HashMap;

use serde_json::{Value, json};
use sqlx::SqliteConnection;

use crate::{Catalog, Error, Kind, Scope, values};

/// Library objects of one kind by database id.
pub(crate) async fn catalog_items<C: Catalog>(
    db: &mut SqliteConnection,
    catalog: &C,
    kind: Kind,
    ids: &[i64],
) -> Result<HashMap<i64, Value>, Error> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    match kind {
        Kind::Track => values(catalog.tracks(db, ids).await?),
        Kind::Album => values(catalog.albums(db, ids).await?),
        Kind::Artist => values(catalog.artists(db, ids).await?),
    }
}

pub(crate) async fn ids(db: &mut SqliteConnection, scope: Scope) -> Result<Value, Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT kind,item_id FROM favourites WHERE user_id=? AND item_id IS NOT NULL
         ORDER BY added_at DESC, item_key",
    )
    .bind(scope.owner())
    .fetch_all(db)
    .await?;
    let mut out = json!({"tracks": [], "albums": [], "artists": []});
    for (kind, id) in rows {
        let key = match kind.as_str() {
            "track" => "tracks",
            "album" => "albums",
            _ => "artists",
        };
        if let Some(list) = out[key].as_array_mut() {
            list.push(scope.public(id).into());
        }
    }
    Ok(out)
}

pub(crate) async fn list<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    kind: Kind,
) -> Result<Value, Error> {
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT item_id,added_at FROM favourites WHERE user_id=? AND kind=? AND item_id IS NOT NULL
         ORDER BY added_at DESC, item_key",
    )
    .bind(scope.owner())
    .bind(kind.as_str())
    .fetch_all(&mut *db)
    .await?;
    let ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let items = catalog_items(db, catalog, kind, &ids).await?;
    let items: Vec<Value> = rows
        .into_iter()
        .filter_map(|(id, added)| {
            items
                .get(&id)
                .map(|item| json!({"addedAt": added, "item": item}))
        })
        .collect();
    Ok(json!({ "items": items }))
}

pub(crate) async fn set(
    db: &mut SqliteConnection,
    scope: Scope,
    kind: Kind,
    public_id: i64,
    on: bool,
    now_ms: i64,
) -> Result<(), Error> {
    let not_found = Error::NotFound(kind.as_str());
    let id = scope.private(public_id).ok_or(not_found)?;
    if !on {
        sqlx::query("DELETE FROM favourites WHERE user_id=? AND kind=? AND item_id=?")
            .bind(scope.owner())
            .bind(kind.as_str())
            .bind(id)
            .execute(db)
            .await?;
        return Ok(());
    }
    // `kind.view()` is one of three fixed names, never user input.
    let key: Option<String> = if matches!((scope, kind), (Scope::Server(_), Kind::Track))
        && tonearm_core::is_provider_id(id)
    {
        sqlx::query_scalar("SELECT key FROM provider_listening_tracks WHERE user_id=? AND id=?")
            .bind(scope.owner())
            .bind(id)
            .fetch_optional(&mut *db)
            .await?
    } else {
        sqlx::QueryBuilder::new("SELECT key FROM ")
            .push(kind.view())
            .push(" WHERE id=")
            .push_bind(id)
            .build_query_scalar()
            .fetch_optional(&mut *db)
            .await?
    };
    let key = key.ok_or(Error::NotFound(kind.as_str()))?;
    sqlx::query(
        "INSERT INTO favourites(user_id,kind,item_id,item_key,added_at) VALUES(?,?,?,?,?)
         ON CONFLICT(user_id,kind,item_key) DO UPDATE SET item_id=excluded.item_id",
    )
    .bind(scope.owner())
    .bind(kind.as_str())
    .bind(id)
    .bind(key)
    .bind(now_ms)
    .execute(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, TestCatalog, Track};

    #[tokio::test]
    async fn favourites_are_per_user_newest_first_and_survive_rescans() {
        let pool = testing::db().await;
        testing::add(&pool, &Track::new(1, "One")).await;
        testing::add(&pool, &Track::new(2, "Two")).await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        set(&mut db, me, Kind::Track, 1, true, 10).await.unwrap();
        set(&mut db, me, Kind::Track, 2, true, 20).await.unwrap();
        set(&mut db, me, Kind::Track, 2, true, 30).await.unwrap(); // again: keeps the first date
        set(&mut db, Scope::Server(2), Kind::Track, 1, true, 40)
            .await
            .unwrap();
        let list = list(&mut db, me, &TestCatalog, Kind::Track).await.unwrap();
        assert_eq!(list["items"][0]["item"]["title"], "Two");
        assert_eq!(list["items"][0]["addedAt"], 20);
        assert_eq!(list["items"][1]["item"]["title"], "One");
        assert_eq!(
            ids(&mut db, me).await.unwrap()["tracks"],
            serde_json::json!([2, 1])
        );

        set(&mut db, me, Kind::Track, 2, false, 50).await.unwrap();
        assert_eq!(
            ids(&mut db, me).await.unwrap()["tracks"],
            serde_json::json!([1])
        );
        assert_eq!(
            ids(&mut db, Scope::Server(2)).await.unwrap()["tracks"],
            serde_json::json!([1])
        );

        // Album and artist favourites use their own keys.
        set(&mut db, me, Kind::Album, 1, true, 60).await.unwrap();
        set(&mut db, me, Kind::Artist, 1, true, 70).await.unwrap();
        let all = ids(&mut db, me).await.unwrap();
        assert_eq!(all["albums"], serde_json::json!([1]));
        assert_eq!(all["artists"], serde_json::json!([1]));
    }

    #[tokio::test]
    async fn unknown_and_other_library_ids_are_not_found() {
        let pool = testing::db().await;
        testing::add(&pool, &Track::new(1, "One")).await;
        let mut db = pool.acquire().await.unwrap();
        assert!(matches!(
            set(&mut db, Scope::Server(1), Kind::Track, 9, true, 1).await,
            Err(Error::NotFound("track"))
        ));
        assert!(matches!(
            set(&mut db, Scope::Server(1), Kind::Track, -1, true, 1).await,
            Err(Error::NotFound("track"))
        ));
        // Device scope: public ids are negative.
        set(&mut db, Scope::Device, Kind::Track, -1, true, 1)
            .await
            .unwrap();
        assert_eq!(
            ids(&mut db, Scope::Device).await.unwrap()["tracks"],
            serde_json::json!([-1])
        );
    }
}
