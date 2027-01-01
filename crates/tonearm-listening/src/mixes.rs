//! Ready-made mixes, per favourite artist, and the summaries the You tab shows.
use serde_json::{Value, json};
use sqlx::{QueryBuilder, SqliteConnection};

use crate::favourites::catalog_items;
use crate::rules::{self, Row, TIE_BREAK, daily_seed, push_random, push_stats};
use crate::{Catalog, DAY_MS, Error, Kind, Scope, smart};

/// Tracks skipped 3+ times in 90 days without a counted play in that time are left out.
const NOT_SKIPPED: &str = "NOT (coalesce(s.skips,0) >= 3 AND coalesce(s.plays90,0) = 0)";

#[derive(Clone, Copy)]
enum Order {
    Plays30,
    Plays,
    Random,
    Added,
    Artist,
}

struct Def {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    filter: &'static str,
    added_within_days: Option<i64>,
    order: Order,
    limit: i64,
    /// Hidden below this many tracks.
    min: usize,
}

const MIXES: [Def; 6] = [
    Def {
        id: "on-repeat",
        name: "On repeat",
        description: "Your most played tracks of the last 30 days",
        filter: "coalesce(s.plays30,0) >= 2",
        added_within_days: None,
        order: Order::Plays30,
        limit: 50,
        min: 5,
    },
    Def {
        id: "most-played",
        name: "Most played",
        description: "Your most played tracks of all time",
        filter: "coalesce(s.plays,0) >= 3",
        added_within_days: None,
        order: Order::Plays,
        limit: 100,
        min: 5,
    },
    Def {
        id: "rediscover",
        name: "Rediscover",
        description: "Played a lot, but not in the last 3 months",
        filter: "coalesce(s.plays,0) >= 5 AND coalesce(s.plays90,0) = 0",
        added_within_days: None,
        order: Order::Random,
        limit: 50,
        min: 1,
    },
    Def {
        id: "recently-added",
        name: "Recently added",
        description: "New in the library in the last 60 days",
        filter: "",
        added_within_days: Some(60),
        order: Order::Added,
        limit: 100,
        min: 1,
    },
    Def {
        id: "never-played",
        name: "Never played",
        description: "Music you haven't played yet",
        filter: "coalesce(s.plays,0) = 0",
        added_within_days: None,
        order: Order::Random,
        limit: 100,
        min: 1,
    },
    Def {
        id: "favourites",
        name: "Favourites shuffle",
        description: "Your favourite tracks, shuffled",
        filter: "t.id IN (SELECT item_id FROM fav)",
        added_within_days: None,
        order: Order::Random,
        limit: 200,
        min: 1,
    },
];

const ARTIST: Def = Def {
    id: "artist",
    name: "",
    description: "",
    filter: "",
    added_within_days: None,
    order: Order::Artist,
    limit: 50,
    min: 1,
};
const ARTIST_MIXES: i64 = 8;

async fn rows(
    db: &mut SqliteConnection,
    owner: i64,
    def: &Def,
    artist: Option<i64>,
    now: i64,
) -> Result<Vec<Row>, Error> {
    let mut qb = QueryBuilder::new("");
    push_stats(&mut qb, owner, now);
    qb.push(" SELECT t.id,t.duration_ms,t.artwork_id FROM ");
    // Mixes that require a play can start with this listener's history,
    // leaving unplayed tracks out of both the join and the sort.
    if matches!(def.id, "on-repeat" | "most-played" | "rediscover") {
        qb.push("s0 s JOIN discovery_tracks t ON t.id=s.track_id WHERE ");
    } else {
        qb.push("discovery_tracks t LEFT JOIN s0 s ON s.track_id=t.id WHERE ");
    }
    qb.push(NOT_SKIPPED)
        .push(" AND t.id NOT IN (SELECT id FROM discovery_exclusions)");
    if !def.filter.is_empty() {
        qb.push(" AND ");
        qb.push(def.filter);
    }
    if let Some(days) = def.added_within_days {
        qb.push(" AND t.added_at >= ");
        qb.push_bind(now - days * DAY_MS);
    }
    if let Some(a) = artist {
        // Each side can use its own artist index. IN also handles the common
        // case where the same artist is credited on both track and album.
        qb.push(" AND t.id IN (SELECT id FROM discovery_tracks WHERE artist_id=")
            .push_bind(a)
            .push(" UNION ALL SELECT id FROM discovery_tracks WHERE album_artist_id=")
            .push_bind(a)
            .push(")");
    }
    qb.push(" ORDER BY ");
    match def.order {
        Order::Plays30 => {
            qb.push("s.plays30 DESC, s.last_played DESC");
        }
        Order::Plays => {
            qb.push("s.plays DESC, s.last_played DESC");
        }
        Order::Random => push_random(&mut qb, daily_seed(now)),
        Order::Added => {
            qb.push("t.added_at DESC");
        }
        Order::Artist => {
            qb.push("(t.id IN (SELECT item_id FROM fav)) DESC, coalesce(s.plays,0) DESC, ");
            push_random(&mut qb, daily_seed(now));
        }
    }
    qb.push(TIE_BREAK);
    qb.push(" LIMIT ");
    qb.push_bind(def.limit);
    Ok(qb.build_query_as::<Row>().fetch_all(db).await?)
}

