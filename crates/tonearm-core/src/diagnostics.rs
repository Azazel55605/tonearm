//! A bounded flight recorder. The wire format deliberately has no free text,
//! track IDs, device names, network addresses, file paths or error messages.
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub enum Metric {
    Mark,
    Playing,
    Paused,
    Stopped,
    Track,
    PositionMs,
    BufferedMs,
    OutputMs,
    Underruns,
    RateHz,
    Channels,
    Bits,
    Route,
    Error,
    ReadStallMs,
    Reopened,
    Retry,
    Download,
    BytesPerSec,
    EncoderPermille,
    DriftMs,
    Disconnected,
    Reconnected,
    Restored,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub seq: u64,
    pub at_ms: u64,
    pub session: String,
    pub metric: Metric,
    pub value: i64,
}

#[derive(Default, Debug)]
struct Log {
    next: u64,
    entries: VecDeque<Sample>,
}

#[derive(Clone, Default, Debug)]
pub struct Journal(Arc<Mutex<Log>>);

#[derive(Clone, Debug)]
pub struct Trace {
    journal: Journal,
    session: String,
}

impl Journal {
    #[must_use]
    pub fn trace(&self, session: String) -> Trace {
        Trace {
            journal: self.clone(),
            session,
        }
    }
    #[must_use]
    pub fn snapshot(&self, after: u64) -> Vec<Sample> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entries
            .iter()
            .filter(|s| s.seq > after)
            .cloned()
            .collect()
    }
    pub fn mark(&self, session: &str) -> Option<Sample> {
        let mut log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !log.entries.iter().any(|e| e.session == session) {
            return None;
        }
        Some(log.push(session, Metric::Mark, 0))
    }
}
impl Log {
    fn push(&mut self, session: &str, metric: Metric, value: i64) -> Sample {
        let at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX);
        self.next += 1;
        let sample = Sample {
            seq: self.next,
            at_ms,
            session: session.to_owned(),
            metric,
            value,
        };
        if self.entries.len() >= LIMIT {
            self.entries.pop_front();
        }
        self.entries.push_back(sample.clone());
        sample
    }
}
impl Trace {
    #[must_use]
    pub fn id(&self) -> &str {
        &self.session
    }
    #[must_use]
    pub fn snapshot(&self, after: u64) -> Vec<Sample> {
        self.journal.snapshot(after)
    }
    pub fn record(&self, metric: Metric, value: impl TryInto<i64>) {
        let mut log = self
            .journal
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        log.push(&self.session, metric, value.try_into().unwrap_or(i64::MAX));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_sequenced_and_marks_known_sessions_only() {
        let j = Journal::default();
        let t = j.trace("abc".into());
        for i in 0..=LIMIT {
            t.record(Metric::PositionMs, i);
        }
        assert_eq!(j.snapshot(0).len(), LIMIT);
        assert!(j.mark("unknown").is_none());
        let mark = j.mark("abc").unwrap();
        assert_eq!(j.snapshot(mark.seq - 1)[0].metric, Metric::Mark);
        assert!(j.snapshot(mark.seq).is_empty());
    }
}
