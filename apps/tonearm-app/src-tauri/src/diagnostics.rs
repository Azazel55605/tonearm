//! Observed on the event dispatcher or range worker, never on an output callback.
use crate::{AppState, playback::PlayerEvent};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tonearm_core::diagnostics::{Metric as M, Sample, Trace};

#[derive(Default)]
pub struct State {
    last: Mutex<Last>,
    next: std::sync::atomic::AtomicU64,
    preview: Mutex<Option<(u64, String)>>,
}

#[derive(Default)]
struct Last {
    position: Option<Instant>,
    buffer: Option<Instant>,
    output: Option<Instant>,
    underruns: u64,
    format: Option<tonearm_core::signal_path::AudioFormat>,
}

fn due(last: &mut Option<Instant>) -> bool {
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
        return false;
    }
    *last = Some(Instant::now());
    true
}

impl State {
    pub fn reset(&self) {
        *self.preview.lock().unwrap_or_else(PoisonError::into_inner) = None;
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Last::default();
    }
    pub fn observe(&self, t: &Trace, e: &PlayerEvent) {
        use PlayerEvent as E;
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        match e {
            E::Diagnostic {
                metric: m,
                value: v,
            } => t.record(*m, *v),
            E::State { state } => t.record(
                match *state {
                    "playing" => M::Playing,
                    "paused" => M::Paused,
                    _ => M::Stopped,
                },
                0,
            ),
            E::Track { .. } => {
                *last = Last::default();
                t.record(M::Track, 0);
            }
            E::Position { ms } if due(&mut last.position) => t.record(M::PositionMs, *ms),
            E::Buffered { ms } if due(&mut last.buffer) => t.record(M::BufferedMs, *ms),
            E::OutputBuffer {
                queued, underruns, ..
            } => {
                if last.underruns != *underruns {
                    t.record(M::Underruns, *underruns);
                    last.underruns = *underruns;
                }
                if let Some(q) = queued
                    && due(&mut last.output)
                {
                    t.record(M::OutputMs, *q);
                }
            }
            E::SignalPath { path } => {
                if let Some(f) = path.stages.iter().rev().find_map(|s| s.output)
                    && last.format != Some(f)
                {
                    last.format = Some(f);
                    t.record(M::RateHz, f.sample_rate);
                    t.record(M::Channels, f.channels);
                    t.record(M::Bits, f.bit_depth);
                }
            }
            E::Output { .. } => t.record(M::Route, 0),
            E::Error { .. } => t.record(M::Error, 0),
            _ => {}
        }
    }
}

pub fn monitor(
    trace: Trace,
    started: Instant,
    len: u64,
    write: Option<tonearm_client::Observe>,
) -> tonearm_client::Observe {
    let rate = Mutex::new((started, 0_u64));
    Arc::new(move |offset, bytes| {
        let mut window = rate.lock().unwrap_or_else(PoisonError::into_inner);
        window.1 += bytes.len() as u64;
        let elapsed = window.0.elapsed().as_millis();
        if elapsed >= 1000 || offset.saturating_add(bytes.len() as u64) >= len {
            trace.record(M::BytesPerSec, u128::from(window.1) * 1000 / elapsed.max(1));
            *window = (Instant::now(), 0);
        }
        drop(window);
        if let Some(write) = &write {
            write(offset, bytes);
        }
    })
}

#[tauri::command]
pub fn diagnostics_get(state: tauri::State<'_, AppState>, after: Option<u64>) -> Vec<Sample> {
    state.server.trace().snapshot(after.unwrap_or_default())
}
#[tauri::command]
pub fn diagnostics_mark(state: tauri::State<'_, AppState>) -> Vec<Sample> {
    state.server.trace().record(M::Mark, 0);
    diagnostics_get(state, None)
}

#[tauri::command]
pub fn diagnostics_preview(
    state: tauri::State<'_, AppState>,
    around: Option<u64>,
) -> Result<serde_json::Value, String> {
    let mut samples = state.server.trace().snapshot(0);
    if let Some(seq) = around {
        let at = samples
            .iter()
            .find(|s| s.seq == seq)
            .ok_or("That event has expired.")?
            .at_ms;
        samples.retain(|s| s.at_ms.abs_diff(at) <= 30_000);
    }
    if samples.is_empty() {
        return Err("No playback to report yet.".into());
    }
    let id = state
        .diagnostics
        .next
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let text = serde_json::to_string_pretty(&samples).map_err(|e| e.to_string())?;
    *state
        .diagnostics
        .preview
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some((id, text.clone()));
    Ok(serde_json::json!({"id":id,"text":text}))
}

#[tauri::command]
pub async fn diagnostics_export(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: u64,
) -> Result<Option<String>, String> {
    let text = state
        .diagnostics
        .preview
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .filter(|(i, _)| *i == id)
        .ok_or("Preview the report again.")?
        .1
        .clone();
    #[cfg(target_os = "android")]
    {
        let _ = app;
        crate::android::share_text("Tonearm playback report", &text)?;
        Ok(None)
    }
    #[cfg(not(target_os = "android"))]
    {
        use std::io::Write;
        use tauri::Manager;
        let dir = app.path().download_dir().map_err(|e| e.to_string())?;
        let path = tauri::async_runtime::spawn_blocking(move || -> std::io::Result<_> {
            let mut file = tempfile::Builder::new()
                .prefix("Tonearm-playback-")
                .suffix(".json")
                .tempfile_in(dir)?;
            file.write_all(text.as_bytes())?;
            file.flush()?;
            Ok(file.keep()?.1)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        Ok(Some(path.display().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_contains_no_error_or_route_text_and_throttles_samples() {
        let state = State::default();
        let trace = tonearm_core::diagnostics::Journal::default().trace("abc".into());
        state.observe(
            &trace,
            &PlayerEvent::Output {
                id: "private route".into(),
            },
        );
        state.observe(
            &trace,
            &PlayerEvent::Error {
                index: None,
                message: "private file".into(),
            },
        );
        for ms in 0..50 {
            state.observe(&trace, &PlayerEvent::Position { ms });
        }
        let samples = trace.snapshot(0);
        assert_eq!(samples.len(), 3);
        assert!(!serde_json::to_string(&samples).unwrap().contains("private"));
    }
}
