//! The visualizer styles of the apps, drawn for the TV.
//!
//! The track's samples are measured as the apps measure them (bands, meters,
//! scope) and every video frame is painted here. `FFmpeg` reads the frames from
//! a loopback socket: its standard input may already carry ambient sound.
//! The classic bars stay an `FFmpeg` filter, see `encoder`.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    // Coordinates.
    clippy::many_single_char_names
)]

use std::collections::VecDeque;
use std::f32::consts::{PI, SQRT_2, TAU};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{channel, sync_channel};

use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex32};
use resvg::tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LinearGradient, Paint, Path, PathBuilder, Pixmap,
    Point, Rect, SpreadMode, Stroke, Transform,
};
use tonearm_core::tokens::{COLOR_TEXT_PRIMARY, Rgba};

use super::{Input, Style};

/// Left, top, width and height on a 1280 by 720 screen.
pub(super) const AREA: [u32; 4] = [590, 116, 576, 368];
const RATE: u32 = 48_000;
const BANDS: usize = 64;
const FLOOR_DB: f32 = -90.0;
const FFT: usize = 4096;
/// How much of the past the spectrogram shows.
const HISTORY_SECONDS: u64 = 8;
const SEGMENTS: f32 = 24.0;

/// The panel's pixel size: painted at most for 1080p and enlarged for 4K.
pub(super) fn size(screen: u32) -> (u32, u32) {
    let screen = screen.min(1920);
    (AREA[2] * screen / 1280, AREA[3] * screen / 1280)
}

/// The sound before a batch that its first frame still shows.
fn warm_ms(style: Style) -> u64 {
    if style == Style::Spectrogram {
        HISTORY_SECONDS * 1000
    } else {
        2000
    }
}

/// 48 kHz 16-bit stereo from the track; stops its decoder when dropped.
enum Samples {
    File(Child),
    Ambient(Box<super::ambient_glow::Source>, Vec<u8>),
}

impl Samples {
    fn open(input: &Input, begin_ms: u64, ms: u64) -> io::Result<Self> {
        Ok(match input {
            Input::File(path) => Self::File(decoder(path, begin_ms, ms)?),
            Input::Ambient(mix) => Self::Ambient(
                Box::new(super::ambient_glow::Source::new(mix, begin_ms, ms, None)?),
                Vec::new(),
            ),
        })
    }

    /// Fills `out`, with silence after the end of the track.
    fn read(&mut self, out: &mut [u8]) -> io::Result<()> {
        let mut filled = 0;
        while filled < out.len() {
            let n = match self {
                Self::File(child) => match child.stdout.as_mut() {
                    Some(pipe) => pipe.read(&mut out[filled..])?,
                    None => 0,
                },
                Self::Ambient(source, rest) => {
                    if rest.is_empty() {
                        *rest = source.read()?;
                    }
                    let n = rest.len().min(out.len() - filled);
                    out[filled..filled + n].copy_from_slice(&rest[..n]);
                    rest.drain(..n);
                    n
                }
            };
            if n == 0 {
                out[filled..].fill(0);
                break;
            }
            filled += n;
        }
        Ok(())
    }
}

