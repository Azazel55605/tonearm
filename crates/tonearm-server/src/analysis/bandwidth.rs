//! Evidence only. A low-pass can also be deliberate mastering or a transfer
//! from an older source. Never change format labels based on this measurement.
#![allow(clippy::cast_precision_loss)]
const N: usize = 4096;

pub(super) struct Probe {
    rate: usize,
    stride: u64,
    next: u64,
    window: Vec<f32>,
    spectrum: Vec<f64>,
    used: u32,
}
impl Probe {
    pub(super) fn new(rate: u32, length: u64) -> Self {
        let stride = length / 17;
        Self {
            rate: rate as usize,
            stride,
            next: if (44100..=96000).contains(&rate) && stride >= N as u64 {
                stride
            } else {
                u64::MAX
            },
            window: Vec::new(),
            spectrum: vec![0.; N / 2],
            used: 0,
        }
    }
    #[inline]
    pub(super) fn push(&mut self, position: u64, sample: f32) {
        if position < self.next {
            return;
        }
        self.window.push(sample);
        if self.window.len() == N {
            self.measure();
            self.window.clear();
            self.next += self.stride;
        }
    }
    fn measure(&mut self) {
        if !self.window.iter().any(|s| s.abs() > 0.01) {
            return;
        }
        let fft = realfft::RealFftPlanner::<f32>::new().plan_fft_forward(N);
        for (i, s) in self.window.iter_mut().enumerate() {
            *s *= 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos();
        }
        let mut bins = fft.make_output_vec();
        if fft.process(&mut self.window, &mut bins).is_ok() {
            for (out, v) in self.spectrum.iter_mut().zip(bins) {
                *out += f64::from(v.norm_sqr());
            }
            self.used += 1;
        }
    }
    pub(super) fn cutoff(&self) -> Option<usize> {
        if self.used < 6 {
            return None;
        }
        let energy = |from: usize, to: usize| {
            self.spectrum[from * N / self.rate..to * N / self.rate]
                .iter()
                .sum::<f64>()
        };
        let total = energy(30, 20000);
        if total <= 0. {
            return None;
        }
        // Look for a steep, sustained shelf. Reject silence, narrow tones
        // and gentle spectral roll-off.
        (12000..=18000).step_by(250).find(|&hz| {
            let below = energy(hz - 1000, hz - 125);
            below > total * 0.00001
                && energy(hz - 2000, hz - 1000) > total * 0.00001
                && energy(hz + 125, hz + 1125) < below * 0.001
                && energy(hz + 1125, 20000) < below * 0.005
        })
    }
}

/// Existing measurements keep their waveform, loudness and fade data.
/// Limit the extra decode to a short excerpt and respect CUE boundaries.
fn excerpt(job: &super::Job, active: &tokio::sync::mpsc::WeakSender<i64>) -> Option<usize> {
    use tonearm_decode::{Block, Decoder};
    let mut decoder = Decoder::open_file(job.path.as_ref()).ok()?;
    let format = decoder.info().format;
    let rate = format.sample_rate;
    let channels = usize::from(format.channels);
    if channels == 0 || !(44100..=96000).contains(&rate) {
        return None;
    }
    let duration = job
        .end_ms
        .map_or(job.duration_ms, |end| end.saturating_sub(job.start_ms))
        .min(job.duration_ms);
    let length = duration.min(12_000);
    let first = job.start_ms.checked_add((duration - length) / 2)?;
    let frames = |ms| {
        u64::try_from(ms)
            .ok()?
            .checked_mul(u64::from(rate))
            .map(|n| n / 1000)
    };
    let start = frames(first)?;
    let count = frames(length)?;
    if start != 0 {
        decoder.seek(start).ok()?;
    }
    decoder.set_end(Some(start + count));
    let mut probe = Probe::new(rate, count);
    let mut position = 0;
    let scale = 2_f32.powi(1 - i32::from(format.bit_depth));
    while position < count && active.strong_count() > 0 {
        let Some(block) = decoder.next_block().ok()? else {
            break;
        };
        match &block {
            Block::Float(data) => {
                for frame in data.chunks_exact(channels) {
                    probe.push(position, frame.iter().sum::<f32>() / channels as f32);
                    position += 1;
                }
            }
            Block::Int(data) => {
                for frame in data.chunks_exact(channels) {
                    probe.push(
                        position,
                        frame.iter().map(|&v| v as f32 * scale).sum::<f32>() / channels as f32,
                    );
                    position += 1;
                }
            }
        }
    }
    probe.cutoff()
}

pub(super) async fn backfill(
    db: &sqlx::SqlitePool,
    active: tokio::sync::mpsc::WeakSender<i64>,
) -> sqlx::Result<bool> {
    let Some(job)=sqlx::query_as::<_,super::Job>(
        "SELECT a.generation,a.track_id,f.path,t.start_ms,t.end_ms,t.duration_ms,1 AS backfill
        FROM bandwidth_queue q JOIN track_analysis a USING(generation) JOIN tracks t ON t.id=a.track_id
        JOIN files f ON f.id=t.file_id LEFT JOIN root_status s ON s.root_id=f.root_id
        WHERE s.issue IS NULL ORDER BY q.generation LIMIT 1").fetch_optional(db).await? else{return Ok(false)};
    let generation = job.generation;
    let worker = active.clone();
    let cutoff = tokio::task::spawn_blocking(move || excerpt(&job, &worker))
        .await
        .ok()
        .flatten();
    if active.strong_count() > 0 {
        let mut tx = db.begin().await?;
        sqlx::query("UPDATE track_analysis SET result=json_set(result,'$.suspiciousCutoffHz',?) WHERE generation=?")
            .bind(cutoff.and_then(|v|i64::try_from(v).ok())).bind(generation).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM bandwidth_queue WHERE generation=?")
            .bind(generation)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_sharp_sustained_band_edge_is_evidence() {
        let mut probe = Probe::new(48000, 480_000);
        probe.used = 10;
        assert_eq!(probe.cutoff(), None);
        probe.spectrum.fill(1.);
        assert_eq!(probe.cutoff(), None);
        probe.spectrum[16000 * N / 48000..].fill(0.);
        assert_eq!(probe.cutoff(), Some(16000));
    }
}
