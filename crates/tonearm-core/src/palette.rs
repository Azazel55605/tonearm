//! Colours taken from album artwork, used to tint glass and light the
//! background.
//!
//! The algorithm is integer-only and deterministic so the TypeScript port in
//! `@tonearm/design` produces identical results; both are tested against
//! `fixtures/palette.example.json`. Callers pass already-downsampled pixels
//! (about 32×32 is plenty).

use serde::{Deserialize, Serialize};

/// Colours derived from one piece of artwork, as `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtPalette {
    /// The most common colour. Tints glass.
    pub dominant: String,
    /// The most colourful common colour. Lights rims and the background.
    /// Equals `dominant` when the artwork has no saturated colours.
    pub vibrant: String,
}

#[derive(Default, Clone, Copy)]
struct Bucket {
    count: u32,
    r: u32,
    g: u32,
    b: u32,
}

impl Bucket {
    fn mean(self) -> [u8; 3] {
        let m = |sum: u32| u8::try_from(sum / self.count).unwrap_or(u8::MAX);
        [m(self.r), m(self.g), m(self.b)]
    }
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Extracts a palette from RGB pixels. Returns `None` for an empty slice.
///
/// Pixels are grouped into 512 buckets (3 bits per channel). The dominant
/// colour is the mean of the fullest bucket. The vibrant colour is the mean of
/// the bucket with the highest `count × chroma²` among buckets with mid
/// lightness (40–215) and chroma of at least 48. Ties go to the lower bucket.
pub fn extract(pixels: &[[u8; 3]]) -> Option<ArtPalette> {
    if pixels.is_empty() {
        return None;
    }
    let mut buckets = [Bucket::default(); 512];
    for &[r, g, b] in pixels {
        let key = (usize::from(r >> 5) << 6) | (usize::from(g >> 5) << 3) | usize::from(b >> 5);
        let bucket = &mut buckets[key];
        bucket.count += 1;
        bucket.r += u32::from(r);
        bucket.g += u32::from(g);
        bucket.b += u32::from(b);
    }

    let mut dominant: Option<Bucket> = None;
    let mut vibrant: Option<(u64, Bucket)> = None;
    for bucket in buckets.iter().copied().filter(|b| b.count > 0) {
        if dominant.is_none_or(|d| bucket.count > d.count) {
            dominant = Some(bucket);
        }
        let [r, g, b] = bucket.mean();
        let max = u32::from(r.max(g).max(b));
        let min = u32::from(r.min(g).min(b));
        let chroma = max - min;
        let lightness = max.midpoint(min);
        if (40..=215).contains(&lightness) && chroma >= 48 {
            let score = u64::from(bucket.count) * u64::from(chroma * chroma);
            if vibrant.is_none_or(|(s, _)| score > s) {
                vibrant = Some((score, bucket));
            }
        }
    }

    let dominant = dominant?.mean();
    let vibrant = vibrant.map_or(dominant, |(_, b)| b.mean());
    Some(ArtPalette {
        dominant: hex(dominant),
        vibrant: hex(vibrant),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_has_no_palette() {
        assert_eq!(extract(&[]), None);
    }

    #[test]
    fn grey_artwork_has_no_vibrant_colour() {
        let p = extract(&[[120, 120, 120]; 16]).unwrap();
        assert_eq!(p.dominant, "#787878");
        assert_eq!(p.vibrant, p.dominant);
    }

    #[test]
    fn small_saturated_area_wins_vibrant_not_dominant() {
        let mut px = vec![[30, 28, 26]; 90];
        px.extend([[200, 40, 40]; 10]);
        let p = extract(&px).unwrap();
        assert_eq!(p.dominant, "#1e1c1a");
        assert_eq!(p.vibrant, "#c82828");
    }

    #[derive(Deserialize)]
    struct Fixture {
        pixels: Vec<[u8; 3]>,
        expected: ArtPalette,
    }

    /// The TypeScript port is tested against the same fixture.
    #[test]
    fn matches_shared_fixture() {
        let f: Fixture =
            serde_json::from_str(include_str!("../../../fixtures/palette.example.json")).unwrap();
        assert_eq!(extract(&f.pixels).unwrap(), f.expected);
    }
}
