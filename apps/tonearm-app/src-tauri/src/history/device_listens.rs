//! Device files stay in the local library. Only an explicit, per-installation
//! opt-in creates a metadata queue for this specific signed-in account.
use super::{AppState, HashMap, History, Mutex, NewPlay, PENDING_LIMIT, Path, lock, read};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Listen {
    id: String,
    started_at: i64,
    title: String,
    artist: String,
    album: String,
}

#[derive(Deserialize, Serialize)]
struct Sharing {
    generation: String,
    since: i64,
    pending: Vec<Listen>,
}

pub(super) struct Outbox {
    path: PathBuf,
    accounts: Mutex<HashMap<String, Sharing>>,
}

impl Outbox {
    pub(super) fn load(dir: &Path) -> Self {
        let path = dir.join("device-listens.json");
        Self {
            accounts: Mutex::new(read(&path)),
            path,
        }
    }

    fn set(&self, account: &str, generation: Option<String>) -> Result<(), String> {
        let mut accounts = lock(&self.accounts);
        if accounts.get(account).map(|a| &a.generation) == generation.as_ref() {
            return Ok(());
        }
        if let Some(generation) = generation {
            if generation.len() != 32 || !generation.bytes().all(|v| v.is_ascii_hexdigit()) {
                return Err("Turn on ListenBrainz sharing for this account first.".into());
            }
            accounts.insert(
                account.to_owned(),
                Sharing {
                    generation,
                    since: tonearm_listening::now_ms(),
                    pending: vec![],
                },
            );
        } else {
            accounts.remove(account);
        }
        crate::save_json(&self.path, &*accounts)
    }

    fn status(&self, account: &str) -> Value {
        let accounts = lock(&self.accounts);
        let a = accounts.get(account);
        json!({"generation":a.map(|a|&a.generation),"pending":a.map_or(0,|a|a.pending.len())})
    }

    pub(super) fn queue(&self, account: &str, plays: &[NewPlay]) -> bool {
        let mut accounts = lock(&self.accounts);
        let Some(a) = accounts.get_mut(account) else {
            return false;
        };
        let count = a.pending.len();
        for p in plays {
            if !p.counted
                || p.started_at < a.since
                || p.track_id >= 0
                || tonearm_core::ambient::is_local(p.track_id)
            {
                continue;
            }
            let (Some(title), Some(artist)) = (&p.title, &p.artist) else {
                continue;
            };
            if title.trim().is_empty() || artist.trim().is_empty() {
                continue;
            }
            let album = p.album.as_deref().unwrap_or_default();
            if [title.as_str(), artist.as_str(), album]
                .iter()
                .any(|v| v.len() > 2048)
            {
                continue;
            }
            a.pending.push(Listen {
                id: p.id.clone(),
                started_at: p.started_at,
                title: title.clone(),
                artist: artist.clone(),
                album: album.into(),
            });
        }
        if count == a.pending.len() {
            return false;
        }
        let over = a.pending.len().saturating_sub(PENDING_LIMIT);
        a.pending.drain(..over);
        self.save(&accounts);
        true
    }

    fn save(&self, accounts: &HashMap<String, Sharing>) {
        if let Err(e) = crate::save_json(&self.path, accounts) {
            eprintln!("Couldn't save device listens: {e}");
        }
    }

    // Before sending any titles after reconnect, check that the server still
    // accepts this generation. Don't hold a playback lock over the network.
    pub(super) fn flush(
        &self,
        account: &str,
        mut send: impl FnMut(Value) -> Option<Value>,
    ) -> bool {
        let Some(generation) = lock(&self.accounts)
            .get(account)
            .filter(|a| !a.pending.is_empty())
            .map(|a| a.generation.clone())
        else {
            return true;
        };
        let mut batch = vec![];
        loop {
            let Some(answer) =
                send(json!({"type":"deviceListens","generation":generation,"plays":batch}))
            else {
                return false;
            };
            let mut accounts = lock(&self.accounts);
            let Some(a) = accounts
                .get_mut(account)
                .filter(|a| a.generation == generation)
            else {
                return true;
            };
            match answer["active"].as_bool() {
                Some(false) => {
                    accounts.remove(account);
                    self.save(&accounts);
                    return true;
                }
                Some(true) => (),
                None => return false,
            }
            if !batch.is_empty() {
                let ids: std::collections::HashSet<_> =
                    batch.iter().map(|p: &Listen| &p.id).collect();
                a.pending.retain(|p| !ids.contains(&p.id));
            }
            let next = a.pending.iter().take(100).cloned().collect::<Vec<_>>();
            if !batch.is_empty() {
                self.save(&accounts);
            }
            if next.is_empty() {
                return true;
            }
            batch = next;
        }
    }
}

fn account(history: &History) -> Result<String, String> {
    lock(&history.recorder)
        .account
        .clone()
        .ok_or_else(|| "Connect to a server first.".into())
}

#[tauri::command]
pub(crate) fn device_listens_get(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    Ok(state.history.device.status(&account(&state.history)?))
}

#[tauri::command]
pub(crate) fn device_listens_set(
    state: tauri::State<'_, AppState>,
    generation: Option<String>,
) -> Result<Value, String> {
    let id = account(&state.history)?;
    state.history.device.set(&id, generation)?;
    Ok(state.history.device.status(&id))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_counted_device_metadata_leaves_after_opt_in_and_generation_check() {
        let dir = tempfile::tempdir().unwrap();
        let outbox = Outbox::load(dir.path());
        let mut play = NewPlay {
            id: "device".into(),
            track_id: -1,
            started_at: 1,
            played_ms: 31_000,
            counted: true,
            title: Some("Song".into()),
            artist: Some("Test".into()),
            album: None,
        };
        let generation = "a".repeat(32);
        assert!(!outbox.queue("a", &[play.clone()]));
        outbox.set("a", Some(generation.clone())).unwrap();
        assert!(!outbox.queue("a", &[play.clone()]));
        play.started_at = tonearm_listening::now_ms();
        let mut skip = play.clone();
        skip.counted = false;
        let mut server = play.clone();
        server.track_id = 1;
        assert!(outbox.queue("a", &[play, skip, server]));
        let outbox = Outbox::load(dir.path());
        assert_eq!(outbox.status("a")["pending"], 1);
        assert!(outbox.flush("b", |_| panic!("Wrong account")));
        assert!(!outbox.flush("a", |_| None));
        let mut calls = 0;
        assert!(outbox.flush("a", |body| {
            assert_eq!(body["plays"].as_array().unwrap().len(), calls);
            assert!(!body.to_string().contains("trackId"));
            calls += 1;
            Some(json!({"active":true}))
        }));
        assert_eq!(calls, 2);
        assert_eq!(outbox.status("a")["pending"], 0);
        lock(&outbox.accounts)
            .get_mut("a")
            .unwrap()
            .pending
            .push(Listen {
                id: "stale".into(),
                title: "Private".into(),
                artist: "Test".into(),
                album: String::new(),
                started_at: 2,
            });
        assert!(outbox.flush("a", |data| {
            assert_eq!(data["plays"], json!([]));
            Some(json!({"active":false}))
        }));
        assert_eq!(
            Outbox::load(dir.path()).status("a")["generation"],
            Value::Null
        );
    }
}
