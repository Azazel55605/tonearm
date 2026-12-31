use super::*;
use tonearm_cast::{
    Snapshot,
    connect::{Choice, Details},
};
use tonearm_listening::now_ms;

pub(super) async fn login(s: &Server, setup: bool, name: &str) -> String {
    let path = if setup {
        "/api/v1/setup"
    } else {
        "/api/v1/auth/login"
    };
    let r = s
        .call(
            "POST",
            path,
            None,
            Some(json!({"username":name,"password":"connect fixture"})),
            &[],
        )
        .await;
    r.json()["token"].as_str().unwrap().into()
}
async fn post(s: &Server, token: &str, path: &str, body: Value) -> Res {
    s.call(
        "POST",
        &format!("/api/v1/connect/{path}"),
        Some(token),
        Some(body),
        &[],
    )
    .await
}
async fn list(s: &Server, token: &str) -> Value {
    s.get("/api/v1/connect", token).await.json()
}
pub(super) fn state(shared: bool, revision: u64) -> Value {
    let snapshot = Snapshot {
        session_id: "engine".into(),
        queue: vec![8, 9],
        revision,
        connect: Some(Box::new(Details {
            output: "dac".into(),
            outputs: vec![Choice {
                id: "dac".into(),
                name: "USB".into(),
            }],
            ..Details::default()
        })),
        ..Snapshot::default()
    };
    json!({"snapshot":snapshot,"name":"Studio","shared":shared,"positionMs":2300})
}
fn pause(revision: u64) -> Value {
    json!({"revision":revision,"sessionId":"engine","action":{"type":"transport","control":{"command":{"type":"pause"}}}})
}

