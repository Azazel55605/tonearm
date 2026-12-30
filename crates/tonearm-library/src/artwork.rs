//! Choosing album artwork and making thumbnails and colour palettes.
//!
//! Priority, best first:
//!
//! 1. An image in the album folder named `cover`, `folder`, `front`, `album`
//!    or `albumart…` (in that order). Folder images are usually the full
//!    resolution scan.
//! 2. An embedded front cover.
//! 3. An embedded picture with an unspecified purpose.
//! 4. Any other image in the folder, except ones that are clearly not the
//!    front (`back`, `cd`, `disc`, `inlay`, `booklet`, `tray`, …).

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader};
use tonearm_core::palette::{self, ArtPalette};

use crate::tags::EmbeddedPicture;

/// Where an album's artwork comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtworkSource {
    File(PathBuf),
    /// Index into the track's embedded pictures.
    Embedded(usize),
}

const FRONT_NAMES: &[&str] = &["cover", "folder", "front", "album"];
const NOT_FRONT: &[&str] = &[
    "back", "cd", "disc", "disk", "inlay", "inside", "booklet", "tray", "matrix", "spine",
];

/// Rank of a folder image: lower is better; `None` if never used.
fn folder_rank(path: &Path) -> Option<usize> {
    let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
    if let Some(i) = FRONT_NAMES.iter().position(|n| stem == *n) {
        return Some(i);
    }
    if stem.starts_with("albumart") {
        return Some(FRONT_NAMES.len());
    }
    let words: Vec<&str> = stem
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words
        .iter()
        .any(|w| NOT_FRONT.iter().any(|n| w.starts_with(n)))
    {
        return None;
    }
    // Generic images rank after embedded art (see `choose`).
    Some(100)
}

/// Picks the artwork for an album from the images in its folder and the
/// pictures embedded in one of its tracks.
#[must_use]
pub fn choose(folder_images: &[PathBuf], embedded: &[EmbeddedPicture]) -> Option<ArtworkSource> {
    let best_file = folder_images
        .iter()
        .filter_map(|p| folder_rank(p).map(|r| (r, p)))
        .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    if let Some((rank, path)) = best_file
        && rank < 100
    {
        return Some(ArtworkSource::File(path.clone()));
    }
    if let Some(i) = embedded.iter().position(|p| p.front_cover) {
        return Some(ArtworkSource::Embedded(i));
    }
    if let Some(i) = embedded.iter().position(|p| p.kind.is_none()) {
        return Some(ArtworkSource::Embedded(i));
    }
    best_file.map(|(_, p)| ArtworkSource::File(p.clone()))
}

/// Facts about an artwork image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtworkInfo {
    pub width: u32,
    pub height: u32,
    pub mime: &'static str,
    pub palette: Option<ArtPalette>,
}

#[derive(Debug, thiserror::Error)]
#[error("artwork: {0}")]
pub struct ArtworkError(String);

fn decode(bytes: &[u8]) -> Result<(DynamicImage, ImageFormat), ArtworkError> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| ArtworkError(e.to_string()))?;
    let format = reader
        .format()
        .ok_or_else(|| ArtworkError("unknown image format".into()))?;
    let img = reader.decode().map_err(|e| ArtworkError(e.to_string()))?;
    Ok((img, format))
}

/// Decodes an image and computes its size and colour palette.
///
/// # Errors
/// Returns [`ArtworkError`] if the image can't be decoded.
pub fn inspect(bytes: &[u8]) -> Result<ArtworkInfo, ArtworkError> {
    let (img, format) = decode(bytes)?;
    Ok(image_info(&img, format))
}

fn image_info(img: &DynamicImage, format: ImageFormat) -> ArtworkInfo {
    let small = img.resize_exact(32, 32, FilterType::Triangle).to_rgb8();
    let pixels: Vec<[u8; 3]> = small.pixels().map(|p| p.0).collect();
    ArtworkInfo {
        width: img.width(),
        height: img.height(),
        mime: match format {
            ImageFormat::Png => "image/png",
            ImageFormat::WebP => "image/webp",
            _ => "image/jpeg",
        },
        palette: palette::extract(&pixels),
    }
}

