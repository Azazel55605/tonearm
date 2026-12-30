//! Reading tags and audio properties from music files.

use std::collections::BTreeMap;
use std::io::{Read, Seek};
use std::path::Path;

use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::picture::{MimeType, PictureType};
use lofty::prelude::{Accessor, ItemKey};
use lofty::probe::Probe;
use lofty::tag::Tag;

/// Everything the library needs from one audio file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub composer: Option<String>,
    pub genre: Option<String>,
    pub year: Option<i32>,
    pub track_number: Option<u32>,
    pub track_total: Option<u32>,
    pub disc_number: Option<u32>,
    pub disc_total: Option<u32>,
    pub musicbrainz_recording_id: Option<String>,
    pub musicbrainz_release_id: Option<String>,
    pub musicbrainz_artist_id: Option<String>,
    pub acoustid_id: Option<String>,
    /// Lookup input only. Never include a fingerprint in track responses.
    pub acoustid_fingerprint: Option<String>,
    /// Public, explicitly selected edition metadata and credits.
    pub recording_tags: BTreeMap<&'static str, String>,
    pub credits: Vec<crate::credits::Credit>,
    pub replaygain_track_gain: Option<f64>,
    pub replaygain_track_peak: Option<f64>,
    pub replaygain_album_gain: Option<f64>,
    pub replaygain_album_peak: Option<f64>,
    pub lyrics: Option<String>,
    pub audio: AudioProperties,
    /// Embedded pictures, best first (front cover before others).
    pub pictures: Vec<EmbeddedPicture>,
}

/// Technical properties of the audio stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioProperties {
    /// Short codec name, e.g. `FLAC`, `MP3`, `ALAC`.
    pub codec: String,
    pub duration_ms: u64,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    /// Kilobits per second of audio.
    pub bitrate_kbps: Option<u32>,
    pub lossless: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedPicture {
    pub front_cover: bool,
    pub kind: Option<crate::materials::Kind>,
    pub mime: Option<String>,
    pub data: Vec<u8>,
}

/// Why a file could not be read.
#[derive(Debug, thiserror::Error)]
#[error("{path}: {message}")]
pub struct TagError {
    pub path: String,
    pub message: String,
}

