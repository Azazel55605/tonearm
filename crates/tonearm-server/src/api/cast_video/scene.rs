//! Paint the static part once, then let libass composite text, timed lyrics
//! and the moving waveform at the encoder's presentation timestamps.
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::Path;

use image::{
    Rgb, RgbImage,
    imageops::{self, FilterType},
};
use tempfile::TempDir;
use tonearm_cast::VideoMode;
use tonearm_core::tokens::{
    COLOR_ACCENT_DEFAULT, COLOR_BASE_PLINTH, COLOR_BASE_PLINTH_DEEP, COLOR_TEXT_PRIMARY,
    COLOR_TEXT_SECONDARY, Rgba,
};

use super::{super::dto::LyricLine, Display, Glow, Style, panel};

/// How long an ambient picture shows its name.
const CAPTION_MS: u64 = 9000;

const ASS_HEADER: &str = "[Script Info]\nScriptType: v4.00+\nPlayResX: 1280\nPlayResY: 720\nWrapStyle: 2\nScaledBorderAndShadow: yes\nYCbCr Matrix: TV.709\n\
            [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
            Style: Default,DejaVu Sans,24,&H00FFFFFF,&H00FFFFFF,&H0,&H0,0,0,0,0,100,100,0,0,1,0,0,5,0,0,0,1\n\
            [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";

#[derive(Debug)]
pub(super) struct Assets {
    dir: TempDir,
    split: bool,
    /// Ambient sound fills the screen instead of a cover.
    pub(super) screen: bool,
    /// The colour of the visualizer: the cover's, as in the apps.
    pub(super) accent: Rgba,
}

impl Assets {
    pub(super) fn path(&self) -> &Path {
        self.dir.path()
    }

    // Chroma-aligned at all supported sizes. Recompute for the actual output
    // in case hardware fallback downscales an already rendered 4K scene.
    pub(super) fn glow_area(&self, width: u32) -> (u32, u32) {
        let left = if self.split { 28 } else { 336 };
        (left * width / 1280, 608 * width / 1280)
    }

    /// The cover's left and top edge, size and corner radius.
    pub(super) fn cover_area(&self, width: u32) -> (u32, u32, u32, u32) {
        let scale = |v: u32| v * width / 1280;
        let left = scale(if self.split { 128 } else { 435 });
        (left, scale(96), scale(410), scale(24))
    }
}

pub(super) struct Scene {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<Vec<u8>>,
    pub waveform: Vec<u8>,
    pub lines: Vec<LyricLine>,
}

impl Scene {
    /// Paints the scene, or only `screen`'s picture when ambient sound fills it.
    pub(super) fn render(
        mut self,
        display: Display,
        duration: u64,
        screen: Option<&tonearm_core::ambient::Mix>,
    ) -> io::Result<Assets> {
        self.lines
            .retain(|l| l.time_ms.is_some_and(|t| t < duration) && !l.text.trim().is_empty());
        self.lines.sort_by_key(|l| l.time_ms);
        self.lines.truncate(4096);
        let visualizer = display.mode == VideoMode::Visualizer;
        let art = self
            .cover
            .as_deref()
            .and_then(|bytes| image::load_from_memory(bytes).ok())
            .map(image::DynamicImage::into_rgb8);
        let assets = Assets {
            dir: tempfile::tempdir()?,
            split: visualizer || !self.lines.is_empty(),
            screen: screen.is_some(),
            accent: art.as_ref().map_or(COLOR_ACCENT_DEFAULT, accent),
        };
        if let Some(mix) = screen {
            let (w, h, _) = display.quality.dimensions();
            let picture = super::moving_cover::Cover::screen(mix, w)
                .ok_or_else(|| io::Error::other("The ambient picture could not be drawn."))?
                .still();
            let picture = if picture.width() == w {
                picture
            } else {
                imageops::resize(&picture, w, h, FilterType::Triangle)
            };
            ppm(&assets.path().join("room.ppm"), &picture)?;
            std::fs::write(assets.path().join("room.ass"), self.caption(duration))?;
            return Ok(assets);
        }
        background(&assets, art.as_ref(), display)?;
        std::fs::write(
            assets.path().join("room.ass"),
            self.subtitles(duration, visualizer.then_some(display.visualizer)),
        )?;
        Ok(assets)
    }

    /// The sound's name over its picture, which has the screen to itself after a while.
    fn caption(&self, duration: u64) -> String {
        let mut ass = String::from(ASS_HEADER);
        let primary = color(COLOR_TEXT_PRIMARY);
        let title = fit(&self.title, 1060, 40);
        event(
            &mut ass,
            0,
            duration.min(CAPTION_MS),
            &format!(r"{{\an1\pos(72,656)\b1\bord0\shad2\4a&H60&\fad(800,1600){primary}}}{title}"),
        );
        ass
    }

    fn subtitles(&self, duration: u64, style: Option<Style>) -> String {
        let visualizer = style.is_some();
        let mut ass = String::from(ASS_HEADER);
        let primary = color(COLOR_TEXT_PRIMARY);
        let secondary = color(COLOR_TEXT_SECONDARY);
        let mode = if visualizer {
            "VISUALIZER"
        } else {
            "LISTENING ROOM"
        };
        event(
            &mut ass,
            0,
            duration,
            &format!(r"{{\an4\pos(104,51)\fs25\b1{primary}}}Tonearm"),
        );
        event(
            &mut ass,
            0,
            duration,
            &format!(r"{{\an6\pos(1215,51)\fnDejaVu Sans Mono\fs18\fsp2{primary}}}{mode}"),
        );
        let title = fit(&self.title, 760, 36);
        let byline = [&*self.artist, &*self.album]
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let details = fit(&byline, 760, 22);
        event(
            &mut ass,
            0,
            duration,
            &format!(r"{{\pos(640,568)\b1{primary}}}{title}"),
        );
        event(
            &mut ass,
            0,
            duration,
            &format!(r"{{\pos(640,604){secondary}}}{details}"),
        );
        if !visualizer {
            self.lyrics(&mut ass, duration);
        }
        for (x, y, align, text) in style.map(panel::labels).unwrap_or_default() {
            let [left, top, ..] = panel::AREA.map(|v| f32::from(u16::try_from(v).unwrap_or(0)));
            let (x, y) = (left + x, top + y);
            event(
                &mut ass,
                0,
                duration,
                &format!(
                    r"{{\an{align}\pos({x:.0},{y:.0})\fnDejaVu Sans Mono\fs16{secondary}}}{text}"
                ),
            );
        }
        timeline(&mut ass, duration, &self.waveform);
        ass
    }

    fn lyrics(&self, ass: &mut String, duration: u64) {
        let primary = color(COLOR_TEXT_PRIMARY);
        let secondary = color(COLOR_TEXT_SECONDARY);
        for (i, line) in self.lines.iter().enumerate() {
            let start = line.time_ms.unwrap_or_default();
            let next = self.lines.get(i + 1);
            let end = next.and_then(|l| l.time_ms).unwrap_or(duration);
            if let Some(prev) = i.checked_sub(1).and_then(|i| self.lines.get(i)) {
                let text = fit(&prev.text, 570, 26);
                event(
                    ass,
                    start,
                    end,
                    &format!(r"{{\an4\pos(612,225){secondary}}}{text}"),
                );
            }
            let current = fit(&line.text, 565, 34);
            event(
                ass,
                start,
                end,
                &format!(r"{{\an4\pos(612,300)\b1{primary}}}{current}"),
            );
            if let Some(next) = next {
                let text = fit(&next.text, 570, 26);
                event(
                    ass,
                    start,
                    end,
                    &format!(r"{{\an4\pos(612,375){secondary}}}{text}"),
                );
            }
        }
        if let Some(first) = self.lines.first() {
            let text = fit(&first.text, 565, 28);
            event(
                ass,
                0,
                first.time_ms.unwrap_or_default(),
                &format!(r"{{\an4\pos(612,300){secondary}}}{text}"),
            );
        }
    }
}

fn color(c: Rgba) -> String {
    format!(r"\1c&H{:02X}{:02X}{:02X}&", c.b, c.g, c.r)
}

fn stamp(ms: u64) -> String {
    format!(
        "{}:{:02}:{:02}.{:02}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms / 10 % 100
    )
}

fn event(ass: &mut String, start: u64, end: u64, text: &str) {
    if start < end {
        let _ = writeln!(
            ass,
            "Dialogue: 0,{},{},Default,,0,0,0,,{text}",
            stamp(start),
            stamp(end)
        );
    }
}

// Screen text is data, never ASS override tags, new events or FFmpeg syntax.
fn fit(text: &str, width: usize, size: usize) -> String {
    let mut clean = String::new();
    let mut units = 0;
    for c in text.trim().chars() {
        let advance = match c {
            'i' | 'l' | ' ' | '.' | ',' | '!' => 3,
            'M' | 'W' | 'm' | 'w' => 9,
            _ if c.is_ascii() => 6,
            _ => 10,
        };
        if (units + advance) * 16 > (width - 20) * 10 {
            clean.push('…');
            break;
        }
        units += advance;
        clean.push(match c {
            '\\' => '＼',
            '{' => '｛',
            '}' => '｝',
            c if c.is_control() => ' ',
            c => c,
        });
    }
    let size = size.min(width * 10 / units.max(1));
    format!(r"{{\fs{size}}}{clean}")
}

fn timeline(ass: &mut String, duration: u64, waveform: &[u8]) {
    let primary = color(COLOR_TEXT_PRIMARY);
    let secondary = color(COLOR_TEXT_SECONDARY);
    let clock = |sec: u64| format!("{}:{:02}", sec / 60, sec % 60);
    let total = clock(duration / 1000);
    event(
        ass,
        0,
        duration,
        &format!(r"{{\pos(1012,645)\fnDejaVu Sans Mono\fs18{secondary}}}{total}"),
    );
    for s in 0..duration.div_ceil(1000) {
        let time = clock(s);
        event(
            ass,
            s * 1000,
            (s + 1) * 1000,
            &format!(r"{{\pos(268,645)\fnDejaVu Sans Mono\fs18{secondary}}}{time}"),
        );
    }
    let mut path = String::new();
    if waveform.is_empty() {
        path.push_str("m 0 15 l 660 15 660 18 0 18");
    } else {
        for i in 0..220 {
            let y = 1 + u32::from(waveform[i * waveform.len() / 220]) * 14 / 255;
            let x = i * 3;
            let _ = write!(
                path,
                "m {x} {} l {} {} {} {} {x} {} ",
                16 - y,
                x + 2,
                16 - y,
                x + 2,
                16 + y,
                16 + y
            );
        }
    }
    event(
        ass,
        0,
        duration,
        &format!(r"{{\an7\pos(310,629)\p1{primary}\alpha&HBB&}}{path}"),
    );
    event(
        ass,
        0,
        duration,
        &format!(
            r"{{\an7\pos(310,629)\p1{primary}\clip(310,620,310,670)\t(0,{duration},\clip(310,620,970,670))}}{path}"
        ),
    );
    event(
        ass,
        0,
        duration,
        &format!(r"{{\an7\move(309,628,969,628,0,{duration})\p1{primary}}}m 0 0 l 2 0 2 34 0 34"),
    );
}

/// The cover's vibrant colour, moved towards the text colour until it stands out from the dark
/// room: the apps' `visibleArt`, from the same palette as the library's.
fn accent(art: &RgbImage) -> Rgba {
    let small = imageops::resize(art, 32, 32, FilterType::Triangle);
    let pixels: Vec<[u8; 3]> = small.pixels().map(|p| p.0).collect();
    let Some([r, g, b]) = tonearm_core::palette::extract(&pixels).and_then(|p| {
        let hex = u32::from_str_radix(p.vibrant.strip_prefix('#')?, 16).ok()?;
        let [_, rgb @ ..] = hex.to_be_bytes();
        Some(rgb)
    }) else {
        return COLOR_ACCENT_DEFAULT;
    };
    visible(Rgba::new(r, g, b, 255))
}

fn visible(art: Rgba) -> Rgba {
    let luminance = |c: Rgba| {
        let [r, g, b] = [c.r, c.g, c.b].map(|v| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let back = luminance(COLOR_BASE_PLINTH);
    let text = COLOR_TEXT_PRIMARY;
    (0..=10_u16)
        .map(|share| {
            let mix = |a: u8, t: u8| {
                let v = (u16::from(a) * (10 - share) + u16::from(t) * share + 5) / 10;
                u8::try_from(v).unwrap_or(u8::MAX)
            };
            Rgba::new(
                mix(art.r, text.r),
                mix(art.g, text.g),
                mix(art.b, text.b),
                255,
            )
        })
        // The least contrast for graphics in WCAG.
        .find(|&c| {
            let front = luminance(c);
            (front.max(back) + 0.05) / (front.min(back) + 0.05) >= 3.0
        })
        .unwrap_or(text)
}

fn rgb(c: Rgba) -> Rgb<u8> {
    Rgb([c.r, c.g, c.b])
}

fn mix(a: Rgb<u8>, b: Rgb<u8>, amount: u16) -> Rgb<u8> {
    Rgb(std::array::from_fn(|i| {
        let v = u16::from(a[i]) * (255 - amount) + u16::from(b[i]) * amount;
        u8::try_from(v / 255).unwrap_or_default()
    }))
}

pub(super) fn rounded(x: u32, y: u32, width: u32, height: u32, radius: u32) -> bool {
    x < width
        && y < height
        && x.abs_diff(x.clamp(radius, width - radius)).pow(2)
            + y.abs_diff(y.clamp(radius, height - radius)).pow(2)
            <= radius * radius
}

// Keep fractional colour until the final rounding. A stationary, non-tiling
// luma dither breaks up dark contours without making the encoder chase noise
// on every frame. Include a little energy at 2x2 so it survives 4:2:0 coding.
fn grain(x: u32, y: u32) -> f32 {
    fn hash(x: u32, y: u32) -> f32 {
        let v = (x | (y << 16)).wrapping_mul(0x9e37_79b9);
        let v = (v ^ (v >> 16)).wrapping_mul(0x85eb_ca6b);
        f32::from(v.to_le_bytes()[3]) / 255.0 - 0.5
    }
    hash(x, y) * 3.4 + hash(x / 2 + 4096, y / 2) * 2.4
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn ambient(x: u32, y: u32, distance2: u32, radius2: u32, tint: Rgb<u8>) -> Rgb<u8> {
    // All coordinates are at most 3840. The final u8 cast saturates.
    let amount = 0.075 + 0.24 * (1.0 - distance2 as f32 / radius2 as f32).max(0.0).powi(2);
    let noise = grain(x, y) + 0.5;
    let deep = rgb(COLOR_BASE_PLINTH_DEEP);
    Rgb(std::array::from_fn(|i| {
        let base = f32::from(deep[i]);
        (base + (f32::from(tint[i]) - base) * amount + noise) as u8
    }))
}

// The area outside the sleeve picks up the nearby colours of the artwork.
// Paint the resting and expanded glow once, keeping the cover, typography
// and spectrum out of the animation.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn halo(
    pixel: Rgb<u8>,
    tint: Rgb<u8>,
    dx: u32,
    dy: u32,
    size: u32,
    glow: Glow,
) -> (Rgb<u8>, Rgb<u8>) {
    let edge = |d: u32| (d as f32 * 410.0 / size as f32 - 150.0).max(0.0);
    let distance = ((edge(dx).powi(2) + edge(dy).powi(2)).sqrt() - 55.0).max(0.0);
    if distance >= 94.0 {
        return (pixel, pixel);
    }
    let mean = (f32::from(tint[0]) + f32::from(tint[1]) + f32::from(tint[2])) / 3.0;
    let light = |radius: f32, opacity: f32| {
        let amount = opacity * (1.0 - distance / radius).max(0.0).powi(2);
        Rgb(std::array::from_fn(|i| {
            let colour = (mean + (f32::from(tint[i]) - mean) * 1.6).clamp(0.0, 255.0);
            let base = f32::from(pixel[i]);
            (base + (1.0 - base / 255.0) * colour * amount + 0.5) as u8
        }))
    };
    (
        light(70.0, 0.19),
        if glow == Glow::Lively {
            light(94.0, 0.5)
        } else {
            light(84.0, 0.34)
        },
    )
}

fn ppm(path: &Path, image: &RgbImage) -> io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    writeln!(file, "P6\n{} {}\n255", image.width(), image.height())?;
    file.write_all(image.as_raw())
}

fn square_cover(img: &RgbImage, size: u32) -> RgbImage {
    let crop_size = img.width().min(img.height());
    let square = imageops::crop_imm(
        img,
        (img.width() - crop_size) / 2,
        (img.height() - crop_size) / 2,
        crop_size,
        crop_size,
    );
    imageops::resize(&*square, size, size, FilterType::Triangle)
}

fn background(assets: &Assets, art: Option<&RgbImage>, display: Display) -> io::Result<()> {
    let (w, h, _) = display.quality.dimensions();
    let scale = |v: u32| v * w / 1280;
    let (left, top, size, radius) = assets.cover_area(w);
    let accent = rgb(COLOR_ACCENT_DEFAULT);
    let deep = rgb(COLOR_BASE_PLINTH_DEEP);
    let text = rgb(COLOR_TEXT_PRIMARY);
    let cover = art.map(|img| square_cover(img, size));
    let palette = art.map(|img| imageops::blur(&imageops::thumbnail(img, 40, 23), 4.0));
    let mut bg = palette.map_or_else(
        || RgbImage::from_pixel(w, h, accent),
        |img| imageops::resize(&img, w, h, FilterType::Triangle),
    );
    let (x0, patch) = assets.glow_area(w);
    let mut peak = (display.glow != Glow::Off).then(|| RgbImage::new(patch, patch));
    let colours = cover.as_ref().filter(|_| peak.is_some()).map(|img| {
        let small = imageops::blur(&imageops::thumbnail(img, 40, 40), 4.5);
        imageops::resize(&small, patch, patch, FilterType::Triangle)
    });
    let radius2 = scale(665).pow(2);
    for (x, y, pixel) in bg.enumerate_pixels_mut() {
        let dx = x.abs_diff(left + size / 2);
        let dy = y.abs_diff(top + size / 2);
        let distance2 = dx * dx + dy * dy;
        *pixel = ambient(x, y, distance2, radius2, *pixel);
        let mut lit = *pixel;
        let gx = x.wrapping_sub(x0);
        let in_patch = peak.is_some() && gx < patch && y < patch;
        let (cx, cy) = (x.wrapping_sub(left), y.wrapping_sub(top));
        if rounded(cx, cy, size, size, radius) {
            *pixel = cover.as_ref().map_or_else(
                || {
                    let d = distance2.isqrt();
                    if d < scale(4) {
                        deep
                    } else if d < scale(40) {
                        accent
                    } else {
                        mix(
                            *pixel,
                            deep,
                            if d % scale(12) < scale(2) { 90 } else { 155 },
                        )
                    }
                },
                |img| *img.get_pixel(cx, cy),
            );
            lit = *pixel;
        } else if in_patch {
            let tint = colours.as_ref().map_or(accent, |img| *img.get_pixel(gx, y));
            let dy = y.abs_diff(top + size / 2 + scale(8));
            (*pixel, lit) = halo(*pixel, tint, dx, dy, size, display.glow);
        }
        let (px, py) = (x.wrapping_sub(scale(218)), y.wrapping_sub(scale(536)));
        if rounded(px, py, scale(844), scale(148), scale(32)) {
            let edge = !rounded(
                px.wrapping_sub(1),
                py.wrapping_sub(1),
                scale(844) - 2,
                scale(148) - 2,
                scale(31),
            );
            let highlight = if edge {
                75
            } else {
                15u32.saturating_sub(py / scale(2))
            };
            let glass = |c| {
                mix(
                    mix(c, deep, 160),
                    text,
                    u16::try_from(highlight).unwrap_or_default(),
                )
            };
            *pixel = glass(*pixel);
            lit = glass(lit);
        }
        let d = (x.abs_diff(scale(79)).pow(2) + y.abs_diff(scale(51)).pow(2)).isqrt();
        if (scale(12)..scale(14)).contains(&d)
            || (scale(2)..scale(5)).contains(&d)
            || ((scale(7)..scale(9)).contains(&d) && (x < scale(79)) == (y < scale(51)))
        {
            *pixel = text;
            lit = text;
        }
        if in_patch && let Some(image) = &mut peak {
            image.put_pixel(gx, y, lit);
        }
    }
    if let Some(image) = peak {
        ppm(&assets.path().join("glow.ppm"), &image)?;
    }
    ppm(&assets.path().join("room.ppm"), &bg)
}

/// Ambient sound has no artwork file. Paint the app's cover for the mix as
/// it starts; the TV's moving cover (see `moving_cover`) starts from it too.
pub(super) fn ambient_cover(mix: &tonearm_core::ambient::Mix) -> Option<Vec<u8>> {
    let image = super::moving_cover::Cover::draw(mix, 600)?.still();
    let mut png = io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}
