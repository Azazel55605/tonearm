//! A single PCM stream per playing group. Timestamp from the number of
//! decoded frames, never from socket writes or timer wake-ups.
mod mix;
use super::{Service, key};
use crate::error::{ApiError, ApiResult};
use std::{
    collections::VecDeque,
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{io::AsyncReadExt, process::Command as Process, task::AbortHandle};
use tonearm_cast::{
    Command, Repeat, Snapshot, State, blend,
    connect::{Action, Details, MAX_QUEUE, Request},
};
use tonearm_core::{loudness::Normalization, sound::Crossfade};
use tonearm_listening::now_ms;

const RATE: i64 = 48_000;
pub(super) const LEAD: i64 = 1_500_000;
const BLOCK: usize = 3840; // 20 ms, 16-bit stereo
#[derive(Debug, sqlx::FromRow)]
pub(super) struct Track {
    pub id: i64,
    pub title: String,
    pub artist_name: String,
    pub album_title: String,
    pub duration_ms: i64,
    pub start_ms: i64,
    pub hash: Option<String>,
    path: String,
}
#[derive(Debug, Clone)]
pub(super) struct Chunk {
    pub at: i64,
    pub bytes: Arc<[u8]>,
}

#[derive(Debug)]
pub(super) struct Group {
    pub name: String,
    pub last_seen: Instant,
    pub state: Snapshot,
    pub track: Option<Arc<Track>>,
    pub chunks: VecDeque<Chunk>,
    pub start: Option<i64>,
    pub generation: u64,
    pub listener: Option<i64>,
    crossfade: Crossfade,
    basic: bool,
    mirror: bool,
    task: Option<AbortHandle>,
    order: Vec<i64>,
}
impl Drop for Group {
    fn drop(&mut self) {
        if let Some(h) = self.task.take() {
            h.abort();
        }
    }
}
fn invalid() -> ApiError {
    ApiError::BadRequest("Choose a valid server library queue.".into())
}
fn local(ids: &[i64]) -> ApiResult<()> {
    if ids.iter().any(|id| tonearm_core::is_provider_id(*id)) {
        return Err(ApiError::BadRequest(
            "Sendspin plays files from this server’s library.".into(),
        ));
    }
    Ok(())
}
impl Group {
    pub fn new() -> ApiResult<Self> {
        Ok(Self {
            name: String::new(),
            last_seen: Instant::now(),
            track: None,
            chunks: VecDeque::new(),
            start: None,
            generation: 0,
            listener: None,
            crossfade: Crossfade::default(),
            basic: false,
            mirror: false,
            task: None,
            order: vec![],
            state: Snapshot {
                session_id: key()?,
                volume: Some(100),
                muted: Some(false),
                volume_is_group: true,
                track_ends: Some(0),
                connect: Some(Box::new(Details {
                    output: "Sendspin".into(),
                    timed_play: true,
                    ..Details::default()
                })),
                ..Snapshot::default()
            },
        })
    }

    pub fn position(&self, now: i64) -> u64 {
        let elapsed = self.start.map_or(0, |t| {
            u64::try_from((now - t).max(0) / 1000).unwrap_or_default()
        });
        self.state.position_ms.saturating_add(elapsed)
    }
    pub fn snapshot(&self, now: i64) -> Snapshot {
        Snapshot {
            position_ms: self.position(now),
            ..self.state.clone()
        }
    }

    fn can_mix(&self) -> bool {
        self.crossfade.enabled && !self.basic && !self.mirror && self.state.repeat != Repeat::One
    }

    pub fn configure(&mut self, ss: &Arc<Service>, id: &str, crossfade: Crossfade, basic: bool) {
        let before = self.can_mix().then_some(self.crossfade);
        self.crossfade = crossfade;
        self.basic = basic;
        if before != self.can_mix().then_some(crossfade)
            && self.state.state == State::Playing
            && (self.state.index + 1 < self.state.queue.len() || self.state.transition.is_some())
        {
            self.state.position_ms = self.position(ss.now());
            self.state.revision = self.state.revision.wrapping_add(1);
            self.restart(ss, id, None);
        }
    }

    fn new_load(&mut self) {
        self.state.load_id = Some(self.state.load_id.unwrap_or_default().wrapping_add(1));
    }

    fn restart(&mut self, service: &Arc<Service>, id: &str, at: Option<i64>) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.generation = self.generation.wrapping_add(1);
        self.start = None;
        self.chunks.clear();
        self.state.error = None;
        self.state.transition = None;
        let Some(&track) = self.state.queue.get(self.state.index) else {
            self.track = None;
            self.state.state = State::Stopped;
            return;
        };
        if self.track.as_ref().is_some_and(|t| t.id != track) {
            self.track = None;
        }
        let job = Decoder {
            id: id.into(),
            generation: self.generation,
            track,
            offset: self.state.position_ms,
            playing: self.state.state == State::Playing,
            at,
            mix: (self.can_mix() && self.state.index + 1 < self.state.queue.len()).then(|| {
                blend::Request::from_queue(
                    &self.state.queue,
                    self.state.index,
                    self.state.shuffle,
                    self.crossfade,
                    Normalization::default(),
                    48_000,
                )
            }),
        };
        self.task = Some(tokio::spawn(job.run(service.clone())).abort_handle());
    }

    pub fn apply(
        &mut self,
        service: &Arc<Service>,
        id: &str,
        request: Request,
        user: i64,
        mirror: bool,
    ) -> ApiResult<()> {
        if !request.matches(&self.state) {
            return Err(ApiError::Conflict("Playback changed. Try again.".into()));
        }
        if !request.valid_for(id) {
            return Err(invalid());
        }
        let mut at = None;
        let restart = match request.action {
            Action::Observe => return Ok(()),
            Action::AdoptRadio { .. } => return Err(invalid()),
            Action::Align { at_ms, position_ms } => {
                let delay = at_ms.saturating_sub(now_ms());
                if !(-5000..=30000).contains(&delay) || self.state.queue.is_empty() {
                    return Err(invalid());
                }
                at = Some(service.now() + delay * 1000);
                self.state.position_ms = position_ms;
                self.state.state = State::Playing;
                self.mirror = mirror;
                if mirror {
                    self.listener = None;
                }
                true
            }
            Action::Transfer { queue, play, .. } => {
                local(&queue.ids)?;
                self.order.clear();
                self.state.queue = queue.ids;
                self.state.index = queue.index;
                self.state.shuffle = queue.shuffle;
                self.state.repeat = queue.repeat;
                self.state.position_ms = queue.position_ms;
                self.state.state = if play { State::Playing } else { State::Paused };
                self.mirror = mirror;
                // Transfers do not carry the controller's history preference.
                self.listener = None;
                self.new_load();
                true
            }
            Action::Transport { control } => {
                let replaces = matches!(control.command, Command::Load { .. })
                    || (self.state.queue.is_empty()
                        && matches!(control.command, Command::Insert { .. }));
                let new_load = replaces
                    || matches!(
                        control.command,
                        Command::Next | Command::Previous | Command::Jump { .. } | Command::Stop
                    )
                    || matches!(control.command, Command::Remove{index} if index == self.state.index);
                let restart = self.command(control.command, service.now())?;
                if replaces {
                    self.mirror = mirror;
                    self.listener = (!mirror && !control.pause_history).then_some(user);
                }
                if new_load {
                    self.new_load();
                }
                restart
            }
            _ => {
                return Err(ApiError::BadRequest(
                    "Select outputs in Sendspin settings.".into(),
                ));
            }
        };
        self.state.revision = self.state.revision.wrapping_add(1);
        if restart {
            self.restart(service, id, at);
        }
        Ok(())
    }

    fn advance(&mut self, natural: bool) {
        let s = &mut self.state;
        s.position_ms = 0;
        if natural && s.repeat == Repeat::One {
            return;
        }
        if s.index + 1 < s.queue.len() {
            s.index += 1;
        } else if s.repeat == Repeat::All {
            s.index = 0;
        } else {
            s.state = State::Stopped;
        }
    }

    #[allow(clippy::too_many_lines)]
    fn command(&mut self, cmd: Command, now: i64) -> ApiResult<bool> {
        let position = self.position(now);
        // The PCM producer has already planned the upcoming queue. Discard
        // that immutable plan if an edit can change the audible sequence.
        let replan = self.crossfade.enabled
            && !self.basic
            && !self.mirror
            && self.state.state == State::Playing
            && match &cmd {
                Command::Repeat { mode } => {
                    (*mode == Repeat::One) != (self.state.repeat == Repeat::One)
                }
                Command::Insert { .. }
                | Command::Remove { .. }
                | Command::Move { .. }
                | Command::ClearUpcoming
                | Command::Shuffle { .. } => self.state.repeat != Repeat::One,
                _ => false,
            };
        let s = &mut self.state;
        let len = s.queue.len();
        match cmd {
            Command::Volume { level } if level <= 100 => s.volume = Some(level),
            Command::AdjustVolume { delta } => {
                s.volume = Some(
                    s.volume
                        .unwrap_or(100)
                        .saturating_add_signed(delta)
                        .min(100),
                );
            }
            Command::Mute { muted } => s.muted = Some(muted),
            Command::Repeat { mode } => s.repeat = mode,
            Command::Load { ids, index } => {
                local(&ids)?;
                self.order.clear();
                s.queue = ids;
                s.index = index;
                s.position_ms = 0;
                s.state = State::Playing;
                s.shuffle = false;
                return Ok(true);
            }
            Command::Insert { ids, next } if ids.len() + len <= MAX_QUEUE => {
                local(&ids)?;
                let at = if next { (s.index + 1).min(len) } else { len };
                s.queue.splice(at..at, ids);
                self.order.clear();
                if len == 0 {
                    s.state = State::Playing;
                    return Ok(true);
                }
            }
            Command::Remove { index } if index < len => {
                self.order.clear();
                s.queue.remove(index);
                if index == s.index {
                    s.index = index.min(s.queue.len().saturating_sub(1));
                    s.position_ms = 0;
                    return Ok(true);
                }
                if index < s.index {
                    s.index -= 1;
                }
            }
            Command::Move { from, to } if from < len && to < len => {
                self.order.clear();
                let track = s.queue.remove(from);
                s.queue.insert(to, track);
                if s.index == from {
                    s.index = to;
                } else if from < s.index && s.index <= to {
                    s.index -= 1;
                } else if from > s.index && s.index >= to {
                    s.index += 1;
                }
            }
            Command::ClearUpcoming => {
                self.order.clear();
                s.queue.truncate(s.index + 1);
            }
            Command::Shuffle { enabled } if len > 0 => {
                if enabled && !s.shuffle {
                    self.order = s.queue.clone();
                    for i in ((s.index + 2)..len).rev() {
                        let n = usize::try_from(u32::from_ne_bytes(super::random()?))
                            .unwrap_or_default();
                        s.queue.swap(i, s.index + 1 + n % (i - s.index));
                    }
                } else if !enabled && s.shuffle && !self.order.is_empty() {
                    s.index = self
                        .order
                        .iter()
                        .position(|v| *v == s.queue[s.index])
                        .unwrap_or_default();
                    s.queue = std::mem::take(&mut self.order);
                }
                s.shuffle = enabled;
            }
            Command::Play if len > 0 => {
                if s.state == State::Playing {
                    return Ok(false);
                }
                s.state = State::Playing;
                return Ok(true);
            }
            Command::Pause if len > 0 => {
                s.position_ms = position;
                s.state = State::Paused;
                return Ok(true);
            }
            Command::Stop => {
                s.state = State::Stopped;
                s.position_ms = 0;
                return Ok(true);
            }
            Command::Next if len > 0 => {
                self.advance(false);
                return Ok(true);
            }
            Command::Previous if len > 0 => {
                if position < 3000 {
                    s.index = s.index.saturating_sub(1);
                }
                s.position_ms = 0;
                return Ok(true);
            }
            Command::Jump { index } if index < len => {
                s.index = index;
                s.position_ms = 0;
                s.state = State::Playing;
                return Ok(true);
            }
            Command::Seek { position_ms } if len > 0 => {
                s.position_ms = position_ms;
                return Ok(true);
            }
            Command::Radio { .. } | Command::ContinueRadio { .. } | Command::StopRadio => {
                return Err(ApiError::BadRequest(
                    "Choose a finite queue for Sendspin.".into(),
                ));
            }
            _ => return Err(invalid()),
        }
        if replan {
            s.position_ms = position;
        }
        Ok(replan)
    }
}

