//! The Android launcher displays the verdict, the last format actually present in the path,
//! and the five-segment trace (one status per stage kind, `None` for a missing stage).
use serde::Serialize;
use tonearm_core::signal_path::{AudioFormat, SampleEncoding, SignalPath, StageKind, StageStatus};

#[derive(Serialize)]
pub(super) struct WidgetSignal {
    status: StageStatus,
    text: String,
    stages: [Option<StageStatus>; 5],
}

pub(super) fn line(path: &SignalPath) -> WidgetSignal {
    let status = path.overall();
    let label = match status {
        StageStatus::BitPerfect => "Bit-perfect",
        StageStatus::Unknown => "Unknown",
        StageStatus::Modified => "Modified",
        StageStatus::Problem => "Problem",
    };
    let output = path.stages.iter().rev().find_map(|s| s.output.or(s.input));
    WidgetSignal {
        status,
        text: output.map_or_else(|| label.into(), |f| format!("{label} · {}", format(f))),
        stages: StageKind::ALL.map(|kind| {
            path.stages
                .iter()
                .find(|s| s.kind == kind)
                .map(|s| s.status)
        }),
    }
}

fn format(f: AudioFormat) -> String {
    match f.encoding {
        SampleEncoding::Dsd | SampleEncoding::Dop => {
            let multiple = (u64::from(f.sample_rate) + 22_050) / 44_100;
            let suffix = if f.encoding == SampleEncoding::Dop {
                " (DoP)"
            } else {
                ""
            };
            format!("DSD{multiple}{suffix}")
        }
        SampleEncoding::PcmFloat | SampleEncoding::PcmInt => {
            let khz = f64::from(f.sample_rate) / 1000.0;
            let suffix = if f.encoding == SampleEncoding::PcmFloat {
                " float"
            } else {
                ""
            };
            format!("{khz} kHz / {}-bit{suffix}", f.bit_depth)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_actual_path_and_preserves_unknown() {
        let empty = serde_json::to_value(line(&SignalPath::default())).unwrap();
        assert_eq!(
            empty,
            serde_json::json!({"status":"unknown","text":"Unknown","stages":[null,null,null,null,null]})
        );
        let path: SignalPath = serde_json::from_str(include_str!(
            "../../../../fixtures/signal-path.example.json"
        ))
        .unwrap();
        let actual = serde_json::to_value(line(&path)).unwrap();
        assert_eq!(actual["status"], "modified");
        assert!(actual["text"].as_str().unwrap().starts_with("Modified · "));
        let expected: Vec<_> = StageKind::ALL
            .iter()
            .map(|kind| {
                path.stages
                    .iter()
                    .find(|s| s.kind == *kind)
                    .map(|s| serde_json::to_value(s.status).unwrap())
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(actual["stages"], serde_json::Value::Array(expected));
        assert!(
            actual["stages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s == "modified")
        );
        let fmt = AudioFormat {
            sample_rate: 44_100,
            bit_depth: 24,
            channels: 2,
            encoding: SampleEncoding::PcmInt,
        };
        assert_eq!(format(fmt), "44.1 kHz / 24-bit");
        assert_eq!(
            format(AudioFormat {
                sample_rate: 2_822_400,
                encoding: SampleEncoding::Dop,
                ..fmt
            }),
            "DSD64 (DoP)"
        );
    }
}
