//! Streams visualizer frames from the engine's output tap to each visible webview.

use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use tauri::ipc::Channel;
use tonearm_engine::analysis::{Frame, GlowReading, Kinds, MeterReading, Visualizer};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MetersDto {
    rms: [f32; 2],
    peak: [f32; 2],
    peak_hold: [f32; 2],
    true_peak: f32,
    vu: [f32; 2],
    clips: u32,
}

#[derive(Debug, Serialize)]
struct SpatialDto {
    layout: &'static str,
    speakers: &'static [&'static str],
    rms: Vec<f32>,
    peak: Vec<f32>,
}

#[derive(Debug, Serialize)]
struct ScopeDto {
    left: Vec<f32>,
    right: Vec<f32>,
}

#[derive(Debug, Serialize)]
struct GlowDto {
    loudness: f32,
    bass: f32,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FrameDto {
    available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    spatial: Option<SpatialDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spectrum: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spectrogram: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    meters: Option<MetersDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<ScopeDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stereo: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    glow: Option<GlowDto>,
}

impl From<Frame> for FrameDto {
    fn from(f: Frame) -> Self {
        Self {
            available: true,
            spatial: f.spatial.map(|v| {
                const ORDER: &[&str] = &["FL", "FR", "FC", "LFE", "BL", "BR", "SL", "SR"];
                let n = usize::from(v.channels);
                SpatialDto {
                    layout: if n == 8 { "7.1" } else { "5.1" },
                    speakers: &ORDER[..n],
                    rms: v.rms[..n].to_vec(),
                    peak: v.peak[..n].to_vec(),
                }
            }),
            spectrum: f.spectrum.map(|b| b.to_vec()),
            spectrogram: f.spectrogram.map(|b| b.to_vec()),
            meters: f.meters.map(|m: MeterReading| MetersDto {
                rms: m.rms,
                peak: m.peak,
                peak_hold: m.peak_hold,
                true_peak: m.true_peak,
                vu: m.vu,
                clips: m.clips,
            }),
            scope: f.scope.map(|(left, right)| ScopeDto { left, right }),
            stereo: f.stereo,
            glow: f.glow.map(|g: GlowReading| GlowDto {
                loudness: g.loudness,
                bass: g.bass,
            }),
        }
    }
}

fn kinds(names: &[String]) -> Kinds {
    let mut k = Kinds::default();
    for n in names {
        match n.as_str() {
            "spectrum" => k.spectrum = true,
            "spectrogram" => k.spectrogram = true,
            "meters" => k.meters = true,
            "scope" => k.scope = true,
            "stereo" => k.stereo = true,
            "glow" => k.glow = true,
            "spatial" => k.spatial = true,
            _ => {}
        }
    }
    k
}

/// Each webview shares one subscription between its canvas and cover glow.
#[derive(Debug, Default)]
pub(super) struct State(Mutex<Current>);

#[derive(Debug, Default)]
struct Current {
    id: u64,
    workers: std::collections::HashMap<String, (u64, Visualizer)>,
}

impl State {
    fn replace(
        &self,
        label: &str,
        open: impl FnOnce() -> Result<Option<Visualizer>, String>,
    ) -> Result<u64, String> {
        let mut current = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let next = open()?;
        current.id += 1;
        let id = current.id;
        let old = current.workers.remove(label);
        if let Some(worker) = next {
            current.workers.insert(label.to_owned(), (id, worker));
        }
        drop(current);
        drop(old);
        Ok(id)
    }

    pub(super) fn stop(&self, id: Option<u64>) {
        let mut current = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let old: Vec<_> = current
            .workers
            .extract_if(|_, (worker_id, _)| id.is_none_or(|id| id == *worker_id))
            .collect();
        drop(current);
        drop(old);
    }

    pub(super) fn close(&self, label: &str) {
        let old = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .workers
            .remove(label);
        drop(old);
    }
}

#[tauri::command]
pub(super) fn visualizer_subscribe(
    webview: tauri::Webview,
    state: tauri::State<'_, crate::AppState>,
    kinds: Vec<String>,
    fps: u32,
    channel: Channel<FrameDto>,
) -> Result<u64, String> {
    state.visualizer.replace(webview.label(), || {
        if state.cast_system.active() {
            channel
                .send(FrameDto::default())
                .map_err(|e| e.to_string())?;
            return Ok(None);
        }
        Visualizer::start(state.playback().tap(), self::kinds(&kinds), fps, move |f| {
            channel.send(f.into()).is_ok()
        })
        .map(Some)
        .map_err(|e| e.to_string())
    })
}

#[tauri::command]
pub(super) fn visualizer_stop(state: tauri::State<'_, crate::AppState>, id: u64) {
    state.visualizer.stop(Some(id));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kinds_and_ignores_unknown_names() {
        let k = kinds(&["spectrum".into(), "glow".into(), "sparkles".into()]);
        assert!(k.spectrum && k.glow && !k.meters && !k.scope && !k.stereo);
    }

    #[test]
    fn frames_serialise_only_the_subscribed_parts() {
        let f = Frame {
            glow: Some(GlowReading {
                loudness: 0.5,
                bass: 0.25,
                pulse: None,
            }),
            ..Frame::default()
        };
        let json = serde_json::to_value(FrameDto::from(f)).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "available": true, "glow": { "loudness": 0.5, "bass": 0.25 } })
        );
    }

    #[test]
    fn meter_readings_use_camel_case() {
        let m = MeterReading {
            rms: [-6.0; 2],
            peak: [-1.0; 2],
            peak_hold: [-1.0; 2],
            true_peak: -0.5,
            vu: [-8.0; 2],
            clips: 0,
        };
        let json = serde_json::to_value(FrameDto::from(Frame {
            meters: Some(m),
            ..Frame::default()
        }))
        .unwrap();
        assert_eq!(json["meters"]["peakHold"], serde_json::json!([-1.0, -1.0]));
        assert_eq!(json["meters"]["truePeak"], serde_json::json!(-0.5));
    }

    #[test]
    fn stale_stops_leave_the_new_subscription_running() {
        let state = State::default();
        let tap = std::sync::Arc::<tonearm_engine::analysis::Tap>::default();
        let open = || {
            Visualizer::start(
                tap.clone(),
                Kinds {
                    glow: true,
                    ..Kinds::default()
                },
                1,
                |_| true,
            )
            .map(Some)
            .map_err(|e| e.to_string())
        };
        let first = state.replace("main", open).unwrap();
        let next = state.replace("main", open).unwrap();
        state.stop(Some(first));
        assert!(tap.active());
        state.replace("visualizer", open).unwrap();
        state.stop(Some(next));
        assert!(tap.active());
        state.close("visualizer");
        assert!(!tap.active());
        assert_eq!(
            serde_json::to_value(FrameDto::default()).unwrap(),
            serde_json::json!({"available": false})
        );
    }
}
