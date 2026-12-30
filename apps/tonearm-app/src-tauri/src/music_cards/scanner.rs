/// `CameraX` supplies unrotated, tightly packed 8-bit luma. Keep the whole frame
/// so a code near the edge of a landscape or tablet preview remains readable.
pub(crate) fn decode(pixels: &[u8], width: usize, height: usize) -> Option<String> {
    if width.min(height) < 21 || width.checked_mul(height)? != pixels.len() {
        return None;
    }
    let at = |x, y| pixels[y * width + x];
    let (cx, cy) = (
        2 * i64::try_from(width).ok()?,
        2 * i64::try_from(height).ok()?,
    );
    // Adaptive thresholding handles uneven lighting. A second pass preserves
    // antialiased dots in the small record labels on printed wallet cards.
    for adaptive in [true, false] {
        let mut image = if adaptive {
            rqrr::PreparedImage::prepare_from_greyscale(width, height, at)
        } else {
            rqrr::PreparedImage::prepare_from_bitmap(width, height, |x, y| at(x, y) < 182)
        };
        let mut grids = image.detect_grids();
        grids.sort_by_key(|grid| {
            let dx = grid.bounds.iter().map(|p| i64::from(p.x)).sum::<i64>() - cx;
            let dy = grid.bounds.iter().map(|p| i64::from(p.y)).sum::<i64>() - cy;
            dx * dx + dy * dy
        });
        if let Some(text) = grids
            .into_iter()
            .find_map(|grid| grid.decode().ok().map(|(_, text)| text))
        {
            return Some(text);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::decode;
    use qrcode::{Color, QrCode};

    #[test]
    fn reads_camera_luma_in_all_four_orientations() {
        let uri = "tonearm://card/009f3a61c2d49f3a61c2d49f3a61c2d4";
        let code = QrCode::new(uri.as_bytes()).unwrap();
        let size = (code.width() + 8) * 5;
        let mut plane = vec![225; size * size];
        for y in 0..code.width() * 5 {
            for x in 0..code.width() * 5 {
                if code[(x / 5, y / 5)] == Color::Dark {
                    plane[(y + 20) * size + x + 20] = 45;
                }
            }
        }
        for _ in 0..4 {
            assert_eq!(decode(&plane, size, size).as_deref(), Some(uri));
            let original = plane.clone();
            for (i, pixel) in plane.iter_mut().enumerate() {
                *pixel = original[(i % size) * size + size - 1 - i / size];
            }
        }
        assert_eq!(decode(&plane[1..], size, size), None);
        assert_eq!(decode(&vec![128; size * size], size, size), None);
    }
}
