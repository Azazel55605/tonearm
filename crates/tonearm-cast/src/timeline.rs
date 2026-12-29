//! One physical stream may span several logical queue entries. All positions
//! sent to a renderer use the stream clock. Everything published to callers
//! uses the active track's clock, starting when its fade-in begins.
use crate::{Device, Media, Repeat, Result, Snapshot};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use utoipa::ToSchema;

/// One track in the physical stream, in playback order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MixPart {
    pub id: i64,
    pub duration_ms: u64,
    /// Time shared with the preceding track. Always zero for the first part.
    pub overlap_ms: u32,
    /// True for a transition chosen from analysis, false for a fixed overlap.
    pub smart: bool,
    /// Per-track loudness decision, frozen at the same time as the mix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalization: Option<tonearm_core::loudness::AppliedGain>,
}

/// A seekable receiver resource and the consecutive tracks it contains.
#[derive(Debug)]
pub struct MixedMedia {
    pub media: Media,
    pub parts: Vec<MixPart>,
}

/// Resolve an optional run starting at the given queue index. The third
/// argument indicates shuffled playback, as used for loudness decisions.
pub type MixSource =
    Arc<dyn Fn(&[i64], usize, bool, &Device) -> Result<Option<MixedMedia>> + Send + Sync>;

/// The preloader must keep its timeline with the URI until AVTransport
/// actually switches to that resource.
pub(crate) struct Prepared {
    pub media: Media,
    pub timeline: Option<Timeline>,
}

impl From<Media> for Prepared {
    fn from(media: Media) -> Self {
        Self {
            media,
            timeline: None,
        }
    }
}

impl Prepared {
    pub fn mix(
        resolver: Option<&MixSource>,
        queue: &[i64],
        index: usize,
        shuffled: bool,
        device: &Device,
    ) -> Result<Option<Self>> {
        let Some(resolver) = resolver else {
            return Ok(None);
        };
        let Some(remaining) = queue.get(index..).filter(|ids| ids.len() >= 2) else {
            return Ok(None);
        };
        let Some(mixed) = resolver(queue, index, shuffled, device)? else {
            return Ok(None);
        };
        let timeline = Timeline::new(mixed.parts, remaining, mixed.media.duration_ms)
            .filter(|_| mixed.media.grant.track == remaining[0] && !mixed.media.live)
            .ok_or("Invalid receiver mix.")?;
        Ok(Some(Self {
            media: mixed.media,
            timeline: Some(timeline),
        }))
    }
}

/// A mixed URL is immutable. The current index in its timeline is distinct
/// from the queue index (the user may edit earlier items or radio may prune
/// the played prefix). Starts are measured from the beginning of the URI.
#[derive(Clone, Debug)]
pub struct Timeline {
    parts: Vec<MixPart>,
    starts: Vec<u64>,
    current: usize,
}

impl Timeline {
    /// Validate a seekable resource against the queue suffix beginning at
    /// the first mixed track. The duration includes the overlap deductions.
    pub fn new(parts: Vec<MixPart>, ids: &[i64], duration_ms: u64) -> Option<Self> {
        if !(2..=crate::blend::MAX_PARTS).contains(&parts.len())
            || parts.len() > ids.len()
            || parts[0].overlap_ms != 0
        {
            return None;
        }
        let mut starts = Vec::with_capacity(parts.len());
        let mut end = 0_u64;
        for (i, part) in parts.iter().enumerate() {
            if part.id != ids[i] || part.duration_ms == 0 {
                return None;
            }
            let overlap = u64::from(part.overlap_ms);
            if i > 0
                && (!(1..=15_000).contains(&overlap)
                    || part.duration_ms.min(parts[i - 1].duration_ms) < 2 * overlap)
            {
                return None;
            }
            let start = end.checked_sub(overlap)?;
            starts.push(start);
            end = start.checked_add(part.duration_ms)?;
        }
        (end == duration_ms).then_some(Self {
            parts,
            starts,
            current: 0,
        })
    }

    pub fn matches(&self, state: &Snapshot) -> bool {
        state.repeat != Repeat::One
            && state
                .index
                .checked_sub(self.current)
                .and_then(|first| state.queue.get(first..))
                .and_then(|remaining| remaining.get(..self.parts.len()))
                .is_some_and(|ids| self.parts.iter().map(|p| p.id).eq(ids.iter().copied()))
    }

    pub fn part(&self) -> MixPart {
        self.parts[self.current]
    }

    pub fn next_start(&self) -> Option<u64> {
        self.starts.get(self.current + 1).copied()
    }

    pub fn absolute(&self, position: u64) -> u64 {
        self.starts[self.current].saturating_add(position)
    }

    /// Seeking into an overlap would replay a different track alongside
    /// the selected one. Reopen from the requested track in that case.
    pub fn seek(&self, position: u64) -> Option<u64> {
        let absolute = self.absolute(position);
        (position >= u64::from(self.part().overlap_ms)
            && self.next_start().is_none_or(|start| absolute < start))
        .then_some(absolute)
    }

