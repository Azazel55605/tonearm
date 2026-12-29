use super::*;
use crate::{api::casting::Listeners, artwork_store::ArtworkStore};
use tonearm_cast::{Command, Control, connect::Request as PlaybackRequest};
use tonearm_library::testing::{FixtureTags, write_wav};

const FADE: Crossfade = Crossfade {
    enabled: true,
    seconds: 1,
    smart: true,
};

async fn setup() -> (tempfile::TempDir, Arc<Service>, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::db::open(&dir.path().join("test.db")).await.unwrap();
    sqlx::query(
        "INSERT INTO users (id,username,password_hash,role,created_at,updated_at)
        VALUES (1,'owner','test','user',0,0)",
    )
    .execute(&db)
    .await
    .unwrap();
    let ss = Service::start(db, ArtworkStore::new(dir.path()).unwrap())
        .await
        .unwrap();
    let first = insert(&ss, 1, "browser", "key1", "Kitchen").await.unwrap();
    let other = insert(&ss, 1, "browser", "key2", "Hall").await.unwrap();
    ss.register("key1", "browser", false, false).await.unwrap();
    let id = ss.lock().players[&first].member.group_id.clone();
    (dir, ss, id, other)
}

async fn settings(ss: &Service, player: &str) -> Crossfade {
    let row: Member = sqlx::query_as("SELECT * FROM sendspin_players WHERE id=?")
        .bind(player)
        .fetch_one(&ss.db)
        .await
        .unwrap();
    row.crossfade
}

#[tokio::test]
async fn group_fades_require_ownership_and_follow_membership() {
    let (_dir, ss, id, other) = setup().await;
    assert_eq!(settings(&ss, &other).await, Crossfade::default());
    assert!(matches!(
        set_crossfade(&ss, 2, &id, FADE).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        set_crossfade(&ss, 1, &id, Crossfade { seconds: 0, ..FADE }).await,
        Err(ApiError::BadRequest(_))
    ));
    set_crossfade(&ss, 1, &id, FADE).await.unwrap();
    update(
        &ss,
        1,
        Action::Join {
            id: other.clone(),
            group_id: id.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(settings(&ss, &other).await, FADE);
    ss.register("key2", "browser", false, false).await.unwrap();
    let fixed = Crossfade {
        smart: false,
        ..FADE
    };
    set_crossfade(&ss, 1, &id, fixed).await.unwrap();
    assert_eq!(settings(&ss, &other).await, fixed);
    assert!(
        ss.lock()
            .players
            .values()
            .all(|p| p.member.crossfade == fixed)
    );
    update(&ss, 1, Action::Separate { id: other.clone() })
        .await
        .unwrap();
    assert_eq!(settings(&ss, &other).await, Crossfade::default());
    assert_eq!(
        ss.lock().players[&other].member.crossfade,
        Crossfade::default()
    );
}

fn request(command: Command, pause_history: bool) -> PlaybackRequest {
    PlaybackRequest::transport(Control {
        command,
        session_id: None,
        revision: None,
        pause_history,
    })
}

async fn add_cuts(dir: &tempfile::TempDir, ss: &Service) {
    let path = dir.path().join("cuts.wav");
    write_wav(&path, &FixtureTags::default(), 48_000, 16, 48_000 * 6, None);
    sqlx::raw_sql(
        "INSERT INTO library_roots(id,path,created_at) VALUES (1,'test',0);
         INSERT INTO artists(id,name) VALUES (1,'Test');
         INSERT INTO albums(id,title,artist_id,folder,created_at)
            VALUES (1,'A',1,'test',0),(2,'B',1,'test',0);",
    )
    .execute(&ss.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO files(id,root_id,path,kind,size,mtime,scanned_at)
        VALUES (1,1,?,'audio',1,1,1)",
    )
    .bind(path.to_string_lossy().as_ref())
    .execute(&ss.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO tracks(id,file_id,album_id,artist_id,title,duration_ms,start_ms,end_ms,
            codec,sample_rate,bit_depth,channels,lossless,created_at,updated_at)
        VALUES (1,1,1,1,'First',2000,0,2000,'wav',48000,16,2,1,0,0),
               (2,1,2,1,'Second',4000,2000,6000,'wav',48000,16,2,1,0,0)",
    )
    .execute(&ss.db)
    .await
    .unwrap();
}

#[tokio::test]
async fn timed_group_changes_metadata_on_the_playout_clock_without_a_stream_reset() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        return;
    }
    let (dir, ss, id, other) = setup().await;
    add_cuts(&dir, &ss).await;
    update(
        &ss,
        1,
        Action::Join {
            id: other,
            group_id: id.clone(),
        },
    )
    .await
    .unwrap();
    ss.register("key2", "browser", false, false).await.unwrap();
    set_crossfade(&ss, 1, &id, FADE).await.unwrap();
    let queue = || Command::Load {
        ids: vec![1, 2],
        index: 0,
    };
    let first = ss.control(1, &id, request(queue(), false), false).unwrap();
    let mut stamp = None;
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            {
                let net = ss.lock();
                let group = &net.groups[&id];
                assert_eq!(group.state.error, None);
                if let Some(base) = group.start {
                    if group.state.index == 0 {
                        assert_eq!(group.track.as_ref().unwrap().title, "First");
                        assert_eq!(group.state.transition.unwrap().overlap_ms, 1000);
                        assert!(!group.state.transition.unwrap().smart); // no cached analysis
                        stamp = Some((group.generation, base));
                    } else {
                        assert_eq!(stamp, Some((group.generation, base - 1_000_000)));
                        assert_eq!(group.track.as_ref().unwrap().title, "Second");
                        assert_eq!(group.state.track_ends, Some(1));
                        assert_ne!(first.load_id, group.state.load_id);
                        assert!(ss.now() >= base);
                        let times: Vec<_> = group.chunks.iter().map(|c| c.at).collect();
                        assert!(times.contains(&base));
                        assert!(times.windows(2).all(|p| p[1] - p[0] == 20_000));
                        let mut history = Listeners::default();
                        let mut plays = vec![];
                        for t in 0..=3 {
                            plays.extend(
                                history.observe(net.playing(base + t * 1_000_000), t * 1000),
                            );
                        }
                        assert_eq!(plays.len(), 1);
                        assert_eq!((plays[0].0, plays[0].1.track_id), (1, 2));
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let pause = ss
        .control(1, &id, request(Command::Pause, false), false)
        .unwrap();
    assert_eq!(pause.index, 1);
    assert!(pause.position_ms < 1000);
    let seek = ss
        .control(
            1,
            &id,
            request(Command::Seek { position_ms: 1550 }, false),
            false,
        )
        .unwrap();
    assert_eq!(seek.load_id, pause.load_id);
    assert_eq!(seek.position_ms, 1550);
    for (paused, mirror) in [(true, false), (false, true)] {
        ss.control(1, &id, request(queue(), paused), mirror)
            .unwrap();
        assert_eq!(ss.lock().groups[&id].listener, None);
    }
    ss.control(1, &id, request(Command::Stop, false), false)
        .unwrap();
}