fn clean(s: Option<std::borrow::Cow<'_, str>>) -> Option<String> {
    s.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

fn get(tag: &Tag, key: ItemKey) -> Option<String> {
    tag.get_string(key)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// Both MusicBrainz IDs and `AcoustID` track IDs are UUIDs.
#[must_use]
pub fn valid_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

/// Compressed Chromaprint strings use URL-safe base64. Bound the amount of
/// data a file can supply to a lookup.
#[must_use]
pub fn valid_fingerprint(s: &str) -> bool {
    (8..=16_384).contains(&s.len())
        && s.trim_end_matches('=')
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && s.len() - s.trim_end_matches('=').len() <= 2
}

fn recording_tags(out: &mut TrackTags, tag: &Tag) {
    out.acoustid_id = out.acoustid_id.take().or_else(|| {
        tag.get_strings(ItemKey::AcoustId)
            .flat_map(|v| v.split([';', ',', '/']))
            .map(str::trim)
            .find(|s| valid_id(s))
            .map(str::to_ascii_lowercase)
    });
    out.acoustid_fingerprint = out
        .acoustid_fingerprint
        .take()
        .or_else(|| get(tag, ItemKey::AcoustIdFingerprint).filter(|s| valid_fingerprint(s)));
    for (name, key) in [
        ("label", ItemKey::Label),
        ("label", ItemKey::Publisher),
        ("catalogNumber", ItemKey::CatalogNumber),
        ("barcode", ItemKey::Barcode),
        ("isrc", ItemKey::Isrc),
        ("country", ItemKey::ReleaseCountry),
        ("releaseGroupId", ItemKey::MusicBrainzReleaseGroupId),
        ("releaseTrackId", ItemKey::MusicBrainzTrackId),
        ("artistId", ItemKey::MusicBrainzArtistId),
        ("producer", ItemKey::Producer),
        ("conductor", ItemKey::Conductor),
        ("lyricist", ItemKey::Lyricist),
        ("remixer", ItemKey::Remixer),
        ("engineer", ItemKey::Engineer),
        ("arranger", ItemKey::Arranger),
    ] {
        if out.recording_tags.contains_key(name) {
            continue;
        }
        let value = tag
            .get_strings(key)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 512)
            .take(16)
            .collect::<Vec<_>>()
            .join(", ");
        if !value.is_empty() {
            out.recording_tags.insert(name, value);
        }
    }
}

/// Parses ReplayGain values such as `-6.52 dB` or `0.988`.
fn parse_gain(s: Option<String>) -> Option<f64> {
    let s = s?;
    let number = s
        .trim()
        .trim_end_matches(|c: char| c.is_alphabetic() || c == ' ');
    number.trim().parse().ok().filter(|v: &f64| v.is_finite())
}

/// Parses `3`, `3/12` style numbers into (number, total).
fn parse_pair(s: Option<String>) -> (Option<u32>, Option<u32>) {
    let Some(s) = s else { return (None, None) };
    let mut parts = s.split('/');
    let n = parts.next().and_then(|v| v.trim().parse().ok());
    let t = parts.next().and_then(|v| v.trim().parse().ok());
    (n, t)
}

fn codec_name(file_type: FileType, bit_depth: Option<u8>) -> (&'static str, bool) {
    match file_type {
        FileType::Flac => ("FLAC", true),
        FileType::Mpeg => ("MP3", false),
        FileType::Mp4 if bit_depth.is_some() => ("ALAC", true),
        FileType::Mp4 | FileType::Aac => ("AAC", false),
        FileType::Opus => ("Opus", false),
        FileType::Vorbis => ("Vorbis", false),
        FileType::Speex => ("Speex", false),
        FileType::Wav => ("WAV", true),
        FileType::Aiff => ("AIFF", true),
        FileType::WavPack => ("WavPack", true),
        FileType::Ape => ("APE", true),
        FileType::Mpc => ("Musepack", false),
        _ => ("Unknown", false),
    }
}

/// Reads tags and audio properties. The format is detected from the content,
/// not only the extension.
///
/// # Errors
/// Returns [`TagError`] if the file can't be opened or isn't a supported
/// audio format.
pub fn read(path: &Path) -> Result<TrackTags, TagError> {
    let file = std::fs::File::open(path).map_err(|e| TagError {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    read_file(path, file)
}

/// Reads a seekable file supplied by the caller, including a storage-provider descriptor.
///
/// # Errors
/// Returns a tag error if the audio cannot be identified or read.
pub fn read_file(path: &Path, file: impl Read + Seek) -> Result<TrackTags, TagError> {
    let err = |message: String| TagError {
        path: path.display().to_string(),
        message,
    };
    let reader = std::io::BufReader::new(file);
    let probe = if let Some(kind) = path.extension().and_then(FileType::from_ext) {
        Probe::with_file_type(reader, kind)
    } else {
        Probe::new(reader)
    };
    let tagged = probe
        .guess_file_type()
        .map_err(|e| err(e.to_string()))?
        .read()
        .map_err(|error| {
            // Lofty's outer error only names the format; its cause identifies the problem.
            let mut cause: &dyn std::error::Error = &error;
            while let Some(next) = cause.source() {
                cause = next;
            }
            err(cause.to_string())
        })?;
    let mut out = track_tags(&tagged);
    crate::credits::read(tagged, &mut out.credits);
    Ok(out)
}

fn track_tags(tagged: &lofty::file::TaggedFile) -> TrackTags {
    let props = tagged.properties();
    let bit_depth = props.bit_depth();
    let (codec, lossless) = codec_name(tagged.file_type(), bit_depth);
    let audio = AudioProperties {
        codec: codec.to_owned(),
        duration_ms: u64::try_from(props.duration().as_millis()).unwrap_or(u64::MAX),
        sample_rate: props.sample_rate(),
        bit_depth,
        channels: props.channels(),
        bitrate_kbps: props.audio_bitrate().or(props.overall_bitrate()),
        lossless,
    };

    let mut out = TrackTags {
        audio,
        ..TrackTags::default()
    };

    // Prefer the format's primary tag, fall back to others for missing fields.
    let mut tags: Vec<&Tag> = Vec::new();
    if let Some(t) = tagged.primary_tag() {
        tags.push(t);
    }
    for t in tagged.tags() {
        if !tags.iter().any(|x| std::ptr::eq(*x, t)) {
            tags.push(t);
        }
    }

    for tag in &tags {
        recording_tags(&mut out, tag);
        out.title = out.title.or_else(|| clean(tag.title()));
        out.artist = out.artist.or_else(|| clean(tag.artist()));
        out.album = out.album.or_else(|| clean(tag.album()));
        out.genre = out.genre.or_else(|| clean(tag.genre()));
        out.album_artist = out.album_artist.or_else(|| get(tag, ItemKey::AlbumArtist));
        out.composer = out.composer.or_else(|| get(tag, ItemKey::Composer));
        out.year = out.year.or_else(|| {
            tag.date()
                .map(|d| i32::from(d.year))
                .or_else(|| {
                    [
                        ItemKey::RecordingDate,
                        ItemKey::Year,
                        ItemKey::OriginalReleaseDate,
                    ]
                    .into_iter()
                    .find_map(|k| get(tag, k))
                    .and_then(|y| y.get(..4).and_then(|y| y.parse().ok()))
                })
                .filter(|y| *y > 0)
        });
        out.track_number = out.track_number.or_else(|| tag.track());
        out.track_total = out.track_total.or_else(|| tag.track_total());
        out.disc_number = out.disc_number.or_else(|| tag.disk());
        out.disc_total = out.disc_total.or_else(|| tag.disk_total());
        if out.track_number.is_none() {
            let (n, t) = parse_pair(get(tag, ItemKey::TrackNumber));
            out.track_number = n;
            out.track_total = out.track_total.or(t);
        }
        out.musicbrainz_recording_id = out
            .musicbrainz_recording_id
            .or_else(|| get(tag, ItemKey::MusicBrainzRecordingId).filter(|s| valid_id(s)));
        out.musicbrainz_release_id = out
            .musicbrainz_release_id
            .or_else(|| get(tag, ItemKey::MusicBrainzReleaseId));
        out.musicbrainz_artist_id = out
            .musicbrainz_artist_id
            .or_else(|| get(tag, ItemKey::MusicBrainzArtistId));
        out.replaygain_track_gain = out
            .replaygain_track_gain
            .or_else(|| parse_gain(get(tag, ItemKey::ReplayGainTrackGain)));
        out.replaygain_track_peak = out
            .replaygain_track_peak
            .or_else(|| parse_gain(get(tag, ItemKey::ReplayGainTrackPeak)));
        out.replaygain_album_gain = out
            .replaygain_album_gain
            .or_else(|| parse_gain(get(tag, ItemKey::ReplayGainAlbumGain)));
        out.replaygain_album_peak = out
            .replaygain_album_peak
            .or_else(|| parse_gain(get(tag, ItemKey::ReplayGainAlbumPeak)));
        out.lyrics = out.lyrics.or_else(|| get(tag, ItemKey::Lyrics));

        for p in tag.pictures() {
            out.pictures.push(EmbeddedPicture {
                front_cover: p.pic_type() == PictureType::CoverFront,
                kind: match p.pic_type() {
                    PictureType::CoverBack => Some(crate::materials::Kind::Back),
                    PictureType::Media => Some(crate::materials::Kind::Disc),
                    PictureType::Leaflet => Some(crate::materials::Kind::Booklet),
                    _ => None,
                },
                mime: p.mime_type().map(|m: &MimeType| m.as_str().to_owned()),
                data: p.data().to_vec(),
            });
        }
    }
    // Stable: front covers first, otherwise keep tag order.
    out.pictures.sort_by_key(|p| !p.front_cover);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, FixtureTags};

    #[test]
    fn reads_flac_vorbis_comments_and_properties() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.flac");
        testing::write_flac(
            &path,
            &FixtureTags {
                title: "Copper Wire",
                artist: "Lena Osk",
                album: "Quiet Machinery",
                album_artist: Some("Lena Osk"),
                track: Some((2, 5)),
                disc: Some((1, 1)),
                year: Some(2024),
                genre: Some("Ambient pop"),
                extra: &[
                    ("ACOUSTID_ID", "CD43F09B-2399-459B-AC44-144ACBA9E010"),
                    ("ACOUSTID_FINGERPRINT", "AQAAbc123_456-7"),
                    ("LABEL", "Needle Records"),
                    ("ISRC", "GBXYZ2400001"),
                    ("CATALOGNUMBER", "NR-21"),
                    (
                        "MUSICBRAINZ_TRACKID",
                        "6f0c8a8e-1a2b-4c3d-9e8f-0a1b2c3d4e5f",
                    ),
                    ("REPLAYGAIN_TRACK_GAIN", "-6.52 dB"),
                    ("REPLAYGAIN_TRACK_PEAK", "0.988"),
                ],
            },
            96_000,
            24,
            96_000 * 3,
            None,
        );
        let t = read(&path).unwrap();
        assert_eq!(t.title.as_deref(), Some("Copper Wire"));
        assert_eq!(t.artist.as_deref(), Some("Lena Osk"));
        assert_eq!(t.album.as_deref(), Some("Quiet Machinery"));
        assert_eq!(t.album_artist.as_deref(), Some("Lena Osk"));
        assert_eq!((t.track_number, t.track_total), (Some(2), Some(5)));
        assert_eq!((t.disc_number, t.disc_total), (Some(1), Some(1)));
        assert_eq!(t.year, Some(2024));
        assert_eq!(t.genre.as_deref(), Some("Ambient pop"));
        assert_eq!(
            t.musicbrainz_recording_id.as_deref(),
            Some("6f0c8a8e-1a2b-4c3d-9e8f-0a1b2c3d4e5f")
        );
        assert_eq!(t.replaygain_track_gain, Some(-6.52));
        assert_eq!(
            t.acoustid_id.as_deref(),
            Some("cd43f09b-2399-459b-ac44-144acba9e010")
        );
        assert_eq!(t.acoustid_fingerprint.as_deref(), Some("AQAAbc123_456-7"));
        assert_eq!(t.recording_tags["isrc"], "GBXYZ2400001");
        assert_eq!(t.recording_tags["label"], "Needle Records");
        assert_eq!(t.recording_tags["catalogNumber"], "NR-21");
        assert_eq!(t.replaygain_track_peak, Some(0.988));
        assert_eq!(t.audio.codec, "FLAC");
        assert!(t.audio.lossless);
        assert_eq!(t.audio.sample_rate, Some(96_000));
        assert_eq!(t.audio.bit_depth, Some(24));
        assert_eq!(t.audio.channels, Some(2));
        assert_eq!(t.audio.duration_ms, 3000);
    }

    #[test]
    fn reads_wav_with_id3_and_embedded_cover() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.wav");
        let png = testing::png(8, 8, [200, 40, 40]);
        testing::write_wav(
            &path,
            &FixtureTags {
                title: "Tide Tables",
                artist: "Marta Vell",
                album: "Field Recordings II",
                album_artist: None,
                track: Some((1, 0)),
                disc: None,
                year: Some(2019),
                genre: None,
                extra: &[],
            },
            44_100,
            16,
            44_100,
            Some(&png),
        );
        let t = read(&path).unwrap();
        assert_eq!(t.title.as_deref(), Some("Tide Tables"));
        assert_eq!(t.track_number, Some(1));
        assert_eq!(t.year, Some(2019));
        assert_eq!(t.audio.codec, "WAV");
        assert_eq!(t.audio.sample_rate, Some(44_100));
        assert_eq!(t.audio.bit_depth, Some(16));
        assert_eq!(t.audio.duration_ms, 1000);
        assert_eq!(t.pictures.len(), 1);
        assert!(t.pictures[0].front_cover);
        assert_eq!(t.pictures[0].data, png);
    }

    #[test]
    fn rejects_non_audio() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fake.flac");
        std::fs::write(&path, b"not audio at all").unwrap();
        assert!(read(&path).is_err());
    }

    #[test]
    fn parses_gain_and_number_pairs() {
        assert_eq!(parse_gain(Some("+1.25 dB".into())), Some(1.25));
        assert_eq!(parse_gain(Some("garbage".into())), None);
        assert_eq!(parse_pair(Some("3/12".into())), (Some(3), Some(12)));
        assert_eq!(parse_pair(Some("7".into())), (Some(7), None));
    }
}
