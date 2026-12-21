use super::*;
use crate::{
    DAY_MS, execute, request,
    testing::{TestCatalog, Track, add, db, play},
};
use tonearm_core::radio::BATCH;

async fn library(size: i64) -> SqlitePool {
    let pool = db().await;
    for id in 1..=size {
        add(&pool, &Track::new(id, "Song")).await;
    }
    pool
}

async fn call(
    pool: &SqlitePool,
    user: i64,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Result<Value, Error> {
    execute(
        pool,
        Scope::Server(user),
        &TestCatalog,
        request(method, path, body)?,
        crate::now_ms(),
    )
    .await
    .map(Option::unwrap_or_default)
}

fn station() -> Station {
    Station::from_track(1, 50).unwrap()
}

#[tokio::test]
async fn fresh_batches_never_repeat_the_queue_or_skip_the_seed() {
    let pool = library(36).await;
    let mut next = Next::start(station());
    let owner = Scope::Server(1);
    let first = ids(&pool, owner, &next).await.unwrap();
    assert_eq!(first.len(), BATCH);
    assert_eq!(first[0], 1);
    assert_eq!(
        first.iter().collect::<std::collections::HashSet<_>>().len(),
        BATCH
    );
    next.recent = first[..6].to_vec();
    next.exclude = first[6..].to_vec();
    let result = call(&pool, 1, "POST", "radio/next", Some(json!(next)))
        .await
        .unwrap();
    let batch = result["tracks"].as_array().unwrap();
    assert_eq!(batch.len(), BATCH);
    assert!(
        batch
            .iter()
            .all(|t| !first.contains(&t["id"].as_i64().unwrap()))
    );
    next.station.discovery = 101;
    assert!(ids(&pool, owner, &next).await.is_err());
    next.station = Station::from_track(-1, 50).unwrap();
    assert!(ids(&pool, owner, &next).await.is_err());
}

#[tokio::test]
async fn discovery_balances_favourites_against_unheard_tracks_and_filters_skips() {
    let pool = library(4).await;
    call(&pool, 1, "PUT", "favourites/track/2", None)
        .await
        .unwrap();
    let now = crate::now_ms();
    play(&pool, 1, 2, &[now - 8 * DAY_MS], true).await;
    play(&pool, 1, 4, &[now - 1000, now - 500, now], false).await;
    let mut next = Next::start(station());
    next.exclude = vec![1];
    let owner = Scope::Server(1);
    next.station.discovery = 0;
    assert_eq!(ids(&pool, owner, &next).await.unwrap(), vec![2, 3]);
    next.station.discovery = 100;
    assert_eq!(ids(&pool, owner, &next).await.unwrap(), vec![3, 2]);
    assert!(
        ids(&pool, Scope::Server(2), &next)
            .await
            .unwrap()
            .contains(&4)
    );
    next.recent = vec![3, 2];
    assert_eq!(ids(&pool, owner, &next).await.unwrap(), vec![3]);
    next.exclude = vec![1, 2, 3];
    assert_eq!(ids(&pool, owner, &next).await.unwrap(), Vec::<i64>::new());
}

#[tokio::test]
async fn saved_stations_are_private_live_definitions_and_detect_reused_track_ids() {
    let pool = library(1).await;
    let path = "radio/stations";
    let input = json!({"name":"  Morning  ","station":station()});
    let saved = call(&pool, 1, "POST", path, Some(input.clone()))
        .await
        .unwrap();
    assert_eq!(saved["name"], "Morning");
    assert_eq!(saved["available"], true);
    let item = format!("{path}/{}", saved["id"].as_str().unwrap());
    assert_eq!(call(&pool, 2, "GET", path, None).await.unwrap(), json!([]));
    for (method, body) in [("GET", None), ("PUT", Some(input)), ("DELETE", None)] {
        assert!(matches!(
            call(&pool, 2, method, &item, body).await,
            Err(Error::NotFound(_))
        ));
    }
    add(&pool, &Track::new(2, "New")).await;
    let mut edited = json!({"name":"Evening","station":station()});
    edited["station"]["discovery"] = json!(95);
    let result = call(&pool, 1, "PUT", &item, Some(edited)).await.unwrap();
    assert_eq!(result["station"]["discovery"], 95);
    let fresh = call(
        &pool,
        1,
        "POST",
        "radio/next",
        Some(json!({"station":result["station"]})),
    )
    .await
    .unwrap();
    assert_eq!(fresh["tracks"][1]["id"], 2);
    sqlx::query("UPDATE tracks SET file_path='another' WHERE id=1")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        call(&pool, 1, "GET", &item, None).await.unwrap()["available"],
        false
    );
    add(&pool, &Track::new(9, "Song")).await;
    sqlx::query("UPDATE tracks SET start_ms=9000 WHERE id=9")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        call(&pool, 1, "GET", &item, None).await.unwrap()["available"],
        false
    );
    add(&pool, &Track::new(10, "Song")).await;
    let linked = call(&pool, 1, "GET", &item, None).await.unwrap();
    assert_eq!(linked["station"]["seed"]["id"], 10);
    assert_eq!(linked["available"], true);
    assert!(
        call(&pool, 1, "DELETE", &item, None)
            .await
            .unwrap()
            .is_null()
    );
    assert_eq!(call(&pool, 1, "GET", path, None).await.unwrap(), json!([]));
}

#[test]
fn offline_selection_includes_only_eligible_downloads() {
    let mut next = Next::start(station());
    next.exclude = vec![1, 2];
    let tracks = (1..=3)
        .map(|id| {
            (
                Song {
                    id,
                    ..Song::default()
                },
                id == 1,
            )
        })
        .collect();
    assert_eq!(offline(&next, tracks), vec![3]);
    assert_eq!(
        offline(
            &next,
            vec![(
                Song {
                    id: 3,
                    ..Song::default()
                },
                false
            )]
        ),
        Vec::<i64>::new()
    );
}
