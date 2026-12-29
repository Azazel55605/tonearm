mod mixes;

use crate::timeline::{Prepared, Timeline};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock, mpsc};
use std::time::{Duration, Instant};
use tonearm_core::{
    diagnostics::{Metric, Trace},
    radio,
};
use utoipa::ToSchema;

use super::{
    Device, GainContext, Media, MediaSource, MixPart, MixSource, Observation, Result, Transport,
};

const MAX_QUEUE: usize = 10_000;
const POLL: Duration = Duration::from_secs(1);
const VIDEO_START_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation: Option<radio::Continuation>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub radio_handoff: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radio: Option<radio::Status>,
    pub session_id: String,
    /// Identifies a specific playback even when another controller reloads the same track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_id: Option<u64>,
    pub queue: Vec<i64>,
    pub index: usize,
    pub state: State,
    pub position_ms: u64,
    pub revision: u64,
    /// Natural ends only. A repeated track or final stop can otherwise look like a seek
    /// or a manual stop. Older servers omit this counter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_ends: Option<u64>,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub volume: Option<u8>,
    /// The playing Sonos group has one fader. Room controls remain individual.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub volume_is_group: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_output: Option<crate::upnp::AudioOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect: Option<Box<crate::connect::Details>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_mode: Option<crate::VideoMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_output: Option<crate::VideoOutput>,
    /// What the previous startup attempt reached, even after a successful retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback_note: Option<String>,
    /// Currently overlapping track or the next planned join in this stream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<MixPart>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Command {
    Radio { station: radio::Station },
    ContinueRadio { discovery: u8 },
    StopRadio,
    Load { ids: Vec<i64>, index: usize },
    Insert { ids: Vec<i64>, next: bool },
    Jump { index: usize },
    Move { from: usize, to: usize },
    Remove { index: usize },
    ClearUpcoming,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Seek { position_ms: u64 },
    Volume { level: u8 },
    AdjustVolume { delta: i8 },
    Mute { muted: bool },
    Shuffle { enabled: bool },
    Repeat { mode: Repeat },
}

impl Command {
    /// These commands can start a selection using private listening data.
    pub fn selects_radio(&self) -> bool {
        matches!(self, Self::Radio { .. } | Self::ContinueRadio { .. })
    }

