//! Decode ahead of the speakers but advance the queue on the playout clock.
//! A logical track boundary must not flush the players' buffered audio.
use super::{BLOCK, Decoder, Group, LEAD, Service, Track, wait};
use crate::api::mixes;
use anyhow::Context;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::mpsc;
use tonearm_cast::{
    Timeline,
    blend::{Program, Request},
};

pub(super) struct Run {
    program: Arc<Program>,
    timeline: Timeline,
    tracks: HashMap<i64, Arc<Track>>,
}

impl Run {
    pub(super) async fn build(service: &Service, req: &Request, offset: i64) -> Option<Self> {
        let program = mixes::build(&service.db, req).await.ok()??;
        let timeline = Timeline::new(program.parts().to_vec(), &req.ids, program.duration_ms())?;
        // A seek into the final overlap should still start on the selected track.
        timeline.seek(u64::try_from(offset).ok()?)?;
        let ids: Vec<_> = program.parts().iter().map(|p| p.id).collect();
        let tracks: HashMap<_, _> = sqlx::query_as::<_, Track>(
            "SELECT t.id,t.title,t.artist_name,t.album_title,t.start_ms,t.duration_ms,t.path,a.hash
             FROM track_details t LEFT JOIN artwork a ON a.id=t.artwork_id
             WHERE t.id IN (SELECT value FROM json_each(?))",
        )
        .bind(sqlx::types::Json(&ids))
        .fetch_all(&service.db)
        .await
        .ok()?
        .into_iter()
        .map(|t| (t.id, Arc::new(t)))
        .collect();
        if !ids.iter().all(|id| tracks.contains_key(id)) {
            return None;
        }
        Some(Self {
            program,
            timeline,
            tracks,
        })
    }

    fn advance(
        &mut self,
        g: &mut Group,
        position: u64,
        origin: i64,
    ) -> anyhow::Result<Option<u64>> {
        anyhow::ensure!(self.timeline.matches(&g.state), "queue changed");
        let previous = g.state.transition;
        let changed = self.timeline.observe(position, &mut g.state);
        let part = self.timeline.part();
        let start = self.timeline.absolute(0);
        if changed {
            g.track = self.tracks.get(&part.id).cloned();
            g.start = Some(origin + i64::try_from(start)? * 1000);
        }
        // Group::position projects from start. The first track may have been
        // opened partway through; subsequent ones always begin at zero.
        if start > 0 {
            g.state.position_ms = 0;
        }
        if changed || previous != g.state.transition {
            g.state.revision = g.state.revision.wrapping_add(1);
        }
        let fade_end = start + u64::from(part.overlap_ms);
        Ok(if fade_end > position {
            Some(fade_end)
        } else {
            self.timeline.next_start()
        })
    }
}

impl Decoder {
    pub(super) async fn play_mix(
        &self,
        service: &Service,
        offset: i64,
        mut run: Run,
    ) -> anyhow::Result<()> {
        // At most ten extra 20 ms blocks. Cancelling the group drops the
        // receiver and unblocks the producer even with both decoders open.
        let (tx, mut rx) = mpsc::channel::<Arc<[u8]>>(10);
        let mut cursor = run.program.cursor(u64::try_from(offset)? * 48);
        let producer = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            let mut pcm = Vec::with_capacity(BLOCK);
            while !tx.is_closed() {
                pcm.clear();
                if cursor.read_pcm(BLOCK / 4, &mut pcm)? == 0
                    || tx.blocking_send(Arc::from(pcm.as_slice())).is_err()
                {
                    break;
                }
            }
            Ok(())
        });
        let first = rx.recv().await.context("empty mix")?;
        let base = self.at.unwrap_or_else(|| service.now() + LEAD);
        let origin = base - offset * 1000;
        let clock = async {
            let mut position = u64::try_from(offset)?;
            loop {
                let next = {
                    let mut net = service.lock();
                    let Some(g) = self.group(&mut net) else { break };
                    run.advance(g, position, origin)?
                };
                let Some(next) = next else { break };
                wait(service, origin + i64::try_from(next)? * 1000).await;
                position = next;
            }
            anyhow::Ok(())
        };
        let play = async {
            let mut frames = 0;
            let mut chunk = Some(first);
            while let Some(bytes) = chunk {
                let count = i64::try_from(bytes.len() / 4)?;
                if !self.enqueue(service, base, frames, bytes).await {
                    return Ok(());
                }
                frames += count;
                chunk = rx.recv().await;
            }
            producer.await??;
            self.finish(service, base, frames).await;
            anyhow::Ok(())
        };
        tokio::try_join!(clock, play)?;
        Ok(())
    }
}
