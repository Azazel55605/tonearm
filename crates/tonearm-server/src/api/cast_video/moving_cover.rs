//! The moving ambient cover on the TV, the same one the apps show in the
//! Listening Room (`tonearm_core::ambient::cover`).
//!
//! Each layer is rasterised once. A frame only moves, turns, scales and fades
//! those images, and the frames form a seamless loop: every motion's period is
//! rounded to divide the loop. The loop is encoded once per mix and size and
//! overlaid on the still cover by each new encoder batch once it is ready.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use image::RgbImage;
use resvg::{tiny_skia, usvg};
use tempfile::TempDir;
use tonearm_core::ambient::{
    Mix,
    cover::{self, Property},
};

/// Long enough that slow drifts keep close to their own speed.
pub(super) const LOOP_SECONDS: u32 = 24;
/// Frames per second of the loop; a 60 Hz stream shows each frame twice.
pub(super) const LOOP_FPS: u32 = 30;
pub(super) const LOOP_FRAMES: u64 = (LOOP_SECONDS * LOOP_FPS) as u64;

struct Drawn {
    image: tiny_skia::Pixmap,
    mask: Option<tiny_skia::Mask>,
    area: [f64; 4],
    motions: Vec<cover::Motion>,
}

/// A mix's cover rasterised at one size, ready to draw at any moment of the loop.
pub(super) struct Cover {
    layers: Vec<Drawn>,
    width: u32,
    height: u32,
}

fn rasterise(svg: &str, width: u32, height: u32, scale: f32) -> Option<tiny_skia::Pixmap> {
    let tree =
        usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(pixmap)
}

/// Rounds a motion's period so it repeats a whole number of times per loop.
fn looped(seconds: f64) -> f64 {
    let whole = f64::from(LOOP_SECONDS);
    whole / (whole / seconds).round().max(1.0)
}

impl Cover {
    pub(super) fn draw(mix: &Mix, size: u32) -> Option<Self> {
        Self::rasterised(cover::layers(mix), size, size)
    }

    /// The picture for a whole screen, drawn at most at 1080p and enlarged for 4K.
    pub(super) fn screen(mix: &Mix, screen: u32) -> Option<Self> {
        let (width, height) = screen_size(screen);
        let units = 400.0 * f64::from(width) / f64::from(height);
        Self::rasterised(cover::scene(mix, units), width, height)
    }

    fn rasterised(layers: Vec<cover::Layer>, width: u32, height: u32) -> Option<Self> {
        let scale = f64::from(height) / 400.0;
        let across = f64::from(width) / scale;
        let layers = layers
            .into_iter()
            .map(|layer| {
                let [_, _, w, h] = layer.area;
                let image = rasterise(
                    &layer.document(),
                    (w * scale).ceil().max(1.0) as u32,
                    (h * scale).ceil().max(1.0) as u32,
                    scale as f32,
                )?;
                // Masks stay in place, so they're drawn over the whole cover.
                let mask = match &layer.mask {
                    Some(mask) => {
                        let whole = cover::Layer {
                            svg: mask.clone(),
                            defs: String::new(),
                            area: [0.0, 0.0, across, 400.0],
                            motions: Vec::new(),
                            mask: None,
                        };
                        let pixmap = rasterise(&whole.document(), width, height, scale as f32)?;
                        Some(tiny_skia::Mask::from_pixmap(
                            pixmap.as_ref(),
                            tiny_skia::MaskType::Alpha,
                        ))
                    }
                    None => None,
                };
                let motions = layer
                    .motions
                    .into_iter()
                    .map(|mut m| {
                        m.seconds = looped(m.seconds);
                        m
                    })
                    .collect();
                Some(Drawn {
                    image,
                    mask,
                    area: layer.area,
                    motions,
                })
            })
            .collect::<Option<_>>()?;
        Some(Self {
            layers,
            width,
            height,
        })
    }

    /// Draws the cover `time` seconds into the loop.
    pub(super) fn frame(&self, time: f64, out: &mut tiny_skia::Pixmap) {
        let k = f64::from(self.height) / 400.0;
        out.fill(tiny_skia::Color::BLACK);
        for layer in &self.layers {
            let mut transform = tiny_skia::Transform::identity();
            let mut opacity = 1.0;
            // The first motion is the outermost, as in the app.
            for m in &layer.motions {
                let v = m.at(time);
                let [ox, oy] = m.origin.unwrap_or([0.0, 0.0]).map(|o| (o * k) as f32);
                let step = match m.property {
                    Property::X => tiny_skia::Transform::from_translate((v * k) as f32, 0.0),
                    Property::Y => tiny_skia::Transform::from_translate(0.0, (v * k) as f32),
                    Property::Rotate => tiny_skia::Transform::from_rotate_at(v as f32, ox, oy),
                    Property::Scale => tiny_skia::Transform::from_translate(ox, oy)
                        .pre_scale(v as f32, v as f32)
                        .pre_translate(-ox, -oy),
                    Property::Opacity => {
                        opacity *= v;
                        continue;
                    }
                };
                transform = transform.pre_concat(step);
            }
            let [x, y, ..] = layer.area;
            let transform = transform.pre_translate((x * k) as f32, (y * k) as f32);
            let paint = tiny_skia::PixmapPaint {
                opacity: opacity.clamp(0.0, 1.0) as f32,
                quality: tiny_skia::FilterQuality::Bilinear,
                ..tiny_skia::PixmapPaint::default()
            };
            out.draw_pixmap(
                0,
                0,
                layer.image.as_ref(),
                &paint,
                transform,
                layer.mask.as_ref(),
            );
        }
    }

