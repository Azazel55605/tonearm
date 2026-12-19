//! A TV only needs a small projection of the native Android media session.
//! The audio engine, history and Connect still receive every event.
use crate::playback::PlayerEvent;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;

#[derive(Default)]
pub(crate) struct Feed {
    // Once selected, stay off the legacy player channel even while hidden.
    pub compact: bool,
    generation: u64,
    sink: Option<Channel<Value>>,
    last: Option<(Instant, u64)>,
    pub revision: u64,
}

impl Feed {
    pub fn watch(&mut self, channel: Channel<Value>) -> u64 {
        self.compact = true;
        self.generation += 1;
        self.sink = Some(channel);
        self.last = None;
        self.generation
    }

    pub fn stop(&mut self, id: u64) {
        if id == self.generation {
            self.sink = None;
        }
    }

    pub fn reload(&mut self) {
        // Never reuse an id while the old page could still be stopping.
        self.sink = None;
        self.compact = false;
    }

    pub fn send(&mut self, value: Value) -> bool {
        if let Some(channel) = &self.sink {
            if channel.send(value).is_ok() {
                return true;
            }
            self.sink = None;
        }
        false
    }

    pub fn seeking(&mut self) {
        self.last = None;
    }

    /// True requests a fresh view. Send the clock separately so ticking the
    /// progress bar never reserializes track text or the rest of the queue.
    pub fn changed(&mut self, event: &PlayerEvent, now: Instant, buffered: Option<u64>) -> bool {
        if matches!(event, PlayerEvent::Queue { .. }) {
            self.revision += 1;
        }
        if self.sink.is_none() {
            return false;
        }
        match event {
            PlayerEvent::Position { ms } => {
                if self.last.is_none_or(|(at, prev)| {
                    now.duration_since(at) >= Duration::from_secs(1)
                        || *ms < prev
                        || *ms - prev > 1500
                }) {
                    self.last = Some((now, *ms));
                    self.send(json!({"type":"progress","positionMs":ms,"bufferedMs":buffered}));
                }
                false
            }
            PlayerEvent::OutputBuffer { .. }
            | PlayerEvent::Buffered { .. }
            | PlayerEvent::TrackEnded
            | PlayerEvent::Fence(_) => false,
            _ => {
                self.last = None;
                true
            }
        }
    }
}

pub(crate) fn queue_page(
    ids: &[String],
    tracks: &HashMap<String, Value>,
    revision: u64,
    index: usize,
    offset: usize,
    limit: usize,
) -> Value {
    let limit = super::page_size(limit);
    // Keep the original indices, even if a track is temporarily unavailable.
    let items = ids
        .get(offset..)
        .unwrap_or_default()
        .iter()
        .take(limit)
        .map(|id| tracks.get(id))
        .collect::<Vec<_>>();
    json!({"revision":revision,"index":index,"offset":offset,
        "total":ids.len(),"limit":limit,"items":items})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tauri::ipc::InvokeResponseBody;

    #[test]
    fn only_a_visible_view_gets_ticks_and_seeks_are_immediate() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let target = messages.clone();
        let channel = Channel::new(move |body| {
            let InvokeResponseBody::Json(raw) = body else {
                panic!("expected JSON")
            };
            target
                .lock()
                .unwrap()
                .push(serde_json::from_str::<Value>(&raw).unwrap());
            Ok(())
        });
        let mut feed = Feed::default();
        let start = Instant::now();
        let state = PlayerEvent::State { state: "playing" };
        assert!(!feed.changed(&state, start, None));
        let old = feed.watch(channel.clone());
        let current = feed.watch(channel);
        feed.stop(old);
        assert!(feed.compact);
        assert!(feed.changed(&state, start, None));
        for ms in (0..=2100).step_by(100) {
            assert!(!feed.changed(
                &PlayerEvent::Position { ms },
                start + Duration::from_millis(ms),
                Some(9000)
            ));
        }
        let at = start + Duration::from_millis(2101);
        assert!(!feed.changed(&PlayerEvent::Buffered { ms: 10_000 }, at, None));
        feed.seeking();
        feed.changed(&PlayerEvent::Position { ms: 2200 }, at, None);
        feed.changed(&PlayerEvent::Position { ms: 50 }, at, None);
        feed.stop(current);
        feed.changed(&PlayerEvent::Position { ms: 7000 }, at, None);
        assert!(!feed.changed(
            &PlayerEvent::Queue {
                ids: vec![],
                index: 0
            },
            at,
            None
        ));
        assert_eq!(feed.revision, 1);
        assert!(feed.compact);
        feed.reload();
        assert!(!feed.compact);
        let sent = messages.lock().unwrap();
        assert_eq!(sent.len(), 5);
        assert_eq!(
            sent[1],
            json!({"type":"progress","positionMs":1000,"bufferedMs":9000})
        );
        assert_eq!(sent[4]["positionMs"], 50);
    }

    #[test]
    fn long_queues_preserve_indices_duplicates_and_missing_metadata() {
        let mut ids = vec!["7".to_owned(); 10_000];
        ids[501] = "unknown".into();
        ids[502] = "-1".into();
        let tracks = HashMap::from([
            ("7".into(), json!({"id":7})),
            ("-1".into(), json!({"id":-1})),
        ]);
        let page = queue_page(&ids, &tracks, 6, 502, 500, usize::MAX);
        assert_eq!(page["total"], 10_000);
        assert_eq!(page["items"].as_array().unwrap().len(), 32);
        assert_eq!(page["revision"], 6);
        assert_eq!(page["items"][0]["id"], 7);
        assert!(page["items"][1].is_null());
        assert_eq!(page["items"][2]["id"], -1);
        assert_eq!(page["items"][3]["id"], 7);
        assert_eq!(
            queue_page(&ids, &tracks, 7, 0, usize::MAX, 0)["items"],
            json!([])
        );
    }
}
