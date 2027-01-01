use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tempfile::TempDir;
use tokio::process::Command;
use tonearm_cast::{Result, SegmentKind, VideoMode};
use tonearm_core::tokens::Rgba;

use super::{BATCH_SIZE, Display, Glow, Quality, SEGMENT_MS, Stream, dash};

#[derive(Clone, Debug)]
pub(super) enum Backend {
    Software,
    Vaapi(PathBuf),
    Nvenc,
}

impl Backend {
    pub(super) fn hardware() -> Vec<Self> {
        let mut options = Vec::new();
        // A GPU selected by Docker need not be numbered zero on the host.
        if Path::new("/dev/nvidiactl").exists() || Path::new("/dev/nvidia0").exists() {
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

    fn configure(&self, cmd: &mut Command, settings: Display, ambient: bool) {
        let uhd = settings.quality == Quality::UltraHd60;
        let hevc = settings.fragmented()
            || settings
                .upnp
                .and_then(|o| o.delivery)
                .is_some_and(tonearm_cast::upnp::Delivery::hevc);
        match self {
            Self::Software if settings.fragmented() => cmd.args([
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-x265-params",
                "pools=6:frame-threads=2:scenecut=0:open-gop=0:repeat-headers=0:aq-mode=3:level-idc=5.1:high-tier=0",
            ]),
            Self::Software if hevc => cmd.args([
                "-c:v",
                "libx265",
                "-preset",
                "ultrafast",
                "-x265-params",
                "pools=4:frame-threads=2:scenecut=0:open-gop=0:repeat-headers=1:aq-mode=3",
            ]),
            Self::Software => cmd.args([
                "-c:v",
                "libx264",
                "-preset",
                if uhd && !hevc {
                    "superfast"
                } else {
                    "veryfast"
                },
                "-threads:v",
                if uhd && !hevc { "6" } else { "3" },
                "-sc_threshold",
                "0",
                "-aq-mode",
                "3",
            ]),
            Self::Nvenc => cmd.args([
                "-c:v",
                if hevc { "hevc_nvenc" } else { "h264_nvenc" },
                "-preset",
                "p3",
                "-spatial-aq",
                "1",
                "-no-scenecut",
                "1",
                "-forced-idr",
                "1",
            ]),
            Self::Vaapi(_) => cmd.args(["-c:v", if hevc { "hevc_vaapi" } else { "h264_vaapi" }]),
        };
        if matches!(self, Self::Nvenc) && !uhd && ambient && settings.glow != Glow::Off {
            // Tiny opacity changes across the textured ambient halo otherwise
            // make NVENC spend entire segments coding near-lossless grain.
            // Leave the selected bitrate available for motion and detail.
            cmd.args(["-qmin:v", if hevc { "14" } else { "10" }]);
        } else if !uhd && !ambient && settings.mode == VideoMode::Visualizer {
            // Lines that move across the whole panel use up Maximum in the
            // same way, and some receivers can't keep up with that much data.
            match self {
                Self::Nvenc => cmd.args(["-qmin:v", if hevc { "16" } else { "12" }]),
                Self::Software if !hevc => cmd.args(["-qmin:v", "12"]),
                _ => cmd,
            };
        }
        if settings.fragmented() {
            cmd.args(["-tag:v", "hev1", "-profile:v", "main"]);
            if !matches!(self, Self::Software) {
                cmd.args(["-level:v", "5.1", "-tier:v", "main"]);
            }
        } else if uhd && !hevc {
            cmd.args(["-profile:v", "high", "-level:v", "5.2"]);
        }
    }
}

fn color(c: Rgba) -> String {
    format!("0x{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// Per-frame decay and smoothing of the halo.
fn envelope(glow: Glow, fps: u32) -> (f32, u32) {
    match (glow, fps) {
        (Glow::Lively, 60) => (0.82, 2),
        (Glow::Lively, _) => (0.67, 1),
        (_, 60) => (0.88, 6),
        (_, _) => (0.77, 3),
    }
}

// Ambient sound brings its own opacity as a third input channel (see
// `ambient_glow`), held for each video frame. Read it with the same meter as
// music, at full scale, so it lands on the same frames.
fn ambient_glow_source(stream: &Stream, lead: u64) -> String {
    let (_, _, fps) = stream.settings.quality.dimensions();
    let (_, side) = stream
        .assets
        .glow_area(stream.settings.quality.dimensions().0);
    let samples = 48_000 / u64::from(fps);
    let skip = lead % samples;
    let warmup = lead / samples;
    format!(
        "[0:a:0]asplit[keep][meter];\
        [meter]pan=mono|c0=c2,atrim=start_sample={skip},asetpts=N/SR/TB,apad=pad_len={samples},\
        showvolume=r={fps}:w=256:h=4:b=0:f=0:t=0:v=0:m=p:p=1:ds=lin:c=0xffffffff,\
        scale=1:1:flags=area,format=gray,trim=start_frame={warmup},\
        setpts=PTS-STARTPTS,scale={side}:{side}:flags=neighbor,setsar=1[mask];\
        [keep]pan=stereo|c0=c0|c1=c1,"
    )
}

fn ambient_glow_filter(stream: &Stream, frames: u64, out: &str) -> String {
    let (width, _, _) = stream.settings.quality.dimensions();
    let (x, side) = stream.assets.glow_area(width);
    format!(
        ",anull[program];\
        [2:v]scale={side}:{side}:out_color_matrix=bt709:out_range=tv,format=yuva420p,\
        loop=loop=-1:size=1:start=0,trim=end_frame={frames},setpts=N[bright];\
        [bright][mask]alphamerge[halo];[room][halo]overlay={x}:0[{out}];[program]anull"
    )
}

// Two stills contain the resting and fully lit sleeve. Use the area of a
// white RMS meter as a one-pixel opacity signal. Only the small halo region
// needs compositing, with no live blur or per-frame artwork scaling.
fn glow_filter(stream: &Stream, frames: u64, lead: u64, out: &str) -> String {
    let (width, _, fps) = stream.settings.quality.dimensions();
    let (x, side) = stream.assets.glow_area(width);
    let (decay, smooth) = envelope(stream.settings.glow, fps);
    // Warm up the envelope from preceding samples on seeks and batch
    // boundaries. Keep only complete video frames before the cut.
    let samples = 48_000 / u64::from(fps);
    let skip = lead % samples;
    let warmup = lead / samples;
    format!(
        ",asplit[program][level];\
        [level]atrim=start_sample={skip},asetpts=N/SR/TB,apad=pad_len={samples},\
        pan=mono|c0=0.5*c0+0.5*c1,lowpass=f=150:p=2:mix=0.8,volume=3.5,\
        showvolume=r={fps}:w=256:h=4:b=0:f={decay}:t=0:v=0:m=r:p=1:c=0xffffffff,\
        scale=1:1:flags=area,format=gray,tmix=frames={smooth},trim=start_frame={warmup},\
        setpts=PTS-STARTPTS,scale={side}:{side}:flags=neighbor,setsar=1[mask];\
        [2:v]scale={side}:{side}:out_color_matrix=bt709:out_range=tv,format=yuva420p,\
        loop=loop=-1:size=1:start=0,trim=end_frame={frames},setpts=N[bright];\
        [bright][mask]alphamerge[halo];[room][halo]overlay={x}:0[{out}];[program]anull"
    )
}

// Ambient sound's moving cover goes over the lit sleeve: the halo's patch
// repaints the still cover. Pick the loop up where this batch starts, and
// round its corners as the still's.
fn moving_cover(stream: &Stream, input: usize, start: u64, frames: u64) -> String {
    use super::moving_cover::{LOOP_FPS, LOOP_FRAMES};
    let (w, h, fps) = stream.settings.quality.dimensions();
    let (x, y, size, _) = stream.assets.cover_area(w);
    let first = start * u64::from(LOOP_FPS) / 1000 % LOOP_FRAMES;
    let count = (frames * u64::from(LOOP_FPS)).div_ceil(u64::from(fps)) + 1;
    if stream.assets.screen {
        // The picture starts to move without a jump: the still one fades into it.
        let fade = if stream
            .moved
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            ""
        } else {
            ",format=yuva420p,fade=t=in:d=2:alpha=1"
        };
        return format!(
            "[{input}:v]trim=start_frame={first}:end_frame={},setpts=N/{LOOP_FPS}/TB,scale={w}:{h}{fade}[moving];\
            [under][moving]overlay=0:0:eof_action=repeat[base];",
            first + count
        );
    }
    let corners = input + 1;
    format!(
        "[{input}:v]trim=start_frame={first}:end_frame={},setpts=N/{LOOP_FPS}/TB,scale={size}:{size},format=yuva444p[moving];\
        [{corners}:v]format=gray,scale={size}:{size}:flags=neighbor,loop=loop=-1:size=1:start=0,trim=end_frame={count},setpts=N/{LOOP_FPS}/TB[corners];\
        [moving][corners]alphamerge[cover];[under][cover]overlay={x}:{y}:eof_action=repeat[base];",
        first + count
    )
}

// The only interpolated filter values are server constants and numbers.
// Tags and lyrics are rendered from a separate, escaped subtitle file.
fn filters(
    stream: &Stream,
    start: u64,
    length: u64,
    preroll: u64,
    backend: &Backend,
    moving: bool,
) -> String {
    use std::fmt::Write as _;
    let (w, h, fps) = stream.settings.quality.dimensions();
    // Round up the last video frame. FFmpeg's output -t rounds to the
    // nearest frame and can silently omit a short final HLS segment.
    let frames = (length * u64::from(fps)).div_ceil(1000);
    let samples = (preroll + length) * 48;
    let lead = preroll * 48;
    // Scale the still once, before looping it. This also handles a CPU
    // fallback after a 4K scene has already been painted for the GPU.
    let glow = stream.settings.glow != Glow::Off;
    let ambient = glow && matches!(stream.input, super::Input::Ambient(_));
    let under = if moving { "under" } else { "base" };
    let base = if glow { "room" } else { under };
    let audio = if ambient {
        ambient_glow_source(stream, lead)
    } else {
        "[0:a:0]".into()
    };
    let mut graph = if moving {
        moving_cover(stream, if glow { 3 } else { 2 }, start, frames)
    } else {
        String::new()
    };
    let _ = write!(
        graph,
        "[1:v]scale={w}:{h}:out_color_matrix=bt709:out_range=tv,format=yuv420p,loop=loop=-1:size=1:start=0,trim=end_frame={frames},setpts=N[{base}];\
        {audio}aresample=48000,aformat=channel_layouts=stereo,apad=pad_dur=0.1,atrim=end_sample={samples},asetpts=N/SR/TB-{lead}"
    );
    if ambient {
        graph.push_str(&ambient_glow_filter(stream, frames, under));
    } else if glow {
        graph.push_str(&glow_filter(stream, frames, lead, under));
    }
    if painted(stream).is_some() {
        let inputs = 2 + usize::from(glow) + if moving { 2 } else { 0 };
        let [x, y, width, height] = super::panel::AREA.map(|v| v * w / 1280);
        let _ = write!(
            graph,
            "[audio];[{inputs}:v]scale={width}:{height}:out_color_matrix=bt709:out_range=tv,format=yuva420p,setpts=N[panel];\
            [base][panel]overlay={x}:{y}:eof_action=repeat"
        );
    } else if stream.settings.mode == VideoMode::Visualizer {
        // Paint the gaps and reflection at four pixels per band. Only
        // widen the 72 bars once their alpha is ready, keeping the full
        // vertical resolution without processing 4K-wide RGBA surfaces.
        let width = w / 160 * 72;
        let height = h * 2 / 5;
        let reflection = height / 4;
        let _ = write!(
            graph,
            ",asplit=2[audio][fft];[fft]atrim=start_sample={lead},asetpts=N/SR/TB,pan=mono|c0=0.5*c0+0.5*c1,volume=0.12,\
            showfreqs=s=72x{height}:rate={fps}:mode=bar:fscale=log:ascale=log:win_size=2048:overlap=0.8:averaging=3:colors={},\
            scale=288:{height}:flags=neighbor,format=rgba,drawgrid=w=4:h=ih:t=1:color=black@0:replace=1,split[columns][reflection];\
            [columns]scale={width}:{height}:flags=neighbor,format=yuva420p[bars];\
            [reflection]vflip,scale=288:{reflection},format=rgba,colorchannelmixer=aa=0.24,scale={width}:{reflection}:flags=neighbor,format=yuva420p[mirror];\
            [base][bars]overlay={}:{}:eof_action=repeat[top];[top][mirror]overlay={}:{}:eof_action=repeat",
            color(stream.assets.accent),
            w * 6 / 13,
            h / 6,
            w * 6 / 13,
            h * 17 / 30 + 4
        );
    } else {
        graph.push_str("[audio];[base]null");
    }
    // showfreqs can finish a window one frame past the main input. Trim
    // the composite too so a segment cannot overlap the next batch.
    let _ = write!(
        graph,
        ",trim=end_frame={frames},setparams=range=tv:color_primaries=bt709:color_trc=bt709:colorspace=bt709,\
        setpts=PTS+{start}/1000/TB,ass=filename=room.ass,setpts=PTS-STARTPTS"
    );
    if matches!(backend, Backend::Vaapi(_)) {
        graph.push_str(",format=nv12,hwupload");
    }
    graph.push_str("[video]");
    graph
}

/// The style painted in `panel`, when the visualizer shows one.
fn painted(stream: &Stream) -> Option<super::Style> {
    let style = stream.settings.visualizer;
    (stream.settings.mode == VideoMode::Visualizer && style != super::Style::Bars).then_some(style)
}

/// Adds the painted visualizer as the last input. The task serves its one reader.
async fn panel_input(
    cmd: &mut Command,
    stream: &Stream,
    start: u64,
    length: u64,
) -> io::Result<Option<tokio::task::JoinHandle<()>>> {
    let Some(style) = painted(stream) else {
        return Ok(None);
    };
    let (screen, _, fps) = stream.settings.quality.dimensions();
    let (width, height) = super::panel::size(screen);
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    cmd.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{width}x{height}"))
        .args(["-framerate", &fps.to_string(), "-i"])
        .arg(format!("tcp://{}", listener.local_addr()?));
    let span = super::panel::Span {
        start_ms: start,
        frames: (length * u64::from(fps)).div_ceil(1000),
        fps,
        screen,
        accent: stream.assets.accent,
    };
    let input = stream.input.clone();
    Ok(Some(tokio::spawn(async move {
        let Ok((socket, _)) = listener.accept().await else {
            return;
        };
        drop(listener);
        let Ok(mut socket) = socket.into_std() else {
            return;
        };
        // It ends when the encoder has every frame, or closes its side.
        let painted = tokio::task::spawn_blocking(move || {
            socket.set_nonblocking(false)?;
            super::panel::run(&input, style, &span, &mut socket)
        });
        if let Ok(Err(error)) = painted.await {
            tracing::debug!(%error, "Visualizer painting stopped");
        }
    })))
}

#[derive(Debug)]
pub(super) struct Batch {
    painter: Option<tokio::task::JoinHandle<()>>,
    first: u64,
    next: u64,
    dash: bool,
    worker: tokio::task::JoinHandle<io::Result<std::process::ExitStatus>>,
    // A separate directory per encoder prevents stale reads after a seek.
    dir: TempDir,
}

impl Drop for Batch {
    fn drop(&mut self) {
        // Aborting drops the kill_on_drop child, even on a cancelled request.
        self.worker.abort();
        // Until the encoder connects; after that the closed socket ends it.
        if let Some(painter) = &self.painter {
            painter.abort();
        }
    }
}

impl Batch {
    fn file(&self, index: u64, kind: SegmentKind) -> Option<PathBuf> {
        if self.dash {
            let number = index.checked_sub(self.first)? + 1;
            let id = u8::from(kind == SegmentKind::Audio);
            Some(self.dir.path().join(format!("{id}-{number}.m4s")))
        } else {
            Some(self.dir.path().join(format!("{index}.ts")))
        }
    }

    pub(super) async fn ready(&self, index: u64, kind: SegmentKind) -> bool {
        if let Some(file) = self.file(index, kind) {
            return tokio::fs::try_exists(file).await.unwrap_or(false);
        }
        false
    }

    pub(super) fn end(&self) -> u64 {
        self.first
            + if self.dash {
                BATCH_SIZE * 2
            } else {
                BATCH_SIZE
            }
    }

    pub(super) async fn contains(&self, index: u64, kind: SegmentKind) -> bool {
        // HLS receivers can request adjacent segments in parallel too. A
        // request for 2 arriving before 1 must not throw away the encoder.
        (self.first..self.end()).contains(&index)
            && (index <= self.next + 1 || self.ready(index, kind).await)
    }

    pub(super) fn can_prefetch(&self, index: u64, segments: u64) -> bool {
        // Leave the two split-track slots to DASH/fMP4. For muxed streams,
        // use the last two requests to hide the next FFmpeg start. Never
        // run two encoders or follow a paused receiver indefinitely.
        !self.dash && self.end() < segments && index + 2 >= self.end() && self.worker.is_finished()
    }

    pub(super) async fn presentation(
        &self,
        settings: Display,
        duration_ms: u64,
    ) -> Result<dash::Presentation> {
        dash::Presentation::load(self.dir.path(), settings, duration_ms).await
    }

    fn output(cmd: &mut Command, dir: &Path, first: u64, dash: bool) {
        if dash {
            dash::configure(cmd, dir, first);
        } else {
            cmd.arg("-start_number")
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
                .arg(dir.join("%d.ts"))
                .args(["-f", "hls"])
                .arg(dir.join("batch.m3u8"));
        }
    }

    pub(super) async fn start(stream: &Stream, backend: &Backend, first: u64) -> io::Result<Self> {
        let dir = tempfile::tempdir()?;
        let quality = stream.settings.quality;
        let (_, _, fps) = quality.dimensions();
        let segment_ms = stream.settings.segment_ms();
        let start = first * segment_ms;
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
                if quality == Quality::UltraHd60 {
                    "4"
                } else {
                    "2"
                },
            ]);
        if let Backend::Vaapi(node) = backend {
            cmd.arg("-vaapi_device").arg(node);
        }
        // Ambient sound is generated as the encoder reads it.
        let source = ambient_source(stream, start - preroll, length + preroll).await?;
        audio_input(
            &mut cmd,
            stream,
            start - preroll,
            source.as_ref().map(super::ambient_glow::Source::channels),
        );
        let framerate = fps.to_string();
        let moving = video_inputs(&mut cmd, stream, &framerate);
        let painter = panel_input(&mut cmd, stream, start, length).await?;
        cmd.arg("-filter_complex")
            .arg(filters(stream, start, length, preroll, backend, moving))
            .args(["-map", "[video]", "-map", "[audio]"]);
        backend.configure(&mut cmd, stream.settings, source.is_some());
        let rate = quality.bitrate_kbps(stream.settings.bitrate);
        let dash = stream.settings.fragmented();
        // HEVC Main tier level 5.1 has a smaller CPB than the 2s AVC buffer.
        let buffer = if dash {
            (rate * 2).min(40_000)
        } else {
            rate * 2
        };
        // FFmpeg 7's loop filter can leave the frame rate unspecified, so
        // HLS otherwise defaults to 25 fps even with a 60 Hz input clock.
        // Count frames to keep IDRs aligned without rounding timestamps.
        let gop = u64::from(fps) * segment_ms / 1000;
        cmd.arg("-r:v")
            .arg(framerate)
            .arg("-g")
            .arg(gop.to_string())
            .args(["-bf", "0", "-force_key_frames"])
            .arg(format!("expr:gte(n,n_forced*{gop})"))
            .arg("-b:v")
            .arg(format!("{rate}k"))
            .arg("-maxrate")
            .arg(format!("{rate}k"))
            .arg("-bufsize")
            .arg(format!("{buffer}k"))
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
            .arg(format!("{start}ms"));
        Self::output(&mut cmd, dir.path(), first, dash);
        let mut child = spawn_monitored(cmd, stream)?;
        if let Some(source) = source {
            let input = child
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("Missing ambient input."))?;
            tokio::spawn(feed(input, source));
        }
        // Reap the process when a batch finishes, even if the TV is paused.
        let worker = tokio::spawn(async move { child.wait().await });
        Ok(Self {
            painter,
            first,
            next: first,
            dash,
            worker,
            dir,
        })
    }

