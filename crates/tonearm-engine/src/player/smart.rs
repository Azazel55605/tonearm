//! One worker per opted-in player. Only the newest adjacent pair is worth
//! analysing. Replacing the next decoder or changing settings cancels its job.

use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, Weak};

use tonearm_core::smart_fade::{Analysis, Transition, plan};

use super::{Decoder, TrackSource, TrackSpec};

pub(super) struct Planner {
    pending: Arc<Mutex<Option<Job>>>,
    wake: SyncSender<()>,
}

struct Job {
    tracks: (TrackSpec, TrackSpec),
    durations_ms: (u64, u64),
    max_ms: u32,
    lifetime: Weak<()>,
    answer: Sender<Option<Transition>>,
}

pub(super) struct Lookup {
    _lifetime: Arc<()>,
    answer: Receiver<Option<Transition>>,
    ready: Option<Transition>,
}

impl Lookup {
    /// Resolve once at the start of the maximum fade window. A late reply
    /// cannot move the boundary after we have started the standard overlap.
    pub(super) fn transition(&mut self) -> Option<Transition> {
        self.ready = self.ready.or_else(|| self.answer.try_recv().ok().flatten());
        self.ready
    }
}

impl Planner {
    pub(super) fn start() -> Option<Self> {
        let pending = Arc::new(Mutex::new(None::<Job>));
        let queue = pending.clone();
        let (wake, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("tonearm-smart-fade".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    let job = queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take();
                    if let Some(job) = job {
                        let _ = job.answer.send(job.plan());
                    }
                }
            })
            .ok()?;
        Some(Self { pending, wake })
    }

    /// The player only tries the mailbox lock. Retry on the next audio block
    /// if the worker is in the middle of picking up the previous job.
    pub(super) fn request(
        &self,
        from: &TrackSpec,
        to: &TrackSpec,
        durations_ms: (u64, u64),
        max_ms: u32,
    ) -> Option<Lookup> {
        let mut slot = self.pending.try_lock().ok()?;
        let lifetime = Arc::new(());
        let (answer, rx) = mpsc::channel();
        *slot = Some(Job {
            tracks: (from.clone(), to.clone()),
            durations_ms,
            max_ms,
            lifetime: Arc::downgrade(&lifetime),
            answer,
        });
        // A full wake channel already guarantees the worker will check the slot.
        let _ = self.wake.try_send(());
        Some(Lookup {
            _lifetime: lifetime,
            answer: rx,
            ready: None,
        })
    }
}

impl Job {
    fn analyse(&self, spec: &TrackSpec, duration_ms: u64) -> Option<Analysis> {
        let active = || self.lifetime.strong_count() > 0;
        if !active() {
            return None;
        }
        let measured = match &spec.source {
            TrackSource::Stream(stream) if !stream.live() && !stream.ambient() => {
                stream.smart_fade_analysis(spec.start_ms, spec.end_ms, &active)
            }
            TrackSource::File(path) => crate::decode::smart_fade::analyse(
                &mut Decoder::open_file(path).ok()?,
                spec.start_ms,
                spec.end_ms,
                &active,
            ),
            _ => None,
        }?;
        // Encoder padding can differ slightly across transcoded copies.
        // Never use a stale analysis with a different duration or CUE range.
        (measured.duration_ms.abs_diff(duration_ms) <= 50).then_some(measured)
    }

    fn plan(&self) -> Option<Transition> {
        let outgoing = self.analyse(&self.tracks.0, self.durations_ms.0)?;
        let incoming = self.analyse(&self.tracks.1, self.durations_ms.1)?;
        let mut transition = plan(&outgoing, &incoming, self.max_ms)?;
        // Anchor to the outgoing beat clock even if a transcode has padding.
        let length = self.durations_ms.0.checked_sub(transition.start_ms)?;
        transition.length_ms = u32::try_from(length).ok()?;
        (500..=self.max_ms)
            .contains(&transition.length_ms)
            .then_some(transition)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{Command, Engine, Event, FadeMode, PlaybackState};
    use crate::{MemoryOutput, testing::write_wav};
    use std::time::Duration;

    fn clicks(ms: usize, offset: usize) -> Vec<i32> {
        (0..ms * 8)
            .map(|i| {
                let time = i / 8;
                if time < offset || (time - offset) % 500 >= 25 {
                    0
                } else if ((time - offset) / 500).is_multiple_of(4) {
                    20_000
                } else {
                    8_000
                }
            })
            .collect()
    }

    #[test]
    fn tracks_keep_their_samples_and_speed_outside_the_aligned_overlap() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("one.wav");
        let b = dir.path().join("two.wav");
        let left = clicks(24_000, 70);
        let right = clicks(24_000, 300);
        write_wav(&a, 8_000, 16, 1, &left);
        write_wav(&b, 8_000, 16, 1, &right);
        let out = MemoryOutput::new();
        let (tx, rx) = mpsc::channel();
        let mut engine = Engine::new(Box::new(out.clone()), tx, Arc::default());
        engine.handle(Command::SetSmartCrossfade(8));
        engine.load(
            vec![TrackSpec::file("a", &a), TrackSpec::file("b", &b)],
            0,
            true,
        );
        let next = engine.prepared.as_mut().unwrap();
        next.ready = Some(next.receiver.recv().unwrap());
        engine.pump();
        // Only this test waits. MemoryOutput runs much faster than a physical DAC.
        let job = engine.prepared.as_mut().unwrap().lookup.as_mut().unwrap();
        let transition = job
            .answer
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap();
        assert!(transition.downbeat);
        assert!(transition.length_ms < 8000);
        assert_eq!(transition.length_ms % 2000, 230);
        job.ready = Some(transition);
        while engine.state == PlaybackState::Playing {
            engine.pump();
        }
        let mixed = out.log().int;
        let overlap = transition.length_ms as usize * 8;
        assert_eq!(mixed.len(), left.len() + right.len() - overlap);
        let dry = left.len() - overlap;
        assert_eq!(mixed[..dry], left[..dry]);
        assert_eq!(mixed[left.len()..], right[overlap..]);
        assert!(rx.try_iter().any(|e| matches!(e, Event::SignalPath(path)
            if path.stages.iter().any(|s| s.summary.contains("Smart fade")
                && s.notes.iter().any(|n| n.contains("Downbeats aligned"))))));
    }

