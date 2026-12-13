use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tempfile::TempDir;
use tokio::process::Command;
use tonearm_cast::{Result, VideoMode};
use tonearm_core::tokens::{COLOR_ACCENT_DEFAULT, Rgba};

use super::{BATCH_SIZE, SEGMENT_MS, Stream};

#[derive(Debug)]
pub(super) enum Backend {
    Software,
    Vaapi(PathBuf),
    Nvenc,
}

impl Backend {
    pub(super) fn hardware() -> Vec<Self> {
        let mut options = Vec::new();
        if Path::new("/dev/nvidia0").exists() {
            options.push(Self::Nvenc);
        }
        if let Ok(nodes) = std::fs::read_dir("/dev/dri") {
            for node in nodes
                .flatten()
                .filter(|f| f.file_name().to_string_lossy().starts_with("renderD"))
            {
                options.push(Self::Vaapi(node.path()));
            }
        }
        options
    }

    fn configure(&self, cmd: &mut Command) {
        match self {
            Self::Software => cmd.args([
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-threads:v",
                "3",
                "-sc_threshold",
                "0",
            ]),
            Self::Nvenc => cmd.args([
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p3",
                "-no-scenecut",
                "1",
                "-forced-idr",
                "1",
            ]),
            Self::Vaapi(_) => cmd.args(["-c:v", "h264_vaapi"]),
        };
    }
}

