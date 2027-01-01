use super::super::{Action, tests::add};
use super::conditions::Conditions;
use super::planner::{Candidate, Rankings};
use super::*;

fn policy(budget_bytes: u64) -> Policy {
    Policy {
        budget_bytes,
        sources: BTreeMap::from([
            (Source::Favourites, Quality::Original),
            (Source::Recent, Quality::Original),
        ]),
        charging_only: false,
        network: Network::Any,
        discovery_mode: Mode::ForYou,
    }
}

fn candidates(ids: &[i64]) -> Vec<Candidate> {
    ids.iter()
        .map(|&id| Candidate {
            id,
            file_size: 8,
            duration_ms: 3_000,
            start_ms: 0,
            end_ms: None,
        })
        .collect()
}

fn rows(ids: &[i64]) -> Vec<Track> {
    let Action::Add { tracks, .. } = add("album:1", ids) else {
        unreachable!()
    };
    tracks
}

fn install(c: &mut Catalog, ids: &[i64]) {
    let p = c.dynamic.policy.as_ref().unwrap();
    let picks = c.select(
        p,
        SPACE_RESERVE + 1024,
        Rankings::from([(Source::Recent, candidates(ids))]),
    );
    let tracks = rows(ids).into_iter().map(|t| (t.id, t)).collect();
    picks
        .hydrate(c, p, tracks, false)
        .unwrap()
        .install(c, "library:1".into());
    c.trim_dynamic();
    c.reconcile();
}

#[test]
fn shared_budget_deduplicates_borrows_and_reserves_manual_work() {
    let mut c = Catalog::default();
    let Action::Add { info, tracks } = add("playlist:1", &[9, 10]) else {
        unreachable!()
    };
    c.add(info, tracks).unwrap();
    c.settings.limit_bytes = Some(56);
    let p = policy(100);
    let mut recent = candidates(&[9, 1, 1, 2, 3, 4, 5, 6]);
    recent[3].file_size = 1024;
    let picks = c.select(
        &p,
        SPACE_RESERVE + 56,
        Rankings::from([
            (Source::Favourites, candidates(&[0, -1, 1 << 50, 1, 10, 7])),
            (Source::Recent, recent),
        ]),
    );
    assert_eq!(picks.budget, 40);
    assert_eq!(picks.ids[&Source::Favourites], [1, 7]);
    assert_eq!(picks.ids[&Source::Recent], [3, 4, 5]);
    let picks = c.select(
        &p,
        SPACE_RESERVE + 25,
        Rankings::from([(Source::Recent, candidates(&[1, 2]))]),
    );
    assert_eq!(picks.ids[&Source::Recent], [1]);
    assert!(picks.limited);
    assert_eq!(picks.budget, 9);
}

#[test]
fn previous_tracks_stay_playable_on_incomplete_or_failed_replacements() {
    let mut c = Catalog::default();
    c.configure_dynamic(Some(policy(16))).unwrap();
    install(&mut c, &[1, 2]);
    c.stored.extend([(1, 8), (2, 8)]);
    c.advance();
    install(&mut c, &[3, 4]);
    assert!(c.has_previous());
    assert_eq!(c.saved_bytes(), 16);
    c.entries[0].state = Status::Failed;
    c.trim_dynamic();
    assert_eq!(c.saved_bytes(), 16);
    c.stored.insert(3, 8);
    c.trim_dynamic();
    assert_eq!(c.saved_bytes(), 16);
    assert!(!c.dynamic_fits(4, 9));
    assert!(c.dynamic_fits(4, 8));
    c.stored.insert(4, 8);
    c.trim_dynamic();
    assert!(!c.has_previous());
    let picks = c.select(
        &policy(16),
        SPACE_RESERVE + 1,
        Rankings::from([(Source::Recent, candidates(&[5, 6]))]),
    );
    assert!(picks.unavailable);
    assert_eq!(c.saved_bytes(), 16);
}

#[test]
fn manual_pins_win_even_with_a_full_budget_and_do_not_need_wifi_to_promote() {
    let mut c = Catalog::default();
    c.configure_dynamic(Some(policy(16))).unwrap();
    c.settings.limit_bytes = Some(16);
    install(&mut c, &[1, 2]);
    c.stored.extend([(1, 8), (2, 8)]);
    let Action::Add { info, tracks } = add("album:4", &[1, 3]) else {
        unreachable!()
    };
    c.add(info, tracks).unwrap();
    c.trim_dynamic();
    c.reconcile();
    assert_eq!(c.entries.len(), 1);
    assert_eq!(c.entries[0].item.key, "album:4");
    assert_eq!(c.next().unwrap().1.id, 3);
    assert!(c.stored.contains_key(&1));
    c.settings.limit_bytes = Some(1);
    c.trim_dynamic();
    assert_eq!(c.entries[0].tracks.len(), 2);
}

#[test]
fn quality_estimates_cover_complete_cue_files_and_exact_rendition_lengths() {
    let mut c = Catalog::default();
    let mut song = candidates(&[7]).pop().unwrap();
    song.file_size = 9_000_000;
    assert_eq!(song.projected(Quality::Medium, &c), 76_096);
    song.end_ms = Some(3_000);
    assert_eq!(song.projected(Quality::Medium, &c), 9_000_000);
    c.encoded.insert(7, Quality::Medium);
    c.stored.insert(7, 297_000);
    assert_eq!(song.projected(Quality::Medium, &c), 297_000);
    assert_eq!(song.projected(Quality::Original, &c), 9_000_000);
}

