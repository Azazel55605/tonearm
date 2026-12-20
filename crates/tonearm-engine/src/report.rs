//! Builds the Signal Path for a track from what the engine knows.

use tonearm_core::signal_path::{
    AudioFormat, SignalPath, Stage, StageKind, StageProperty, StageStatus,
};

use crate::decode::SourceInfo;
use crate::output::OutputSession;
use crate::player::TrackSource;

/// A codec's display name, e.g. `FLAC` for `flac` or `PCM` for `pcm_s24le`.
#[must_use]
pub fn codec_name(codec: &str) -> String {
    match codec {
        c if c.starts_with("pcm") => "PCM".into(),
        "vorbis" => "Vorbis".into(),
        "opus" => "Opus".into(),
        c => c.to_ascii_uppercase(),
    }
}

/// `24-bit / 96 kHz`, or `44.1 kHz` for float formats.
#[must_use]
pub fn describe(format: &AudioFormat) -> String {
    let khz = f64::from(format.sample_rate) / 1000.0;
    let rate = if format.sample_rate.is_multiple_of(1000) {
        format!("{khz:.0} kHz")
    } else {
        format!("{khz:.1} kHz")
    };
    let detail = match format.encoding {
        tonearm_core::signal_path::SampleEncoding::PcmInt => {
            format!("{}-bit / {rate}", format.bit_depth)
        }
        _ => rate,
    };
    match format.channels {
        6 => format!("{detail} · 5.1"),
        8 => format!("{detail} · 7.1"),
        _ => detail,
    }
}

/// The Signal Path for `info` played through `session`. With no processing,
/// there is no Processing stage.
#[must_use]
pub fn build(
    source: &TrackSource,
    info: &SourceInfo,
    processing: Option<Stage>,
    session: &dyn OutputSession,
) -> SignalPath {
    let name = codec_name(&info.codec);
    let mut src = Stage::new(
        StageKind::Source,
        if info.lossless {
            StageStatus::BitPerfect
        } else {
            StageStatus::Modified
        },
        format!("{name} · {}", describe(&info.format)),
    );
    src.output = Some(info.format);
    if !info.lossless {
        src.notes.push(format!(
            "{name} is a lossy format: the file holds an approximation of the original recording."
        ));
    }

    let transport = match source {
        TrackSource::Ambient(_) => Stage::new(
            StageKind::Transport,
            StageStatus::BitPerfect,
            "Ambient sound · generated on this device",
        ),
        TrackSource::File(_) => {
            Stage::new(StageKind::Transport, StageStatus::BitPerfect, "Local file")
        }
        TrackSource::Stream(opener) => {
            let conversion = opener.transcoding();
            let status = if conversion.is_some() {
                StageStatus::Modified
            } else {
                StageStatus::BitPerfect
            };
            let mut t = Stage::new(StageKind::Transport, status, opener.describe());
            let configured = conversion.as_deref().unwrap_or("off");
            let reported = conversion
                .as_deref()
                .or_else(|| opener.local_original().then_some("off"));
            t.properties.push(StageProperty::new(
                "transcoding",
                Some(configured),
                reported,
            ));
            t
        }
    };

    let mut decoder = Stage::new(
        StageKind::Decoder,
        StageStatus::BitPerfect,
        if matches!(source, TrackSource::Ambient(_)) {
            "Ambient synthesis".into()
        } else {
            format!("{name} decoder")
        },
    );
    decoder.input = Some(info.format);
    decoder.output = Some(info.format);

    let mut output = session.signal_path_stage();
    if output.input.is_none() {
        output.input = Some(session.accepted_format());
    }
    let mut stages = vec![src, transport, decoder];
    stages.extend(processing);
    stages.push(output);
    SignalPath { stages }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonearm_core::signal_path::SampleEncoding;

    #[test]
    fn describes_formats_plainly() {
        let f = AudioFormat {
            sample_rate: 44_100,
            bit_depth: 16,
            channels: 2,
            encoding: SampleEncoding::PcmInt,
        };
        assert_eq!(describe(&f), "16-bit / 44.1 kHz");
        let g = AudioFormat {
            sample_rate: 96_000,
            bit_depth: 24,
            ..f
        };
        assert_eq!(describe(&g), "24-bit / 96 kHz");
        assert_eq!(
            describe(&AudioFormat { channels: 8, ..g }),
            "24-bit / 96 kHz · 7.1"
        );
        assert_eq!(codec_name("pcm_s24le"), "PCM");
        assert_eq!(codec_name("flac"), "FLAC");
    }
}
