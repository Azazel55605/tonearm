//! Read chapter metadata on demand. Do not decode audio or add work to library scans.
use lofty::{file::TaggedFileExt, ogg::tag::VorbisComments, tag::TagType};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use symphonia::core::{
    formats::probe::Hint,
    io::MediaSourceStream,
    meta::{ChapterGroupItem, StandardTag},
};

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    pub position_ms: i64,
    pub title: String,
}

fn embedded(file: File, markers: &mut Vec<Marker>) {
    let stream = MediaSourceStream::new(
        Box::new(file),
        symphonia::core::io::MediaSourceStreamOptions::default(),
    );
    let Ok(reader) = symphonia::default::get_probe().probe(
        &Hint::new(),
        stream,
        symphonia::core::formats::FormatOptions::default(),
        symphonia::core::meta::MetadataOptions::default(),
    ) else {
        return;
    };
    let Some(group) = reader.chapters() else {
        return;
    };
    let mut items = group.items.iter().collect::<Vec<_>>();
    while let Some(item) = items.pop() {
        match item {
            ChapterGroupItem::Group(g) => items.extend(g.items.iter()),
            ChapterGroupItem::Chapter(c) => {
                let title = c
                    .tags
                    .iter()
                    .find_map(|tag| match tag.std.as_ref()? {
                        StandardTag::ChapterTitle(text) | StandardTag::TrackTitle(text) => {
                            Some(text.to_string())
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                if let Ok(position_ms) = i64::try_from(c.start_time.as_millis()) {
                    markers.push(Marker { position_ms, title });
                }
            }
        }
        if markers.len() >= 10000 {
            break;
        }
    }
}

fn stamp(value: &str) -> Option<i64> {
    let mut fields = value.split(':');
    let hour: i64 = fields.next()?.parse().ok()?;
    let minute: i64 = fields.next()?.parse().ok()?;
    let rest = fields.next()?;
    let (second, frac) = rest.split_once('.').unwrap_or((rest, "0"));
    let second: i64 = second.parse().ok()?;
    if fields.next().is_some()
        || !(0..=99999).contains(&hour)
        || !(0..60).contains(&minute)
        || !(0..60).contains(&second)
    {
        return None;
    }
    let ms = frac
        .chars()
        .chain(std::iter::repeat('0'))
        .take(3)
        .collect::<String>()
        .parse::<i64>()
        .ok()?;
    Some(((hour * 60 + minute) * 60 + second) * 1000 + ms)
}

fn vorbis(file: &mut File, markers: &mut Vec<Marker>) -> Option<()> {
    let mut tagged = lofty::probe::Probe::new(std::io::BufReader::new(file))
        .options(lofty::config::ParseOptions::new().read_cover_art(false))
        .guess_file_type()
        .ok()?
        .read()
        .ok()?;
    let comments = VorbisComments::from(tagged.remove(TagType::VorbisComments)?);
    let mut entries = std::collections::BTreeMap::<u16, (Option<i64>, String)>::new();
    for (field, text) in comments.items() {
        let field = field.to_ascii_uppercase();
        let Some(suffix) = field.strip_prefix("CHAPTER") else {
            continue;
        };
        let num = suffix.strip_suffix("NAME").unwrap_or(suffix);
        let Ok(n) = num.parse::<u16>() else {
            continue;
        };
        let entry = entries.entry(n).or_default();
        if suffix == num {
            entry.0 = stamp(text);
        } else {
            text.clone_into(&mut entry.1);
        }
    }
    markers.extend(entries.into_values().filter_map(|(ms, title)| {
        Some(Marker {
            position_ms: ms?,
            title,
        })
    }));
    Some(())
}

// Nero chapter lists in M4A/M4B. Walk only the container boxes leading to
// moov/udta/chpl, seeking over mdat even on large audiobooks.
fn nero(file: &mut File, markers: &mut Vec<Marker>) -> Option<()> {
    let mut end = file.metadata().ok()?.len();
    for wanted in [b"moov", b"udta", b"chpl"] {
        let mut found = false;
        for _ in 0..4096 {
            let at = file.stream_position().ok()?;
            if at.checked_add(8)? > end {
                return None;
            }
            let mut size = [0; 4];
            let mut kind = [0; 4];
            file.read_exact(&mut size).ok()?;
            file.read_exact(&mut kind).ok()?;
            let next = match u32::from_be_bytes(size) {
                0 => end,
                1 => {
                    let mut wide = [0; 8];
                    file.read_exact(&mut wide).ok()?;
                    at.checked_add(u64::from_be_bytes(wide))?
                }
                n => at.checked_add(u64::from(n))?,
            };
            if next > end || next < file.stream_position().ok()? {
                return None;
            }
            if kind == *wanted {
                end = next;
                found = true;
                break;
            }
            file.seek(SeekFrom::Start(next)).ok()?;
        }
        if !found {
            return None;
        }
    }
    let len = end.checked_sub(file.stream_position().ok()?)?;
    let mut input = file.take(len);
    let mut header = [0; 4];
    input.read_exact(&mut header).ok()?;
    if header[0] == 1 {
        input.read_exact(&mut header).ok()?;
    }
    let mut count = [0];
    input.read_exact(&mut count).ok()?;
    for _ in 0..count[0] {
        let mut at = [0; 8];
        input.read_exact(&mut at).ok()?;
        let mut len = [0];
        input.read_exact(&mut len).ok()?;
        let mut text = vec![0; len[0] as usize];
        input.read_exact(&mut text).ok()?;
        markers.push(Marker {
            position_ms: i64::from_be_bytes(at) / 10000,
            title: String::from_utf8_lossy(&text).into_owned(),
        });
    }
    Some(())
}

/// Positions are relative to the selected CUE segment, as in the player.
#[must_use]
pub fn read(mut file: File, start_ms: i64, duration_ms: i64) -> Vec<Marker> {
    let mut markers = Vec::new();
    let mut kind = [0; 8];
    if file.read_exact(&mut kind).is_err() || file.rewind().is_err() {
        return markers;
    }
    if &kind[..4] == b"fLaC" || &kind[..4] == b"OggS" {
        vorbis(&mut file, &mut markers);
    } else if &kind[4..] == b"ftyp" {
        nero(&mut file, &mut markers);
    }
    if markers.is_empty() && file.rewind().is_ok() {
        embedded(file, &mut markers);
    }
    markers.retain_mut(|m| {
        m.position_ms = m.position_ms.saturating_sub(start_ms);
        (0..duration_ms).contains(&m.position_ms)
    });
    markers.sort_by_key(|m| m.position_ms);
    markers.dedup_by_key(|m| m.position_ms);
    for (index, m) in markers.iter_mut().enumerate() {
        if m.title.trim().is_empty() {
            m.title = format!("Chapter {}", index + 1);
        }
    }
    markers
}

#[cfg(test)]
mod tests {
    #[test]
    fn chapter_comments_are_segment_relative() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chapters.flac");
        crate::testing::write_flac(
            &path,
            &crate::testing::FixtureTags {
                extra: &[
                    ("CHAPTER001", "00:00:00.001"),
                    ("CHAPTER002", "00:00:01.25"),
                    ("CHAPTER002NAME", "Middle"),
                    ("CHAPTER003", "00:00:02.000"),
                ],
                ..Default::default()
            },
            48000,
            16,
            144_000,
            None,
        );
        let chapters = super::read(std::fs::File::open(path).unwrap(), 1000, 1000);
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].position_ms, 250);
        assert_eq!(chapters[0].title, "Middle");
    }
}
