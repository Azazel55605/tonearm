//! Chromecast 4K. Supply one static timeline over independently generated
//! batches, with an HEVC video track and a separate AAC track.
use std::fmt::Write as _;
use std::path::Path;

use tokio::process::Command;
use tonearm_cast::Result;

use super::{Display, SEGMENT_MS};

pub(super) fn configure(cmd: &mut Command, dir: &Path, first: u64) {
    // Without frag_discont, FFmpeg puts the batch offset into an edit list
    // in the new init file and restarts the fragment clock at zero. Cast
    // keeps the original init file across seeks. Keep both tracks on the
    // same continuous 48 kHz clock, including their fragment sequence IDs.
    cmd.args(["-seg_duration", &format!("{}ms", SEGMENT_MS / 2)])
        .args([
            "-use_template",
            "1",
            "-use_timeline",
            "0",
            "-init_seg_name",
            "init-$RepresentationID$.mp4",
            "-media_seg_name",
            "$RepresentationID$-$Number$.m4s",
            "-format_options",
        ])
        .arg(format!(
            "movflags=+frag_discont:use_editlist=0:video_track_timescale=48000:fragment_index={}",
            first + 1
        ))
        .args(["-f", "dash"])
        .arg(dir.join("batch.mpd"));
}

#[derive(Debug)]
pub(super) struct Presentation {
    pub(super) manifest: String,
    pub(super) video_init: Vec<u8>,
    pub(super) audio_init: Vec<u8>,
}

impl Presentation {
    pub(super) async fn load(dir: &Path, settings: Display, duration_ms: u64) -> Result<Self> {
        let (video_init, audio_init) = tokio::try_join!(
            tokio::fs::read(dir.join("init-0.mp4")),
            tokio::fs::read(dir.join("init-1.mp4")),
        )
        .map_err(|e| e.to_string())?;
        let codec = hevc_codec(&video_init).ok_or("Missing HEVC Main configuration.")?;
        let (width, height, fps) = settings.quality.dimensions();
        let rate = settings.quality.bitrate_kbps(settings.bitrate) * 1000;
        let timeline = timeline(duration_ms, settings.segment_ms());
        let seconds = duration_ms / 1000;
        let ms = duration_ms % 1000;
        let manifest = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<MPD xmlns="urn:mpeg:dash:schema:mpd:2011" profiles="urn:mpeg:dash:profile:isoff-live:2011"
 type="static" mediaPresentationDuration="PT{seconds}.{ms:03}S" minBufferTime="PT1.6S">
  <Period id="0" start="PT0S">
    <AdaptationSet id="0" contentType="video" segmentAlignment="true" startWithSAP="1">
      <Representation id="0" mimeType="video/mp4" codecs="{codec}" bandwidth="{rate}" width="{width}" height="{height}" frameRate="{fps}" sar="1:1">
        <SegmentTemplate timescale="1000" initialization="video.mp4" media="video-$Number$.m4s" startNumber="1">
          <SegmentTimeline>{timeline}</SegmentTimeline>
        </SegmentTemplate>
      </Representation>
    </AdaptationSet>
    <AdaptationSet id="1" contentType="audio" segmentAlignment="true" startWithSAP="1" lang="und">
      <Representation id="1" mimeType="audio/mp4" codecs="mp4a.40.2" bandwidth="256000" audioSamplingRate="48000">
        <AudioChannelConfiguration schemeIdUri="urn:mpeg:dash:23003:3:audio_channel_configuration:2011" value="2"/>
        <SegmentTemplate timescale="1000" initialization="audio.mp4" media="audio-$Number$.m4s" startNumber="1">
          <SegmentTimeline>{timeline}</SegmentTimeline>
        </SegmentTemplate>
      </Representation>
    </AdaptationSet>
  </Period>
</MPD>
"#
        );
        Ok(Self {
            manifest,
            video_init,
            audio_init,
        })
    }
}

// Make the exact end explicit, including a partial final fragment. Some
// clients otherwise request a nonexistent segment beyond the track.
fn timeline(duration: u64, step: u64) -> String {
    let full = duration / step;
    let tail = duration % step;
    let mut entries = String::new();
    if full > 0 {
        let _ = write!(entries, r#"<S t="0" d="{step}" r="{}"/>"#, full - 1);
    }
    if tail > 0 {
        let _ = write!(entries, r#"<S t="{}" d="{tail}"/>"#, full * step);
    }
    entries
}

// FFmpeg 7 writes only "hvc1" in its temporary manifest. Use the actual
// profile compatibility and constraint flags emitted by the selected encoder
// so the receiver can check the complete codec string before downloading.
fn hevc_codec(init: &[u8]) -> Option<String> {
    let start = init.windows(4).position(|name| name == b"hvcC")? + 4;
    let config = init.get(start..start + 13)?;
    if config[0] != 1 || config[1] != 1 || config[12] > 153 {
        return None;
    }
    let compatibility = u32::from_be_bytes(config[2..6].try_into().ok()?).reverse_bits();
    let mut codec = format!("hvc1.1.{compatibility:X}.L{}", config[12]);
    let constraints = &config[6..12];
    if let Some(last) = constraints.iter().rposition(|&b| b != 0) {
        for byte in &constraints[..=last] {
            let _ = write!(codec, ".{byte:02X}");
        }
    }
    Some(codec)
}