    #[test]
    fn an_unanswered_lookup_does_not_delay_or_shorten_the_standard_fade() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("silence.wav");
        write_wav(&path, 8_000, 16, 1, &vec![0; 24_000]);
        let out = MemoryOutput::new();
        let (tx, rx) = mpsc::channel();
        let mut engine = Engine::new(Box::new(out.clone()), tx, Arc::default());
        engine.handle(Command::SetSmartCrossfade(1));
        engine.load(
            vec![TrackSpec::file("a", &path), TrackSpec::file("b", &path)],
            0,
            true,
        );
        let next = engine.prepared.as_mut().unwrap();
        next.ready = Some(next.receiver.recv().unwrap());
        let (_pending, answer) = mpsc::channel();
        next.lookup = Some(Lookup {
            _lifetime: Arc::new(()),
            answer,
            ready: None,
        });
        while engine.index == 0 {
            engine.pump();
        }
        assert!(matches!(
            engine.fade.as_ref().unwrap().1.mode,
            FadeMode::Fallback
        ));
        while engine.state == PlaybackState::Playing {
            engine.pump();
        }
        assert_eq!(out.log().int.len(), 40_000);
        assert!(rx.try_iter().any(|e| matches!(e, Event::SignalPath(path)
            if path.stages.iter().any(|s| s.summary.contains("Crossfade")
                && s.notes.iter().any(|n| n.contains("standard crossfade"))))));
    }

    #[test]
    fn a_cue_measurement_reads_only_the_requested_track_edges_and_cancels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cuts.wav");
        let mut pcm = vec![0; 8000 * 8];
        pcm.extend(clicks(32_000, 70));
        pcm.extend(vec![0; 40_000 * 8]);
        pcm.extend(clicks(32_000, 300));
        pcm.extend(vec![0; 8000 * 8]);
        write_wav(&path, 8000, 16, 1, &pcm);
        let run = |active: &dyn Fn() -> bool| {
            crate::decode::smart_fade::analyse(
                &mut Decoder::open_file(&path).unwrap(),
                8000,
                Some(112_000),
                active,
            )
        };
        let calls = std::cell::Cell::new(0);
        assert!(
            run(&|| {
                calls.set(calls.get() + 1);
                calls.get() < 5
            })
            .is_none()
        );
        let analysis = run(&|| true).unwrap();
        assert_eq!(analysis.duration_ms, 104_000);
        assert_eq!(analysis.intro.beats_ms[0], 70);
        assert_eq!(analysis.outro.beats_ms[0], 72_300);
    }

    #[test]
    fn protected_transitions_leave_the_worker_idle_and_new_settings_drop_old_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("album.wav");
        write_wav(&path, 8_000, 16, 1, &vec![0; 24_000]);
        let (tx, _) = mpsc::channel();
        let mut engine = Engine::new(Box::new(MemoryOutput::new()), tx, Arc::default());
        engine.handle(Command::SetSmartCrossfade(1));
        let mut from = TrackSpec::file("a", &path);
        from.album_id = Some("album".into());
        let mut to = from.clone();
        to.id = "b".into();
        engine.load(vec![from, to], 0, true);
        let next = engine.prepared.as_mut().unwrap();
        next.ready = Some(next.receiver.recv().unwrap());
        engine.pump();
        assert!(engine.prepared.as_ref().unwrap().lookup.is_none());
        engine.queue[1].album_id = None;
        engine.pump();
        assert!(engine.prepared.as_ref().unwrap().lookup.is_some());
        engine.handle(Command::SetCrossfade(Some(1)));
        assert!(engine.prepared.as_ref().unwrap().lookup.is_none());
        assert!(engine.smart.is_none());
    }
}
