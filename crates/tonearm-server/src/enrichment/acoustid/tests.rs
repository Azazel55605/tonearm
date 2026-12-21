use axum::{
    Router,
    http::{HeaderMap, StatusCode, Uri},
    response::IntoResponse,
};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Mutex;
use tonearm_library::testing::{self, FixtureTags};

use super::*;
use crate::db::now;
use crate::{artwork_store::ArtworkStore, enrichment::http, scanner::Scanner};

const TRACK: &str = "6626763e-0b07-4d15-b944-2fba3b80de98";
const RECORDING: &str = "a51c450b-23fa-46a9-8318-d0179454b098";
const OTHER: &str = "935fa6c3-10e8-44c9-8683-9dba7af22d90";
const FP: &str = "AQAAS0kkZUmiJEmkJJCP";

struct Fixture {
    dir: tempfile::TempDir,
    service: Enrichment,
    scanner: Arc<Scanner>,
    calls: Arc<Mutex<Vec<String>>>,
    reply: Arc<Mutex<(StatusCode, Value)>>,
}

fn found(ids: &[&str], score: f64) -> Value {
    let recordings = ids
        .iter()
        .map(|id| json!({"id":id,"title":"Needle","artists":[{"name":"Lena"}],"duration":12}))
        .collect::<Vec<_>>();
    json!({"status":"ok","results":[{"score":score,"id":TRACK,"recordings":recordings}]})
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir(&music).unwrap();
        let db = crate::db::open(&dir.path().join("catalog.db"))
            .await
            .unwrap();
        sqlx::query("INSERT INTO library_roots(path,created_at) VALUES(?,1)")
            .bind(music.to_str())
            .execute(&db)
            .await
            .unwrap();
        let scanner = Scanner::new(db.clone(), ArtworkStore::new(dir.path()).unwrap());
        let calls = Arc::new(Mutex::new(Vec::new()));
        let log = calls.clone();
        let reply = Arc::new(Mutex::new((StatusCode::OK, found(&[RECORDING], 1.0))));
        let responses = reply.clone();
        let api = Router::new().route(
            "/lookup",
            axum::routing::post(move |uri: Uri, headers: HeaderMap, body: String| {
                let log = log.clone();
                let responses = responses.clone();
                async move {
                    assert!(uri.query().is_none());
                    assert_eq!(headers["Acoustid-App-Key"], "app-private");
                    assert_eq!(headers["Acoustid-User-Key"], "user-private");
                    log.lock().await.push(body);
                    let (code, data) = responses.lock().await.clone();
                    (code, [("retry-after", "300")], axum::Json(data)).into_response()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let sources = http::Sources::local(&format!("http://{}", listener.local_addr().unwrap()));
        tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
        let service = Enrichment::new(db, sources, dir.path());
        Self {
            dir,
            service,
            scanner,
            calls,
            reply,
        }
    }

    fn file(&self, name: &str, tags: &FixtureTags<'_>) {
        testing::write_flac(
            &self.dir.path().join("music").join(name),
            tags,
            44100,
            16,
            44100 * 12,
            None,
        );
    }

    async fn scan(&self, full: bool) {
        let mut events = self.scanner.subscribe();
        self.scanner.start(full, None).await.unwrap();
        loop {
            let p = events.recv().await.unwrap();
            if p.phase == "done" {
                assert_eq!(p.status, "completed");
                assert_eq!(p.errors, 0);
                break;
            }
        }
    }

    async fn enable(&self) {
        self.service
            .configure_acoustid(AcoustidOptions {
                enabled: true,
                mode: AcoustidMode::Missing,
                application_key: Some("app-private".into()),
                user_key: Some("user-private".into()),
                forget_keys: false,
            })
            .await
            .unwrap();
    }
    async fn work(&self) {
        self.service
            .process_recordings(&Arc::downgrade(&self.scanner))
            .await
            .unwrap();
    }
    async fn track(&self, id: i64) -> Value {
        let row = sqlx::query_as("SELECT * FROM track_details WHERE id=?")
            .bind(id)
            .fetch_one(&self.service.db)
            .await
            .unwrap();
        serde_json::to_value(crate::api::library::track_dto(row, false)).unwrap()
    }
}

#[tokio::test]
async fn local_tags_are_private_and_reused_before_decoding() {
    let f = Fixture::new().await;
    f.file(
        "tagged.flac",
        &FixtureTags {
            album: "Quiet",
            extra: &[
                ("ACOUSTID_ID", TRACK),
                ("ACOUSTID_FINGERPRINT", FP),
                ("LABEL", "Local label"),
            ],
            ..Default::default()
        },
    );
    f.scan(false).await;
    let before = std::fs::read(f.dir.path().join("music/tagged.flac")).unwrap();
    f.work().await;
    assert!(f.calls.lock().await.is_empty());
    let track = f.track(1).await;
    assert_eq!(track["acoustidId"], TRACK);
    assert_eq!(track["recordingTags"]["label"], "Local label");
    assert_eq!(track["hasAcoustidFingerprint"], true);
    assert!(!track.to_string().contains(FP));
    assert!(
        f.service
            .decide_recording(1, RecordingDecision::Lookup)
            .await
            .is_err()
    );
    f.enable().await;
    let summary = f.service.acoustid_summary().await.unwrap();
    assert_eq!(
        (summary.tagged, summary.fingerprints, summary.pending),
        (1, 1, 1)
    );
    assert!(!serde_json::to_string(&summary).unwrap().contains("private"));
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT credentials FROM acoustid_settings")
        .fetch_one(&f.service.db)
        .await
        .unwrap();
    assert!(!String::from_utf8_lossy(&sealed).contains("private"));
    f.work().await;
    assert_eq!(
        f.calls.lock().await.as_slice(),
        [format!("meta=recordings&trackid={TRACK}")]
    );
    let track = f.track(1).await;
    assert_eq!(track["musicbrainzRecordingId"], RECORDING);
    assert_eq!(track["identificationSource"], "taggedId");
    assert_eq!(track["title"], "Needle");
    assert_eq!(track["artist"]["name"], "Lena");
    f.scan(true).await;
    f.work().await;
    let indexed: i64 = sqlx::query_scalar(
        "SELECT ref_id FROM search WHERE kind='track' AND search MATCH 'Needle'",
    )
    .fetch_one(&f.service.db)
    .await
    .unwrap();
    assert_eq!(indexed, 1);
    assert_eq!(f.calls.lock().await.len(), 1);
    assert_eq!(
        std::fs::read(f.dir.path().join("music/tagged.flac")).unwrap(),
        before
    );
    f.file(
        "tagged.flac",
        &FixtureTags {
            title: "Replaced with a different song",
            ..Default::default()
        },
    );
    f.scan(false).await;
    let replaced = f.track(1).await;
    assert!(replaced["musicbrainzRecordingId"].is_null());
    assert!(replaced["acoustidId"].is_null());
}

#[tokio::test]
async fn incremental_scan_backfills_tags_and_late_results_cannot_undo_a_decision() {
    let f = Fixture::new().await;
    f.file(
        "existing.flac",
        &FixtureTags {
            title: "Needle",
            artist: "Lena",
            extra: &[("ACOUSTID_ID", TRACK)],
            ..Default::default()
        },
    );
    f.scan(false).await;
    // Simulate an existing library at the point the new migration ran.
    sqlx::query("DELETE FROM recording_tags")
        .execute(&f.service.db)
        .await
        .unwrap();
    assert_eq!(f.service.acoustid_summary().await.unwrap().unindexed, 1);
    f.scan(false).await;
    assert_eq!(f.track(1).await["acoustidId"], TRACK);
    assert_eq!(f.service.acoustid_summary().await.unwrap().unindexed, 0);

    f.enable().await;
    let response = f.reply.lock().await;
    let ignore = async {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while f.calls.lock().await.is_empty() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        f.service
            .decide_recording(1, RecordingDecision::Ignore)
            .await
            .unwrap();
        drop(response);
    };
    tokio::join!(f.work(), ignore);
    assert_eq!(f.service.recording(1).await.unwrap().status, "ignored");
    assert!(f.track(1).await["musicbrainzRecordingId"].is_null());
    f.work().await;
    assert_eq!(f.calls.lock().await.len(), 1);
}

#[tokio::test]
async fn complete_files_and_known_recordings_are_skipped_and_review_never_overwrites_tags() {
    let f = Fixture::new().await;
    f.file(
        "complete.flac",
        &FixtureTags {
            title: "Local edit",
            artist: "Lena",
            album: "Quiet",
            extra: &[("ACOUSTID_FINGERPRINT", FP)],
            ..Default::default()
        },
    );
    f.file(
        "known.flac",
        &FixtureTags {
            artist: "Lena",
            extra: &[("MUSICBRAINZ_TRACKID", OTHER), ("ACOUSTID_ID", TRACK)],
            ..Default::default()
        },
    );
    f.scan(false).await;
    f.enable().await;
    f.work().await;
    assert_eq!(f.service.acoustid_summary().await.unwrap().pending, 0);
    assert!(f.calls.lock().await.is_empty());
    let id = sqlx::query_scalar("SELECT id FROM tracks WHERE title='Local edit'")
        .fetch_one(&f.service.db)
        .await
        .unwrap();
    f.service
        .decide_recording(id, RecordingDecision::Lookup)
        .await
        .unwrap();
    *f.reply.lock().await = (StatusCode::OK, found(&[OTHER, RECORDING, RECORDING], 1.0));
    f.work().await;
    assert_eq!(
        f.calls.lock().await.as_slice(),
        [format!("meta=recordings&duration=12&fingerprint={FP}")]
    );
    let summary = f.service.acoustid_summary().await.unwrap();
    assert_eq!(summary.review_count, 1);
    assert_eq!(summary.review[0].candidates.len(), 2);
    assert!(f.track(id).await["musicbrainzRecordingId"].is_null());
    assert!(
        f.service
            .decide_recording(
                id,
                RecordingDecision::Select {
                    recording_id: TRACK.into()
                }
            )
            .await
            .is_err()
    );
    f.service
        .decide_recording(
            id,
            RecordingDecision::Select {
                recording_id: OTHER.into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(f.track(id).await["musicbrainzRecordingId"], OTHER);
    assert_eq!(f.track(id).await["title"], "Local edit");
    f.service
        .decide_recording(id, RecordingDecision::Ignore)
        .await
        .unwrap();
    assert!(f.track(id).await["musicbrainzRecordingId"].is_null());
    f.work().await;
    assert_eq!(f.calls.lock().await.len(), 1);
}

#[tokio::test]
async fn manual_mode_waits_for_a_request_even_with_incomplete_tags() {
    let f = Fixture::new().await;
    f.file(
        "untitled.flac",
        &FixtureTags {
            extra: &[("ACOUSTID_ID", TRACK)],
            ..Default::default()
        },
    );
    f.scan(false).await;
    f.enable().await;
    f.service
        .configure_acoustid(AcoustidOptions {
            enabled: true,
            mode: AcoustidMode::Manual,
            application_key: None,
            user_key: None,
            forget_keys: false,
        })
        .await
        .unwrap();
    f.work().await;
    assert!(f.calls.lock().await.is_empty());
    assert_eq!(f.service.acoustid_summary().await.unwrap().pending, 0);
    f.service
        .decide_recording(1, RecordingDecision::Lookup)
        .await
        .unwrap();
    f.work().await;
    assert_eq!(f.calls.lock().await.len(), 1);
    assert_eq!(f.track(1).await["musicbrainzRecordingId"], RECORDING);
}

#[tokio::test]
async fn throttling_pauses_the_queue_and_key_errors_require_a_new_opt_in() {
    let f = Fixture::new().await;
    for name in ["a.flac", "b.flac"] {
        f.file(
            name,
            &FixtureTags {
                title: "Needle",
                artist: "Lena",
                extra: &[("ACOUSTID_ID", TRACK)],
                ..Default::default()
            },
        );
    }
    f.scan(false).await;
    f.enable().await;
    *f.reply.lock().await = (
        StatusCode::TOO_MANY_REQUESTS,
        json!({"status":"error","error":{"code":14}}),
    );
    let before = now();
    f.work().await;
    f.work().await;
    assert_eq!(f.calls.lock().await.len(), 1);
    assert!(f.service.acoustic_settings().await.unwrap().resume_at >= before + 300);
    assert_eq!(f.service.recording(1).await.unwrap().status, "retry");
    sqlx::raw_sql(
        "UPDATE acoustid_settings SET resume_at=0;UPDATE recording_matches SET retry_at=0",
    )
    .execute(&f.service.db)
    .await
    .unwrap();
    *f.reply.lock().await = (
        StatusCode::BAD_REQUEST,
        json!({"status":"error","error":{"code":21}}),
    );
    f.work().await;
    assert!(!f.service.acoustid_summary().await.unwrap().enabled);
    assert_eq!(f.calls.lock().await.len(), 2);
    *f.reply.lock().await = (StatusCode::OK, found(&[RECORDING], 0.7));
    f.enable().await;
    f.work().await;
    assert_eq!(f.service.acoustid_summary().await.unwrap().review_count, 2);
}

#[tokio::test]
async fn locally_generated_chromaprint_uses_the_cue_slice() {
    let f = Fixture::new().await;
    let path = f.dir.path().join("music/disc.wav");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=duration=27:seed=42:sample_rate=44100",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::write(
        path.with_extension("cue"),
        "FILE \"disc.wav\" WAVE\n TRACK 01 AUDIO\n INDEX 01 00:00:00\n TRACK 02 AUDIO\n INDEX 01 00:12:00\n",
    )
    .unwrap();
    f.scan(false).await;
    f.enable().await;
    f.work().await;
    let mut calls = f.calls.lock().await.clone();
    calls.sort();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].starts_with("meta=recordings&duration=12&fingerprint="));
    assert!(calls[1].starts_with("meta=recordings&duration=15&fingerprint="));
    assert_ne!(
        calls[0].split_once("fingerprint=").unwrap().1,
        calls[1].split_once("fingerprint=").unwrap().1
    );
}
