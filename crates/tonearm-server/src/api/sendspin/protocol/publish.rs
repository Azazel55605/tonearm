use super::super::audio::{Chunk, LEAD, Track};
use super::{Service, Wire};
use anyhow::{Context, Result};
use serde_json::json;
use std::sync::Arc;
use syncspin_core::messages::{
    ArtworkChannelState, ArtworkMessage, AudioChunkHeader, ClientHello, ClientState,
};
use tonearm_cast::State;

#[allow(clippy::struct_excessive_bools)]
#[derive(Default)]
pub(super) struct Peer {
    pub roles: Vec<String>,
    browser: bool,
    ready: bool,
    streaming: bool,
    ahead: i64,
    volume_control: bool,
    art: Vec<ArtworkChannelState>,
    cursor: i64,
    changed: bool,
    sent: Option<Stamp>,
    last_report: i64,
}
#[derive(PartialEq, Eq)]
struct Stamp {
    group: String,
    name: String,
    generation: u64,
    track: Option<i64>,
    state: State,
    started: bool,
    level: u8,
    delay: i64,
}
struct Update {
    stamp: Stamp,
    ticket: String,
    player: String,
    track: Option<Arc<Track>>,
    start: i64,
    position: u64,
    error: Option<String>,
    chunks: Vec<Chunk>,
}
impl Peer {
    pub fn browser() -> Self {
        Self {
            browser: true,
            ready: true,
            ahead: LEAD + 500_000,
            ..Self::default()
        }
    }
    pub fn new(hello: &ClientHello) -> Self {
        let roles = hello
            .supported_roles
            .iter()
            .filter(|r| matches!(r.as_str(), "player@v1" | "metadata@v1" | "artwork@v1"))
            .cloned()
            .collect();
        let capacity = hello
            .player_support
            .as_ref()
            .map_or(0, |p| p.buffer_capacity);
        let ahead = i64::try_from(capacity.min(400_000) * 1000 / 192).unwrap_or_default();
        Self {
            roles,
            ahead: (ahead - 60_000).clamp(20_000, LEAD + 500_000),
            ..Self::default()
        }
    }
    pub fn update(&mut self, state: ClientState) {
        if self.ready != state.available {
            self.ready = state.available;
            self.changed = true;
        }
        if let Some(player) = state.player {
            let volume = player.supported_commands.iter().any(|c| c == "volume");
            if self.volume_control != volume {
                self.volume_control = volume;
                self.changed = true;
            }
        }
        if let Some(art) = state.artwork {
            let channels: Vec<_> = art
                .channels
                .into_iter()
                .take(4)
                .map(|c| {
                    if c.source == "album" && c.format.as_deref() == Some("jpeg") {
                        c
                    } else {
                        ArtworkChannelState::none()
                    }
                })
                .collect();
            if self.art != channels {
                self.art = channels;
                self.changed = true;
            }
        }
    }

    fn collect(&self, ss: &Service, id: &str, serial: u64) -> Result<Update> {
        let now = ss.now();
        let net = ss.lock();
        let p = net
            .players
            .get(id)
            .filter(|p| p.serial == serial)
            .context("revoked")?;
        let m = &p.member;
        let g = net.groups.get(&m.group_id).context("group gone")?;
        let delay = m.delay_ms * 1000;
        let level = if m.muted || g.state.muted == Some(true) {
            0
        } else {
            u8::try_from((m.volume * i64::from(g.state.volume.unwrap_or(100)) + 50) / 100)?
        };
        let stamp = Stamp {
            group: m.group_id.clone(),
            name: g.name.clone(),
            state: g.state.state,
            generation: g.generation,
            track: g.track.as_ref().map(|t| t.id),
            started: g.start.is_some(),
            level,
            delay,
        };
        let reset = self.reset(&stamp);
        let chunks = if p.fallback || !self.ready {
            vec![]
        } else {
            g.chunks
                .iter()
                .filter(|c| {
                    (reset || c.at > self.cursor)
                        && c.at + delay > now - 20_000
                        && c.at + delay <= now + self.ahead
                })
                .cloned()
                .collect()
        };
        Ok(Update {
            stamp,
            ticket: p.ticket.clone(),
            player: m.name.clone(),
            track: g.track.clone(),
            start: g.start.unwrap_or(now) + delay,
            position: g.position(now - delay),
            error: g.state.error.clone(),
            chunks,
        })
    }
    fn reset(&self, s: &Stamp) -> bool {
        self.changed
            || self.sent.as_ref().is_none_or(|old| {
                old.generation != s.generation
                    || old.group != s.group
                    || old.delay != s.delay
                    || old.started != s.started
            })
    }
    pub async fn write(
        &mut self,
        ss: &Service,
        id: &str,
        serial: u64,
        wire: &mut Wire,
    ) -> Result<()> {
        let update = self.collect(ss, id, serial)?;
        let s = &update.stamp;
        let reset = self.reset(s);
        if reset {
            self.cursor = 0;
            if std::mem::take(&mut self.streaming) {
                wire.json("stream/clear", json!({"server_transmitted":ss.now()}))
                    .await?;
                wire.json("stream/end", json!({})).await?;
            }
        }
        let changed = reset || self.sent.as_ref() != Some(s);
        if changed || ss.now() - self.last_report >= 1_000_000 {
            self.last_report = ss.now();
            self.report(ss, wire, &update, changed).await?;
        }
        if reset && self.ready && s.started {
            let mut payload = json!({
                "server_transmitted": ss.now(),
                "player": {"codec": "pcm", "sample_rate": 48000, "channels": 2, "bit_depth": 16}
            });
            if !self.art.is_empty() {
                payload["artwork"] = json!({"channels":self.art});
            }
            wire.json("stream/start", payload).await?;
            self.streaming = true;
        }
        // A mixed stream keeps the same generation across track changes.
        // Replace (or clear) its cover without flushing buffered audio.
        if self.streaming
            && !self.art.is_empty()
            && (reset || self.sent.as_ref().is_some_and(|old| old.track != s.track))
        {
            let hash = update.track.as_ref().and_then(|t| t.hash.as_deref());
            self.cover(ss, wire, hash, update.start).await?;
        }
        for chunk in update.chunks {
            let at = chunk.at + s.delay;
            let header = AudioChunkHeader {
                timestamp_us: at,
                send_ahead: u32::try_from((at - ss.now()).max(0))?,
            };
            let mut bytes = header.encode(&chunk.bytes);
            if !self.browser && !self.volume_control && s.level < 100 {
                for sample in bytes[AudioChunkHeader::LEN..].as_chunks_mut::<2>().0 {
                    let pcm = i32::from(i16::from_le_bytes([sample[0], sample[1]]));
                    sample.copy_from_slice(
                        &i16::try_from(pcm * i32::from(s.level) / 100)?.to_le_bytes(),
                    );
                }
            }
            wire.binary(bytes).await?;
            self.cursor = chunk.at;
        }
        self.sent = Some(update.stamp);
        self.changed = false;
        Ok(())
    }