#[test]
fn gates_are_independent_and_unknown_conditions_fail_closed() {
    let mut p = policy(1);
    let wired = Conditions {
        wifi: false,
        unmetered: true,
        powered: true,
    };
    let hotspot = Conditions {
        wifi: true,
        unmetered: false,
        powered: false,
    };
    p.network = Network::Wifi;
    assert_eq!(wired.blocked(&p), Some("wifi"));
    assert_eq!(hotspot.blocked(&p), None);
    p.charging_only = true;
    assert_eq!(hotspot.blocked(&p), Some("charging"));
    p.network = Network::Unmetered;
    assert_eq!(wired.blocked(&p), None);
    assert_eq!(hotspot.blocked(&p), Some("unmetered"));
    assert_eq!(Conditions::default().blocked(&p), Some("unmetered"));
    assert!(policy(0).validate().is_err());
    p.sources.clear();
    assert!(p.validate().is_err());
    assert!(
        serde_json::from_value::<Policy>(json!({"sources":{"external":"128"},
        "network":"any","chargingOnly":false,"budgetBytes":1000}))
        .is_err()
    );
}

#[test]
fn one_large_recording_cannot_take_every_sources_share() {
    let c = Catalog::default();
    let mut fav = candidates(&[1, 2]);
    fav[0].file_size = 16;
    let picks = c.select(
        &policy(16),
        SPACE_RESERVE + 24,
        Rankings::from([
            (Source::Favourites, fav),
            (Source::Recent, candidates(&[3])),
        ]),
    );
    assert_eq!(picks.ids[&Source::Favourites], [2]);
    assert_eq!(picks.ids[&Source::Recent], [3]);
    let low = c.select(
        &policy(16),
        SPACE_RESERVE,
        Rankings::from([(Source::Recent, candidates(&[3]))]),
    );
    assert!(low.unavailable);
    assert!(low.ids.is_empty());
}

#[test]
fn restart_after_quality_change_keeps_the_complete_selected_file_only() {
    use super::super::{audio_path, read_catalog};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let mut c = Catalog::default();
    c.configure_dynamic(Some(policy(16))).unwrap();
    install(&mut c, &[1]);
    crate::save_json(&dir.join("catalog.json"), &c).unwrap();
    let original = audio_path(dir, 1, Quality::Original, 8, None);
    let old = audio_path(dir, 1, Quality::Medium, 4, None);
    let partial = dir.join(".transfer-cutoff");
    std::fs::write(&original, b"complete").unwrap();
    std::fs::write(&old, b"prev").unwrap();
    std::fs::write(&partial, b"some").unwrap();
    let recovered = read_catalog(dir).unwrap();
    assert_eq!(recovered.quality(1), Quality::Original);
    assert_eq!(recovered.stored[&1], 8);
    assert_eq!(recovered.entries[0].state, Status::Done);
    assert!(original.exists() && !old.exists() && !partial.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_rankings_and_cancelled_transfers_cannot_replace_the_offline_library() {
    use axum::{Json, Router, routing::get};
    use std::{
        sync::{
            Arc,
            atomic::{AtomicI64, Ordering},
        },
        time::Duration,
    };
    use tokio::sync::Notify;

    let dir = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let revision = Arc::new(AtomicI64::new(1));
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let changes = revision.clone();
    let data = revision.clone();
    let wait = release.clone();
    let signal = started.clone();
    let app = Router::new()
        .route(
            "/api/v1/library/changes",
            get(move || {
                let r = changes.load(Ordering::SeqCst);
                async move {
                    Json(json!({"instance":"test","revision":r,"scanning":false,
                "playlists":0,"favourites":0,"mixes":0,"day":3}))
                }
            }),
        )
        .route(
            "/api/v1/library/download-candidates",
            get(|| async {
                Json(json!([{"id":2,"fileSize":8,"durationMs":100,"startMs":0,"endMs":null}]))
            }),
        )
        .route(
            "/api/v1/cast/queue/tracks",
            get(move || {
                data.store(2, Ordering::SeqCst);
                async { Json(rows(&[2])) }
            }),
        )
        .route(
            "/api/v1/tracks/2/stream",
            get(move || {
                let (started, release) = (signal.clone(), wait.clone());
                async move {
                    started.notify_one();
                    release.notified().await;
                    [0_u8; 8].to_vec()
                }
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let d = Downloads::open(
        dir.path(),
        tonearm_client::Client::new(&url).unwrap(),
        "listener",
        Arc::new(|_, _| {}),
    );
    let mut p = policy(8);
    p.sources.remove(&Source::Favourites);
    let account = d.account.clone();
    assert!(
        d.preview_dynamic(&account, Some(&p))
            .unwrap_err()
            .contains("library changed")
    );
    d.apply(&account, Action::SetPaused { paused: true })
        .unwrap();
    d.apply(&account, Action::SetDynamic { policy: p }).unwrap();
    assert_eq!(
        d.snapshot(&account).unwrap()["dynamic"]["blockedBy"],
        "paused"
    );
    d.apply(&account, Action::SetPaused { paused: false })
        .unwrap();
    tokio::time::timeout(Duration::from_secs(8), started.notified())
        .await
        .unwrap();
    assert!(d.library(&account).unwrap().is_empty());
    d.apply(&account, Action::ClearDynamic).unwrap();
    release.notify_one();
    tokio::time::timeout(Duration::from_secs(8), async {
        while d.lock().running {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(d.file(2).is_none());
    assert!(d.lock().catalog.entries.is_empty());
    assert!(!d.dir.join("2.audio").exists());
    d.close();
}