    fn transition(&self, position: u64) -> Option<MixPart> {
        if position < u64::from(self.part().overlap_ms) {
            Some(self.part())
        } else {
            self.parts.get(self.current + 1).copied()
        }
    }

    /// Map one receiver observation to the audible queue entry. The incoming
    /// track takes over at fade-in, matching the native engine. A late poll
    /// can cross several boundaries. A receiver-side rewind is not an ending.
    /// Call `matches` after queue edits and replace invalid timelines first.
    pub fn observe(&mut self, position: u64, state: &mut Snapshot) -> bool {
        let next = self.starts.partition_point(|&start| start <= position) - 1;
        let old = std::mem::replace(&mut self.current, next);
        if next != old {
            state.index = state.index.saturating_sub(old).saturating_add(next);
            let crossed = u64::try_from(next.abs_diff(old)).unwrap_or_default();
            state.load_id = Some(state.load_id.unwrap_or_default().wrapping_add(crossed));
            if next > old {
                state.track_ends = Some(state.track_ends.unwrap_or_default().wrapping_add(crossed));
            }
        }
        state.position_ms = (position - self.starts[next]).min(self.part().duration_ms);
        state.transition = self.transition(state.position_ms);
        if let Some(output) = &mut state.audio_output {
            output.normalization = self.part().normalization;
        }
        next != old
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn part(id: i64, duration_ms: u64, overlap_ms: u32) -> MixPart {
        MixPart {
            id,
            duration_ms,
            overlap_ms,
            smart: id == 2,
            normalization: None,
        }
    }

    fn session() -> (Timeline, Snapshot) {
        let state = Snapshot {
            queue: vec![77, 1, 2, 3, 44],
            index: 1,
            load_id: Some(9),
            track_ends: Some(0),
            ..Snapshot::default()
        };
        let parts = vec![
            part(1, 10_000, 0),
            part(2, 12_000, 2000),
            part(3, 15_000, 1000),
        ];
        let timeline = Timeline::new(parts, &state.queue[1..], 34_000).unwrap();
        (timeline, state)
    }

    #[test]
    fn rejects_non_contiguous_or_unsafe_timelines() {
        let a = part(1, 10_000, 0);
        let b = part(2, 10_000, 2000);
        let ids = [1, 2];
        assert!(Timeline::new(vec![a, b], &ids, 18_000).is_some());
        assert!(Timeline::new(vec![a], &ids, 10_000).is_none());
        assert!(Timeline::new(vec![a, b], &[1], 18_000).is_none());
        assert!(Timeline::new(vec![a, b], &[1, 3], 18_000).is_none());
        assert!(Timeline::new(vec![a, b], &ids, 17_999).is_none());
        assert!(Timeline::new(vec![part(1, 10_000, 1), b], &ids, 17_999).is_none());
        assert!(Timeline::new(vec![a, part(2, 10_000, 0)], &ids, 20_000).is_none());
        assert!(Timeline::new(vec![a, part(2, 10_000, 5001)], &ids, 14_999).is_none());
        assert!(Timeline::new(vec![part(1, u64::MAX, 0), b], &ids, 7999).is_none());
    }

    #[test]
    fn incoming_clock_takes_over_at_fade_in_without_counting_a_rewind() {
        let (mut timeline, mut state) = session();
        assert!(!timeline.observe(7999, &mut state));
        assert_eq!(state.transition, Some(part(2, 12_000, 2000)));
        assert!(timeline.observe(8000, &mut state));
        assert_eq!((state.index, state.position_ms), (2, 0));
        assert_eq!((state.load_id, state.track_ends), (Some(10), Some(1)));
        assert!(!timeline.observe(9500, &mut state));
        assert_eq!(state.position_ms, 1500);
        assert!(state.transition.unwrap().smart);
        assert_eq!(timeline.seek(1999), None);
        assert_eq!(timeline.seek(2000), Some(10_000));
        assert_eq!(timeline.seek(11_000), None);
        assert!(!timeline.observe(10_000, &mut state));
        assert_eq!(state.transition, Some(part(3, 15_000, 1000)));
        assert!(timeline.observe(7999, &mut state));
        assert_eq!((state.index, state.position_ms), (1, 7999));
        assert_eq!((state.load_id, state.track_ends), (Some(11), Some(1)));
        assert!(timeline.observe(34_001, &mut state));
        assert_eq!((state.index, state.position_ms), (3, 15_000));
        assert_eq!((state.load_id, state.track_ends), (Some(13), Some(3)));
        assert!(state.transition.is_none());
    }

    #[test]
    fn only_edits_affecting_the_buffered_run_require_reloading_it() {
        let (mut timeline, mut state) = session();
        timeline.observe(11_000, &mut state);
        state.queue.remove(0);
        state.index -= 1;
        state.queue.push(45);
        assert!(timeline.matches(&state));
        state.repeat = Repeat::One;
        assert!(!timeline.matches(&state));
        state.repeat = Repeat::Off;
        state.queue.swap(2, 3);
        assert!(!timeline.matches(&state));
    }
}