    pub(super) async fn stop(&mut self) {
        self.worker.abort();
        let _ = (&mut self.worker).await;
    }

    pub(super) async fn read(&mut self, index: u64, kind: SegmentKind) -> Result<Vec<u8>> {
        let file = self.file(index, kind).ok_or("Outside this Cast batch.")?;
        loop {
            let finished = self.worker.is_finished();
            // Both muxers publish closed fragments by atomic rename.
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

/// Adds the still scene, the lit sleeve and, once ready, the moving cover.
/// Returns whether the moving cover is among them.
fn video_inputs(cmd: &mut Command, stream: &Stream, framerate: &str) -> bool {
    cmd.args(["-framerate", framerate, "-i", "room.ppm"]);
    if stream.settings.glow != Glow::Off {
        cmd.args(["-framerate", framerate, "-i", "glow.ppm"]);
    }
    // Until the moving cover is ready, a batch shows the still one.
    let cover = stream.cover.as_ref().and_then(|c| c.ready());
    if let Some(cover) = cover {
        cmd.args(["-stream_loop", "-1", "-i"]).arg(cover.path());
        if !stream.assets.screen {
            cmd.arg("-i").arg(cover.corners());
        }
    }
    cover.is_some()
}

/// Writes the halo's opacity track for an ambient batch; see `ambient_glow`.
async fn ambient_source(
    stream: &Stream,
    begin: u64,
    ms: u64,
) -> io::Result<Option<super::ambient_glow::Source>> {
    let super::Input::Ambient(mix) = &stream.input else {
        return Ok(None);
    };
    let (_, _, fps) = stream.settings.quality.dimensions();
    let halo =
        (stream.settings.glow != Glow::Off).then(|| (fps, envelope(stream.settings.glow, fps).0));
    let mix = mix.clone();
    tokio::task::spawn_blocking(move || super::ambient_glow::Source::new(&mix, begin, ms, halo))
        .await
        .map_err(io::Error::other)?
        .map(Some)
}

fn audio_input(cmd: &mut Command, stream: &Stream, offset: u64, channels: Option<u8>) {
    match &stream.input {
        super::Input::File(path) => {
            cmd.arg("-ss")
                .arg(format!("{offset}ms"))
                .arg("-i")
                .arg(path);
        }
        super::Input::Ambient(_) => {
            cmd.stdin(Stdio::piped())
                .args(["-f", "s16le", "-ar", "48000", "-ac"])
                .arg(channels.unwrap_or(2).to_string())
                .args(["-i", "pipe:0"]);
        }
    }
}

// Generate only this batch and its encoder preroll. Closing the pipe stops
// generation on a seek, a failed encoder or a released grant.
async fn feed(
    mut input: tokio::process::ChildStdin,
    mut source: super::ambient_glow::Source,
) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;
    loop {
        let (next, data) = tokio::task::spawn_blocking(move || {
            let data = source.read()?;
            Ok::<_, io::Error>((source, data))
        })
        .await
        .map_err(io::Error::other)??;
        if data.is_empty() {
            return Ok(());
        }
        source = next;
        input.write_all(&data).await?;
    }
}

fn spawn_monitored(mut cmd: Command, stream: &Stream) -> io::Result<tokio::process::Child> {
    if stream.trace.is_some() {
        cmd.args(["-progress", "pipe:1", "-nostats"])
            .stdout(Stdio::piped());
    }
    let mut child = cmd.spawn()?;
    if let (Some(trace), Some(pipe)) = (stream.trace.clone(), child.stdout.take()) {
        tokio::spawn(async move {
            use tokio::io::AsyncBufReadExt;
            let mut lines = tokio::io::BufReader::new(pipe).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(speed) = line
                    .strip_prefix("speed=")
                    .and_then(|v| v.trim().strip_suffix('x'))
                    .and_then(|v| v.parse::<f64>().ok())
                    && speed.is_finite()
                {
                    #[allow(clippy::cast_possible_truncation)]
                    trace.record(
                        tonearm_core::diagnostics::Metric::EncoderPermille,
                        (speed * 1000.).round() as i64,
                    );
                }
            }
        });
    }
    Ok(child)
}
