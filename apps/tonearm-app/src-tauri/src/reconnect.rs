//! A short-lived permission to undo a disconnect pause. Nothing about the
//! pending pause survives a process restart or an explicit transport action.
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);

/// The existing sound profile uses a UUID derived from the Bluetooth address
/// or USB serial. A numbered Android port or a model alone isn't an identity.
pub fn identity(keys: &[String]) -> Option<&str> {
    let key = keys.first()?;
    let (_, unit) = key.split_once(':')?;
    let uuid = unit.rsplit_once(':')?.1;
    ((unit.starts_with("usb:") || unit.starts_with("bluetooth:"))
        && uuid.len() == 36
        && uuid.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        }))
    .then_some(key)
}

#[derive(Default)]
pub struct Resume {
    generation: u64,
    allowed: bool,
    pending: Option<(String, Instant)>,
}
impl Resume {
    pub fn intent(&mut self, play: bool) {
        self.generation = self.generation.wrapping_add(1);
        self.allowed = play;
        self.pending = None;
    }

    pub fn disconnected(&mut self, key: Option<&str>, playing: bool, now: Instant) {
        if playing && self.allowed {
            self.intent(false);
            self.pending = key.map(|key| (key.into(), now));
        }
    }

    pub fn ticket(&self) -> Option<u64> {
        self.pending.as_ref().map(|_| self.generation)
    }

    pub fn matches(&self, ticket: u64, key: &str, now: Instant) -> bool {
        ticket == self.generation
            && self
                .pending
                .as_ref()
                .is_some_and(|(id, since)| id == key && now.duration_since(*since) < WINDOW)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn port_numbers_and_models_cannot_opt_in() {
        for value in [
            "android",
            "shared:bluetooth:15",
            "exclusive:usb:1234:4321",
            "shared:3:Headphones",
        ] {
            assert!(identity(&[value.to_owned()]).is_none());
        }
        let stable = "shared:bluetooth:3bc30df6-40b9-4303-9ace-64f365499c3b";
        assert_eq!(identity(&[stable.into()]), Some(stable));
    }
    #[test]
    fn resume_requires_playing_matching_unit_and_fresh_intent() {
        let mut r = Resume::default();
        let now = Instant::now();
        r.disconnected(Some("a"), true, now);
        assert!(r.ticket().is_none());
        r.intent(true);
        r.disconnected(Some("a"), false, now);
        assert!(r.ticket().is_none());
        r.disconnected(Some("a"), true, now);
        let id = r.ticket().unwrap();
        assert!(!r.matches(id, "speaker", now));
        assert!(r.matches(id, "a", now + Duration::from_secs(1)));
        assert!(!r.matches(id, "a", now + WINDOW));
        r.intent(false);
        r.disconnected(Some("a"), true, now);
        assert!(!r.matches(id, "a", now));
        r.intent(true);
        r.disconnected(Some("a"), true, now);
        assert!(!r.matches(id, "a", now));
    }
}
