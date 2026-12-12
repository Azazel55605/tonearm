//! Turns playback observations into plays and skips. Hosts feed it from engine events
//! or cast snapshots; it only needs which queue entry is playing, where, and when.
use std::hash::{DefaultHasher, Hash, Hasher};

/// One queue entry. `key` changes when another entry starts, even for the same track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: u64,
    pub track_id: i64,
    pub duration_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    /// `None` when nothing is loaded or playback stopped.
    pub entry: Option<Entry>,
    pub playing: bool,
    pub position_ms: u64,
    /// Wall-clock time of the observation, ms since the epoch.
    pub at_ms: i64,
}

/// A counted play, or a skip (`counted: false`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finished {
    pub track_id: i64,
    pub started_at: i64,
    pub played_ms: u64,
    pub counted: bool,
}

/// A stable key for a queue entry from parts such as session, index and track.
#[must_use]
pub fn entry_key(parts: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    h.finish()
}

const SKIP_BEFORE_MS: u64 = 30_000;
const FULL_COUNT_MS: u64 = 240_000;
/// Position moves further than the wall clock by more than this: a seek.
const SEEK_SLACK_MS: u64 = 1_500;

fn threshold(duration_ms: u64) -> u64 {
    if duration_ms == 0 {
        FULL_COUNT_MS
    } else if duration_ms < SKIP_BEFORE_MS {
        duration_ms.saturating_sub(1_000).max(1)
    } else {
        (duration_ms / 2).min(FULL_COUNT_MS)
    }
}

#[derive(Debug)]
struct Current {
    entry: Entry,
    started_at: i64,
    played_ms: u64,
    last_position: u64,
    last_at: i64,
    playing: bool,
    counted: bool,
}

#[derive(Debug, Default)]
pub struct Counter {
    current: Option<Current>,
}

impl Counter {
    /// Feeds one observation and returns what finished or counted because of it.
    pub fn observe(&mut self, o: Observation) -> Vec<Finished> {
        let mut out = Vec::new();
        let same = matches!((&self.current, o.entry), (Some(c), Some(e)) if c.entry.key == e.key);
        let restarted = same
            && self
                .current
                .as_ref()
                .is_some_and(|c| o.position_ms < 3_000 && o.position_ms + 5_000 < c.last_position);
        if !same || restarted {
            if let Some(done) = self.current.take() {
                out.extend(leave(&done));
            }
            if let Some(entry) = o.entry.filter(|_| o.playing) {
                self.current = Some(Current {
                    entry,
                    started_at: o
                        .at_ms
                        .saturating_sub(i64::try_from(o.position_ms).unwrap_or(0)),
                    played_ms: 0,
                    last_position: o.position_ms,
                    last_at: o.at_ms,
                    playing: o.playing,
                    counted: false,
                });
            }
            return out;
        }
        let Some(c) = self.current.as_mut() else {
            return out;
        };
        // Metadata may arrive after the first playback event.
        if let Some(entry) = o.entry {
            c.entry = entry;
        }
        if c.playing && o.position_ms >= c.last_position {
            let moved = o.position_ms - c.last_position;
            let wall = u64::try_from(o.at_ms.saturating_sub(c.last_at)).unwrap_or(0);
            if moved <= wall + SEEK_SLACK_MS {
                c.played_ms = c.played_ms.saturating_add(moved);
            }
        }
        c.last_position = o.position_ms;
        c.last_at = o.at_ms;
        c.playing = o.playing;
        if !c.counted && c.played_ms >= threshold(c.entry.duration_ms) {
            c.counted = true;
            out.push(Finished {
                track_id: c.entry.track_id,
                started_at: c.started_at,
                played_ms: c.played_ms,
                counted: true,
            });
        }
        out
    }
}

