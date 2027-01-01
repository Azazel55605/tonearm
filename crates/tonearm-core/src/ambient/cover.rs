//! Covers for ambient sound, drawn from the mix as a stack of layers that can move.
//!
//! The same cover as the apps draw (`apps/tonearm-app/src/ambientArt.ts`); keep the
//! two in step. Each sound has its own colour, place and pattern, and a mix of
//! several sounds blends them by level. A layer is SVG markup in cover units (the
//! cover is 400 × 400) inside its `area`, with simple motions: it is drawn once and
//! then only moved, turned, scaled or faded, which phones and the TV video can do
//! without redrawing it.
#![allow(clippy::cast_precision_loss)]

use std::fmt::Write as _;

use super::{
    Mix,
    look::{hash, hsl, rgb, spot, tint, weights},
};

/// What a motion changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Property {
    X,
    Y,
    Rotate,
    Scale,
    Opacity,
}

/// A looping change of one property over `seconds`.
#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    pub property: Property,
    /// Evenly spaced over the loop, or at `key_times`; linear in between.
    pub values: Vec<f64>,
    pub key_times: Option<Vec<f64>>,
    pub seconds: f64,
    /// The centre of a rotation or scale, in cover units.
    pub origin: Option<[f64; 2]>,
}

impl Motion {
    fn new(property: Property, values: Vec<f64>, seconds: f64) -> Self {
        Self {
            property,
            values,
            key_times: None,
            seconds,
            origin: None,
        }
    }

    /// The value `time` seconds in, looping.
    #[must_use]
    pub fn at(&self, time: f64) -> f64 {
        let n = self.values.len();
        if n < 2 || self.seconds <= 0.0 {
            return self.values.first().copied().unwrap_or_default();
        }
        let progress = (time / self.seconds).rem_euclid(1.0);
        let key = |k: usize| {
            self.key_times
                .as_ref()
                .and_then(|t| t.get(k).copied())
                .unwrap_or(k as f64 / (n - 1) as f64)
        };
        for k in 1..n {
            let (from, to) = (key(k - 1), key(k));
            if progress <= to {
                let part = if to > from {
                    (progress - from) / (to - from)
                } else {
                    1.0
                };
                return self.values[k - 1] + (self.values[k] - self.values[k - 1]) * part;
            }
        }
        self.values[n - 1]
    }
}

/// One drawn part of a cover.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub svg: String,
    pub defs: String,
    /// x, y, width and height in cover units.
    pub area: [f64; 4],
    /// Applied outermost first.
    pub motions: Vec<Motion>,
    /// Stays in place while the layer moves beneath it; white shows.
    pub mask: Option<String>,
}

impl Layer {
    fn still(svg: String, defs: String, area: [f64; 4]) -> Self {
        Self {
            svg,
            defs,
            area,
            motions: Vec::new(),
            mask: None,
        }
    }

    /// The layer as its own SVG document, framed to its area.
    #[must_use]
    pub fn document(&self) -> String {
        frame(self.area, &self.svg, &self.defs)
    }

    /// The mask as its own SVG document, framed to the layer's area.
    #[must_use]
    pub fn mask_document(&self) -> Option<String> {
        self.mask.as_deref().map(|m| frame(self.area, m, ""))
    }
}

fn frame([x, y, w, h]: [f64; 4], svg: &str, defs: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x} {y} {w} {h}" width="{w}" height="{h}" preserveAspectRatio="none"><defs>{defs}</defs>{svg}</svg>"#
    )
}

#[derive(Clone, Copy)]
enum Move {
    Up,
    Down,
    Twinkle,
}

#[derive(Clone, Copy)]
enum Pattern {
    /// Frequency, slope and offset of the noise's alpha.
    Grain([f64; 3]),
    Swells {
        flat: bool,
    },
    Streaks {
        slant: f64,
        count: u32,
        bolt: bool,
    },
    Gusts,
    Specks {
        movement: Move,
        count: u32,
        size: f64,
    },
    Rings {
        centres: &'static [[f64; 2]],
        spin: bool,
    },
    Bands,
    Stems,
}

