//! Generates small, valid music files for tests, so no copyrighted or binary
//! fixtures need to be committed. Enabled for this crate's tests and, through
//! the `testing` feature, for other crates' tests.

use std::io::Cursor;
use std::path::Path;

use lofty::config::WriteOptions;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::{Accessor, ItemKey, TagExt};
use lofty::tag::{Tag, TagType};

/// Tags to write into a generated file.
#[derive(Debug, Clone, Copy, Default)]
pub struct FixtureTags<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub album_artist: Option<&'a str>,
    /// (number, total); total 0 means unknown.
    pub track: Option<(u32, u32)>,
    pub disc: Option<(u32, u32)>,
    pub year: Option<i32>,
    pub genre: Option<&'a str>,
    /// Extra Vorbis comments (FLAC only).
    pub extra: &'a [(&'a str, &'a str)],
}

/// Deterministic pseudo-random bytes, standing in for encoded audio.
#[must_use]
pub fn payload(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x.to_le_bytes()[0]
        })
        .collect()
}

/// A solid-colour PNG.
///
/// # Panics
/// Panics if encoding fails, which can't happen for valid sizes.
#[must_use]
pub fn png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(width, height, image::Rgb(rgb));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .expect("PNG encoding");
    out.into_inner()
}

fn block(out: &mut Vec<u8>, kind: u8, last: bool, body: &[u8]) {
    out.push(kind | if last { 0x80 } else { 0 });
    let len = u32::try_from(body.len()).expect("block size");
    out.extend_from_slice(&len.to_be_bytes()[1..]);
    out.extend_from_slice(body);
}

fn u32le(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(&u32::try_from(s.len()).expect("length").to_le_bytes());
    out.extend_from_slice(s);
}

fn u32be(out: &mut Vec<u8>, s: &[u8]) {
    out.extend_from_slice(&u32::try_from(s.len()).expect("length").to_be_bytes());
    out.extend_from_slice(s);
}

/// Writes a FLAC file with STREAMINFO, Vorbis comments, an optional front
/// cover and `payload` bytes standing in for audio frames. Tag readers only
/// need the metadata blocks; the file is not decodable audio.
///
/// # Panics
/// Panics on I/O errors.
pub fn write_flac(
    path: &Path,
    tags: &FixtureTags<'_>,
    sample_rate: u32,
    bits: u8,
    total_samples: u64,
    cover_png: Option<&[u8]>,
) {
    let mut out = b"fLaC".to_vec();

    let mut si = Vec::with_capacity(34);
    si.extend_from_slice(&4096u16.to_be_bytes());
    si.extend_from_slice(&4096u16.to_be_bytes());
    si.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    let channels: u64 = 2;
    let packed: u64 = (u64::from(sample_rate) << 44)
        | ((channels - 1) << 41)
        | ((u64::from(bits) - 1) << 36)
        | (total_samples & 0xF_FFFF_FFFF);
    si.extend_from_slice(&packed.to_be_bytes());
    si.extend_from_slice(&[0; 16]);
    block(&mut out, 0, false, &si);

    let mut comments: Vec<String> = vec![
        format!("TITLE={}", tags.title),
        format!("ARTIST={}", tags.artist),
        format!("ALBUM={}", tags.album),
    ];
    if let Some(a) = tags.album_artist {
        comments.push(format!("ALBUMARTIST={a}"));
    }
    if let Some((n, t)) = tags.track {
        comments.push(format!("TRACKNUMBER={n}"));
        if t > 0 {
            comments.push(format!("TRACKTOTAL={t}"));
        }
    }
    if let Some((n, t)) = tags.disc {
        comments.push(format!("DISCNUMBER={n}"));
        if t > 0 {
            comments.push(format!("DISCTOTAL={t}"));
        }
    }
    if let Some(y) = tags.year {
        comments.push(format!("DATE={y}"));
    }
    if let Some(g) = tags.genre {
        comments.push(format!("GENRE={g}"));
    }
    for (k, v) in tags.extra {
        comments.push(format!("{k}={v}"));
    }
    let mut vc = Vec::new();
    u32le(&mut vc, b"tonearm fixtures");
    vc.extend_from_slice(&u32::try_from(comments.len()).expect("count").to_le_bytes());
    for c in &comments {
        u32le(&mut vc, c.as_bytes());
    }
    block(&mut out, 4, cover_png.is_none(), &vc);

    if let Some(png) = cover_png {
        let mut pic = Vec::new();
        pic.extend_from_slice(&3u32.to_be_bytes());
        u32be(&mut pic, b"image/png");
        u32be(&mut pic, b"");
        pic.extend_from_slice(&[0; 16]);
        u32be(&mut pic, png);
        block(&mut out, 6, true, &pic);
    }

    let seed = u32::try_from(tags.title.len()).unwrap_or(0) ^ sample_rate;
    out.extend(payload(48 * 1024, seed));
    std::fs::write(path, out).expect("write FLAC fixture");
}

/// Writes a PCM WAV file of silence with an `ID3v2` tag.
///
/// # Panics
/// Panics on I/O or tag-writing errors.
pub fn write_wav(
    path: &Path,
    tags: &FixtureTags<'_>,
    sample_rate: u32,
    bits: u16,
    frames: u32,
    cover_png: Option<&[u8]>,
) {
    let channels: u16 = 2;
    let block_align = channels * bits / 8;
    let data_len = frames * u32::from(block_align);
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.resize(out.len() + data_len as usize, 0);
    std::fs::write(path, out).expect("write WAV fixture");

    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title(tags.title.to_owned());
    tag.set_artist(tags.artist.to_owned());
    tag.set_album(tags.album.to_owned());
    if let Some(a) = tags.album_artist {
        tag.insert_text(ItemKey::AlbumArtist, a.to_owned());
    }
    if let Some((n, t)) = tags.track {
        tag.set_track(n);
        if t > 0 {
            tag.set_track_total(t);
        }
    }
    if let Some((n, t)) = tags.disc {
        tag.set_disk(n);
        if t > 0 {
            tag.set_disk_total(t);
        }
    }
    if let Some(y) = tags.year {
        tag.insert_text(ItemKey::RecordingDate, y.to_string());
    }
    if let Some(g) = tags.genre {
        tag.set_genre(g.to_owned());
    }
    if let Some(png) = cover_png {
        tag.push_picture(
            Picture::unchecked(png.to_vec())
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
    }
    tag.save_to_path(path, WriteOptions::default())
        .expect("write ID3 tag");
}
