//! How ambient sound looks without an artwork file. The apps draw its cover
//! from the mix; lights and video covers use the same colours and places.
//! Keep `LOOKS` and `SPOTS` in the app's `ambientArt.ts` in step with this.
use super::Mix;

/// Hue, saturation and lightness per sound.
const TINTS: &[(&str, [u16; 3])] = &[
    ("white", [215, 14, 72]),
    ("pink", [338, 58, 64]),
    ("brown", [24, 52, 40]),
    ("ocean", [196, 68, 46]),
    ("rain", [226, 42, 52]),
    ("wind", [158, 32, 58]),
    ("fireplace", [18, 78, 52]),
    ("forest", [128, 38, 38]),
    ("river", [188, 56, 48]),
    ("waterfall", [198, 44, 62]),
    ("thunderstorm", [248, 30, 40]),
    ("summerNight", [64, 62, 56]),
    ("snowstorm", [205, 30, 84]),
    ("mountain", [172, 22, 56]),
    ("underwater", [184, 72, 34]),
    ("cave", [36, 18, 38]),
    ("coffeeShop", [28, 46, 42]),
    ("train", [8, 34, 46]),
    ("airplane", [204, 24, 64]),
    ("car", [348, 30, 44]),
    ("city", [42, 70, 58]),
    ("library", [40, 34, 60]),
    ("fan", [190, 14, 66]),
    ("cabin", [20, 44, 34]),
    ("vinyl", [355, 22, 34]),
    ("spaceship", [262, 40, 52]),
    ("green", [100, 44, 52]),
    ("blue", [210, 62, 58]),
    ("violet", [272, 48, 60]),
    ("binaural", [176, 48, 54]),
    ("drone", [282, 32, 44]),
    ("bowls", [44, 58, 54]),
    ("chimes", [58, 46, 70]),
    ("space", [236, 46, 40]),
];

/// The original six keep their places on the 400 × 400 cover.
const SPOTS: &[(&str, [u16; 2])] = &[
    ("white", [96, 84]),
    ("pink", [312, 92]),
    ("brown", [104, 316]),
    ("ocean", [304, 300]),
    ("rain", [204, 60]),
    ("wind", [64, 206]),
];

/// The app's FNV-1a hash, so a sound this table doesn't know yet still gets
/// the same look everywhere.
pub(crate) fn hash(id: &str) -> u32 {
    id.encode_utf16().fold(2_166_136_261_u32, |h, c| {
        (h ^ u32::from(c)).wrapping_mul(16_777_619)
    })
}

pub(crate) fn hsl(id: &str) -> [u16; 3] {
    TINTS.iter().find(|(key, _)| *key == id).map_or_else(
        || [u16::try_from(hash(id) % 360).unwrap_or_default(), 40, 52],
        |&(_, t)| t,
    )
}

/// A sound's colour as RGB.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn tint(id: &str) -> [u8; 3] {
    let [hue, sat, light] = hsl(id);
    rgb([f32::from(hue), f32::from(sat), f32::from(light)])
}

/// Hue in degrees, saturation and lightness in percent, as in CSS.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn rgb([hue, sat, light]: [f32; 3]) -> [u8; 3] {
    let (sat, light) = (sat / 100.0, light / 100.0);
    let chroma = sat * light.min(1.0 - light);
    let channel = |offset: f32| {
        let sector = (offset + hue / 30.0) % 12.0;
        let value = light - chroma * (sector - 3.0).min(9.0 - sector).clamp(-1.0, 1.0);
        (value * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [channel(0.0), channel(8.0), channel(4.0)]
}

#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn spot(id: &str) -> [f32; 2] {
    if let Some(&(_, [x, y])) = SPOTS.iter().find(|(key, _)| *key == id) {
        return [f32::from(x), f32::from(y)];
    }
    let angle = f64::from(hash(id) % 360).to_radians();
    [
        (200.0 + 128.0 * angle.cos()).round() as f32,
        (200.0 + 128.0 * angle.sin()).round() as f32,
    ]
}

/// Audible sounds and their share of the mix, loudest first; equal levels
/// go to the first key by name, as on the app's cover.
#[must_use]
pub fn weights(mix: &Mix) -> Vec<(&'static str, f32)> {
    let layers = mix.layers();
    let total: f32 = layers.iter().map(|&(_, level)| f32::from(level)).sum();
    let mut out: Vec<_> = layers
        .into_iter()
        .map(|(id, level)| (id, f32::from(level) / total))
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    out
}

/// The loudest sound's colour as `#rrggbb`, for lights.
#[must_use]
pub fn color(mix: &Mix) -> Option<String> {
    let (id, _) = weights(mix).into_iter().next()?;
    let [r, g, b] = tint(id);
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loudest_sound_sets_the_colour() {
        let mix = Mix {
            rain: 30,
            ocean: 70,
            ..Mix::default()
        };
        // hsl(196 68% 46%), as the app draws ocean.
        assert_eq!(color(&mix).as_deref(), Some("#269bc5"));
        let tie = Mix {
            rain: 50,
            ocean: 50,
            ..Mix::default()
        };
        assert_eq!(color(&tie).as_deref(), Some("#269bc5"));
        assert_eq!(color(&Mix::default()), None);
        let w = weights(&mix);
        assert_eq!(w[0].0, "ocean");
        assert!((w[0].1 - 0.7).abs() < 1e-6);
    }

    #[test]
    fn every_catalogue_sound_has_a_tint() {
        for sound in super::super::sounds() {
            assert!(
                TINTS.iter().any(|(id, _)| *id == sound.id),
                "{} needs a colour",
                sound.id
            );
        }
        // An unknown sound gets a steady place on the ring.
        let [x, y] = spot("someNewSound");
        assert!(((x - 200.0).hypot(y - 200.0) - 128.0).abs() < 1.0);
    }
}
