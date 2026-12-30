//! A single cancellable worker, independent of the webview and playback.
use super::{Library, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tonearm_core::smart_fade::Analyzer;
use tonearm_engine::decode::loudness::{Blocks, Meter};
use tonearm_engine::{Block, Decoder};

#[derive(Default)]
pub(super) struct Worker {
    enabled: AtomicBool,
    discovery: AtomicBool,
    running: AtomicBool,
    requested: AtomicBool,
}

impl Worker {
    pub(super) fn new(discovery: bool) -> Self {
        Self {
            discovery: AtomicBool::new(discovery),
            ..Self::default()
        }
    }
    fn profiles(&self) -> bool {
        self.discovery.load(Ordering::Acquire)
    }
    fn active(&self) -> bool {
        self.profiles() || self.enabled()
    }
    pub(super) fn profile_status(&self, db: &Connection) -> Result<Value> {
        let pending: i64 = db.query_row(
            "SELECT count(*) FROM device_profiles WHERE profile IS NULL",
            [],
            |r| r.get(0),
        )?;
        Ok(
            json!({"enabled":self.profiles(),"pending":pending,"running":self.profiles() && self.running.load(Ordering::Acquire) && pending>0}),
        )
    }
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
            json!({"enabled":self.enabled(),"running":self.enabled() && self.running.load(Ordering::Acquire),"pending":pending}),
        )
    }
}

struct Job {
    id: i64,
    generation: i64,
    name: String,
    start: i64,
    end: Option<i64>,
    duration: u64,
    loudness: bool,
    discovery: bool,
}

#[derive(Default)]
struct Measurement {
    blocks: Option<Blocks>,
    lufs: Option<f64>,
    profile: Option<tonearm_core::smart_fade::Profile>,
    fade: Option<tonearm_core::smart_fade::Analysis>,
}

impl Library {
    pub(super) fn set_discovery(self: &Arc<Self>, enabled: bool) -> Result<()> {
        {
            let db = self.db();
            db.execute(
                "UPDATE discovery_settings SET enabled=? WHERE id=1",
                [enabled],
            )?;
            self.meter.discovery.store(enabled, Ordering::Release);
        }
        self.resume_measurement();
        (self.changed)();
        Ok(())
    }

    pub(crate) fn set_measurement(self: &Arc<Self>, enabled: bool) {
        if self.meter.enabled.swap(enabled, Ordering::AcqRel) == enabled {
            return;
        }
        self.resume_measurement();
        (self.changed)();
    }

    pub(crate) fn resume_measurement(self: &Arc<Self>) {
        if !self.meter.active() {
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
                while library.meter.active()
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
        if self.meter.enabled() && self.aggregate_album()? {
            return Ok(true);
        }
        let job = self.db().query_row(
            "SELECT x.track_id,x.generation,t.metadata->>'$.fileName',t.start,t.metadata->>'$.endMs',
                t.metadata->>'$.durationMs', ?1 AND x.blocks IS NULL, ?2 AND p.profile IS NULL
             FROM device_levels x JOIN tracks t ON t.id=x.track_id JOIN device_profiles p ON p.generation=x.generation
             WHERE x.generation=coalesce(
               (SELECT min(generation) FROM device_levels WHERE ?1 AND blocks IS NULL),
               (SELECT min(generation) FROM device_profiles WHERE ?2 AND profile IS NULL))",
            params![self.meter.enabled(),self.meter.profiles()], |r| Ok(Job {
                id: r.get(0)?, generation: r.get(1)?, name: r.get(2)?,
                start: r.get(3)?, end: r.get(4)?,duration:r.get::<_,Option<i64>>(5)?.unwrap_or_default().unsigned_abs(),
                loudness:r.get(6)?,discovery:r.get(7)?,
            }),
        ).optional()?;
        let Some(job) = job else {
            return Ok(false);
        };
        let result = match self.measure(&job) {
            Ok(Some(data)) => data,
            Ok(None) => return Ok(false),
            Err(_) => Measurement::default(),
        };
        if self.scanning() {
            return Ok(false);
        }
        let mut db = self.db();
        let tx = db.transaction()?;
        if job.loudness && self.meter.enabled() {
            tx.execute(
                "UPDATE device_levels SET blocks=?,lufs=?,peak_db=? WHERE generation=?",
                params![
                    serde_json::to_string(&result.blocks)?,
                    result.lufs,
                    result.blocks.and_then(|b| b.peak_db),
                    job.generation
                ],
            )?;
        }
        if job.discovery && self.meter.profiles() {
            tx.execute(
                "UPDATE device_profiles SET profile=? WHERE generation=?",
                params![serde_json::to_string(&result.profile)?, job.generation],
            )?;
            if let Some(fade) = result.fade {
                tx.execute("INSERT OR IGNORE INTO device_fades(generation,result) SELECT generation,? FROM device_levels WHERE generation=?",
                    params![serde_json::to_string(&fade)?,job.generation])?;
            }
        }
        tx.commit()?;
        Ok(true)
    }

    #[allow(clippy::cast_precision_loss)]
    fn measure(&self, job: &Job) -> Result<Option<Measurement>> {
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
        let mut meter = if job.loudness {
            Some(Meter::new(format).ok_or("Unsupported measurement format")?)
        } else {
            None
        };
        let mut analyzer = job
            .discovery
            .then(|| Analyzer::with_summary(format.sample_rate, job.duration));
        let mut frames_read = 0_u64;
        let scale = 2.0_f32.powi(1 - i32::from(format.bit_depth));
        let mut floats = Vec::new();
        while let Some(block) = decoder.next_block()? {
            if !((job.loudness && self.meter.enabled()) || (job.discovery && self.meter.profiles()))
                || self.scanning()
            {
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
            if let Some(meter) = &mut meter {
                meter.push(samples).ok_or("Invalid PCM")?;
            }
            if let Some(analyzer) = &mut analyzer {
                for frame in samples.chunks_exact(usize::from(format.channels)) {
                    analyzer.add(
                        frame.iter().map(|v| v.abs()).fold(0., f32::max),
                        frame.iter().sum::<f32>() / f32::from(format.channels),
                    );
                    frames_read += 1;
                }
            }
        }
        let mut result = Measurement::default();
        if let Some(meter) = meter {
            let (blocks, lufs, _) = meter.finish();
            result.blocks = Some(blocks);
            result.lufs = lufs;
        }
        if let Some(analyzer) = analyzer {
            result.profile = analyzer.profile();
            if job.duration > 0
                && (frames_read * 1000 / u64::from(format.sample_rate)).abs_diff(job.duration) <= 50
            {
                result.fade = Some(analyzer.finish());
            }
        }
        Ok(Some(result))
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
