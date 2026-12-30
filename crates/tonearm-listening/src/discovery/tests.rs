use super::*;
use crate::{
    DAY_MS, execute, request,
    testing::{TestCatalog, Track, add, db, play},
};
use sqlx::SqlitePool;
const NOW: i64 = 200 * DAY_MS;
async fn library() -> SqlitePool {
    let db = db().await;
    for (i, title) in ["First", "Second", "Third", "Fourth", "Last"]
        .into_iter()
        .enumerate()
    {
        let id = i64::try_from(i).unwrap() + 1;
        let mut t = Track::new(id, title);
        t.album = title;
        t.duration_ms = 120_000;
        add(&db, &t).await;
        if id != 5 {
            let profile = json!({"bpm":100+id*5,"key":"C major","energy":id*20,"bass":50,"brightness":20,"rhythm":50,"tonal":65,"midrange":30});
            sqlx::query("INSERT INTO discovery_audio VALUES(?,?,NULL,2)")
                .bind(id)
                .bind(Json(profile))
                .execute(&db)
                .await
                .unwrap();
        }
    }
    db
}
async fn call(
    db: &SqlitePool,
    user: i64,
    method: &str,
    path: &str,
    data: Value,
) -> Result<Value, Error> {
    Ok(execute(
        db,
        Scope::Server(user),
        &TestCatalog,
        request(method, path, Some(data))?,
        NOW,
    )
    .await?
    .unwrap_or(Value::Null))
}
#[tokio::test]
async fn curve_tempo_replacement_and_fades() {
    let db = library().await;
    let build = |input| call(&db, 1, "POST", "discovery/preview", input);
    let mix =
        build(json!({"recipe":{"minutes":6,"curve":"rising","minBpm":105,"maxBpm":115},"seed":12}))
            .await
            .unwrap();
    let ids = |v: &Value| {
        v["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["track"]["id"].as_i64().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&mix), [1, 2, 3]);
    assert_eq!(mix["durationMs"], 348_000);
    assert_eq!(mix["transitions"][0]["reason"], "fixed");
    assert_eq!(mix["coverage"]["analysed"], 4);
    let updated = build(json!({"trackIds":[1,2,3],"replaceId":2,"exclude":[5]}))
        .await
        .unwrap();
    assert_eq!(ids(&updated), [1, 4, 3]);
    assert!(build(json!({"trackIds":[1,1]})).await.is_err());
    assert!(
        build(json!({"recipe":{"minBpm":160,"maxBpm":100}}))
            .await
            .is_err()
    );
    assert!(
        build(json!({"recipe":{"sources":[{"kind":"track","id":-5}]}}))
            .await
            .is_err()
    );
}
#[tokio::test]
async fn respects_history_and_untagged_audio_and_relinks_recipes() {
    let db = library().await;
    play(&db, 1, 5, &[DAY_MS], true).await;
    play(&db, 1, 2, &[NOW - 1, NOW - 2, NOW - 3], false).await;
    let list = call(&db, 1, "POST", "discovery/picks", json!({}))
        .await
        .unwrap();
    assert_eq!(list["entries"].as_array().unwrap().len(), 4);
    for user in [1, 2] {
        let old = call(
            &db,
            user,
            "POST",
            "discovery/picks",
            json!({"mode":"rediscover"}),
        )
        .await
        .unwrap();
        if user == 2 {
            assert_eq!(old["entries"], json!([]));
            continue;
        }
        assert_eq!(old["entries"][0]["track"]["id"], 5);
        assert!(old["entries"][0]["profile"].is_null());
        assert_eq!(
            old["entries"][0]["reasons"][0],
            "Last heard over 90 days ago"
        );
    }
    let saved = call(
        &db,
        1,
        "POST",
        "discovery/recipes",
        json!({"name":"A","recipe":{"sources":[{"kind":"track","id":1}]}}),
    )
    .await
    .unwrap();
    let path = format!("discovery/recipes/{}", saved["id"].as_str().unwrap());
    assert!(call(&db, 2, "GET", &path, Value::Null).await.is_err());
    sqlx::query("UPDATE tracks SET id=11 WHERE id=1")
        .execute(&db)
        .await
        .unwrap();
    add(&db, &Track::new(1, "New")).await;
    let current = call(&db, 1, "GET", &path, Value::Null).await.unwrap();
    assert_eq!(current["recipe"]["sources"][0]["id"], 11);
    assert_eq!(current["available"], true);
    assert!(!current.to_string().contains("/music/"));
}

#[tokio::test]
async fn explicit_order_uses_the_same_beat_planner_and_respects_disabled_fades() {
    use tonearm_core::smart_fade::Edge;
    let db = library().await;
    let edge = |start| Edge {
        start_ms: start,
        end_ms: start + 32000,
        boundary_ms: start + 16000,
        bpm: Some(120),
        beats_ms: (0..64_u64).map(|i| start + i * 500).collect(),
        beat_confidence: 0.9,
        energy: vec![120; 320],
        ..Edge::default()
    };
    let fade = Analysis {
        intro: edge(0),
        outro: edge(88_000),
        duration_ms: 120_000,
    };
    let expected = plan(&fade, &fade, 6000).unwrap();
    sqlx::query("UPDATE discovery_audio SET fade=? WHERE track_id IN(1,2)")
        .bind(Json(fade))
        .execute(&db)
        .await
        .unwrap();
    let preview = |input| call(&db, 1, "POST", "discovery/preview", input);
    let mix = preview(json!({"trackIds":[2,1]})).await.unwrap();
    assert_eq!(mix["transitions"][0]["plan"], json!(expected));
    assert_eq!(mix["durationMs"], 240_000 - expected.length_ms);
    let gapless = preview(json!({"trackIds":[2,1],"recipe":{"fadeSeconds":0}}))
        .await
        .unwrap();
    assert_eq!(gapless["transitions"][0]["reason"], "off");
    assert_eq!(gapless["durationMs"], 240_000);
    assert!(
        preview(json!({"recipe":{"onlySources":true}}))
            .await
            .is_err()
    );
    let source =
        preview(json!({"recipe":{"sources":[{"kind":"track","id":3}],"onlySources":true}}))
            .await
            .unwrap();
    assert_eq!(source["entries"].as_array().unwrap().len(), 1);
    assert_eq!(source["entries"][0]["track"]["id"], 3);
}
