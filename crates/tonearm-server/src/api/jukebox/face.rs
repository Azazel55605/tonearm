//! The drawn face of a music card: a record slipping out of its sleeve, with
//! the code as the record's label and the tonearm from the app icon beside it.
//!
//! Everything is vector and in millimetres. Colours come from the cover, so
//! each album gets its own pressing. The code keeps what scanners need: dark
//! modules on a near-white label, finder eyes with the standard proportions
//! and about four clear modules all around, also towards the round rim.
use qrcode::{Color, EcLevel, QrCode};
use std::fmt::Write as _;

pub(super) type Rgb = [f32; 3];
const WHITE: Rgb = [255.; 3];
/// Width of the code relative to the label's radius.
pub(super) const CODE: f32 = 1.27;
const PLINTH: Rgb = [20., 19., 18.];

pub(super) fn parse(hex: &str) -> Option<Rgb> {
    let v = u32::from_str_radix(hex.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    let [_, r, g, b] = v.to_be_bytes();
    Some([f32::from(r), f32::from(g), f32::from(b)])
}

pub(super) fn css(c: Rgb) -> String {
    format!("rgb({:.0},{:.0},{:.0})", c[0], c[1], c[2])
}

fn mix(a: Rgb, b: Rgb, amount: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * amount)
}