fn pattern(id: &str) -> Pattern {
    use Pattern::{Bands, Grain, Gusts, Rings, Specks, Stems, Streaks, Swells};
    let specks = |movement, count, size| Specks {
        movement,
        count,
        size,
    };
    match id {
        "white" => Grain([0.9, 1.9, -0.78]),
        "pink" => Grain([0.14, 1.7, -0.62]),
        "brown" => Grain([0.028, 1.3, -0.38]),
        "ocean" => Swells { flat: false },
        "rain" => Streaks {
            slant: 0.28,
            count: 46,
            bolt: false,
        },
        "wind" | "mountain" => Gusts,
        "fireplace" => specks(Move::Up, 34, 3.0),
        "forest" => Stems,
        "river" | "drone" => Swells { flat: true },
        "waterfall" => Streaks {
            slant: 0.0,
            count: 40,
            bolt: false,
        },
        "thunderstorm" => Streaks {
            slant: 0.36,
            count: 56,
            bolt: true,
        },
        "summerNight" => specks(Move::Twinkle, 26, 3.5),
        "snowstorm" => specks(Move::Down, 60, 3.0),
        "underwater" => specks(Move::Up, 22, 6.0),
        "cave" => Rings {
            centres: &[[200.0, 120.0]],
            spin: false,
        },
        "coffeeShop" => Grain([0.05, 1.4, -0.45]),
        "train" | "airplane" | "car" | "spaceship" => Bands,
        "city" => specks(Move::Twinkle, 40, 2.5),
        "library" => Grain([0.6, 1.5, -0.7]),
        "fan" | "vinyl" => Rings {
            centres: &[[200.0, 200.0]],
            spin: true,
        },
        "cabin" => Grain([0.04, 1.3, -0.4]),
        "green" => Grain([0.32, 1.8, -0.7]),
        "blue" => Grain([1.2, 2.0, -0.82]),
        "violet" => Grain([1.6, 2.0, -0.86]),
        "binaural" => Rings {
            centres: &[[120.0, 200.0], [280.0, 200.0]],
            spin: false,
        },
        "bowls" => Rings {
            centres: &[[200.0, 230.0]],
            spin: false,
        },
        "chimes" => specks(Move::Twinkle, 18, 4.0),
        "space" => specks(Move::Twinkle, 70, 2.4),
        // A sound this version doesn't know still gets a steady look of its own.
        _ => Grain([0.2, 1.6, -0.6]),
    }
}

fn css([r, g, b]: [f64; 3], scale: f64) -> String {
    let c = |v: f64| (v * scale).round().min(255.0);
    format!("rgb({} {} {})", c(r), c(g), c(b))
}

/// A fixed sequence of numbers in [0, 1), so a pattern looks the same every time.
struct Sequence(u32);

impl Sequence {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0) / 4_294_967_296.0
    }
}

struct Bounds([f64; 4]);

impl Bounds {
    fn new() -> Self {
        Self([
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ])
    }

    fn grow(&mut self, x: f64, y: f64, pad: f64) {
        let b = &mut self.0;
        b[0] = b[0].min(x - pad);
        b[1] = b[1].min(y - pad);
        b[2] = b[2].max(x + pad);
        b[3] = b[3].max(y + pad);
    }

    fn area(&self) -> [f64; 4] {
        let [x0, y0, x1, y1] = self.0;
        [
            (x0 - 4.0).floor(),
            (y0 - 4.0).floor(),
            (x1 - x0 + 8.0).ceil(),
            (y1 - y0 + 8.0).ceil(),
        ]
    }
}

/// Scenes are as tall as a cover, and as wide as their screen needs.
const SIDE: f64 = 400.0;