/// Favourite artists with a mix, most played first.
async fn favourite_artists(
    db: &mut SqliteConnection,
    owner: i64,
) -> Result<Vec<(i64, String)>, Error> {
    Ok(sqlx::query_as(
        "SELECT a.id, a.name FROM favourites f JOIN listening_artists a ON a.id=f.item_id
         WHERE f.user_id=? AND f.kind='artist'
         ORDER BY (SELECT count(*) FROM plays p JOIN discovery_tracks t ON t.id=p.track_id
                   WHERE p.user_id=f.user_id AND p.counted=1
                     AND (t.artist_id=a.id OR t.album_artist_id=a.id)) DESC,
                  f.added_at DESC
         LIMIT ?",
    )
    .bind(owner)
    .bind(ARTIST_MIXES)
    .fetch_all(db)
    .await?)
}

fn summary(
    scope: Scope,
    id: &str,
    kind: &str,
    name: &str,
    description: &str,
    rows: &[Row],
) -> Value {
    let mut art: Vec<i64> = Vec::new();
    for (_, _, a) in rows {
        if let Some(a) = a
            && !art.contains(a)
        {
            art.push(*a);
            if art.len() == 4 {
                break;
            }
        }
    }
    json!({
        "id": id,
        "kind": kind,
        "name": name,
        "description": description,
        "trackCount": rows.len(),
        "durationMs": rows.iter().map(|r| r.1).sum::<i64>(),
        "artworkIds": art.into_iter().map(|a| scope.public(a)).collect::<Vec<_>>(),
    })
}

fn artist_texts(name: &str) -> (String, String) {
    (
        format!("{name} mix"),
        format!("{name}, favourites and most played first"),
    )
}

pub(crate) async fn list(
    db: &mut SqliteConnection,
    scope: Scope,
    now: i64,
) -> Result<Vec<Value>, Error> {
    let owner = scope.owner();
    let mut out = Vec::new();
    for def in &MIXES {
        let found = rows(db, owner, def, None, now).await?;
        if found.len() >= def.min {
            out.push(summary(
                scope,
                def.id,
                "mix",
                def.name,
                def.description,
                &found,
            ));
        }
    }
    for (artist, name) in favourite_artists(db, owner).await? {
        let found = rows(db, owner, &ARTIST, Some(artist), now).await?;
        if !found.is_empty() {
            let (title, description) = artist_texts(&name);
            out.push(summary(
                scope,
                &format!("artist-{}", scope.public(artist)),
                "mix",
                &title,
                &description,
                &found,
            ));
        }
    }
    let smart: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT id,name,rules FROM smart_playlists WHERE user_id=? ORDER BY updated_at DESC, id",
    )
    .bind(owner)
    .fetch_all(&mut *db)
    .await?;
    for (id, name, stored) in smart {
        let rules = serde_json::from_str(&stored)?;
        let found = rules::tracks(db, owner, &rules, now).await?;
        out.push(summary(
            scope,
            &format!("smart-{id}"),
            "smart",
            &name,
            "Smart playlist",
            &found,
        ));
    }
    Ok(out)
}