impl Drop for Samples {
    fn drop(&mut self) {
        if let Self::File(child) = self {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn decoder(path: &PathBuf, begin_ms: u64, ms: u64) -> io::Result<Child> {
    Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-ss"])
        .arg(format!("{begin_ms}ms"))
        .arg("-i")
        .arg(path)
        .args(["-map", "0:a:0", "-t"])
        .arg(format!("{ms}ms"))
        .args(["-ac", "2", "-ar", "48000", "-f", "s16le", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

/// 64 logarithmic bands from 20 Hz to 20 kHz, as `tonearm_engine::analysis` has them.
struct Spectrum {
    fft: Arc<dyn RealToComplex<f32>>,
    hann: Vec<f32>,
    input: Vec<f32>,
    output: Vec<Complex32>,
    bins: [(usize, usize); BANDS],
}

impl Spectrum {
    fn new() -> Self {
        let fft = RealFftPlanner::new().plan_fft_forward(FFT);
        let edge = |i: usize| {
            let hz = 20.0 * 1000_f32.powf(i as f32 / BANDS as f32);
            (hz * FFT as f32 / RATE as f32).round() as usize
        };
        Self {
            hann: (0..FFT)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / FFT as f32).cos())
                .collect(),
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            fft,
            bins: std::array::from_fn(|i| {
                let first = edge(i).clamp(1, FFT / 2);
                (first, edge(i + 1).clamp(first + 1, FFT / 2 + 1))
            }),
        }
    }

    /// Each band's level, 0 at -90 dB and 1 at full scale.
    fn bands(&mut self, sound: &[Vec<f32>; 2]) -> [f32; BANDS] {
        let mut powers = [0.0_f32; BANDS];
        for channel in sound {
            let recent = &channel[channel.len() - FFT..];
            for ((out, x), k) in self.input.iter_mut().zip(recent).zip(&self.hann) {
                *out = x * k;
            }
            if self.fft.process(&mut self.input, &mut self.output).is_err() {
                continue;
            }
            for (power, &(first, end)) in powers.iter_mut().zip(&self.bins) {
                for bin in &self.output[first..end] {
                    *power = power.max(bin.norm_sqr());
                }
            }
        }
        let scale = (4.0 / FFT as f32).powi(2);
        powers.map(|p| {
            let db = (10.0 * (p * scale).max(1e-9).log10()).clamp(FLOOR_DB, 0.0);
            1.0 - db / FLOOR_DB
        })
    }
}

fn db(linear: f32) -> f32 {
    (20.0 * linear.max(1e-6).log10()).max(-120.0)
}

/// The musical range from -20 to 0 dB gets half the width, as in the apps.
pub(super) fn meter_scale(db: f32) -> f32 {
    if db <= -60.0 {
        0.0
    } else if db <= -20.0 {
        (db + 60.0) / 80.0
    } else {
        (0.5 + (db + 20.0) / 40.0).min(1.0)
    }
}

/// The angle of a VU needle, in radians clockwise from the right. 0 VU is -18 dBFS.
fn needle_angle(vu_db: f32) -> f32 {
    PI * (1.2 + 0.6 * ((vu_db + 38.0) / 23.0).clamp(0.0, 1.0))
}

/// The centre and radius of each VU dial, on the panel's 576 by 368 grid.
const DIALS: [[f32; 3]; 2] = [[141.0, 224.0, 128.0], [435.0, 224.0, 128.0]];
/// The meter bars: left edge, width, height, and both tops.
const METERS: [f32; 5] = [28.0, 536.0, 34.0, 138.0, 188.0];

/// Words and numbers beside a style, drawn with the scene's other text:
/// x and y on the panel, alignment as in ASS, and the text.
pub(super) fn labels(style: Style) -> Vec<(f32, f32, u8, &'static str)> {
    match style {
        Style::MeterBars => {
            let [x, width, height, left, right] = METERS;
            let mut out = vec![
                (10.0, left + height / 2.0, 5, "L"),
                (10.0, right + height / 2.0, 5, "R"),
            ];
            for (db, text) in [
                (-40.0, "−40"),
                (-20.0, "−20"),
                (-10.0, "−10"),
                (-3.0, "−3"),
                (0.0, "0"),
            ] {
                out.push((x + width * meter_scale(db), right + height + 20.0, 5, text));
            }
            out
        }
        Style::Needles => DIALS
            .iter()
            .zip(["L · VU", "R · VU"])
            .map(|([x, ..], text)| (*x, 292.0, 5, text))
            .collect(),
        Style::Stereo => vec![(298.0, 14.0, 4, "M"), (456.0, 172.0, 5, "S")],
        _ => Vec::new(),
    }
}

fn paint(c: Rgba, alpha: f32) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(shade(c, alpha));
    paint
}

fn shade(c: Rgba, alpha: f32) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

fn gradient(from: (f32, f32), to: (f32, f32), c: Rgba, alphas: [f32; 2]) -> Paint<'static> {
    let mut out = paint(c, alphas[1]);
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(from.0, from.1),
        Point::from_xy(to.0, to.1),
        vec![
            GradientStop::new(0.0, shade(c, alphas[0])),
            GradientStop::new(1.0, shade(c, alphas[1])),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        out.shader = shader;
    }
    out
}

fn pill(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    let r = h.min(w) / 2.0;
    let mut b = PathBuilder::new();
    b.push_circle(x + r, y + r, r);
    b.push_circle(x + w - r, y + r, r);
    b.push_rect(Rect::from_xywh(x + r, y, (w - 2.0 * r).max(0.01), h)?);
    b.finish()
}

/// 255 / alpha in 16.16 fixed point: dividing every translucent pixel took longer than painting.
const STRAIGHT: [u32; 256] = {
    let mut out = [0; 256];
    let mut a = 1;
    while a < 256 {
        out[a] = (255 << 16) / a as u32;
        a += 1;
    }
    out
};

/// What one frame shows.
#[derive(Clone)]
struct Moment {
    fps: u32,
    /// The latest samples of each channel, at least `FFT` of them.
    sound: [Vec<f32>; 2],
    smoothed: [f32; BANDS],
    peaks: [f32; BANDS / 2],
    hold: [(f32, f32); 2],
    vu: [f32; 2],
    levels: [f32; 2],
    /// One set of bands per frame, the newest last.
    past: VecDeque<[u8; BANDS]>,
    /// Frames measured since the start of the track.
    frame: u64,
}

impl Moment {
    fn new(fps: u32, frame: u64) -> Self {
        Self {
            fps,
            sound: [vec![0.0; FFT], vec![0.0; FFT]],
            smoothed: [0.0; BANDS],
            peaks: [0.0; BANDS / 2],
            hold: [(-120.0, 0.0); 2],
            vu: [0.0; 2],
            levels: [-120.0; 2],
            past: VecDeque::new(),
            frame,
        }
    }
}

/// Measures the sound frame by frame. Its state after the warm-up matches the previous batch's.
struct Listener {
    style: Style,
    spectrum: Spectrum,
    now: Moment,
}

impl Listener {
    fn new(style: Style, fps: u32, frame: u64) -> Self {
        Self {
            style,
            spectrum: Spectrum::new(),
            now: Moment::new(fps, frame),
        }
    }

    /// Takes in one video frame of sound.
    fn listen(&mut self, pcm: &[u8]) {
        let dt = 1.0 / self.now.fps as f32;
        let frames = pcm.as_chunks::<4>().0;
        for (c, channel) in self.now.sound.iter_mut().enumerate() {
            channel.extend(
                frames
                    .iter()
                    .map(|s| f32::from(i16::from_le_bytes([s[c * 2], s[c * 2 + 1]])) / 32_768.0),
            );
            channel.drain(..channel.len() - FFT);
            let recent = &channel[FFT - frames.len().min(FFT)..];
            let peak = db(recent.iter().fold(0.0_f32, |m, x| m.max(x.abs())));
            let rms =
                (recent.iter().map(|x| x * x).sum::<f32>() / recent.len().max(1) as f32).sqrt();
            self.now.levels[c] = peak;
            let (hold, since) = &mut self.now.hold[c];
            if peak >= *hold {
                (*hold, *since) = (peak, 0.0);
            } else {
                *since += dt;
                if *since > 1.5 {
                    *hold = (*hold - 20.0 * dt).max(peak);
                }
            }
            // A VU meter reaches 99% of a step in 300 ms.
            self.now.vu[c] += (rms - self.now.vu[c]) * (1.0 - (-dt * 4.605 / 0.3).exp());
        }
        self.now.frame += 1;
        if matches!(
            self.style,
            Style::Curve | Style::Segments | Style::Spectrogram
        ) {
            let now = self.spectrum.bands(&self.now.sound);
            // Bars fall by 60 dB per second and rise at once.
            for (value, now) in self.now.smoothed.iter_mut().zip(now) {
                *value = now.max(*value + 60.0 / FLOOR_DB * dt);
            }
            for (i, peak) in self.now.peaks.iter_mut().enumerate() {
                let lit = self.now.smoothed[i * 2].max(self.now.smoothed[i * 2 + 1]);
                *peak = (*peak - 9.0 / SEGMENTS * dt).max(lit);
            }
            if self.style == Style::Spectrogram {
                self.now.past.push_back(now.map(|v| (v * 255.0) as u8));
                let keep = HISTORY_SECONDS as usize * self.now.fps as usize + 1;
                while self.now.past.len() > keep {
                    self.now.past.pop_front();
                }
            }
        }
    }
}

/// Paints moments, each on its own, so several painters can share a batch.
struct Painter {
    style: Style,
    accent: Rgba,
    canvas: Pixmap,
    now: Moment,
}

impl Painter {
    /// Paints the current frame as RGBA with straight alpha.
    fn paint(&mut self) -> &[u8] {
        if self.style == Style::Spectrogram {
            self.spectrogram();
            return self.canvas.data();
        }
        self.canvas.fill(Color::TRANSPARENT);
        match self.style {
            Style::Curve => self.curve(),
            Style::Segments => self.segments(),
            Style::MeterBars => self.meters(),
            Style::Needles => self.needles(),
            Style::Waveform => self.waveform(),
            Style::Stereo => self.stereo(),
            Style::Bars | Style::Spectrogram => {}
        }
        for p in self.canvas.data_mut().as_chunks_mut::<4>().0 {
            let a = p[3];
            if a != 0 && a != 255 {
                let scale = STRAIGHT[usize::from(a)];
                for c in &mut p[..3] {
                    *c = ((u32::from(*c) * scale + 0x8000) >> 16).min(255) as u8;
                }
            }
        }
        self.canvas.data()
    }

    fn grid(&self) -> Transform {
        let scale = self.canvas.width() as f32 / AREA[2] as f32;
        Transform::from_scale(scale, scale)
    }

    fn fill(&mut self, path: Option<Path>, paint: &Paint) {
        let grid = self.grid();
        if let Some(path) = path {
            self.canvas
                .fill_path(&path, paint, FillRule::Winding, grid, None);
        }
    }

    fn stroke(&mut self, path: Option<Path>, paint: &Paint, width: f32) {
        let grid = self.grid();
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        if let Some(path) = path {
            self.canvas.stroke_path(&path, paint, &stroke, grid, None);
        }
    }

    fn line(&mut self, from: (f32, f32), to: (f32, f32), paint: &Paint, width: f32) {
        let mut b = PathBuilder::new();
        b.move_to(from.0, from.1);
        b.line_to(to.0, to.1);
        self.stroke(b.finish(), paint, width);
    }

    fn curve(&mut self) {
        let (w, h) = (AREA[2] as f32, AREA[3] as f32);
        let hairline = paint(COLOR_TEXT_PRIMARY, 0.1);
        for y in [0.25, 0.5, 0.75] {
            self.line((0.0, h * y), (w, h * y), &hairline, 1.0);
        }
        let u = self.now.smoothed;
        let point = |i: usize| {
            (
                i as f32 / (BANDS - 1) as f32 * w,
                h - 2.0 - u[i] * (h - 10.0),
            )
        };
        let trace = |b: &mut PathBuilder| {
            let (x, y) = point(0);
            b.move_to(x, y);
            for i in 1..BANDS {
                let ((px, py), (x, y)) = (point(i - 1), point(i));
                b.quad_to(px, py, f32::midpoint(px, x), f32::midpoint(py, y));
            }
            let (x, y) = point(BANDS - 1);
            b.line_to(x, y);
        };
        let mut area = PathBuilder::new();
        trace(&mut area);
        area.line_to(w, h);
        area.line_to(0.0, h);
        area.close();
        let light = gradient((0.0, 0.0), (0.0, h), self.accent, [0.5, 0.03]);
        self.fill(area.finish(), &light);
        for (width, alpha) in [(9.0, 0.12), (3.0, 1.0)] {
            let mut line = PathBuilder::new();
            trace(&mut line);
            self.stroke(line.finish(), &paint(self.accent, alpha), width);
        }
    }

    fn segments(&mut self) {
        let (w, h) = (AREA[2] as f32, AREA[3] as f32);
        let columns = BANDS / 2;
        let step = w / columns as f32;
        let tall = h / SEGMENTS;
        // One path per shade.
        let mut lit: Vec<PathBuilder> =
            (0..SEGMENTS as usize).map(|_| PathBuilder::new()).collect();
        let mut off = PathBuilder::new();
        let mut marks = PathBuilder::new();
        for i in 0..columns {
            let level = self.now.smoothed[i * 2].max(self.now.smoothed[i * 2 + 1]);
            let count = (level * SEGMENTS).round() as usize;
            let mark = (self.now.peaks[i] * SEGMENTS).round() as usize;
            for (k, row) in lit.iter_mut().enumerate() {
                let y = h - (k + 1) as f32 * tall;
                let Some(cell) = Rect::from_xywh(i as f32 * step, y, step - 4.0, tall - 3.0) else {
                    continue;
                };
                if k < count {
                    row.push_rect(cell);
                } else if k + 1 == mark {
                    marks.push_rect(cell);
                } else {
                    off.push_rect(cell);
                }
            }
        }
        self.fill(off.finish(), &paint(COLOR_TEXT_PRIMARY, 0.06));
        self.fill(marks.finish(), &paint(COLOR_TEXT_PRIMARY, 0.7));
        for (k, row) in lit.into_iter().enumerate() {
            let alpha = 0.35 + 0.65 * k as f32 / SEGMENTS;
            self.fill(row.finish(), &paint(self.accent, alpha));
        }
    }

    /// Scrolls by whole pixels on a grid from the start of the track, so nothing
    /// shimmers and batches meet exactly.
    fn spectrogram(&mut self) {
        let (w, h) = (self.canvas.width() as usize, self.canvas.height() as usize);
        let shades: Vec<[u8; 4]> = (0..=255_u8)
            .map(|v| {
                let value = f32::from(v) / 255.0;
                // The loudest parts turn towards the text colour.
                let hot = ((value - 0.7) / 0.2).clamp(0.0, 1.0);
                let (a, b) = (self.accent, COLOR_TEXT_PRIMARY);
                let blend =
                    |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * hot) as u8;
                [
                    blend(a.r, b.r),
                    blend(a.g, b.g),
                    blend(a.b, b.b),
                    ((value * value * 1.6).min(1.0) * 255.0) as u8,
                ]
            })
            .collect();
        // Each row lies between two bands.
        let rows: Vec<(usize, usize, u32)> = (0..h)
            .map(|y| {
                let band = ((h - y) as f32 - 0.5) / h as f32 * BANDS as f32 - 0.5;
                let band = band.clamp(0.0, (BANDS - 1) as f32);
                let low = band as usize;
                (low, (low + 1).min(BANDS - 1), (band.fract() * 256.0) as u32)
            })
            .collect();
        let span = HISTORY_SECONDS * u64::from(self.now.fps);
        let newest = self.now.frame * w as u64 / span;
        let oldest = self.now.frame - self.now.past.len() as u64;
        let columns: Vec<Option<&[u8; BANDS]>> = (0..w)
            .map(|x| {
                let column = (newest + x as u64 + 1).checked_sub(w as u64)?;
                let at = (column * span / w as u64).checked_sub(oldest)? as usize;
                self.now
                    .past
                    .get(at.min(self.now.past.len().checked_sub(1)?))
            })
            .collect();
        let pixels = self.canvas.data_mut().as_chunks_mut::<4>().0;
        for (row, &(low, high, part)) in pixels.chunks_exact_mut(w).zip(&rows) {
            for (pixel, bands) in row.iter_mut().zip(&columns) {
                *pixel = bands.map_or([0; 4], |b| {
                    let v = u32::from(b[low]) * (256 - part) + u32::from(b[high]) * part;
                    shades[(v >> 8) as usize]
                });
            }
        }
    }

    fn meters(&mut self) {
        let [x, width, height, left, right] = METERS;
        let light = gradient((x, 0.0), (x + width, 0.0), self.accent, [0.45, 1.0]);
        for (c, y) in [left, right].into_iter().enumerate() {
            self.fill(pill(x, y, width, height), &paint(COLOR_TEXT_PRIMARY, 0.08));
            let level = meter_scale(self.now.levels[c]);
            if level > 0.0 {
                self.fill(pill(x, y, (width * level).max(height), height), &light);
            }
            let hold = meter_scale(self.now.hold[c].0);
            if hold > 0.0 {
                let at = (x + width * hold).clamp(x + 4.0, x + width - 4.0);
                self.line(
                    (at, y + 3.0),
                    (at, y + height - 3.0),
                    &paint(COLOR_TEXT_PRIMARY, 0.9),
                    3.0,
                );
            }
        }
    }

    fn needles(&mut self) {
        for (c, [x, y, r]) in DIALS.into_iter().enumerate() {
            let on = |angle: f32, r: f32| (x + angle.cos() * r, y + angle.sin() * r);
            let arc = |from: f32, to: f32| {
                let mut b = PathBuilder::new();
                for i in 0..=48_u8 {
                    let (px, py) = on(PI * (from + (to - from) * f32::from(i) / 48.0), r);
                    if i == 0 {
                        b.move_to(px, py);
                    } else {
                        b.line_to(px, py);
                    }
                }
                b.finish()
            };
            let mut card = PathBuilder::new();
            if let Some(rect) = Rect::from_xywh(x - 139.0, 64.0, 278.0, 246.0) {
                card.push_rect(rect);
            }
            self.fill(card.finish(), &paint(COLOR_TEXT_PRIMARY, 0.05));
            let scale = paint(COLOR_TEXT_PRIMARY, 0.45);
            self.stroke(arc(1.2, 1.8), &scale, 2.0);
            for k in 0..=6_u8 {
                let a = PI * (1.2 + 0.1 * f32::from(k));
                self.line(on(a, r - 10.0), on(a, r), &scale, 2.0);
            }
            self.stroke(arc(1.68, 1.8), &paint(self.accent, 1.0), 5.0);
            let tip = on(needle_angle(db(self.now.vu[c])), r + 4.0);
            self.line((x, y), tip, &paint(self.accent, 0.25), 8.0);
            self.line((x, y), tip, &paint(COLOR_TEXT_PRIMARY, 1.0), 3.0);
            self.fill(
                PathBuilder::from_circle(x, y, 8.0),
                &paint(COLOR_TEXT_PRIMARY, 1.0),
            );
        }
    }

    fn waveform(&mut self) {
        const SPAN: usize = 1024;
        let (w, h) = (AREA[2] as f32, AREA[3] as f32);
        self.line(
            (0.0, h / 2.0),
            (w, h / 2.0),
            &paint(COLOR_TEXT_PRIMARY, 0.1),
            1.0,
        );
        // Start on a rising zero crossing, so a steady tone stands still.
        let latest = FFT - SPAN;
        let crossing = |s: &[f32]| {
            (latest - 1024..latest)
                .rev()
                .find(|&i| s[i - 1] < 0.0 && s[i] >= 0.0)
        };
        let start = crossing(&self.now.sound[0])
            .or_else(|| crossing(&self.now.sound[1]))
            .unwrap_or(latest);
        for (c, (color, alpha)) in [(self.accent, 1.0), (COLOR_TEXT_PRIMARY, 0.5)]
            .into_iter()
            .enumerate()
            .rev()
        {
            let trace = {
                let mut b = PathBuilder::new();
                for (i, v) in self.now.sound[c][start..start + SPAN]
                    .iter()
                    .step_by(2)
                    .enumerate()
                {
                    let x = i as f32 * 2.0 / (SPAN - 2) as f32 * w;
                    let y = h / 2.0 - v.clamp(-1.0, 1.0) * h * 0.46;
                    if i == 0 {
                        b.move_to(x, y);
                    } else {
                        b.line_to(x, y);
                    }
                }
                b.finish()
            };
            self.stroke(trace, &paint(color, alpha), 2.5);
        }
    }

    fn stereo(&mut self) {
        let (x, y) = (AREA[2] as f32 / 2.0, AREA[3] as f32 / 2.0);
        let r = 170.0;
        let hairline = paint(COLOR_TEXT_PRIMARY, 0.14);
        self.line((x, y - r), (x, y + r), &hairline, 1.0);
        self.line((x - r, y), (x + r, y), &hairline, 1.0);
        // Older sound fades out behind the newest.
        for (from, to, alpha) in [(0, 1365, 0.18), (1365, 2730, 0.4), (2730, FFT, 0.85)] {
            let mut dots = PathBuilder::new();
            for i in (from..to).step_by(2) {
                let (left, right) = (self.now.sound[0][i], self.now.sound[1][i]);
                let (mid, side) = ((left + right) / SQRT_2, (left - right) / SQRT_2);
                if let Some(dot) = Rect::from_xywh(x + side * r - 1.1, y - mid * r - 1.1, 2.2, 2.2)
                {
                    dots.push_rect(dot);
                }
            }
            self.fill(dots.finish(), &paint(self.accent, alpha));
        }
    }
}

/// Where in the track a batch's frames are.
pub(super) struct Span {
    pub start_ms: u64,
    pub frames: u64,
    pub fps: u32,
    pub screen: u32,
    /// The album's colour.
    pub accent: Rgba,
}

/// Painters at work on one batch. They keep ahead of playback also on a small server, and leave
/// cores for the encoder.
fn painters() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2).min(4))
}