struct Decoder {
    id: String,
    generation: u64,
    track: i64,
    offset: u64,
    playing: bool,
    at: Option<i64>,
    mix: Option<blend::Request>,
}
impl Decoder {
    fn group<'a>(&self, net: &'a mut super::Network) -> Option<&'a mut Group> {
        net.groups
            .get_mut(&self.id)
            .filter(|g| g.generation == self.generation)
    }
    async fn run(self, service: Arc<Service>) {
        let result = self.decode(&service).await;
        let mut net = service.lock();
        let Some(g) = self.group(&mut net) else {
            return;
        };
        g.task = None;
        if let Err(e) = result {
            tracing::warn!(error=%e,track=self.track,"Sendspin decode failed");
            g.state.state = State::Stopped;
            g.state.error = Some(
                "Could not decode this track. Check the file and server FFmpeg installation."
                    .into(),
            );
            g.start = None;
            g.state.transition = None;
            g.chunks.clear();
            g.generation += 1;
        } else if self.playing {
            g.state.track_ends = Some(g.state.track_ends.unwrap_or_default() + 1);
            g.advance(true);
            g.new_load();
            g.restart(&service, &self.id, None);
        } else {
            return;
        }
        g.state.revision = g.state.revision.wrapping_add(1);
    }

    async fn decode(&self, service: &Service) -> anyhow::Result<()> {
        let track: Track = sqlx::query_as(
            "SELECT t.id,t.title,t.artist_name,t.album_title,t.start_ms,t.duration_ms,t.path,a.hash
             FROM track_details t LEFT JOIN artwork a ON a.id=t.artwork_id WHERE t.id=?",
        )
        .bind(self.track)
        .fetch_one(&service.db)
        .await?;
        let offset = i64::try_from(self.offset)?.min((track.duration_ms - 1).max(0));
        let track = Arc::new(track);
        if let Some(g) = self.group(&mut service.lock()) {
            g.state.position_ms = u64::try_from(offset)?;
            g.track = Some(track.clone());
        }
        if !self.playing {
            return Ok(());
        }
        if let Some(req) = &self.mix
            && let Some(mix) = mix::Run::build(service, req, offset).await
        {
            return self.play_mix(service, offset, mix).await;
        }
        let mut cmd = Process::new("ffmpeg");
        cmd.kill_on_drop(true)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-ss",
            ])
            .arg(seconds(track.start_ms + offset))
            .arg("-i")
            .arg(&track.path);
        if track.duration_ms > 0 {
            cmd.arg("-t").arg(seconds(track.duration_ms - offset));
        }
        let mut child = cmd
            .args([
                "-map", "0:a:0", "-vn", "-ac", "2", "-ar", "48000", "-f", "s16le", "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut pipe = child
            .stdout
            .take()
            .ok_or_else(|| anyhow::anyhow!("no audio pipe"))?;
        let mut frames = 0i64;
        let mut start = None;
        loop {
            let mut data = [0; BLOCK];
            let mut read = 0;
            while read < BLOCK {
                let n = tokio::time::timeout(Duration::from_secs(10), pipe.read(&mut data[read..]))
                    .await??;
                if n == 0 {
                    break;
                }
                read += n;
            }
            if read == 0 {
                break;
            }
            let base =
                *start.get_or_insert_with(|| self.at.unwrap_or_else(|| service.now() + LEAD));
            if !self
                .enqueue(service, base, frames, Arc::from(&data[..read]))
                .await
            {
                return Ok(());
            }
            frames += i64::try_from(read / 4)?;
        }
        anyhow::ensure!(
            child.wait().await?.success() && frames > 0,
            "ffmpeg returned no playable audio"
        );
        self.finish(service, start.unwrap_or_default(), frames)
            .await;
        Ok(())
    }

    async fn enqueue(&self, service: &Service, base: i64, frames: i64, bytes: Arc<[u8]>) -> bool {
        let at = base + frames * 1_000_000 / RATE;
        wait(service, at - LEAD).await;
        let mut net = service.lock();
        let Some(g) = self.group(&mut net) else {
            return false;
        };
        g.start.get_or_insert(base);
        g.chunks.push_back(Chunk { at, bytes });
        while g.chunks.len() > 100 {
            g.chunks.pop_front();
        }
        true
    }

    async fn finish(&self, service: &Service, base: i64, frames: i64) {
        // Let the slowest calibrated speaker finish its last queued block.
        let tail = service
            .lock()
            .players
            .values()
            .filter(|p| p.member.group_id == self.id)
            .map(|p| p.member.delay_ms.max(0) * 1000)
            .max()
            .unwrap_or_default();
        wait(service, base + frames * 1_000_000 / RATE + tail).await;
    }
}
async fn wait(service: &Service, until: i64) {
    if let Ok(us) = u64::try_from(until - service.now()) {
        tokio::time::sleep(Duration::from_micros(us)).await;
    }
}
fn seconds(ms: i64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_players_mirrors_and_repeat_one_use_individual_files() {
        let mut group = Group::new().unwrap();
        group.crossfade.enabled = true;
        group.state.state = State::Playing;
        group.state.queue = vec![1, 2, 3];
        group.start = Some(1_000_000);
        assert!(group.can_mix());
        for (basic, mirror) in [(true, false), (false, true)] {
            group.basic = basic;
            group.mirror = mirror;
            assert!(!group.can_mix());
        }
        group.mirror = false;
        // gain changes don't interrupt the underlying stream
        assert!(
            !group
                .command(Command::Volume { level: 42 }, 7_000_000)
                .unwrap()
        );
        assert!(
            group
                .command(Command::Remove { index: 1 }, 7_000_000)
                .unwrap()
        );
        assert_eq!(group.state.queue, vec![1, 3]);
        assert_eq!(group.state.position_ms, 6000);
        group.start = Some(8_000_000);
        assert!(
            group
                .command(Command::Repeat { mode: Repeat::One }, 9_000_000)
                .unwrap()
        );
        assert_eq!(group.state.position_ms, 7000);
        assert!(!group.can_mix());
    }
}