    async fn report(&self, ss: &Service, wire: &mut Wire, u: &Update, changed: bool) -> Result<()> {
        let s = &u.stamp;
        let now = ss.now();
        let playing = s.state == State::Playing && s.started;
        if self.browser {
            let track = u.track.as_ref().map(|t| {
                json!({
                    "id": t.id,
                    "title": t.title,
                    "artist": t.artist_name,
                    "album": t.album_title,
                    "durationMs": t.duration_ms,
                    "cover": t.hash.is_some(),
                    "url": format!("/kiosk-media/{}/{}", u.ticket, t.id)
                })
            });
            wire.json(
                "tonearm/state",
                json!({
                    "name": u.player,
                    "group": s.name,
                    "groupId": s.group,
                    "state": s.state,
                    "volume": s.level,
                    "positionMs": u.position,
                    "startUs": u.start,
                    "nowUs": now,
                    "playing": playing,
                    "track": track,
                    "error": u.error,
                    "generation": s.generation
                }),
            )
            .await?;
            return Ok(());
        }
        if changed {
            wire.json(
                "group/update",
                json!({"group_id":s.group.strip_prefix("spin-").unwrap_or(&s.group),"group_name":s.name,
                "playback_state":if playing{"playing"}else{"stopped"}}),
            )
            .await?;
            if self.volume_control {
                wire.json(
                    "server/command",
                    json!({"player":{"command":"volume","volume":s.level}}),
                )
                .await?;
            }
        }
        if self.roles.iter().any(|r| r == "metadata@v1") {
            let meta=u.track.as_ref().map_or_else(||json!({"title":"","album":"","artist":""}),|t|json!({
                "timestamp":now.max(u.start),"title":t.title,"album":t.album_title,"artist":t.artist_name,
                "progress":{"track_progress":u.position,"track_duration":t.duration_ms,"playback_speed":if playing{1000}else{0}}
            }));
            wire.json("server/state", json!({"metadata":meta})).await?;
        }
        Ok(())
    }

    async fn cover(
        &self,
        ss: &Service,
        wire: &mut Wire,
        hash: Option<&str>,
        at: i64,
    ) -> Result<()> {
        for (i, c) in self
            .art
            .iter()
            .enumerate()
            .filter(|(_, c)| c.source == "album")
        {
            let size = c
                .width
                .unwrap_or(512)
                .max(c.height.unwrap_or(512))
                .clamp(64, 1024);
            let bytes = match hash {
                Some(hash) => ss.art.read(hash, Some(size)).await.unwrap_or_default(),
                None => Vec::new(),
            };
            let channel = u8::try_from(i)?;
            wire.binary(
                ArtworkMessage::Announce {
                    channel,
                    timestamp_us: at,
                    total_size: u32::try_from(bytes.len())?,
                }
                .encode(),
            )
            .await?;
            for data in bytes.chunks(60_000) {
                wire.binary(ArtworkMessage::Part { channel, data }.encode())
                    .await?;
            }
        }
        Ok(())
    }
}