    /// The cover as it starts, for the still scene and the apps' cover art.
    pub(super) fn still(&self) -> RgbImage {
        let mut pixmap = tiny_skia::Pixmap::new(self.width, self.height).expect("cover size");
        self.frame(0.0, &mut pixmap);
        RgbImage::from_fn(self.width, self.height, |x, y| {
            let p = pixmap.pixel(x, y).expect("inside the cover");
            image::Rgb([p.red(), p.green(), p.blue()])
        })
    }

    /// Encodes the whole loop, lossy but close to the frames, for ffmpeg to overlay.
    fn encode(&self, path: &Path) -> io::Result<()> {
        let size = format!("{}x{}", self.width, self.height);
        let mut child = Command::new("ffmpeg")
            .args(["-nostdin", "-loglevel", "error", "-y", "-f", "rawvideo"])
            .args(["-pix_fmt", "rgba", "-s", &size])
            .args(["-framerate", &LOOP_FPS.to_string(), "-i", "-"])
            // 4:4:4 keeps an odd-sized cover whole and the thin lines' colour.
            .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "16"])
            .args(["-pix_fmt", "yuv444p", "-g", &LOOP_FPS.to_string()])
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Missing encoder input."))?;
        // A few frames at a time, leaving most of the processor to playback.
        let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 6));
        let mut pixmaps = (0..threads)
            .map(|_| tiny_skia::Pixmap::new(self.width, self.height))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| io::Error::other("Empty cover."))?;
        let frames: Vec<u64> = (0..LOOP_FRAMES).collect();
        for group in frames.chunks(threads) {
            std::thread::scope(|scope| {
                for (n, pixmap) in group.iter().zip(&mut pixmaps) {
                    scope.spawn(move || self.frame(*n as f64 / f64::from(LOOP_FPS), pixmap));
                }
            });
            for pixmap in &pixmaps[..group.len()] {
                if let Err(error) = input.write_all(pixmap.data()) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            }
        }
        drop(input);
        let status = child.wait()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "Cover loop encoder failed: {status}"
            )))
        }
    }
}

/// The pixel size of a whole-screen picture on a screen this wide.
fn screen_size(screen: u32) -> (u32, u32) {
    let width = screen.min(1920);
    (width, width * 9 / 16)
}

/// The cover's rounded corners as a mask, as the still cover has them: white shows the loop.
fn corners(path: &Path, size: u32, radius: u32) -> io::Result<()> {
    let mut pgm = format!("P5\n{size} {size}\n255\n").into_bytes();
    for y in 0..size {
        for x in 0..size {
            pgm.push(if super::scene::rounded(x, y, size, size, radius) {
                255
            } else {
                0
            });
        }
    }
    std::fs::write(path, pgm)
}

/// An encoded loop, shared by every stream of the same mix and size.
pub(super) struct Loop {
    dir: TempDir,
}

impl Loop {
    pub(super) fn path(&self) -> PathBuf {
        self.dir.path().join("cover.mkv")
    }

    pub(super) fn corners(&self) -> PathBuf {
        self.dir.path().join("corners.pgm")
    }
}

impl std::fmt::Debug for Loop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Loop")
            .field("dir", &self.dir.path())
            .finish()
    }
}

/// The loop for a stream, which is ready some time after the stream starts.
#[derive(Debug, Default)]
pub(super) struct Pending(OnceLock<Arc<Loop>>);

impl Pending {
    pub(super) fn ready(&self) -> Option<&Loop> {
        self.0.get().map(AsRef::as_ref)
    }
}

type Cache = Mutex<Vec<(String, Arc<Loop>)>>;

/// The last few loops, so playing a soundscape again starts with its cover moving.
fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(Cache::default)
}

const CACHED: usize = 4;

fn key(mix: &Mix, size: u32, radius: u32) -> String {
    format!("{size}:{radius}:{:?}", cover::layers(mix))
}

/// Starts making the loop for `mix` at `size`, or reuses a recent one.
pub(super) fn prepare(mix: &Mix, size: u32, radius: u32) -> Arc<Pending> {
    make(key(mix, size, radius), mix, move |mix, made| {
        corners(&made.corners(), size, radius)?;
        Ok(Cover::draw(mix, size))
    })
}

/// The same for the picture across a screen this wide.
pub(super) fn prepare_screen(mix: &Mix, screen: u32) -> Arc<Pending> {
    let (width, height) = screen_size(screen);
    let key = format!("{width}x{height}:{:?}", cover::layers(mix));
    make(key, mix, move |mix, _| Ok(Cover::screen(mix, screen)))
}

fn make(
    key: String,
    mix: &Mix,
    draw: impl FnOnce(&Mix, &Loop) -> io::Result<Option<Cover>> + Send + 'static,
) -> Arc<Pending> {
    let pending = Arc::new(Pending::default());
    if let Ok(cache) = cache().lock()
        && let Some((_, made)) = cache.iter().find(|(k, _)| *k == key)
    {
        let _ = pending.0.set(made.clone());
        return pending;
    }
    let (mix, out) = (mix.clone(), pending.clone());
    tokio::task::spawn_blocking(move || {
        let made = (|| {
            let made = Loop {
                dir: tempfile::tempdir()?,
            };
            let cover = draw(&mix, &made)?.ok_or("The cover could not be drawn.")?;
            cover.encode(&made.path())?;
            Ok::<_, Box<dyn std::error::Error>>(Arc::new(made))
        })();
        match made {
            Ok(made) => {
                if let Ok(mut cache) = cache().lock() {
                    cache.retain(|(k, _)| *k != key);
                    cache.push((key, made.clone()));
                    let extra = cache.len().saturating_sub(CACHED);
                    cache.drain(..extra);
                }
                let _ = out.0.set(made);
            }
            Err(error) => tracing::warn!(%error, "Ambient cover stays still on the TV"),
        }
    });
    pending
}
