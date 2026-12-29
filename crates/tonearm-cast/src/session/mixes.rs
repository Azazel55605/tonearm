//! Translate between the receiver's immutable stream and a mutable queue.
use super::{
    Command, Control, GainContext, MixSource, POLL, Playback, Prepared, Repeat, Result, Session,
    State, Timeline, Transport,
};
use std::time::{Duration, Instant};

pub(super) const REJECTED: &str =
    "The receiver could not play a continuous mix. Playing individual tracks.";

impl Session {
    pub(super) fn mixer(&self) -> Option<&MixSource> {
        if self.mix_rejected || self.state.repeat == Repeat::One {
            return None;
        }
        self.mixer.as_ref()
    }

    /// Catch a join between polls before a relative skip or queue edit.
    /// UPnP may also have advanced into the preloaded mixed URI already.
    pub(super) fn sync_mix(&mut self, control: &Control, edit: bool) -> Result<()> {
        let pending = self.queued.as_ref().is_some_and(|m| m.timeline.is_some());
        let relative = matches!(control.command, Command::Next | Command::Previous);
        if ((edit || relative) && (self.timeline.is_some() || pending))
            || (pending && matches!(control.command, Command::Pause | Command::Seek { .. }))
        {
            self.read_status()?;
            if control.revision.is_some_and(|r| r != self.state.revision) {
                return Err("The queue changed on another controller. Try again.".into());
            }
        }
        Ok(())
    }

    pub(super) fn playback(&self) -> Option<Playback> {
        let media = self.media.as_ref()?;
        let (track_id, duration_ms) = self.timeline.as_ref().map_or_else(
            || (media.grant.track, media.duration_ms),
            |t| (t.part().id, t.part().duration_ms),
        );
        Some(Playback {
            user: self.user,
            session_id: self.state.session_id.clone(),
            load: self.state.load_id.unwrap_or_default(),
            track_id,
            duration_ms,
            playing: self.state.state == State::Playing,
            position_ms: self.state.position_ms,
        })
    }

    pub(super) fn stream_position(&self) -> u64 {
        let ms = self.state.position_ms;
        self.timeline.as_ref().map_or(ms, |t| t.absolute(ms))
    }

    pub(super) fn poll_interval(&self) -> Duration {
        if self.state.state == State::Playing
            && let Some(boundary) = self.timeline.as_ref().and_then(Timeline::next_start)
        {
            // Aim the last poll before a transition at the incoming beat.
            // AVTransport can report positions rounded to whole seconds.
            Duration::from_millis(boundary.saturating_sub(self.stream_position()))
                .clamp(Duration::from_millis(250), POLL)
        } else {
            POLL
        }
    }

    pub(super) fn record_position(&mut self, stream_ms: u64) {
        if let Some(timeline) = self.timeline.as_mut() {
            if timeline.observe(stream_ms, &mut self.state) {
                self.radio.advance();
                // A rewind at the physical player can leave a stale
                // SetNextAVTransportURI prepared for the end of the run.
                self.clear_next();
            }
        } else {
            self.state.position_ms = stream_ms;
        }
    }

    fn seek_stream(&mut self, absolute: u64) -> Result<()> {
        match self.transport()? {
            Transport::Upnp(r) => r.seek(absolute),
            Transport::Cast(r) => r.control("SEEK", Some(absolute)),
        }?;
        self.record_position(absolute);
        self.last_playing = Instant::now();
        Ok(())
    }

    pub(super) fn seek(&mut self, position_ms: u64) -> Result<()> {
        let media = self.media.as_ref().ok_or("There is no active track.")?;
        if media.live {
            return Err("Live radio cannot seek.".into());
        }
        let duration = self
            .timeline
            .as_ref()
            .map_or(media.duration_ms, |t| t.part().duration_ms);
        let ms = if duration == 0 {
            position_ms
        } else {
            position_ms.min(duration)
        };
        self.confirm_media()?;
        let Some(timeline) = self.timeline.as_ref() else {
            return self.seek_stream(ms);
        };
        if let Some(absolute) = timeline.seek(ms) {
            self.seek_stream(absolute)
        } else {
            self.reopen_at(ms, true)
        }
    }

    /// Keep a failed mixed startup from being retried on every subsequent
    /// track. A new queue tries again, including after a receiver setting change.
    pub(super) fn retry_individual(&mut self) -> Result<()> {
        self.mix_rejected = true;
        self.reopen_at(self.state.position_ms, false)?;
        if self.state.playback_note.is_none() {
            self.state.playback_note = Some(REJECTED.into());
        }
        self.state.revision = self.state.revision.wrapping_add(1);
        Ok(())
    }

    /// An edit can invalidate even already-buffered future samples. Reopen
    /// the current logical item and resume at its own position. An edited URI
    /// must never continue playing the old queue if replacement fails.
    pub(super) fn reopen_at(&mut self, ms: u64, allow_mix: bool) -> Result<()> {
        let paused = self.state.state == State::Paused;
        let load = self.state.load_id;
        let index = self.state.index;
        let id = *self.state.queue.get(index).ok_or("No track to resume.")?;
        let context = GainContext::at(&self.state.queue, index, self.state.shuffle);
        let mixed = if allow_mix {
            Prepared::mix(
                self.mixer(),
                &self.state.queue,
                index,
                self.state.shuffle,
                &self.device,
            )
            .map(|item| item.filter(|m| m.timeline.as_ref().is_some_and(|t| t.seek(ms).is_some())))
        } else {
            Ok(None)
        };
        let result = self.load(id, context, mixed).and_then(|()| {
            self.state.load_id = load;
            if paused {
                self.action("Pause", "PAUSE")?;
                self.state.state = State::Paused;
            }
            if ms > 0 {
                self.seek_stream(ms)?;
            }
            Ok(())
        });
        if let Err(reason) = result {
            let _ = self.action("Stop", "STOP");
            self.stop();
            self.state.revision = self.state.revision.wrapping_add(1);
            self.state.error = Some(reason.clone());
            return Err(reason);
        }
        Ok(())
    }
}