/// Paints a batch into `out`. Ends early when the encoder stops reading.
///
/// One thread listens, as each frame builds on the last, and deals the moments out to the
/// painters in turn. This one collects the pictures in the same order.
pub(super) fn run(
    input: &Input,
    style: Style,
    span: &Span,
    out: &mut impl Write,
) -> io::Result<()> {
    let fps = u64::from(span.fps);
    let warm = warm_ms(style).min(span.start_ms);
    let begin = span.start_ms - warm;
    let lead = warm * fps / 1000;
    let ms = warm + (span.frames * 1000).div_ceil(fps);
    let mut samples = Samples::open(input, begin, ms)?;
    let (width, height) = size(span.screen);
    std::thread::scope(|scope| {
        let mut moments = Vec::new();
        let mut pictures = Vec::new();
        for _ in 0..painters() {
            let canvas =
                Pixmap::new(width, height).ok_or_else(|| io::Error::other("Empty visualizer."))?;
            let (moment, next) = sync_channel::<Moment>(2);
            let (done, picture) = sync_channel::<Vec<u8>>(2);
            // Painted buffers come back to be filled again.
            let (spare, used) = channel::<Vec<u8>>();
            moments.push(moment);
            pictures.push((picture, spare));
            let accent = span.accent;
            scope.spawn(move || {
                let mut painter = Painter {
                    style,
                    accent,
                    canvas,
                    now: Moment::new(0, 0),
                };
                for now in next {
                    painter.now = now;
                    let mut buffer = used.try_recv().unwrap_or_default();
                    buffer.clear();
                    buffer.extend_from_slice(painter.paint());
                    if done.send(buffer).is_err() {
                        return;
                    }
                }
            });
        }
        let listening = scope.spawn(move || -> io::Result<()> {
            let mut listener = Listener::new(style, span.fps, begin * fps / 1000);
            let mut pcm = vec![0; (RATE / span.fps) as usize * 4];
            let mut painter = moments.iter().cycle();
            for frame in 0..lead + span.frames {
                samples.read(&mut pcm)?;
                listener.listen(&pcm);
                // A painter is gone once nobody reads its pictures.
                if frame >= lead
                    && let Some(painter) = painter.next()
                    && painter.send(listener.now.clone()).is_err()
                {
                    break;
                }
            }
            Ok(())
        });
        let mut written = Ok(());
        for (picture, spare) in pictures.iter().cycle() {
            // The painters stop after the last moment.
            let Ok(buffer) = picture.recv() else { break };
            written = out.write_all(&buffer);
            if written.is_err() {
                break;
            }
            let _ = spare.send(buffer);
        }
        // Lets painters and listener go when the encoder left early.
        drop(pictures);
        listening
            .join()
            .map_err(|_| io::Error::other("The visualizer stopped."))??;
        written?;
        out.flush()
    })
}