fn color(c: Rgba) -> String {
    format!("0x{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

// The only interpolated filter values are server constants and numbers.
// Tags and lyrics are rendered from a separate, escaped subtitle file.
fn filters(stream: &Stream, start: u64, length: u64, preroll: u64, backend: &Backend) -> String {
    use std::fmt::Write as _;
    let (w, h, fps) = stream.settings.quality.dimensions();
    // Round up the last video frame. FFmpeg's output -t rounds to the
    // nearest frame and can silently omit a short final HLS segment.
    let frames = (length * u64::from(fps)).div_ceil(1000);
    let samples = (preroll + length) * 48;
    let lead = preroll * 48;
    let mut graph = format!(
        "[1:v]format=yuv420p,loop=loop=-1:size=1:start=0,trim=end_frame={frames},setpts=N[base];\
        [0:a:0]aresample=48000,aformat=channel_layouts=stereo,apad=pad_dur=0.1,atrim=end_sample={samples},asetpts=N/SR/TB-{lead}"
    );
    if stream.settings.mode == VideoMode::Visualizer {
        let bar = w / 160;
        let _ = write!(
            graph,
            ",asplit=2[audio][fft];[fft]atrim=start_sample={lead},asetpts=N/SR/TB,pan=mono|c0=0.5*c0+0.5*c1,volume=0.12,\
            showfreqs=s=72x{}:rate={fps}:mode=bar:fscale=log:ascale=log:win_size=2048:overlap=0.8:averaging=3:colors={},\
            scale={}:{}:flags=neighbor,format=rgba,drawgrid=w={bar}:h=ih:t={}:color=black@0:replace=1,format=yuva420p,split[bars][reflection];\
            [reflection]vflip,scale=iw:ih/4,format=rgba,colorchannelmixer=aa=0.24[mirror];\
            [base][bars]overlay={}:{}:eof_action=repeat[top];[top][mirror]overlay={}:{}:eof_action=repeat",
            h * 2 / 5,
            color(COLOR_ACCENT_DEFAULT),
            bar * 72,
            h * 2 / 5,
            bar / 4,
            w * 6 / 13,
            h / 6,
            w * 6 / 13,
            h * 17 / 30 + 4
        );
    } else {
        graph.push_str("[audio];[base]null");
    }
    let _ = write!(
        graph,
        ",setpts=PTS+{start}/1000/TB,ass=filename=room.ass,setpts=PTS-STARTPTS"
    );
    if matches!(backend, Backend::Vaapi(_)) {
        graph.push_str(",format=nv12,hwupload");
    }
    graph.push_str("[video]");
    graph
}

#[derive(Debug)]
pub(super) struct Batch {
    first: u64,
    next: u64,
    worker: tokio::task::JoinHandle<io::Result<std::process::ExitStatus>>,
    // A separate directory per encoder prevents stale reads after a seek.
    dir: TempDir,
}

impl Drop for Batch {
    fn drop(&mut self) {
        // Aborting drops the kill_on_drop child, even on a cancelled request.
        self.worker.abort();
    }
}

impl Batch {
    pub(super) async fn contains(&self, index: u64) -> bool {
        // On a forward seek, don't wait for all intervening segments to render.
        (self.first..self.first + BATCH_SIZE).contains(&index)
            && (index <= self.next
                || tokio::fs::try_exists(self.dir.path().join(format!("{index}.ts")))
                    .await
                    .unwrap_or(false))
    }

    pub(super) fn start(stream: &Stream, backend: &Backend, first: u64) -> io::Result<Self> {
        let dir = tempfile::tempdir()?;
        let (w, _, fps) = stream.settings.quality.dimensions();
        let start = first * SEGMENT_MS;
        let length = (stream.duration_ms - start).min(SEGMENT_MS * BATCH_SIZE);
        // Give the resampler and AAC encoder 15 packets of real preceding
        // samples at a batch boundary. Negative timestamps are discarded
        // after encoding so no extra audio reaches the receiver.
        let preroll = start.min(320);
        let mut cmd = Command::new("ffmpeg");
        cmd.current_dir(stream.assets.path())
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-filter_complex_threads",
                "2",
            ]);
        if let Backend::Vaapi(node) = backend {
            cmd.arg("-vaapi_device").arg(node);
        }
        cmd.arg("-ss")
            .arg(format!("{}ms", start - preroll))
            .arg("-i")
            .arg(&stream.input)
            .arg("-framerate")
            .arg(fps.to_string())
            .args(["-i", "room.ppm", "-filter_complex"])
            .arg(filters(stream, start, length, preroll, backend))
            .args(["-map", "[video]", "-map", "[audio]"]);
        backend.configure(&mut cmd);
        let rate = if w == 1280 {
            2500
        } else if fps == 60 {
            6500
        } else {
            4200
        };
        cmd.arg("-g")
            .arg((fps * 32 / 10).to_string())
            .args([
                "-bf",
                "0",
                "-force_key_frames",
                "expr:gte(t,n_forced*3.2)",
                "-b:v",
            ])
            .arg(format!("{rate}k"))
            .arg("-maxrate")
            .arg(format!("{rate}k"))
            .arg("-bufsize")
            .arg(format!("{}k", rate * 2))
            .args([
                "-c:a",
                "aac",
                "-ac",
                "2",
                "-ar",
                "48000",
                "-b:a",
                "256k",
                "-bsf:a",
                "noise=drop='lt(pts,0)'",
                "-avoid_negative_ts",
                "disabled",
                "-output_ts_offset",
            ])
            .arg(format!("{start}ms"))
            .arg("-start_number")
            .arg(first.to_string())
            .args([
                "-hls_time",
                "3.2",
                "-hls_flags",
                "independent_segments+temp_file",
                "-hls_list_size",
                "0",
                "-hls_segment_filename",
            ])
            .arg(dir.path().join("%d.ts"))
            .args(["-f", "hls"])
            .arg(dir.path().join("batch.m3u8"));
        let mut child = cmd.spawn()?;
        // Reap the process when a batch finishes, even if the TV is paused.
        let worker = tokio::spawn(async move { child.wait().await });
        Ok(Self {
            first,
            next: first,
            worker,
            dir,
        })
    }

    pub(super) async fn stop(&mut self) {
        self.worker.abort();
        let _ = (&mut self.worker).await;
    }

    pub(super) async fn read(&mut self, index: u64) -> Result<Vec<u8>> {
        let file = self.dir.path().join(format!("{index}.ts"));
        loop {
            let finished = self.worker.is_finished();
            // The HLS muxer renames each .tmp file after closing it.
            match tokio::fs::read(&file).await {
                Ok(data) if !data.is_empty() => {
                    self.next = self.next.max(index + 1);
                    return Ok(data);
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound && !finished => {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                _ => return Err("FFmpeg did not produce the requested Cast segment.".into()),
            }
        }
    }
}
