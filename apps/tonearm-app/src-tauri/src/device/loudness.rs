//! A single cancellable worker, independent of the webview and playback.
use super::{Library, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tonearm_engine::decode::loudness::{Blocks, Meter};
use tonearm_engine::{Block, Decoder};

#[derive(Default)]
pub(super) struct Worker {
    enabled: AtomicBool,
    running: AtomicBool,
    requested: AtomicBool,
}

impl Worker {
    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub(super) fn status(&self, db: &Connection) -> Result<Value> {
        let pending: i64 = db.query_row(
            "SELECT count(*) FROM device_levels WHERE blocks IS NULL",
            [],
            |row| row.get(0),
        )?;
        Ok(
            json!({"enabled":self.enabled(),"running":self.running.load(Ordering::Acquire),"pending":pending}),
        )
    }
}

struct Job {
    id: i64,
    generation: i64,
    name: String,
    start: i64,
    end: Option<i64>,
}

impl Library {
    pub(crate) fn set_measurement(self: &Arc<Self>, enabled: bool) {
        if self.meter.enabled.swap(enabled, Ordering::AcqRel) == enabled {
            return;
        }
        if enabled {
            self.resume_measurement();
        }
        (self.changed)();
    }

    pub(super) fn resume_measurement(self: &Arc<Self>) {
        if !self.meter.enabled() {
            return;
        }
        self.meter.requested.store(true, Ordering::Release);
        if self.meter.running.swap(true, Ordering::AcqRel) {
            return;
        }
        let library = self.clone();
        let launch = std::thread::Builder::new()
            .name("tonearm-loudness".into())
            .spawn(move || {
                library.meter.requested.store(false, Ordering::Release);
                let mut last = Instant::now();
                let mut changed = false;
                while library.meter.enabled()
                    && Arc::strong_count(&library) > 1
                    && !library.scanning()
                {
                    match library.measure_one() {
                        Ok(true) => changed = true,
                        Ok(false) => break,
                        Err(error) => {
                            eprintln!("Device loudness analysis deferred: {error}");
                            break;
                        }
                    }
                    if last.elapsed() >= Duration::from_secs(30) {
                        library.measurement_changed();
                        changed = false;
                        last = Instant::now();
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                library.meter.running.store(false, Ordering::Release);
                if changed {
                    library.measurement_changed();
                } else {
                    (library.changed)();
                }
                if library.meter.requested.swap(false, Ordering::AcqRel) {
                    library.resume_measurement();
                }
            });
        if launch.is_err() {
            self.meter.running.store(false, Ordering::Release);
        }
    }

    fn scanning(&self) -> bool {
        !self
            .scans
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
    }

    fn measurement_changed(&self) {
        self.catalog_revision.fetch_add(1, Ordering::Relaxed);
        (self.changed)();
    }

    // Only the two short database operations hold the library lock.
    fn measure_one(&self) -> Result<bool> {
        if self.aggregate_album()? {
            return Ok(true);
        }
        let job = self.db().query_row(
            "SELECT x.track_id,x.generation,t.metadata->>'$.fileName',t.start,t.metadata->>'$.endMs'
             FROM device_levels x JOIN tracks t ON t.id=x.track_id
             WHERE x.blocks IS NULL ORDER BY x.generation LIMIT 1",
            [], |r| Ok(Job {
                id: r.get(0)?, generation: r.get(1)?, name: r.get(2)?,
                start: r.get(3)?, end: r.get(4)?,
            }),
        ).optional()?;
        let Some(job) = job else {
            return Ok(false);
        };
        let result = self.measure(&job);
        if !self.meter.enabled() || self.scanning() {
            return Ok(false);
        }
        let (blocks, lufs) = match result {
            Ok(Some((b, l))) => (Some(b), l),
            // A pause during decoding must never cache an unsupported result.
            Ok(None) => return Ok(false),
            Err(_) => (None, None),
        };
        self.db().execute(
            "UPDATE device_levels SET blocks=?,lufs=?,peak_db=? WHERE generation=?",
            params![
                serde_json::to_string(&blocks)?,
                lufs,
                blocks.and_then(|b| b.peak_db),
                job.generation
            ],
        )?;
        Ok(true)
    }

    #[allow(clippy::cast_precision_loss)]
    fn measure(&self, job: &Job) -> Result<Option<(Blocks, Option<f64>)>> {
        let file = self.open_file(-job.id)?;
        let ext = std::path::Path::new(&job.name)
            .extension()
            .and_then(|v| v.to_str());
        let mut decoder =
            Decoder::open_stream(Box::new(crate::server::LocalFile::new(file)?), ext)?;
        let format = decoder.info().format;
        let frames = |ms: i64| {
            ms.unsigned_abs()
                .saturating_mul(u64::from(format.sample_rate))
                / 1000
        };
        if job.start > 0 {
            decoder.seek(frames(job.start))?;
        }
        decoder.set_end(job.end.map(frames));
        let mut meter = Meter::new(format).ok_or("Unsupported measurement format")?;
        let scale = 2.0_f32.powi(1 - i32::from(format.bit_depth));
        let mut floats = Vec::new();
        while let Some(block) = decoder.next_block()? {
            if !self.meter.enabled() || self.scanning() {
                return Ok(None);
            }
            let samples = match &block {
                Block::Float(data) => data,
                Block::Int(data) => {
                    floats.clear();
                    floats.extend(data.iter().map(|&s| s as f32 * scale));
                    &floats
                }
            };
            meter.push(samples).ok_or("Invalid PCM")?;
        }
        let (blocks, lufs, _) = meter.finish();
        Ok(Some((blocks, lufs)))
    }

    fn aggregate_album(&self) -> Result<bool> {
        let db = self.db();
        let next = db
            .query_row(
                "SELECT generation,album_id FROM device_album_levels
             WHERE dirty=1 ORDER BY generation LIMIT 1",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?;
        let Some((generation, album)) = next else {
            return Ok(false);
        };
        // The placeholder can contain unrelated singles with no album tags.
        let ready: bool = db.query_row(
            "SELECT (title!='Unknown album' OR release_key!='') AND NOT EXISTS(
                SELECT 1 FROM tracks t LEFT JOIN device_levels x ON x.track_id=t.id
                WHERE t.album=albums.id AND (x.blocks IS NULL OR x.blocks='null'))
             FROM albums WHERE id=?",
            [album],
            |r| r.get(0),
        )?;
        let mut total = Blocks::default();
        if ready {
            let mut stmt = db.prepare(
                "SELECT x.blocks FROM device_levels x JOIN tracks t ON x.track_id=t.id
                 WHERE t.album=?",
            )?;
            for row in stmt.query_map([album], |r| r.get::<_, String>(0))? {
                total.merge(serde_json::from_str(&row?)?);
            }
        }
        db.execute(
            "UPDATE device_album_levels SET dirty=0,lufs=?,peak_db=? WHERE generation=?",
            params![total.integrated(), total.peak_db, generation],
        )?;
        Ok(true)
    }
}