/// Rounded to one decimal, as JavaScript's `Number(v.toFixed(1))`.
fn tenths(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// How many shapes a picture `wide` times a cover's width holds.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn scaled(count: f64, wide: f64) -> u32 {
    (count * wide).round() as u32
}

/// Shapes drawn at the sound's strength.
fn shown(o: &str, svg: &str, area: [f64; 4], motions: Vec<Motion>) -> Layer {
    Layer {
        svg: format!(r#"<g opacity="{o}">{svg}</g>"#),
        defs: String::new(),
        area,
        motions,
        mask: None,
    }
}

/// A copy one cover away follows the shapes, so the loop is seamless.
fn drift(o: &str, shapes: &str, b: &Bounds, (dx, dy): (f64, f64), seconds: f64) -> Layer {
    let mut both = Bounds(b.0);
    let [x0, y0, x1, y1] = b.0;
    both.grow(x0 - dx, y0 - dy, 0.0);
    both.grow(x1 - dx, y1 - dy, 0.0);
    shown(
        o,
        &format!(
            r#"{shapes}<g transform="translate({} {})">{shapes}</g>"#,
            -dx, -dy
        ),
        both.area(),
        vec![
            Motion::new(Property::X, vec![0.0, dx], seconds),
            Motion::new(Property::Y, vec![0.0, dy], seconds),
        ],
    )
}

/// Each sound's own pattern, in a lighter shade of its colour, stronger when it's louder.
// Short geometry names match the app's `ambientArt.ts`, to keep the two in step.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)]
fn motif(id: &str, weight: f64, i: usize, across: f64) -> Vec<Layer> {
    let wide = across / SIDE;
    let stretch = if wide > 1.0 {
        format!(r#" transform="scale({wide} 1)""#)
    } else {
        String::new()
    };
    let whole = [0.0, 0.0, across, SIDE];
    let [h, sat, l] = hsl(id).map(f32::from);
    let ink = css(
        rgb([h, (sat + 10.0).min(100.0), (l + 24.0).min(92.0)]).map(f64::from),
        1.0,
    );
    let o = format!("{:.2}", 0.3 + 0.6 * weight);
    let mut next = Sequence(hash(id) % 997);
    let mut out = Vec::new();
    let o = o.as_str();
    match pattern(id) {
        Pattern::Grain([frequency, slope, offset]) => {
            let [r, g, b] = rgb([h, sat, (l + 24.0).min(92.0)]).map(|v| f64::from(v) / 255.0);
            // Grain fills the whole cover, so it stays softer than the drawn patterns.
            // Moving, it only breathes.
            let strong = 0.2 + 0.4 * weight;
            let soft = 0.1 + 0.2 * weight;
            out.push(Layer {
                defs: format!(
                    r#"<filter id="m{i}" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="{frequency}" numOctaves="2" seed="{}"/><feColorMatrix values="0 0 0 0 {r:.3} 0 0 0 0 {g:.3} 0 0 0 0 {b:.3} 0 0 0 {slope} {offset}"/></filter>"#,
                    7 + i
                ),
                svg: format!(r#"<rect width="{across}" height="400" filter="url(#m{i})"/>"#),
                area: whole,
                motions: vec![Motion::new(
                    Property::Opacity,
                    vec![strong, soft, strong],
                    9.0 + i as f64,
                )],
                mask: None,
            });
        }
        Pattern::Swells { flat } => {
            // Swells across the lower half, wider apart towards the front; flatter ones
            // run on. Each starts a wavelength further left and rolls one per loop.
            for k in 0..6_u32 {
                let k = f64::from(k);
                let y = if flat {
                    150.0 + k * 40.0
                } else {
                    214.0 + k * k * 5.0 + k * 18.0
                };
                let a = if flat { 4.0 + k } else { 8.0 + k * 2.5 };
                let w = if flat {
                    90.0 + k * 12.0
                } else {
                    50.0 + k * 8.0
                };
                let start = -20.0 - w;
                let mut d = format!("M{start} {y}");
                let mut x = start;
                while x < across + 20.0 {
                    let _ = write!(d, " q{} {} {} 0 t{} 0", w / 4.0, -a, w / 2.0, w / 2.0);
                    x += w;
                }
                let mut b = Bounds::new();
                b.grow(start, y - a, 4.0 + k);
                b.grow(x, y + a, 4.0 + k);
                let seconds = if flat { 4.0 } else { 7.0 } + k * 0.8;
                out.push(shown(
                    o,
                    &format!(
                        r#"<path d="{d}" fill="none" stroke="{ink}" stroke-width="{}" stroke-opacity="{:.2}" stroke-linecap="round"/>"#,
                        2.0 + k * 0.6,
                        0.45 + k * 0.1
                    ),
                    b.area(),
                    vec![
                        Motion::new(Property::X, vec![0.0, w / 2.0, w], seconds),
                        Motion::new(
                            Property::Y,
                            vec![0.0, if flat { 0.0 } else { -3.0 }, 0.0],
                            seconds,
                        ),
                    ],
                ));
            }
        }
        Pattern::Streaks { slant, count, bolt } => {
            // Slanted streaks falling across the cover; they reach further right so the
            // slant never uncovers a corner while they move.
            let mut rain = Sequence(41);
            let mut b = Bounds::new();
            let mut drops = String::new();
            // As JavaScript rounds the half up.
            for _ in 0..scaled(f64::from(count) * 1.5, wide) {
                let x = rain.next() * (across + 40.0 + 420.0 * slant) - 20.0;
                let y = rain.next() * 420.0 - 20.0;
                let len = if slant == 0.0 { 30.0 } else { 14.0 } + rain.next() * 22.0;
                let width = 1.5 + rain.next() * 1.5;
                b.grow(x, y, width);
                b.grow(x - len * slant, y + len, width);
                let _ = write!(
                    drops,
                    r#"<line x1="{x:.1}" y1="{y:.1}" x2="{:.1}" y2="{:.1}" stroke="{ink}" stroke-width="{width:.1}" stroke-opacity="{:.2}" stroke-linecap="round"/>"#,
                    x - len * slant,
                    y + len,
                    0.35 + rain.next() * 0.5
                );
            }
            let seconds = if slant == 0.0 { 3.0 } else { 5.0 };
            out.push(drift(o, &drops, &b, (-420.0 * slant, 420.0), seconds));
            if bolt {
                let mut flash =
                    Motion::new(Property::Opacity, vec![0.0, 0.0, 0.95, 0.2, 0.9, 0.0], 7.0);
                flash.key_times = Some(vec![0.0, 0.78, 0.8, 0.83, 0.86, 1.0]);
                out.push(shown(
                    o,
                    &format!(
                        r#"<path d="M{} 30 l-40 120 l32 0 l-46 130" fill="none" stroke="{ink}" stroke-width="5" stroke-linejoin="round"/>"#,
                        236.0 + (across - SIDE) / 2.0
                    ),
                    [172.0 + (across - SIDE) / 2.0, 20.0, 74.0, 270.0],
                    vec![flash],
                ));
            }
        }
        Pattern::Gusts => {
            // Long sweeping lines, some ending in a curl; their gusts flow along them.
            const PERIOD: f64 = 270.0;
            const LINES: [&str; 5] = [
                "M-10 92 C 90 60, 170 128, 262 92 S 372 70, 410 104",
                "M-10 150 C 70 132, 150 178, 236 150 c 30 -10, 40 -40, 14 -46 c -18 -4, -26 14, -12 22",
                "M30 262 C 120 236, 210 286, 300 252 S 390 232, 420 248",
                "M-10 318 C 80 300, 150 340, 220 318 c 28 -9, 34 -36, 10 -40 c -16 -2, -22 12, -10 18",
                "M120 206 C 190 192, 260 222, 330 200 S 400 190, 420 196",
            ];
            // A mountain's wind sits over a ridge.
            if id == "mountain" {
                out.push(shown(
                    o,
                    &format!(
                        r#"<path{stretch} d="M-10 360 L90 250 L150 300 L240 190 L330 290 L410 240" fill="none" stroke="{ink}" stroke-width="3" stroke-opacity="0.6" stroke-linejoin="round"/>"#
                    ),
                    whole,
                    Vec::new(),
                ));
            }
            // Each line stays in place as a mask while a strip of dashes slides beneath it.
            for (k, d) in LINES.iter().enumerate() {
                let kf = k as f64;
                let mut stripes = String::new();
                // Each line's gusts start at a different place, so the gaps don't line up.
                let mut x = -14.0 - PERIOD - ((k * 97) % 270) as f64;
                while x < across + 24.0 {
                    let _ = write!(
                        stripes,
                        r#"<rect x="{x}" y="0" width="140" height="400"/><rect x="{}" y="0" width="60" height="400"/>"#,
                        x + 180.0
                    );
                    x += PERIOD;
                }
                out.push(Layer {
                    svg: format!(
                        r#"<g opacity="{o}" fill="{ink}" fill-opacity="{:.2}">{stripes}</g>"#,
                        0.5 + (k % 3) as f64 * 0.15
                    ),
                    defs: String::new(),
                    area: [-14.0 - 2.0 * PERIOD, 0.0, across + 38.0 + 2.0 * PERIOD, 400.0],
                    motions: vec![Motion::new(
                        Property::X,
                        vec![0.0, PERIOD],
                        6.0 + kf * 1.3,
                    )],
                    mask: Some(format!(
                        r##"<path{stretch} d="{d}" fill="none" stroke="#fff" stroke-width="{}" stroke-linecap="round"/>"##,
                        3 - (k % 2)
                    )),
                });
            }
        }
        Pattern::Specks {
            movement,
            count,
            size,
        } => {
            // Embers and bubbles rise, snow falls, lights and stars twinkle.
            let mut b = Bounds::new();
            let mut dots = String::new();
            for k in 0..scaled(f64::from(count), wide) {
                let x = next.next() * across;
                let y = next.next() * 400.0;
                let r = size * (0.5 + next.next());
                let op = 0.4 + next.next() * 0.55;
                // Bubbles are drawn as rings rather than sparks.
                let fill = if matches!(movement, Move::Up) && id == "underwater" {
                    format!(r#"fill="none" stroke="{ink}" stroke-width="1.5""#)
                } else {
                    format!(r#"fill="{ink}""#)
                };
                // Only a few twinkle, each on its own.
                if matches!(movement, Move::Twinkle) && k % 3 == 0 {
                    let seconds = tenths(2.5 + next.next() * 3.0);
                    out.push(shown(
                        o,
                        &format!(r#"<circle cx="{x:.1}" cy="{y:.1}" r="{r:.1}" {fill}/>"#),
                        [
                            (x - r - 2.0).floor(),
                            (y - r - 2.0).floor(),
                            (2.0 * r + 4.0).ceil(),
                            (2.0 * r + 4.0).ceil(),
                        ],
                        vec![Motion::new(Property::Opacity, vec![op, 0.1, op], seconds)],
                    ));
                    continue;
                }
                b.grow(x, y, r + 2.0);
                let _ = write!(
                    dots,
                    r#"<circle cx="{x:.1}" cy="{y:.1}" r="{r:.1}" {fill} opacity="{op:.2}"/>"#
                );
            }
            match movement {
                Move::Up => out.push(drift(o, &dots, &b, (0.0, -400.0), 9.0)),
                Move::Down => out.push(drift(o, &dots, &b, (-80.0, 400.0), 7.0)),
                Move::Twinkle if !dots.is_empty() => out.push(shown(o, &dots, whole, Vec::new())),
                Move::Twinkle => {}
            }
        }
        Pattern::Rings { centres, spin } => {
            // Ripples spread from each centre; a turning record or fan spins its grooves.
            let gap = if spin { 16.0 } else { 26.0 };
            // Across a whole screen, ripples go on to its edges.
            let ripples = if wide > 1.0 {
                scaled((across / 2.0 + 60.0) / gap + 0.5, 1.0)
            } else {
                7
            };
            let fade = if spin {
                0.07
            } else {
                0.49 / f64::from(ripples)
            };
            for &[x, cy] in centres {
                let cx = x + (across - SIDE) / 2.0;
                let mut rings = String::new();
                for k in 1..=(if spin { 10 } else { ripples }) {
                    let kf = f64::from(k);
                    let r = 24.0 + kf * gap;
                    let dashes = if spin {
                        format!(r#" stroke-dasharray="{} {}""#, 40 + k * 9, 12 + k * 3)
                    } else {
                        String::new()
                    };
                    let ring = format!(
                        r#"<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="{ink}" stroke-width="{}" stroke-opacity="{:.2}"{dashes}/>"#,
                        if spin { 1.5 } else { 2.5 },
                        0.75 - kf * fade
                    );
                    if spin {
                        rings.push_str(&ring);
                    } else {
                        // Each ripple grows to the next one's place.
                        let mut grow = Motion::new(Property::Scale, vec![1.0, (r + gap) / r], 4.0);
                        grow.origin = Some([cx, cy]);
                        out.push(shown(
                            o,
                            &ring,
                            [cx - r - 3.0, cy - r - 3.0, 2.0 * r + 6.0, 2.0 * r + 6.0],
                            vec![grow],
                        ));
                    }
                }
                if spin {
                    let r = 24.0 + 10.0 * gap + 2.0;
                    let mut turn = Motion::new(
                        Property::Rotate,
                        vec![0.0, 360.0],
                        if id == "fan" { 6.0 } else { 12.0 },
                    );
                    turn.origin = Some([cx, cy]);
                    out.push(shown(
                        o,
                        &rings,
                        [cx - r, cy - r, 2.0 * r, 2.0 * r],
                        vec![turn],
                    ));
                }
            }
        }
        Pattern::Bands => {
            // Speed lines passing a window; each runs on to the left so its dashes can
            // slide in.
            for k in 0..9_u32 {
                let kf = f64::from(k);
                let y = 70.0 + kf * 32.0 + next.next() * 10.0;
                let width = 1.5 + next.next() * 2.0;
                let opacity = 0.4 + next.next() * 0.45;
                let dash = format!(
                    "{} {}",
                    (60.0 + next.next() * 120.0).round(),
                    (30.0 + next.next() * 60.0).round()
                );
                let seconds = tenths(2.0 + next.next() * 2.0);
                let run = 300.0 + kf * 20.0;
                out.push(shown(
                    o,
                    &format!(
                        r#"<line x1="{}" y1="{y:.1}" x2="{}" y2="{y:.1}" stroke="{ink}" stroke-width="{width:.1}" stroke-opacity="{opacity:.2}" stroke-linecap="round" stroke-dasharray="{dash}" stroke-dashoffset="{}"/>"#,
                        -20.0 - run,
                        across + 20.0,
                        -run
                    ),
                    [-24.0 - run, (y - 4.0).floor(), across + 48.0 + run, 8.0],
                    vec![Motion::new(Property::X, vec![0.0, run], seconds)],
                ));
            }
        }
        Pattern::Stems => {
            // Tree trunks with a few leaves; the trunks sway from their base.
            let mut leaves = String::new();
            for k in 0..scaled(9.0, wide) {
                let x = 24.0 + f64::from(k) * 44.0 + next.next() * 16.0;
                let top = 60.0 + next.next() * 140.0;
                let bend = (next.next() - 0.5) * 30.0;
                let seconds = tenths(6.0 + next.next() * 4.0);
                let width = 3.0 + next.next() * 4.0;
                let mut sway = Motion::new(
                    Property::Rotate,
                    vec![0.0, if k % 2 == 1 { 1.5 } else { -1.5 }, 0.0],
                    seconds,
                );
                sway.origin = Some([x.round(), 400.0]);
                out.push(shown(
                    o,
                    &format!(
                        r#"<path d="M{x:.1} 420 Q {:.1} {} {:.1} {top:.1}" fill="none" stroke="{ink}" stroke-width="{width:.1}" stroke-opacity="0.6" stroke-linecap="round"/>"#,
                        x + bend,
                        f64::midpoint(top, 200.0),
                        x + bend / 2.0
                    ),
                    [
                        (x - bend.abs() - 8.0).floor(),
                        (top - 8.0).floor(),
                        (2.0 * bend.abs() + 16.0).ceil(),
                        (436.0 - top).ceil(),
                    ],
                    vec![sway],
                ));
                let _ = write!(
                    leaves,
                    r#"<circle cx="{:.1}" cy="{top:.1}" r="{:.1}" fill="{ink}" opacity="0.35"/>"#,
                    x + bend / 2.0,
                    10.0 + next.next() * 14.0
                );
            }
            out.push(shown(o, &leaves, whole, Vec::new()));
        }
    }
    out
}

/// The cover's layers, bottom first: the mix's colours, each sound's pattern and the label.
#[must_use]
pub fn layers(mix: &Mix) -> Vec<Layer> {
    draw(mix, SIDE, false)
}

/// The same picture drawn `width` units wide and 400 tall to fill a screen, without the
/// record's label.
#[must_use]
pub fn scene(mix: &Mix, width: f64) -> Vec<Layer> {
    draw(mix, width, true)
}

fn draw(mix: &Mix, width: f64, scene: bool) -> Vec<Layer> {
    let wide = width / SIDE;
    let weights: Vec<(&str, f64)> = weights(mix)
        .into_iter()
        .map(|(id, w)| (id, f64::from(w)))
        .collect();
    // The base is the mix's average colour, so the whole cover shifts with it.
    let mut mean = [0.0_f64; 3];
    for &(id, weight) in &weights {
        for (m, c) in mean.iter_mut().zip(tint(id)) {
            *m += f64::from(c) * weight;
        }
    }
    if weights.is_empty() {
        mean = [60.0, 58.0, 56.0];
    }
    let single = weights.len() == 1;
    let mut out = vec![Layer::still(
        format!(r#"<rect width="{width}" height="400" fill="url(#g)"/>"#),
        format!(
            r#"<linearGradient id="g" x1="0" y1="0" x2="{width}" y2="400" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient>"#,
            css(mean, 0.62),
            css(mean, 0.2)
        ),
        [0.0, 0.0, width, SIDE],
    )];
    // The loudest sound is drawn last, on top. Each colour's light drifts around its place.
    for (i, &(id, weight)) in weights.iter().enumerate().rev() {
        let [sx, y] = if single {
            [200.0, 200.0]
        } else {
            spot(id).map(f64::from)
        };
        let x = (sx * wide).round();
        let r = (if single {
            300.0
        } else {
            150.0 + 230.0 * weight
        } * wide.sqrt())
        .round();
        let colour = css(tint(id).map(f64::from), 1.0);
        let fi = i as f64;
        out.push(Layer {
            defs: format!(
                r#"<radialGradient id="l{i}" cx="{x}" cy="{y}" r="{r}" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="{colour}" stop-opacity="{:.2}"/><stop offset="1" stop-color="{colour}" stop-opacity="0"/></radialGradient>"#,
                0.45 + 0.5 * weight
            ),
            svg: format!(
                r#"<rect x="{}" y="{}" width="{}" height="{}" fill="url(#l{i})"/>"#,
                x - r,
                y - r,
                2.0 * r,
                2.0 * r
            ),
            area: [x - r, y - r, 2.0 * r, 2.0 * r],
            motions: vec![
                Motion::new(Property::X, vec![0.0, 22.0, -14.0, 0.0], 13.0 + fi * 3.0),
                Motion::new(Property::Y, vec![0.0, -16.0, 20.0, 0.0], 17.0 + fi * 2.0),
            ],
            mask: None,
        });
    }
    for (i, &(id, weight)) in weights.iter().enumerate().rev() {
        out.extend(motif(id, weight, i, width));
    }
    if scene {
        return out;
    }
    let top = weights
        .first()
        .map_or(mean, |&(id, _)| tint(id).map(f64::from));
    out.push(Layer::still(
        format!(
            r##"<circle cx="200" cy="200" r="22" fill="{}" fill-opacity="0.9"/><circle cx="200" cy="200" r="3" fill="#141312"/>"##,
            css(top, 1.15)
        ),
        String::new(),
        [176.0, 176.0, 48.0, 48.0],
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mix(sounds: &[(&str, u8)]) -> Mix {
        let mut json = serde_json::Map::new();
        let mut layers = serde_json::Map::new();
        for &(id, level) in sounds {
            if ["white", "pink", "brown", "ocean", "rain", "wind"].contains(&id) {
                json.insert(id.into(), level.into());
            } else {
                layers.insert(id.into(), serde_json::json!({ "level": level }));
            }
        }
        json.insert("settings".into(), serde_json::json!({ "layers": layers }));
        serde_json::from_value(json.into()).expect("mix")
    }

    #[test]
    fn motions_loop_through_their_values() {
        let mut flash = Motion::new(Property::Opacity, vec![0.0, 1.0, 0.0], 4.0);
        assert!((flash.at(0.0)).abs() < 1e-9);
        assert!((flash.at(1.0) - 0.5).abs() < 1e-9);
        assert!((flash.at(2.0) - 1.0).abs() < 1e-9);
        assert!((flash.at(5.0) - 0.5).abs() < 1e-9, "loops");
        flash.key_times = Some(vec![0.0, 0.75, 1.0]);
        assert!((flash.at(1.5) - 0.5).abs() < 1e-9);
        assert!((flash.at(3.5) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn every_sound_draws_layers_that_only_move() {
        for sound in super::super::sounds() {
            let layers = layers(&mix(&[(sound.id, 60), ("rain", 30)]));
            // Background, two lights and the label at least, plus each sound's pattern.
            assert!(layers.len() > 4, "{}", sound.id);
            for layer in &layers {
                let [_, _, w, h] = layer.area;
                assert!(w > 0.0 && h > 0.0, "{}", sound.id);
                assert!(!layer.svg.contains("<animate"));
                for m in &layer.motions {
                    assert!(m.values.len() > 1 && m.seconds > 0.0, "{}", sound.id);
                }
            }
        }
    }

    #[test]
    fn a_scene_fills_its_width_and_leaves_out_the_label() {
        for sound in [
            "rain",
            "fireplace",
            "binaural",
            "mountain",
            "forest",
            "train",
            "pink",
        ] {
            let mix = mix(&[(sound, 60)]);
            let scene = scene(&mix, 711.0);
            assert_eq!(scene[0].area, [0.0, 0.0, 711.0, 400.0], "{sound}");
            assert!(scene.iter().all(|l| !l.svg.contains("#141312")), "{sound}");
            let reach = scene[2..].iter().map(|l| l.area[0] + l.area[2]);
            assert!(reach.fold(0.0, f64::max) > 640.0, "{sound}");
        }
    }

    #[test]
    fn a_mix_draws_the_same_cover_every_time() {
        let storm = mix(&[("thunderstorm", 70), ("wind", 40)]);
        assert_eq!(layers(&storm), layers(&storm));
        assert_ne!(layers(&storm), layers(&mix(&[("thunderstorm", 70)])));
        // Wind lines stay in place while their gusts slide beneath them.
        let gusts = layers(&storm)
            .into_iter()
            .filter(|l| l.mask.is_some())
            .count();
        assert_eq!(gusts, 5);
        assert!(
            layers(&Mix::default()).len() == 2,
            "a silent mix is a plain cover"
        );
    }
}