/// WCAG relative luminance.
fn luminance(c: Rgb) -> f32 {
    let [r, g, b] = c.map(|v| {
        let v = v / 255.;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Move `c` towards `to` until it reads against `on`.
fn readable(c: Rgb, to: Rgb, on: Rgb, ratio: f32) -> Rgb {
    (0..=20u8)
        .map(|i| mix(c, to, f32::from(i) / 20.))
        .find(|c| contrast(*c, on) >= ratio)
        .unwrap_or(to)
}

fn hsl(hue: f32, s: f32, l: f32) -> Rgb {
    let a = s * l.min(1. - l);
    [0., 8., 4.].map(|n: f32| {
        let k = (n + hue / 30.) % 12.;
        255. * (l - a * (k - 3.).min(9. - k).clamp(-1., 1.))
    })
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Look {
    Paper,
    Ink,
    Sleeve,
}

/// Where the parts sit, in millimetres from the card's top-left corner.
pub(super) struct Plan {
    pub size: (f32, f32),
    /// Left, top and side of the cover.
    pub cover: (f32, f32, f32),
    /// Centre and radius of the record, and the radius of its label.
    pub disc: (f32, f32, f32, f32),
    /// The tonearm's pivot, elbow and headshell.
    pub arm: [(f32, f32); 3],
}

pub(super) struct Palette {
    background: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    vinyl: Rgb,
    groove: Rgb,
    label: Rgb,
    code: Rgb,
    glow: Rgb,
}

impl Palette {
    /// `cover` holds the artwork's dominant and vibrant colours. Without a
    /// cover the card's own ID picks a hue, so blank cards still differ.
    pub fn new(look: Look, cover: Option<(Rgb, Rgb)>, seed: u8) -> Self {
        let (dominant, vibrant) = cover.unwrap_or_else(|| generated(seed));
        let label = mix(WHITE, vibrant, 0.05);
        // A saturated code is still far darker than any scanner needs.
        let code = readable(mix(vibrant, PLINTH, 0.35), PLINTH, label, 9.);
        let dark = look != Look::Paper;
        let background = if dark {
            mix(PLINTH, dominant, 0.16)
        } else {
            mix(WHITE, vibrant, 0.13)
        };
        let text = if dark {
            [240., 235., 228.]
        } else {
            readable(mix(vibrant, PLINTH, 0.6), PLINTH, background, 11.)
        };
        // Coloured vinyl on paper, black vinyl with a hint of the cover otherwise.
        let vinyl = if dark {
            mix([11., 10., 9.], vibrant, 0.07)
        } else {
            // A cover without colour gets a classic black record.
            let colour = vibrant.iter().fold(0f32, |a, v| a.max(*v))
                - vibrant.iter().fold(255f32, |a, v| a.min(*v));
            mix(vibrant, PLINTH, if colour < 32. { 0.88 } else { 0.18 })
        };
        Self {
            background,
            text,
            muted: readable(mix(text, background, 0.38), text, background, 5.),
            groove: if dark {
                mix(vinyl, WHITE, 0.24)
            } else if luminance(vinyl) < 0.05 {
                mix(vinyl, WHITE, 0.3)
            } else {
                mix(vinyl, PLINTH, 0.55)
            },
            vinyl,
            label,
            code,
            glow: vibrant,
        }
    }
}

#[cfg(test)]
impl Palette {
    pub fn contrasts(&self) -> [f32; 3] {
        [
            contrast(self.code, self.label),
            contrast(self.text, self.background),
            contrast(self.muted, self.background),
        ]
    }
}

fn generated(seed: u8) -> (Rgb, Rgb) {
    let hue = f32::from(seed) * 360. / 256.;
    (hsl(hue, 0.42, 0.24), hsl((hue + 28.) % 360., 0.52, 0.56))
}

/// A stand-in cover: the grooves of the app icon, and what the card holds.
fn blank_cover(svg: &mut String, plan: &Plan, look: Look, kind: &str, id: &str, seed: u8) {
    let (dominant, vibrant) = generated(seed);
    let (x, y, side) = plan.cover;
    let (w, h) = plan.size;
    let (x, y, side, rx) = if look == Look::Sleeve {
        (0., 0., w.max(h), 0.)
    } else {
        (x, y, side, side * 0.035)
    };
    let (cx, cy) = (x + side * 0.4, y + side * 0.6);
    let _ = write!(
        svg,
        r#"<defs><linearGradient id="c{id}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient><clipPath id="s{id}"><rect x="{x}" y="{y}" width="{side}" height="{side}" rx="{rx}"/></clipPath></defs><g clip-path="url(#s{id})"><rect x="{x}" y="{y}" width="{side}" height="{side}" fill="url(#c{id})"/>"#,
        css(mix(dominant, vibrant, 0.55)),
        css(dominant),
    );
    for i in 0..13u8 {
        let _ = write!(
            svg,
            r##"<circle cx="{cx:.2}" cy="{cy:.2}" r="{:.2}" fill="none" stroke="#fff" stroke-opacity="{}" stroke-width="{:.2}"/>"##,
            side * (0.2 + 0.075 * f32::from(i)),
            if i % 3 == 0 { 0.2 } else { 0.1 },
            side * 0.006,
        );
    }
    let icon = match kind {
        "playlist" => "M16 5H3M11 12H3M11 19H3M21 16V5M21 16a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
        "station" => {
            "M16.2 7.8a6 6 0 0 1 0 8.4M19 5a10 10 0 0 1 0 14M5 19A10 10 0 0 1 5 5M7.8 16.2a6 6 0 0 1 0-8.4M14 12a2 2 0 1 1-4 0a2 2 0 1 1 4 0"
        }
        "scene" => "M10 8h4M12 21v-9M12 8V3M17 16h4M19 12V3M19 21v-5M3 14h4M5 10V3M5 21v-7",
        _ => "M22 12a10 10 0 1 1-20 0a10 10 0 1 1 20 0M14 12a2 2 0 1 1-4 0a2 2 0 1 1 4 0",
    };
    if look == Look::Sleeve {
        svg.push_str("</g>");
        return;
    }
    let glyph = side * 0.3;
    let _ = write!(
        svg,
        r##"<circle cx="{cx:.2}" cy="{cy:.2}" r="{:.2}" fill="{}"/><g transform="translate({:.2} {:.2}) scale({:.4})" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="{icon}"/></g></g>"##,
        side * 0.24,
        css(mix(dominant, PLINTH, 0.35)),
        cx - glyph / 2.,
        cy - glyph / 2.,
        glyph / 24.,
    );
}

/// The code itself, `size` millimetres wide and centred on `cx`, `cy`.
/// Vertical runs become rounded bars, like a level meter, and the middle
/// carries a small record.
fn code(svg: &mut String, code: &QrCode, (cx, cy): (f32, f32), size: f32, ink: Rgb, label: Rgb) {
    let n = code.width();
    #[allow(clippy::cast_precision_loss)] // At most 41 modules.
    let modules = n as f32;
    let unit = size / modules;
    // The middle carries the spindle. Error correction restores those few modules.
    let middle = modules / 2.;
    let hole = 2.4f32;
    let eye = |x: usize, y: usize| {
        (y < 7 && (x < 7 || x >= n - 7)) || (x < 7 && y >= n - 7)
            // Versions 2–6 have a single alignment mark, centred on n - 7.
            || ((n - 9..n - 4).contains(&x) && (n - 9..n - 4).contains(&y))
    };
    #[allow(clippy::cast_precision_loss)]
    let dark = |x: usize, y: usize| {
        let (dx, dy) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
        code[(x, y)] == Color::Dark && !eye(x, y) && dx.hypot(dy) > hole + 0.6
    };
    let _ = write!(
        svg,
        r#"<g transform="translate({:.3} {:.3}) scale({unit:.5})" fill="{}" stroke="{}"><path fill="none" stroke-width=".92" stroke-linecap="round" d=""#,
        cx - size / 2.,
        cy - size / 2.,
        css(ink),
        css(ink),
    );
    for x in 0..n {
        let mut y = 0;
        while y < n {
            let start = y;
            while y < n && dark(x, y) {
                y += 1;
            }
            if y > start {
                // A zero-length line with round caps is a dot.
                let _ = write!(svg, "M{x}.5 {start}.5v{}", y - start - 1);
            } else {
                y += 1;
            }
        }
    }
    svg.push_str("\"/>");
    // Each eye is a turntable from above: a square plinth, a round platter.
    // Decoders find the code by the outer corners, so those stay (almost)
    // square. Rounding them more made strict decoders miss the code.
    let far = modules - 3.5;
    for (x, y, half, platter, dot) in [
        (3.5, 3.5, 3.5, 2.5, 1.5),
        (far, 3.5, 3.5, 2.5, 1.5),
        (3.5, far, 3.5, 2.5, 1.5),
        (modules - 6.5, modules - 6.5, 2.5, 1.5, 0.6),
    ] {
        let _ = write!(
            svg,
            r#"<g stroke="none"><rect x="{}" y="{}" width="{side}" height="{side}" rx=".2"/><circle cx="{x}" cy="{y}" r="{platter}" fill="{}"/><circle cx="{x}" cy="{y}" r="{dot}"/></g>"#,
            x - half,
            y - half,
            css(label),
            side = half * 2.,
        );
    }
    let _ = write!(
        svg,
        r#"<circle cx="{middle}" cy="{middle}" r="{hole}" stroke="none"/><circle cx="{middle}" cy="{middle}" r="1.6" fill="none" stroke="{0}" stroke-width=".22" stroke-opacity=".6"/><circle cx="{middle}" cy="{middle}" r=".75" fill="{0}" stroke="none"/></g>"#,
        css(label)
    );
}

fn record(svg: &mut String, plan: &Plan, p: &Palette, look: Look, id: &str) {
    let (cx, cy, r, label) = plan.disc;
    let opacity = if look == Look::Sleeve { 0.8 } else { 1. };
    let _ = write!(
        svg,
        r#"<g><circle cx="{cx}" cy="{cy}" r="{r}" fill="{}" fill-opacity="{opacity}"/><g fill="none" stroke="{}">"#,
        css(p.vinyl),
        css(p.groove),
    );
    // The gaps between songs fall in different places on every card.
    let bytes = id.as_bytes();
    let step = 0.62;
    let mut at = label + 1.7;
    let mut i = 0usize;
    let mut gap = 3 + usize::from(bytes[0] % 5);
    while at < r - 0.9 {
        if i == gap {
            gap += 5 + usize::from(bytes[(i + 1) % bytes.len()] % 7);
            at += step * 0.9;
        } else {
            let faint = 0.3 + 0.1 * f32::from(bytes[i % bytes.len()] % 4);
            let _ = write!(
                svg,
                r#"<circle cx="{cx}" cy="{cy}" r="{at:.2}" stroke-width=".13" stroke-opacity="{faint:.1}"/>"#
            );
        }
        at += step;
        i += 1;
    }
    svg.push_str("</g>");
    // Light catches the grooves in two opposite wedges that fade outwards.
    let shine = if look == Look::Sleeve { 0.022 } else { 0.034 };
    for i in 0..14u8 {
        let angle = if i % 2 == 0 { -52f32 } else { 128. };
        let spread = 2. + 2.4 * f32::from(i / 2);
        let point = |a: f32| {
            let a = a.to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        };
        let ((x1, y1), (x2, y2)) = (point(angle - spread), point(angle + spread));
        let _ = write!(
            svg,
            r##"<path d="M{cx} {cy}L{x1:.2} {y1:.2}A{r} {r} 0 0 1 {x2:.2} {y2:.2}z" fill="#fff" fill-opacity="{shine}"/>"##
        );
    }
    let _ = write!(
        svg,
        r#"<circle cx="{cx}" cy="{cy}" r="{label}" fill="{}"/><circle cx="{cx}" cy="{cy}" r="{:.2}" fill="none" stroke="{}" stroke-width=".16"/></g>"#,
        css(p.label),
        label - 0.45,
        css(mix(p.label, p.code, 0.45)),
    );
}

/// Curved text above and below the code, as on a record label.
fn label_text(svg: &mut String, plan: &Plan, p: &Palette, id: &str) {
    let (cx, cy, _, label) = plan.disc;
    let size = label * 0.105;
    // Baselines sit so both lines keep the same distance from the rim.
    let (top, bottom) = (label * 0.84, label * 0.84 + size * 0.72);
    let _ = write!(
        svg,
        r##"<path id="t{id}" d="M{:.2} {cy}A{top:.2} {top:.2} 0 0 1 {:.2} {cy}" fill="none"/><path id="b{id}" d="M{:.2} {cy}A{bottom:.2} {bottom:.2} 0 0 0 {:.2} {cy}" fill="none"/><g class="label" font-size="{size:.2}" fill="{}" text-anchor="middle"><text><textPath href="#t{id}" startOffset="50%">TONEARM</textPath></text><text><textPath href="#b{id}" startOffset="50%">{}</textPath></text></g>"##,
        cx - top,
        cx + top,
        cx - bottom,
        cx + bottom,
        css(p.code),
        id[..6].to_ascii_uppercase(),
    );
}

fn tonearm(svg: &mut String, plan: &Plan, p: &Palette) {
    let [(px, py), (ex, ey), (hx, hy)] = plan.arm;
    let unit = plan.disc.3 / 14.;
    let angle = (hy - ey).atan2(hx - ex).to_degrees();
    // The counterweight continues the arm past its pivot.
    let (dx, dy) = (px - ex, py - ey);
    let length = dx.hypot(dy);
    let (wx, wy) = (px + dx / length * 4.2 * unit, py + dy / length * 4.2 * unit);
    // On paper the arm crosses both the card and the record. A dark arm would
    // vanish on black vinyl, so there it turns to a brushed grey.
    let metal = if contrast(p.text, p.vinyl) < 1.8 {
        mix(p.text, p.background, 0.42)
    } else {
        p.text
    };
    let (metal, base) = (css(metal), css(p.background));
    let _ = write!(
        svg,
        r#"<g fill="none" stroke="{metal}" stroke-linecap="round" stroke-linejoin="round"><path d="M{wx:.2} {wy:.2}L{px} {py}L{ex} {ey}L{hx} {hy}" stroke="{base}" stroke-opacity=".35" stroke-width="{:.2}"/><path d="M{px} {py}L{wx:.2} {wy:.2}" stroke-width="{:.2}"/><path d="M{px} {py}L{ex} {ey}L{hx} {hy}" stroke-width="{:.2}"/><circle cx="{px}" cy="{py}" r="{:.2}" fill="{metal}" stroke="none"/><circle cx="{px}" cy="{py}" r="{:.2}" fill="{base}" stroke="none"/><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{:.2}" transform="rotate({angle:.1} {hx} {hy})" fill="{metal}" stroke="none"/></g>"#,
        1.5 * unit,
        2.3 * unit,
        0.95 * unit,
        2.5 * unit,
        0.95 * unit,
        hx - 1.6 * unit,
        hy - 1.2 * unit,
        3.6 * unit,
        2.4 * unit,
        0.5 * unit,
    );
}

pub(super) struct Face<'a> {
    pub plan: &'a Plan,
    pub look: Look,
    pub palette: &'a Palette,
    pub kind: &'a str,
    pub id: &'a str,
    pub uri: &'a str,
    pub seed: u8,
    pub has_cover: bool,
}

/// Two layers. The cover image goes between them, over the record on a
/// normal card and under everything in the edge-to-edge style.
pub(super) fn draw(f: &Face) -> Result<(String, String), String> {
    let qr = QrCode::with_error_correction_level(f.uri.as_bytes(), EcLevel::M)
        .map_err(|e| e.to_string())?;
    let (w, h) = f.plan.size;
    let (cx, cy, radius, label) = f.plan.disc;
    let open =
        |class: &str| format!(r#"<svg class="{class}" viewBox="0 0 {w} {h}" aria-hidden="true">"#);
    let (mut under, mut over) = (open("under"), open("over"));
    let (p, id) = (f.palette, f.id);
    let _ = write!(
        under,
        r#"<rect width="{w}" height="{h}" fill="{}"/>"#,
        css(p.background)
    );
    if f.look == Look::Sleeve {
        if !f.has_cover {
            blank_cover(&mut under, f.plan, f.look, f.kind, id, f.seed);
        }
        // Darkens the corner that holds the text, whatever the cover shows.
        let base = css(mix(PLINTH, p.background, 0.5));
        let _ = write!(
            over,
            r#"<defs><linearGradient id="g{id}" x1=".25" y1="1" x2=".45" y2=".1"><stop offset="0" stop-color="{base}" stop-opacity=".96"/><stop offset=".42" stop-color="{base}" stop-opacity=".82"/><stop offset="1" stop-color="{base}" stop-opacity="0"/></linearGradient></defs><rect width="{w}" height="{h}" fill="url(#g{id})"/>"#
        );
        record(&mut over, f.plan, p, f.look, id);
    } else {
        if f.look == Look::Ink {
            let _ = write!(
                under,
                r#"<defs><radialGradient id="g{id}" gradientUnits="userSpaceOnUse" cx="{cx}" cy="{cy}" r="{:.1}"><stop offset=".55" stop-color="{glow}" stop-opacity=".42"/><stop offset="1" stop-color="{glow}" stop-opacity="0"/></radialGradient></defs><rect width="{w}" height="{h}" fill="url(#g{id})"/>"#,
                radius * 1.75,
                glow = css(p.glow),
            );
        }
        record(&mut under, f.plan, p, f.look, id);
        if !f.has_cover {
            blank_cover(&mut over, f.plan, f.look, f.kind, id, f.seed);
        }
    }
    code(&mut over, &qr, (cx, cy), label * CODE, p.code, p.label);
    label_text(&mut over, f.plan, p, id);
    tonearm(&mut over, f.plan, p);
    under.push_str("</svg>");
    over.push_str("</svg>");
    Ok((under, over))
}