/// Reads the palette and generates a cover preview from one decoded image.
///
/// # Errors
/// Returns an error if decoding or JPEG encoding fails.
pub fn inspect_with_thumbnail(
    bytes: &[u8],
    max_side: u32,
) -> Result<(ArtworkInfo, Vec<u8>), ArtworkError> {
    let (img, format) = decode(bytes)?;
    Ok((image_info(&img, format), encode_thumbnail(img, max_side)?))
}

/// Makes a JPEG thumbnail whose longest side is at most `max_side` pixels.
/// Images that are already small enough are re-encoded, not enlarged.
///
/// # Errors
/// Returns [`ArtworkError`] if the image can't be decoded or encoded.
pub fn thumbnail(bytes: &[u8], max_side: u32) -> Result<Vec<u8>, ArtworkError> {
    let (img, _) = decode(bytes)?;
    encode_thumbnail(img, max_side)
}

fn encode_thumbnail(img: DynamicImage, max_side: u32) -> Result<Vec<u8>, ArtworkError> {
    let img = if img.width() > max_side || img.height() > max_side {
        img.resize(max_side, max_side, FilterType::Lanczos3)
    } else {
        img
    };
    let mut out = Cursor::new(Vec::new());
    let rgb = DynamicImage::ImageRgb8(img.to_rgb8());
    rgb.write_to(&mut out, ImageFormat::Jpeg)
        .map_err(|e| ArtworkError(e.to_string()))?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    fn pic(front: bool) -> EmbeddedPicture {
        EmbeddedPicture {
            front_cover: front,
            kind: None,
            mime: Some("image/png".into()),
            data: vec![1],
        }
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names
            .iter()
            .map(|n| PathBuf::from(format!("/a/{n}")))
            .collect()
    }

    #[test]
    fn named_folder_image_beats_embedded() {
        let files = paths(&["scan.jpg", "Folder.JPG", "cover.png"]);
        assert_eq!(
            choose(&files, &[pic(true)]),
            Some(ArtworkSource::File(PathBuf::from("/a/cover.png")))
        );
        assert_eq!(
            choose(&paths(&["AlbumArt_{X}_Large.jpg"]), &[pic(true)]),
            Some(ArtworkSource::File(PathBuf::from(
                "/a/AlbumArt_{X}_Large.jpg"
            )))
        );
    }

    #[test]
    fn embedded_front_beats_other_embedded_and_generic_files() {
        let files = paths(&["scan.jpg"]);
        assert_eq!(
            choose(&files, &[pic(false), pic(true)]),
            Some(ArtworkSource::Embedded(1))
        );
        assert_eq!(
            choose(&files, &[pic(false)]),
            Some(ArtworkSource::Embedded(0))
        );
    }

    #[test]
    fn embedded_material_is_not_a_front_cover() {
        let mut back = pic(false);
        back.kind = Some(crate::materials::Kind::Back);
        assert!(choose(&[], &[back.clone()]).is_none());
        assert_eq!(
            choose(&[], &[back, pic(false)]),
            Some(ArtworkSource::Embedded(1))
        );
    }

    #[test]
    fn generic_file_used_last_and_back_covers_never() {
        assert_eq!(
            choose(&paths(&["back.jpg", "zz.jpg", "scan.jpg"]), &[]),
            Some(ArtworkSource::File(PathBuf::from("/a/scan.jpg")))
        );
        assert_eq!(
            choose(&paths(&["Back Cover.jpg", "cd1.png", "inlay.jpg"]), &[]),
            None
        );
        assert_eq!(choose(&[], &[]), None);
    }

    #[test]
    fn inspect_and_thumbnail() {
        let png = testing::png(600, 400, [50, 78, 112]);
        let info = inspect(&png).unwrap();
        assert_eq!(
            (info.width, info.height, info.mime),
            (600, 400, "image/png")
        );
        assert_eq!(info.palette.unwrap().dominant, "#324e70");

        let thumb = thumbnail(&png, 300).unwrap();
        let t = inspect(&thumb).unwrap();
        assert_eq!((t.width, t.height, t.mime), (300, 200, "image/jpeg"));

        assert!(inspect(b"nope").is_err());
    }
}