fn leave(c: &Current) -> Option<Finished> {
    let skipped = !c.counted
        && (c.entry.duration_ms == 0 || c.entry.duration_ms >= SKIP_BEFORE_MS)
        && c.played_ms < SKIP_BEFORE_MS;
    skipped.then_some(Finished {
        track_id: c.entry.track_id,
        started_at: c.started_at,
        played_ms: c.played_ms,
        counted: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(key: u64, dur: u64, pos: u64, t: i64, playing: bool) -> Observation {
        Observation {
            entry: Some(Entry {
                key,
                track_id: i64::try_from(key).unwrap(),
                duration_ms: dur,
            }),
            playing,
            position_ms: pos,
            at_ms: t,
        }
    }

    /// Plays from 0 in 1 s steps up to `until` ms, starting at wall time `t0`.
    fn run(c: &mut Counter, key: u64, dur: u64, until: u64, t0: i64) -> Vec<Finished> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos <= until {
            out.extend(c.observe(at(key, dur, pos, t0 + i64::try_from(pos).unwrap(), true)));
            pos += 1000;
        }
        out
    }

    #[test]
    fn counts_at_half_or_four_minutes() {
        let mut c = Counter::default();
        let out = run(&mut c, 1, 200_000, 99_000, 0);
        assert_eq!(out, []);
        let out = c.observe(at(1, 200_000, 100_000, 100_000, true));
        assert_eq!(
            out,
            vec![Finished {
                track_id: 1,
                started_at: 0,
                played_ms: 100_000,
                counted: true
            }]
        );
        // A long track counts at 4 minutes.
        let mut c = Counter::default();
        let out = run(&mut c, 2, 3_600_000, 240_000, 0);
        assert_eq!(out.len(), 1);
        assert!(out[0].counted);
        assert_eq!(out[0].played_ms, 240_000);
    }

    #[test]
    fn pauses_and_seeks_dont_add_time() {
        let mut c = Counter::default();
        run(&mut c, 1, 200_000, 50_000, 0);
        // Paused for a minute: position stays, wall time moves.
        assert_eq!(c.observe(at(1, 200_000, 50_000, 60_000, false)), []);
        assert_eq!(c.observe(at(1, 200_000, 50_000, 110_000, false)), []);
        // A seek far ahead adds nothing.
        assert_eq!(c.observe(at(1, 200_000, 150_000, 111_000, true)), []);
        // 50 s more of real play reaches the 100 s threshold.
        let mut out = Vec::new();
        for s in 1..=50 {
            out.extend(c.observe(at(
                1,
                200_000,
                150_000 + s * 1000,
                111_000 + i64::try_from(s * 1000).unwrap(),
                true,
            )));
        }
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].played_ms, 100_000);
    }

    #[test]
    fn early_changes_are_skips_and_middle_changes_are_nothing() {
        let mut c = Counter::default();
        run(&mut c, 1, 200_000, 10_000, 0);
        let out = c.observe(at(2, 200_000, 0, 11_000, true));
        assert_eq!(
            out,
            vec![Finished {
                track_id: 1,
                started_at: 0,
                played_ms: 10_000,
                counted: false
            }]
        );
        run(&mut c, 2, 200_000, 60_000, 11_000);
        let out = c.observe(Observation {
            entry: None,
            playing: false,
            position_ms: 0,
            at_ms: 80_000,
        });
        assert!(
            out.is_empty(),
            "60 s of a 200 s track is neither a play nor a skip"
        );
    }

    #[test]
    fn short_tracks_count_when_finished_and_never_skip() {
        let mut c = Counter::default();
        let out = run(&mut c, 1, 20_000, 19_000, 0);
        assert_eq!(out.len(), 1);
        assert!(out[0].counted);
        let mut c = Counter::default();
        run(&mut c, 3, 20_000, 5_000, 0);
        assert_eq!(c.observe(at(4, 20_000, 0, 6_000, true)), []);
    }

    #[test]
    fn preloading_is_not_a_skip_and_late_metadata_sets_the_threshold() {
        let mut c = Counter::default();
        c.observe(at(1, 120_000, 0, 0, false));
        assert_eq!(c.observe(at(2, 0, 0, 1000, true)), []);
        assert_eq!(c.observe(at(2, 0, 1000, 2000, true)), []);
        assert!(c.observe(at(2, 3000, 2000, 3000, true))[0].counted);
    }

    #[test]
    fn repeat_one_starts_a_new_play() {
        let mut c = Counter::default();
        let first = run(&mut c, 1, 60_000, 59_000, 0);
        assert_eq!(first.len(), 1);
        // Same entry, back to the start: a new play that counts again.
        let mut again = Vec::new();
        for s in 0..=30 {
            again.extend(c.observe(at(
                1,
                60_000,
                s * 1000,
                60_000 + i64::try_from(s * 1000).unwrap(),
                true,
            )));
        }
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].started_at, 60_000);
    }

    #[test]
    fn resuming_mid_track_dates_the_play_back() {
        let mut c = Counter::default();
        let out = c.observe(at(1, 200_000, 30_000, 1_000_000, true));
        assert_eq!(out, []);
        let mut out = Vec::new();
        for s in 1..=100 {
            out.extend(c.observe(at(
                1,
                200_000,
                30_000 + s * 1000,
                1_000_000 + i64::try_from(s * 1000).unwrap(),
                true,
            )));
        }
        assert_eq!(out[0].started_at, 970_000);
    }
}