pub(crate) async fn open<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    id: &str,
    now: i64,
) -> Result<Value, Error> {
    let owner = scope.owner();
    let (mix, found) = if let Some(def) = MIXES.iter().find(|d| d.id == id) {
        let found = rows(db, owner, def, None, now).await?;
        (
            summary(scope, def.id, "mix", def.name, def.description, &found),
            found,
        )
    } else if let Some(artist) = id
        .strip_prefix("artist-")
        .and_then(|a| scope.private(a.parse::<i64>().ok()?))
    {
        let name: String = sqlx::query_scalar("SELECT name FROM listening_artists WHERE id=?")
            .bind(artist)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(Error::NotFound("mix"))?;
        let found = rows(db, owner, &ARTIST, Some(artist), now).await?;
        let (title, description) = artist_texts(&name);
        (
            summary(scope, id, "mix", &title, &description, &found),
            found,
        )
    } else if let Some(smart_id) = id.strip_prefix("smart-") {
        let (name, r) = smart::stored(db, scope, smart_id).await?;
        let found = rules::tracks(db, owner, &r, now).await?;
        (
            summary(scope, id, "smart", &name, "Smart playlist", &found),
            found,
        )
    } else {
        return Err(Error::NotFound("mix"));
    };
    let ids: Vec<i64> = found.iter().map(|r| r.0).collect();
    let items = catalog_items(db, catalog, Kind::Track, &ids).await?;
    let tracks: Vec<Value> = ids.iter().filter_map(|id| items.get(id).cloned()).collect();
    Ok(json!({ "mix": mix, "tracks": tracks }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, TestCatalog, Track};
    use crate::{DAY_MS, Kind, favourites};

    const NOW: i64 = 400 * DAY_MS;
    const TITLES: [&str; 9] = ["", "A", "B", "C", "D", "E", "Old", "Skipped", "New"];

    async fn library() -> sqlx::SqlitePool {
        let pool = testing::db().await;
        for id in 1..=8_i64 {
            let mut t = Track::new(id, TITLES[usize::try_from(id).unwrap()]);
            t.added_at = if id <= 2 { NOW - 10 * DAY_MS } else { 0 };
            if id == 8 {
                t.artist = "Solo";
                t.album_artist = "Solo";
                t.album = "Alone";
            }
            testing::add(&pool, &t).await;
        }
        for id in 1..=5 {
            testing::play(&pool, 1, id, &[NOW - DAY_MS, NOW - 2 * DAY_MS], true).await;
        }
        let old: Vec<i64> = (200..205).map(|d| NOW - d * DAY_MS).collect();
        testing::play(&pool, 1, 6, &old, true).await;
        testing::play(
            &pool,
            1,
            7,
            &[NOW - DAY_MS, NOW - 2 * DAY_MS, NOW - 3 * DAY_MS],
            false,
        )
        .await;
        pool
    }

    fn ids(list: &[Value]) -> Vec<String> {
        list.iter()
            .map(|m| m["id"].as_str().unwrap().to_owned())
            .collect()
    }

    #[tokio::test]
    async fn mixes_appear_when_they_have_enough_tracks() {
        let pool = library().await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        let all = list(&mut db, me, NOW).await.unwrap();
        // Most played needs 5 tracks with 3+ plays; Favourites needs a favourite.
        // Never played leaves out "Skipped" (3 recent skips, no recent play).
        assert_eq!(
            ids(&all),
            ["on-repeat", "rediscover", "recently-added", "never-played"]
        );
        assert_eq!(all[0]["trackCount"], 5);
        assert_eq!(all[0]["kind"], "mix");
        assert_eq!(all[0]["name"], "On repeat");
        let never = open(&mut db, me, &TestCatalog, "never-played", NOW)
            .await
            .unwrap();
        assert_eq!(
            never["tracks"],
            serde_json::json!([{"id": 8, "title": "New"}])
        );

        favourites::set(&mut db, me, Kind::Track, 8, true, NOW)
            .await
            .unwrap();
        favourites::set(&mut db, me, Kind::Artist, 2, true, NOW)
            .await
            .unwrap();
        let all = list(&mut db, me, NOW).await.unwrap();
        assert_eq!(ids(&all)[4..], ["favourites", "artist-2"]);
        assert_eq!(all[5]["name"], "Solo mix");
        let solo = open(&mut db, me, &TestCatalog, "artist-2", NOW)
            .await
            .unwrap();
        assert_eq!(
            solo["mix"]["description"],
            "Solo, favourites and most played first"
        );
        assert_eq!(solo["tracks"][0]["title"], "New");
        assert!(matches!(
            open(&mut db, me, &TestCatalog, "nope", NOW).await,
            Err(Error::NotFound("mix"))
        ));
    }

    #[tokio::test]
    async fn random_mixes_keep_their_order_for_a_day() {
        let pool = library().await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        for id in 1..=5 {
            favourites::set(&mut db, me, Kind::Track, id, true, NOW)
                .await
                .unwrap();
        }
        let a = open(&mut db, me, &TestCatalog, "favourites", NOW)
            .await
            .unwrap();
        let b = open(&mut db, me, &TestCatalog, "favourites", NOW + 1_000)
            .await
            .unwrap();
        assert_eq!(a, b);
        assert_eq!(a["tracks"].as_array().unwrap().len(), 5);
        // Some later day orders them differently.
        let mut changed = false;
        for day in 1..=10 {
            let c = open(&mut db, me, &TestCatalog, "favourites", NOW + day * DAY_MS)
                .await
                .unwrap();
            changed |= c["tracks"] != a["tracks"];
        }
        assert!(changed, "the order changes from day to day");
    }

    #[tokio::test]
    async fn smart_playlists_are_listed_after_mixes_even_when_empty() {
        let pool = library().await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        let made = crate::smart::create(&mut db, me, serde_json::from_value(serde_json::json!({
            "name": "Nothing",
            "rules": {"match":"all","rules":[{"field":"genre","op":"is","value":"Polka"}],"sort":"random","limit":null}
        })).unwrap(), NOW).await.unwrap();
        let all = list(&mut db, me, NOW).await.unwrap();
        let last = all.last().unwrap();
        assert_eq!(
            last["id"],
            format!("smart-{}", made["id"].as_str().unwrap())
        );
        assert_eq!(last["kind"], "smart");
        assert_eq!(last["trackCount"], 0);
    }
}