#[tokio::test]
async fn players_are_private_until_shared_and_resume_stays_private() {
    let s = Server::new().await;
    let host = login(&s, true, "admin").await;
    let controller = login(&s, false, "admin").await;
    s.call(
        "POST",
        "/api/v1/users",
        Some(&host),
        Some(json!({"username":"other","password":"connect fixture","role":"user"})),
        &[],
    )
    .await;
    let other = login(&s, false, "other").await;
    assert_eq!(
        s.call("GET", "/api/v1/connect", None, None, &[])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    // Drop the long poll after publication. Disconnecting doesn't destroy the player.
    assert!(
        tokio::time::timeout(
            Duration::from_millis(150),
            post(&s, &host, "report", state(false, 1))
        )
        .await
        .is_err()
    );
    let mine = list(&s, &host).await;
    assert_eq!(mine["players"][0]["here"], true);
    let id = mine["players"][0]["id"].as_str().unwrap();
    let path = format!("players/{id}");
    assert_eq!(list(&s, &controller).await["players"][0]["here"], false);
    assert_eq!(list(&s, &other).await["players"], json!([]));
    assert_eq!(
        s.get(&format!("/api/v1/connect/{path}"), &other)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        post(&s, &other, &path, pause(1)).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        post(&s, &controller, &path, pause(0)).await.status,
        StatusCode::CONFLICT
    );
    let mut invalid = state(true, 2);
    invalid["snapshot"]["queue"] = json!([-1]);
    assert_eq!(
        post(&s, &host, "report", invalid).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(list(&s, &other).await["players"], json!([]));

    let queue = json!({"ids":[8,9],"index":0,"positionMs":2300,"shuffle":true,"repeat":"all"});
    assert_eq!(
        post(&s, &host, "resume", queue.clone()).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(list(&s, &controller).await["resume"]["queue"], queue);
    let report = async {
        let mut station = state(true, 1);
        station["snapshot"]["radioHandoff"] = json!(true);
        station["snapshot"]["continuation"] = continuation();
        let r = post(&s, &host, "report", station).await.json();
        let job = &r["job"];
        assert_eq!(
            job["request"]["action"]["control"]["command"]["type"],
            "pause"
        );
        let mut reply = state(true, 2);
        reply["ack"] = json!({"id":job["id"],"error":null});
        let next = post(&s, &host, "report", reply).await.json();
        assert!(next["job"].is_null());
    };
    let remote = async {
        for _ in 0..50 {
            if !list(&s, &other).await["players"]
                .as_array()
                .unwrap()
                .is_empty()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        check_station_access(&s, &controller, &other, &path).await;
        let mut private = pause(1);
        private["action"]["control"]["command"] =
            json!({"type":"radio","station":{"seed":{"kind":"playlist","id":"private"}}});
        assert_eq!(
            post(&s, &other, &path, private).await.status,
            StatusCode::CONFLICT
        );
        let r = post(&s, &other, &path, pause(1)).await;
        assert_eq!(r.status, StatusCode::OK);
        assert_eq!(r.json()["revision"], 2);
    };
    tokio::join!(report, remote);
    assert!(list(&s, &other).await["resume"].is_null());
    let alarm = json!({"player":id,"name":"Test","output":"dac","atMs":now_ms()+50000,"daily":false,"ids":[8]});
    assert_eq!(
        post(&s, &other, "schedules", alarm).await.status,
        StatusCode::NOT_FOUND
    );
    s.call("DELETE", "/api/v1/connect/report", Some(&host), None, &[])
        .await;
    assert_eq!(list(&s, &controller).await["players"], json!([]));
    assert_eq!(list(&s, &controller).await["resume"]["queue"], queue);
    s.call(
        "DELETE",
        "/api/v1/connect/resume",
        Some(&controller),
        None,
        &[],
    )
    .await;
    assert!(list(&s, &host).await["resume"].is_null());
}

#[tokio::test]
async fn offline_alarm_is_missed_and_daily_alarm_advances_once() {
    let s = Server::new().await;
    let host = login(&s, true, "owner").await;
    assert!(
        tokio::time::timeout(
            Duration::from_millis(150),
            post(&s, &host, "report", state(false, 1))
        )
        .await
        .is_err()
    );
    let id = list(&s, &host).await["players"][0]["id"].clone();
    let at = now_ms() + 650;
    let alarm = json!({"player":id,"name":"Wake","output":"dac","atMs":at,"daily":true,"ids":[8]});
    let mut bad = alarm.clone();
    bad["output"] = json!("removed");
    assert_eq!(
        post(&s, &host, "schedules", bad).await.status,
        StatusCode::BAD_REQUEST
    );
    let mut bad = alarm.clone();
    bad["ids"] = json!([-4]);
    assert_eq!(
        post(&s, &host, "schedules", bad).await.status,
        StatusCode::BAD_REQUEST
    );
    let saved = post(&s, &host, "schedules", alarm).await;
    assert_eq!(saved.status, StatusCode::CREATED);
    s.call("DELETE", "/api/v1/connect/report", Some(&host), None, &[])
        .await;
    for _ in 0..50 {
        let data = list(&s, &host).await;
        let item = &data["schedules"][0];
        if item["result"] == "Missed · player offline" {
            assert_eq!(item["atMs"], at + 86_400_000);
            let path = format!("/api/v1/connect/schedules/{}", saved.json()["id"]);
            assert_eq!(
                s.call("DELETE", &path, Some(&host), None, &[]).await.status,
                StatusCode::NO_CONTENT
            );
            assert_eq!(list(&s, &host).await["schedules"], json!([]));
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("expected missed alarm");
}

fn continuation() -> Value {
    json!({"station":{"library":"server","seed":{"kind":"track","id":8},"discovery":69},"continuing":true})
}

async fn check_station_access(s: &Server, owner: &str, guest: &str, path: &str) {
    let url = format!("/api/v1/connect/{path}");
    assert_eq!(
        s.get(&url, owner).await.json()["continuation"],
        continuation()
    );
    let public = s.get(&url, guest).await.json();
    assert!(public.get("continuation").is_none());
    assert!(public.get("radioHandoff").is_none());
    let adopt = json!({"revision":1,"sessionId":"engine","action":{"type":"adoptRadio","continuation":continuation()}});
    assert_eq!(
        post(s, guest, path, adopt).await.status,
        StatusCode::FORBIDDEN
    );
}