    /// A shared receiver can only load IDs in its server's library.
    pub fn has_device_tracks(&self) -> bool {
        match self {
            Self::Radio { station } => station.library == radio::Library::Device,
            Self::Load { ids, .. } | Self::Insert { ids, .. } => ids.iter().any(|&id| id < 0),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Control {
    pub session_id: Option<String>,
    pub revision: Option<u64>,
    pub command: Command,
    /// The device sending this has listening history paused: a queue this command loads
    /// isn't recorded on the server.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pause_history: bool,
}

type Reply = tokio::sync::oneshot::Sender<Result<Snapshot>>;

/// Private to the host. Queue ownership comes from the authenticated controller,
/// never from a client-supplied field or a public session response.
#[derive(Clone, Debug)]
pub struct Playback {
    pub user: Option<i64>,
    pub session_id: String,
    pub load: u64,
    pub track_id: i64,
    pub duration_ms: u64,
    pub playing: bool,
    pub position_ms: u64,
}

#[derive(Debug)]
struct Published {
    snapshot: Snapshot,
    playback: Option<Playback>,
    audible_at: Option<Instant>,
}

/// One ordered worker owns the transport and queue for a physical output.
/// Reading a snapshot never connects to or changes the receiver.
#[derive(Clone, Debug)]
pub struct Host {
    tx: mpsc::SyncSender<(Control, Option<i64>, Reply)>,
    state: Arc<RwLock<Published>>,
}
impl Host {
    /// # Errors
    /// Returns an error when the playback worker cannot start.
    pub fn new(device: Device, source: MediaSource) -> Result<Self> {
        Self::with_radio(device, source, None)
    }

    /// The caller provides a library resolver, never the controller's credentials.
    ///
    /// # Errors
    /// Returns an error when the playback worker cannot start.
    pub fn with_radio(
        device: Device,
        source: MediaSource,
        selection: Option<radio::Source<i64>>,
    ) -> Result<Self> {
        Self::with_mixes(device, source, selection, None)
    }

    /// Add a host-supplied resolver for continuous, seekable queue mixes.
    /// # Errors
    /// Returns an error when the playback worker cannot start.
    pub fn with_mixes(
        device: Device,
        source: MediaSource,
        selection: Option<radio::Source<i64>>,
        mixer: Option<MixSource>,
    ) -> Result<Self> {
        Self::monitored(device, source, selection, mixer, None)
    }

    /// Attach local diagnostics without sending device information to the log.
    /// # Errors
    /// Returns an error when the playback worker cannot start.
    pub fn monitored(
        device: Device,
        source: MediaSource,
        selection: Option<radio::Source<i64>>,
        mixer: Option<MixSource>,
        trace: Option<Trace>,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<(Control, Option<i64>, Reply)>(32);
        let initial = Snapshot {
            session_id: format!("{:016x}", getrandom::u64().map_err(|e| e.to_string())?),
            track_ends: Some(0),
            ..Snapshot::default()
        };
        let state = Arc::new(RwLock::new(Published {
            snapshot: initial.clone(),
            playback: None,
            audible_at: None,
        }));
        let snapshot = state.clone();
        std::thread::Builder::new()
            .name("tonearm-cast".into())
            .spawn(move || {
                let mut radio = radio::Runner::default();
                radio.source = selection;
                let mut session = Session {
                    recovery: Recovery::default(),
                    radio,
                    device,
                    source,
                    mixer,
                    timeline: None,
                    mix_rejected: false,
                    state: initial,
                    user: None,
                    media: None,
                    preparing: None,
                    queued: None,
                    next_attempted: false,
                    transport: None,
                    last_playing: Instant::now(),
                    waiting_for_play: true,
                    unshuffled: Vec::new(),
                };
                let publish = |s: &Session| {
                    let mut view = snapshot
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    view.snapshot.clone_from(&s.state);
                    view.audible_at = (s.state.state == State::Playing
                        && !s.waiting_for_play
                        && s.state.error.is_none())
                    .then_some(s.last_playing);
                    view.playback = s.playback();
                };
                let mut previous = State::Stopped;
                let mut poll_at = Instant::now() + POLL;
                loop {
                    let wait = if session.media.is_some() {
                        poll_at.saturating_duration_since(Instant::now())
                    } else {
                        Duration::from_secs(3600)
                    };
                    match rx.recv_timeout(wait) {
                        Ok((c, user, reply)) => {
                            let result = session.apply(c, user);
                            session.record_state(trace.as_ref(), &mut previous);
                            session.refill();
                            publish(&session);
                            let _ = reply.send(result.map(|()| session.state.clone()));
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    if session.media.is_some() && Instant::now() >= poll_at {
                        session.poll_connection(trace.as_ref(), &mut previous);
                        session.refill();
                        publish(&session);
                        poll_at = Instant::now() + session.recovery.delay(session.poll_interval());
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { tx, state })
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .snapshot
            .clone()
    }

    /// The current media only, without copying a potentially large queue.
    pub fn playback(&self) -> Option<Playback> {
        self.state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .playback
            .clone()
    }

    /// For time-sensitive effects, wait for the renderer to acknowledge
    /// playback. A load command may precede actual sound by several seconds.
    pub fn audible_playback(&self) -> Option<Playback> {
        let view = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        view.audible_at.filter(|at| at.elapsed() < POLL * 4)?;
        view.playback.clone()
    }

    /// # Errors
    /// Reports stale edits, invalid queues and device errors to the controller.
    pub async fn control(&self, c: Control) -> Result<Snapshot> {
        self.control_for(c, None).await
    }

    /// Submit a command on behalf of an authenticated user. Ownership changes in
    /// the ordered worker, even if the HTTP caller disconnects during the load.
    ///
    /// # Errors
    /// Reports the same session and transport errors as [`Self::control`].
    pub async fn control_for(&self, c: Control, user: Option<i64>) -> Result<Snapshot> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.tx
            .try_send((c, user, tx))
            .map_err(|_| "The receiver is busy. Try again.")?;
        rx.await.map_err(|_| "The receiver session ended.")?
    }
}

/// Only resume the stream that was confirmed playing before losing contact.
/// A different URI, paused transport or an explicit edit wins over recovery.
#[derive(Default)]
struct Recovery {
    since: Option<Instant>,
    retries: u32,
    resume: bool,
}
impl Recovery {
    fn failed(&mut self, state: State, confirmed: bool) {
        if self.since.is_none() {
            self.since = Some(Instant::now());
            self.resume = confirmed && state == State::Playing;
        }
        self.retries = self.retries.saturating_add(1);
    }
    fn delay(&self, normal: Duration) -> Duration {
        if self.retries == 0 {
            normal
        } else {
            Duration::from_secs(1 << self.retries.saturating_sub(1).min(3))
        }
    }
    fn expired(&self) -> bool {
        self.since
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(120))
    }
    fn may_restore(&self, obs: &Observation, ms: u64, duration: u64) -> bool {
        self.resume
            && !self.expired()
            && matches!(obs, Observation::RetainedStop(_) | Observation::Failed)
            && (duration == 0 || ms.saturating_add(2500) < duration)
    }
}

struct Session {
    recovery: Recovery,
    radio: radio::Runner<i64>,
    device: Device,
    source: MediaSource,
    mixer: Option<MixSource>,
    timeline: Option<Timeline>,
    mix_rejected: bool,
    state: Snapshot,
    user: Option<i64>,
    media: Option<Media>,
    queued: Option<Prepared>,
    preparing: Option<mpsc::Receiver<Option<Prepared>>>,
    next_attempted: bool,
    transport: Option<Transport>,
    last_playing: Instant,
    waiting_for_play: bool,
    unshuffled: Vec<i64>,
}
impl Session {
    fn transport(&mut self) -> Result<&mut Transport> {
        if self.transport.is_none() {
            self.transport = Some(Transport::connect(&self.device)?);
        }
        self.transport
            .as_mut()
            .ok_or_else(|| "Receiver connection failed.".into())
    }

    fn start(&mut self, media: &Media) -> Result<()> {
        match self.transport()? {
            Transport::Upnp(r) => r.load(media),
            Transport::Cast(r) => r.load(media),
        }
    }

    fn load(
        &mut self,
        id: i64,
        context: GainContext,
        mixed: Result<Option<Prepared>>,
    ) -> Result<()> {
        let note = match mixed {
            Ok(Some(item)) => {
                if self.start(&item.media).is_ok() {
                    self.clear_next();
                    self.accept(item);
                    self.refresh_volume();
                    return Ok(());
                }
                self.mix_rejected = true;
                Some(mixes::REJECTED)
            }
            Ok(None) => None,
            Err(_) => Some("Could not prepare a continuous mix. Playing individual tracks."),
        };
        let mut media = (self.source)(id, &self.device, None, context)?;
        if let Some(reason) = note {
            media.grant.note_startup(reason);
        }
        if let Err(error) = self.start(&media) {
            if self.is_sonos() && error.starts_with("Receiver rejected ") {
                self.state.playback_note = Some("Sonos rejected the playback command.".into());
                if let Some(retry) = self.sonos_pcm(&media) {
                    media = retry.map_err(|e| format!("{error} PCM retry failed. {e}"))?;
                } else {
                    return Err(error);
                }
            } else {
                self.state.playback_note = media.grant.failure.get().cloned();
                return Err(error);
            }
        }
        self.clear_next();
        self.accept(media.into());
        self.refresh_volume();
        Ok(())
    }

    fn accept(&mut self, item: Prepared) {
        let Prepared { media, timeline } = item;
        self.timeline = timeline;
        self.state.transition = None;
        self.record_position(0);
        self.radio.advance();
        self.state.load_id = Some(self.state.load_id.unwrap_or_default().wrapping_add(1));
        self.state.video_mode = media.grant.video_mode();
        self.state.video_output = media.grant.video().as_ref().map(|video| video.output());
        self.state.audio_output = media.grant.audio.get().cloned();
        self.state.playback_note = media.grant.failure.get().cloned();
        self.media = Some(media);
        self.waiting_for_play = true;
        self.last_playing = Instant::now();
        self.state.state = State::Playing;
        self.state.position_ms = 0;
        self.next_attempted = false;
    }

    fn is_sonos(&self) -> bool {
        matches!(&self.transport, Some(Transport::Upnp(r)) if r.is_sonos())
    }

    fn sonos_pcm(&self, media: &Media) -> Option<Result<Media>> {
        let Some(Transport::Upnp(renderer)) = &self.transport else {
            return None;
        };
        let policy = media.grant.policy.get()?.sonos_retry()?;
        let gain = media
            .grant
            .audio
            .get()
            .and_then(|output| output.normalization);
        let retry = (self.source)(
            media.grant.track,
            &self.device,
            Some(policy),
            GainContext::Retry(gain),
        );
        Some(retry.and_then(|pcm| {
            renderer.start(&pcm, true)?;
            pcm.grant.note_startup(
                "Sonos could not start the first stream. Retried with 16-bit PCM WAV.",
            );
            Ok(pcm)
        }))
    }

    fn retry_sonos(&mut self) {
        let Some(media) = &self.media else { return };
        let failure = media.grant.audio_failure();
        match self.sonos_pcm(media) {
            Some(Ok(pcm)) => {
                // Same track and load ID. Only the representation changes.
                self.clear_next();
                self.state.audio_output = pcm.grant.audio.get().cloned();
                self.state.playback_note = pcm.grant.failure.get().cloned();
                self.media = Some(pcm);
                self.last_playing = Instant::now();
                self.state.revision = self.state.revision.wrapping_add(1);
            }
            result => {
                self.stop();
                self.state.playback_note = Some(failure.into());
                self.state.error = Some(match result {
                    Some(Err(e)) => format!("{failure} PCM retry failed. {e}"),
                    _ => failure.into(),
                });
            }
        }
    }

    fn clear_next(&mut self) {
        self.preparing = None;
        self.next_attempted = false;
        if self.queued.take().is_some()
            && let Some(Transport::Upnp(r)) = &self.transport
        {
            let _ = r.set_next(None);
        }
    }

    // Only queue a single audio item on renderers advertising the action.
    // Preparation can transcode a whole track. Keep transport controls live.
    fn preload(&mut self) {
        let Some(Transport::Upnp(r)) = &self.transport else {
            return;
        };
        if let Some(rx) = &self.preparing {
            let item = match rx.try_recv() {
                Ok(media) => media,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => None,
            };
            self.preparing = None;
            if let Some(prepared) = item
                && prepared.media.grant.video_mode().is_none()
                && r.set_next(Some(&prepared.media)).is_ok()
            {
                self.queued = Some(prepared);
            }
            return;
        }
        let Some(media) = self.media.as_ref() else {
            return;
        };
        if self.next_attempted
            || self
                .timeline
                .as_ref()
                .is_some_and(|t| t.next_start().is_some())
            || self.state.video_mode.is_some()
            || !media.grant.preload.get().copied().unwrap_or(false)
            || self.state.repeat == Repeat::One
            || self.state.state != State::Playing
        {
            return;
        }
        let Some(&next) = self.state.queue.get(self.state.index + 1) else {
            return;
        };
        self.next_attempted = true;
        if !r.supports_next() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let context = GainContext::at(&self.state.queue, self.state.index + 1, self.state.shuffle);
        let source = self.source.clone();
        let device = self.device.clone();
        let mix = self.mixer().map(|m| (m.clone(), self.state.queue.clone()));
        let index = self.state.index + 1;
        let shuffled = self.state.shuffle;
        if std::thread::Builder::new()
            .name("tonearm-next".into())
            .spawn(move || {
                let mixed = mix.and_then(|(m, ids)| {
                    Prepared::mix(Some(&m), &ids, index, shuffled, &device)
                        .ok()
                        .flatten()
                });
                let _ = tx.send(
                    mixed.or_else(|| source(next, &device, None, context).ok().map(Into::into)),
                );
            })
            .is_ok()
        {
            self.preparing = Some(rx);
        }
    }

    fn fallback(&mut self, reason: &str) -> bool {
        if self.state.video_mode.is_none()
            || !self.waiting_for_play
            || self.state.state != State::Playing
        {
            return false;
        }
        let Some(item) = &self.media else {
            return false;
        };
        let success = match self.transport.as_mut() {
            Some(Transport::Upnp(r)) => r.retry_audio(item).is_ok(),
            Some(Transport::Cast(r)) => {
                item.grant.video_failure(reason);
                self.state.playback_note = item.grant.failure.get().cloned();
                r.retry(item).is_ok()
            }
            None => false,
        };
        if success {
            self.state.video_mode = item.grant.video_mode();
            self.state.video_output = item.grant.video().as_ref().map(|video| video.output());
            self.state.revision = self.state.revision.wrapping_add(1);
            self.last_playing = Instant::now();
        }
        success
    }

    fn refresh_volume(&mut self) {
        self.state.volume_is_group = false;
        (self.state.volume, self.state.muted) = match &self.transport {
            Some(Transport::Upnp(r)) => match r.group_output() {
                Ok(group) => {
                    self.state.volume_is_group = group;
                    (r.level(group), r.muted(group))
                }
                Err(_) => (None, None),
            },
            Some(Transport::Cast(r)) => r.volume,
            None => (None, None),
        };
    }

    /// The host serializes relative changes from different controllers. Read
    /// from the receiver so a stale phone snapshot cannot jump the volume.
    fn adjust_volume(&mut self, delta: i8) -> Result<()> {
        if !(-100..=100).contains(&delta) {
            return Err("Volume adjustment must be between −100 and 100.".into());
        }
        if let Transport::Cast(r) = self.transport()? {
            r.receiver_status()?;
        }
        self.refresh_volume();
        let level = self
            .state
            .volume
            .ok_or("This receiver does not report its volume.")?;
        self.set_volume(level.saturating_add_signed(delta).min(100))
    }

    fn set_volume(&mut self, level: u8) -> Result<()> {
        use crate::upnp::RoomAction;
        if level > 100 {
            return Err("Volume must be between 0 and 100.".into());
        }
        let group = self.state.volume_is_group;
        match self.transport()? {
            Transport::Upnp(r) if group => r.change_room(&RoomAction::GroupVolume { level })?,
            Transport::Upnp(r) if !r.group_output()? => r.set_volume(level)?,
            Transport::Upnp(_) => return Err("The Sonos group changed. Try again.".into()),
            Transport::Cast(r) => r.set_volume(level)?,
        }
        self.state.volume = Some(level);
        Ok(())
    }

    fn set_mute(&mut self, muted: bool) -> Result<()> {
        use crate::upnp::RoomAction;
        let group = self.state.volume_is_group;
        match self.transport()? {
            Transport::Upnp(r) if group => r.change_room(&RoomAction::GroupMute { muted })?,
            Transport::Upnp(r) if !r.group_output()? => {
                r.change_room(&RoomAction::Mute { muted })?;
            }
            Transport::Upnp(_) => return Err("The Sonos group changed. Try again.".into()),
            Transport::Cast(r) => r.set_mute(muted)?,
        }
        self.state.muted = Some(muted);
        Ok(())
    }

    fn jump(&mut self, index: usize) -> Result<()> {
        let &id = self
            .state
            .queue
            .get(index)
            .ok_or("That track is no longer in the queue.")?;
        self.load(
            id,
            GainContext::at(&self.state.queue, index, self.state.shuffle),
            Prepared::mix(
                self.mixer(),
                &self.state.queue,
                index,
                self.state.shuffle,
                &self.device,
            ),
        )?;
        self.state.index = index;
        Ok(())
    }

    fn stop(&mut self) {
        self.recovery = Recovery::default();
        self.radio.clear();
        self.queued = None;
        self.preparing = None;
        self.state.audio_output = None;
        self.state.volume = None;
        self.state.volume_is_group = false;
        self.state.muted = None;
        self.state.video_mode = None;
        self.state.video_output = None;
        self.media = None;
        self.timeline = None;
        self.state.transition = None;
        self.transport = None;
        self.state.state = State::Stopped;
        self.state.position_ms = 0;
    }

    fn advance(&mut self, automatic: bool) -> Result<()> {
        let s = &self.state;
        let next = if automatic && s.repeat == Repeat::One {
            Some(s.index)
        } else if s.index + 1 < s.queue.len() {
            Some(s.index + 1)
        } else if s.repeat == Repeat::All && !s.queue.is_empty() {
            Some(0)
        } else {
            None
        };
        if let Some(i) = next {
            self.jump(i)
        } else {
            if !automatic && self.media.is_some() {
                self.action("Stop", "STOP")?;
            }
            self.stop();
            Ok(())
        }
    }

    fn observe(&mut self) -> Result<Observation> {
        let media = self.media.as_ref().ok_or("There is no active track.")?;
        let url = media.cast_url();
        let next = self.queued.as_ref().map(|item| item.media.cast_url());
        match self.transport()? {
            Transport::Upnp(r) => r.observe(&url, next.as_deref()),
            Transport::Cast(r) => r.observe(&url),
        }
    }

    fn confirm_media(&mut self) -> Result<()> {
        let observed = self.observe()?;
        if matches!(
            observed,
            Observation::Stopped | Observation::Failed | Observation::Finished
        ) {
            self.stop();
            self.state.revision = self.state.revision.wrapping_add(1);
            return Err("The receiver is no longer playing this session.".into());
        }
        Ok(())
    }

    fn action(&mut self, upnp: &str, cast: &str) -> Result<()> {
        self.confirm_media()?;
        match self.transport()? {
            Transport::Upnp(r) => r.control(upnp),
            Transport::Cast(r) => r.control(cast, None),
        }
    }

    fn refill(&mut self) {
        let s = &mut self.state;
        if s.state == State::Playing
            && s.repeat == Repeat::Off
            && let Some(ids) = self.radio.poll(s.index, s.queue.len(), |i| s.queue[i])
            && check_ids(&ids, 0).is_ok()
        {
            if s.index > radio::HISTORY * 2 {
                s.queue.drain(..s.index - radio::HISTORY);
                s.index = radio::HISTORY;
            }
            s.queue.extend(ids);
            s.revision = s.revision.wrapping_add(1);
        }
        s.radio = self.radio.status().cloned();
    }

    fn apply(&mut self, control: Control, user: Option<i64>) -> Result<()> {
        if control
            .session_id
            .as_ref()
            .is_some_and(|id| id != &self.state.session_id)
            || control.revision.is_some_and(|r| r != self.state.revision)
        {
            return Err("The queue changed on another controller. Try again.".into());
        }
        // Gain changes do not replace the queue, invalidate index edits or clear playback errors.
        if matches!(
            control.command,
            Command::Volume { .. } | Command::AdjustVolume { .. } | Command::Mute { .. }
        ) {
            return self.command(control.command);
        }
        self.recovery.resume = false;
        let replaces = matches!(
            control.command,
            Command::Load { .. } | Command::Radio { .. }
        ) || (self.state.queue.is_empty()
            && matches!(control.command, Command::Insert { .. }));
        let edit = matches!(
            control.command,
            Command::Insert { .. }
                | Command::Move { .. }
                | Command::Remove { .. }
                | Command::ClearUpcoming
                | Command::Shuffle { .. }
                | Command::Repeat { .. }
        );
        self.sync_mix(&control, edit)?;
        match control.command {
            Command::Radio { station } => {
                if !station.valid() {
                    return Err("Invalid radio station.".into());
                }
                let select = self.radio.source.as_ref().ok_or("Radio is unavailable.")?;
                let ids = select(user, radio::Next::start(station.clone()))?;
                self.load_queue(ids, 0, false)?;
                self.state.repeat = Repeat::Off;
                self.state.shuffle = false;
                self.radio.start(station, user, false);
            }
            Command::ContinueRadio { discovery } => {
                if discovery > 100 || self.radio.source.is_none() || self.media.is_none() {
                    return Err(
                        "Choose a playing library queue and a discovery level from 0 to 100."
                            .into(),
                    );
                }
                if self.radio.status().is_some() {
                    self.radio.balance(discovery);
                } else {
                    let station = self
                        .state
                        .queue
                        .last()
                        .and_then(|id| radio::Station::from_track(*id, discovery))
                        .ok_or("Choose a library track to continue from.")?;
                    self.radio.start(station, user, true);
                }
            }
            Command::StopRadio => self.radio.clear(),
            command => {
                let end = replaces || matches!(command, Command::ClearUpcoming | Command::Stop);
                let jump = matches!(command, Command::Jump { .. } | Command::Previous);
                self.command(command)?;
                if end {
                    self.radio.clear();
                } else if jump {
                    self.radio.invalidate();
                }
            }
        }
        if edit {
            self.radio.invalidate();
            self.clear_next();
            if self
                .timeline
                .as_ref()
                .is_some_and(|t| !t.matches(&self.state))
            {
                // A renderer may have buffered the entire stream. New grants
                // alone cannot retract samples for a now-removed track.
                self.reopen_at(self.state.position_ms, true)?;
            }
        }
        if replaces {
            self.recovery = Recovery::default();
            self.user = user.filter(|_| !control.pause_history);
        }
        self.state.revision = self.state.revision.wrapping_add(1);
        self.state.error = None;
        Ok(())
    }

    fn load_queue(&mut self, mut ids: Vec<i64>, index: usize, shuffled: bool) -> Result<()> {
        check_ids(&ids, 0)?;
        let id = *ids.get(index).ok_or("Choose a track in the queue.")?;
        let original = if shuffled {
            let original = ids[index + 1..].to_vec();
            shuffle(&mut ids[index + 1..])?;
            original
        } else {
            Vec::new()
        };
        self.mix_rejected = false;
        self.load(
            id,
            GainContext::at(&ids, index, shuffled),
            Prepared::mix(self.mixer(), &ids, index, shuffled, &self.device),
        )?;
        self.unshuffled = original;
        self.state.queue = ids;
        self.state.index = index;
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn command(&mut self, c: Command) -> Result<()> {
        match c {
            Command::Radio { .. } | Command::ContinueRadio { .. } | Command::StopRadio => {
                return Err("Invalid radio command.".into());
            }
            Command::Load { ids, index } => self.load_queue(ids, index, self.state.shuffle)?,
            Command::Insert { ids, next } => {
                check_ids(&ids, self.state.queue.len())?;
                if self.state.queue.is_empty() {
                    return self.command(Command::Load { ids, index: 0 });
                }
                let at = if next {
                    self.state.index + 1
                } else {
                    self.state.queue.len()
                };
                self.state.queue.splice(at..at, ids);
            }
            Command::Jump { index } => self.jump(index)?,
            Command::Move { from, to } => {
                let len = self.state.queue.len();
                if from >= len || to >= len {
                    return Err("Invalid queue position.".into());
                }
                let track = self.state.queue.remove(from);
                self.state.queue.insert(to, track);
                let i = self.state.index;
                self.state.index = if i == from {
                    to
                } else if from < i && to >= i {
                    i - 1
                } else if from > i && to <= i {
                    i + 1
                } else {
                    i
                };
            }
            Command::Remove { index } => {
                let len = self.state.queue.len();
                if index >= len {
                    return Err("Invalid queue position.".into());
                }
                if index == self.state.index && self.media.is_some() {
                    if index + 1 < len {
                        let mut remaining = self.state.queue.clone();
                        remaining.remove(index);
                        self.load(
                            remaining[index],
                            GainContext::at(&remaining, index, self.state.shuffle),
                            Prepared::mix(
                                self.mixer(),
                                &remaining,
                                index,
                                self.state.shuffle,
                                &self.device,
                            ),
                        )?;
                    } else {
                        self.command(Command::Stop)?;
                    }
                }
                self.state.queue.remove(index);
                if index < self.state.index {
                    self.state.index -= 1;
                }
                self.state.index = self
                    .state
                    .index
                    .min(self.state.queue.len().saturating_sub(1));
            }
            Command::ClearUpcoming => self.state.queue.truncate(self.state.index + 1),
            Command::Next => self.advance(false)?,
            Command::Previous
                if self.media.is_some()
                    && (self.state.position_ms > 3000 || self.state.index == 0) =>
            {
                self.command(Command::Seek { position_ms: 0 })?;
            }
            Command::Previous => self.jump(self.state.index.saturating_sub(1))?,
            Command::Play => {
                if self.media.is_none() {
                    self.jump(self.state.index)?;
                } else if self.state.state != State::Playing {
                    self.action("Play", "PLAY")?;
                    self.state.state = State::Playing;
                    self.last_playing = Instant::now();
                }
            }
            Command::Pause => {
                if self.state.state == State::Playing {
                    self.action("Pause", "PAUSE")?;
                    self.state.state = State::Paused;
                }
            }
            Command::Stop => {
                let result = if self.media.is_some() {
                    self.action("Stop", "STOP")
                } else {
                    Ok(())
                };
                self.stop();
                if let Err(e) = result {
                    self.state.revision = self.state.revision.wrapping_add(1);
                    let message =
                        format!("Session ended. The receiver could not confirm Stop: {e}");
                    self.state.error = Some(message.clone());
                    return Err(message);
                }
            }
            Command::Seek { position_ms } => self.seek(position_ms)?,
            Command::Volume { level } => self.set_volume(level)?,
            Command::AdjustVolume { delta } => self.adjust_volume(delta)?,
            Command::Mute { muted } => self.set_mute(muted)?,
            Command::Shuffle { enabled } => {
                let start = (self.state.index + 1).min(self.state.queue.len());
                let upcoming = &mut self.state.queue[start..];
                if enabled && !self.state.shuffle {
                    self.unshuffled = upcoming.to_vec();
                    shuffle(upcoming)?;
                } else if !enabled && self.state.shuffle {
                    restore_order(upcoming, &self.unshuffled);
                    self.unshuffled.clear();
                }
                self.state.shuffle = enabled;
            }
            Command::Repeat { mode } => self.state.repeat = mode,
        }
        Ok(())
    }

    fn record_state(&self, trace: Option<&Trace>, previous: &mut State) {
        if let Some(t) = trace
            && *previous != self.state.state
        {
            *previous = self.state.state;
            t.record(
                match *previous {
                    State::Playing => Metric::Playing,
                    State::Stopped => Metric::Stopped,
                    State::Paused => Metric::Paused,
                },
                0,
            );
        }
    }

    fn poll_connection(&mut self, trace: Option<&Trace>, previous: &mut State) {
        if let Err(e) = self.poll() {
            self.transport = None;
            if self.recovery.since.is_none()
                && let Some(t) = trace
            {
                t.record(Metric::Disconnected, 0);
            }
            self.recovery
                .failed(self.state.state, !self.waiting_for_play);
            if self.recovery.expired() {
                self.stop();
                self.state.revision = self.state.revision.wrapping_add(1);
            }
            self.state.error = Some(e);
        } else {
            if self.recovery.since.is_some()
                && let Some(t) = trace
            {
                t.record(Metric::Reconnected, 0);
            }
            self.recovery = Recovery::default();
        }
        self.record_state(trace, previous);
        if self.state.state == State::Playing
            && let Some(t) = trace
        {
            t.record(Metric::PositionMs, self.state.position_ms);
        }
    }

    fn poll(&mut self) -> Result<()> {
        self.read_status()?;
        if self.media.is_some() {
            self.preload();
            self.refresh_volume();
        }
        Ok(())
    }

    fn accept_next(&mut self, ms: u64) -> Result<()> {
        let next = self.queued.take().ok_or("Missing queued track.")?;
        self.state.index += 1;
        self.accept(next);
        self.waiting_for_play = false;
        self.record_position(ms);
        self.state.track_ends = Some(self.state.track_ends.unwrap_or_default().wrapping_add(1));
        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    fn read_status(&mut self) -> Result<()> {
        let Some(media) = self.media.as_ref() else {
            return Ok(());
        };
        let duration = media.duration_ms;
        let live = media.live;
        let obs = self.observe()?;
        if self.state.state == State::Playing
            && self
                .recovery
                .may_restore(&obs, self.stream_position(), duration)
        {
            self.recovery.resume = false;
            self.reopen_at(if live { 0 } else { self.state.position_ms }, false)?;
            self.state.error = None;
            return Ok(());
        }
        let obs = if let Observation::RetainedStop(ms) = obs {
            Observation::TransportStopped(ms)
        } else {
            obs
        };
        // Some receivers report PLAYING with the clock stuck at zero.
        // Never retry a paused track or one that already made progress.
        let sonos = self.is_sonos() && !self.media.as_ref().is_some_and(|media| media.live);
        let obs = if (sonos
            || self.timeline.is_some()
            || (self.device.protocol == crate::Protocol::Chromecast
                && self.state.video_mode.is_some()))
            && self.waiting_for_play
            && matches!(obs, Observation::Playing(0))
        {
            Observation::Loading
        } else {
            obs
        };
        let before = (self.state.state, self.state.index);
        self.state.error = None;
        match obs {
            Observation::Next(ms) => self.accept_next(ms)?,
            Observation::Playing(ms) => {
                self.waiting_for_play = false;
                self.state.state = State::Playing;
                self.record_position(ms);
                self.last_playing = Instant::now();
            }
            Observation::Paused(ms) => {
                self.state.state = State::Paused;
                self.record_position(ms);
            }
            Observation::Finished => self.finish()?,
            // AVTransport reports STOPPED for both EOF and a physical stop.
            // Use the last receiver position to distinguish them.
            Observation::TransportStopped(0)
                if self.waiting_for_play
                    && self.last_playing.elapsed() < Duration::from_secs(3) => {}
            Observation::Failed if self.timeline.is_some() => self.retry_individual()?,
            Observation::TransportStopped(0) | Observation::Loading
                if self.timeline.is_some()
                    && self.waiting_for_play
                    && self.state.state == State::Playing
                    && (!matches!(obs, Observation::Loading)
                        || self.last_playing.elapsed() >= VIDEO_START_TIMEOUT) =>
            {
                self.retry_individual()?;
            }
            Observation::TransportStopped(0) | Observation::Failed | Observation::Loading
                if sonos
                    && self.waiting_for_play
                    && self.state.state == State::Playing
                    && (!matches!(obs, Observation::Loading)
                        || self.last_playing.elapsed() >= VIDEO_START_TIMEOUT) =>
            {
                self.retry_sonos();
            }
            Observation::TransportStopped(0) | Observation::Failed
                if self.fallback("was rejected") => {}
            Observation::Loading
                if self.last_playing.elapsed() >= VIDEO_START_TIMEOUT
                    && self.waiting_for_play
                    && self.state.state == State::Playing
                    && self.state.video_mode.is_some() =>
            {
                if !self.fallback("stalled during startup") {
                    self.stop();
                    self.state.error = Some("The receiver could not start playback.".into());
                }
            }
            Observation::Loading => {}
            Observation::RetainedStop(ms) | Observation::TransportStopped(ms) => {
                let elapsed =
                    u64::try_from(self.last_playing.elapsed().as_millis()).unwrap_or_default();
                if self.state.state == State::Playing
                    && duration > 0
                    && ms
                        .max(self.stream_position().saturating_add(elapsed.min(2500)))
                        .saturating_add(1500)
                        >= duration
                {
                    self.finish()?;
                } else {
                    self.stop();
                }
            }
            Observation::Stopped => self.stop(),
            Observation::Failed => {
                self.stop();
                self.state.error = Some("The receiver could not play this track.".into());
            }
        }
        if before != (self.state.state, self.state.index) {
            self.state.revision = self.state.revision.wrapping_add(1);
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        // A short final part (or a receiver position jump) can reach EOF
        // without ever appearing in a poll.
        if self.timeline.is_some()
            && let Some(media) = &self.media
        {
            self.record_position(media.duration_ms);
        }
        self.state.track_ends = Some(self.state.track_ends.unwrap_or_default().wrapping_add(1));
        if let Err(e) = self.advance(true) {
            self.stop();
            return Err(e);
        }
        Ok(())
    }
}

fn check_ids(ids: &[i64], existing: usize) -> Result<()> {
    if ids.is_empty() || existing.saturating_add(ids.len()) > MAX_QUEUE || ids.contains(&0) {
        Err(format!("Choose between 1 and {MAX_QUEUE} library tracks."))
    } else {
        Ok(())
    }
}

fn shuffle(ids: &mut [i64]) -> Result<()> {
    for i in (1..ids.len()).rev() {
        let n = getrandom::u64().map_err(|e| e.to_string())?;
        let j = usize::try_from(n % ((i + 1) as u64)).map_err(|e| e.to_string())?;
        ids.swap(i, j);
    }
    Ok(())
}

/// Retain the played prefix and put newly enqueued items after the original
/// upcoming tracks. Occurrences of the same track are interchangeable.
fn restore_order(upcoming: &mut [i64], original: &[i64]) {
    let mut remaining = std::collections::HashMap::<i64, usize>::new();
    for &id in upcoming.iter() {
        *remaining.entry(id).or_default() += 1;
    }
    let ordered: Vec<_> = original
        .iter()
        .chain(upcoming.iter())
        .copied()
        .filter(|id| {
            if let Some(count) = remaining.get_mut(id)
                && *count > 0
            {
                *count -= 1;
                true
            } else {
                false
            }
        })
        .collect();
    upcoming.copy_from_slice(&ordered);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnect_never_takes_over_a_new_session_or_restarts_a_finished_track() {
        let mut loss = Recovery::default();
        for _ in 0..10 {
            loss.failed(State::Playing, true);
        }
        assert_eq!(loss.delay(POLL), Duration::from_secs(8));
        assert!(loss.may_restore(&Observation::RetainedStop(0), 5600, 15000));
        assert!(loss.may_restore(&Observation::Failed, 5600, 15000));
        assert!(!loss.may_restore(&Observation::Stopped, 5600, 15000));
        assert!(!loss.may_restore(&Observation::Paused(5000), 5600, 15000));
        assert!(!loss.may_restore(&Observation::TransportStopped(0), 5600, 15000));
        assert!(!loss.may_restore(&Observation::RetainedStop(0), 14000, 15000));
        loss.resume = false;
        loss.failed(State::Playing, true);
        assert!(!loss.may_restore(&Observation::Failed, 5600, 15000));
        loss.since = Some(
            Instant::now()
                .checked_sub(Duration::from_secs(121))
                .unwrap(),
        );
        assert!(loss.expired());
    }
    #[test]
    fn unshuffle_preserves_added_and_removed_duplicates() {
        let mut upcoming = [5, 2, 4, 2, 7];
        super::restore_order(&mut upcoming, &[1, 2, 2, 3, 4]);
        assert_eq!(upcoming, [2, 2, 4, 5, 7]);
    }
}
#[cfg(test)]
mod control_tests {
    use super::*;

    #[test]
    fn pause_history_is_optional_and_only_sent_when_set() {
        let c: Control = serde_json::from_value(
            serde_json::json!({"sessionId":null,"revision":null,"command":{"type":"play"}}),
        )
        .unwrap();
        assert!(!c.pause_history);
        assert!(
            serde_json::to_value(&c)
                .unwrap()
                .get("pauseHistory")
                .is_none()
        );
        let c: Control = serde_json::from_value(
            serde_json::json!({"command":{"type":"play"},"pauseHistory":true}),
        )
        .unwrap();
        assert!(c.pause_history);
    }
}
