//! Tonearm app shell (skeleton).
//!
//! Hosts the shared web UI and exposes a few commands that prove the bridge
//! between the UI and the Rust crates works on each platform. No audio yet:
//! the engine and platform outputs arrive in Phase 2 (see ADR 0002).

use serde::Serialize;
use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, SignalPath, Stage, StageKind, StageStatus,
};
use tonearm_engine::{AudioOutput, MemoryOutput, OutputRequest, Samples};

/// Facts about the running build, shown on the Diagnostics screen.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    version: &'static str,
    os: &'static str,
    arch: &'static str,
    family: &'static str,
    mobile: bool,
    debug: bool,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        family: std::env::consts::FAMILY,
        mobile: cfg!(mobile),
        debug: cfg!(debug_assertions),
    }
}

/// Builds a Signal Path in Rust by pushing a test signal through the
/// engine's in-memory output, so the UI can render a report that really
/// came from the engine crates.
#[tauri::command]
fn engine_self_test() -> Result<SignalPath, String> {
    let format = AudioFormat {
        sample_rate: 96_000,
        bit_depth: 24,
        channels: 2,
        encoding: SampleEncoding::PcmInt,
    };
    let mut output = MemoryOutput::new();
    let mut session = output
        .open(OutputRequest {
            format,
            exclusive: true,
        })
        .map_err(|e| e.to_string())?;
    let input: Vec<i32> = (0..4096).map(|i| (i * 7919) % (1 << 23)).collect();
    session
        .write(Samples::Int(&input))
        .map_err(|e| e.to_string())?;
    let identical = output.log().int == input;

    let mut source = Stage::new(
        StageKind::Source,
        StageStatus::BitPerfect,
        "Generated test signal",
    );
    source.output = Some(format);
    let mut output = session.signal_path_stage();
    if !identical {
        output.status = StageStatus::Problem;
        output
            .notes
            .push("Samples changed on the way through the engine.".into());
    }
    Ok(SignalPath {
        stages: vec![source, output],
    })
}

/// Entry point shared by the desktop binary and the mobile libraries.
///
/// # Panics
/// Panics if the Tauri runtime fails to start, which is unrecoverable.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_info, engine_self_test])
        .run(tauri::generate_context!())
        .expect("failed to start the Tonearm app");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_self_test_reports_bit_perfect_path() {
        let path = engine_self_test().expect("self-test runs");
        assert!(path.is_well_ordered());
        assert_eq!(path.overall(), StageStatus::BitPerfect);
    }

    #[test]
    fn app_info_serialises_camel_case() {
        let json = serde_json::to_value(app_info()).expect("serialises");
        assert!(json.get("mobile").is_some());
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
    }
}
