//! Album-folder metadata shared by the server, desktop paths and Android document providers.

use crate::{
    cue,
    scan::{FileKind, FoundFile},
    tags::{self, TrackTags},
};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const UNKNOWN_ARTIST: &str = "Unknown artist";
pub const UNKNOWN_ALBUM: &str = "Unknown album";

/// A track as found on disk, before it is stored.
#[derive(Debug)]
pub struct NewTrack {
    pub file: PathBuf,
    pub cue: Option<PathBuf>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    pub duration_ms: i64,
    pub track_number: Option<u32>,
    pub tags: TrackTags,
}

#[derive(Debug, Default)]
pub struct DirRead {
    pub tracks: Vec<NewTrack>,
    pub images: Vec<PathBuf>,
    pub errors: HashMap<PathBuf, String>,
}

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn ms(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// Finds the audio file a CUE sheet's `FILE` line refers to. Rips often keep a
/// sheet naming `album.wav` next to `album.flac`, so the extension may differ.
fn resolve_cue_file(dir: &Path, name: &str, audio: &[PathBuf]) -> Option<PathBuf> {
    let wanted = dir.join(name.replace('\\', "/"));
    if let Some(p) = audio.iter().find(|p| **p == wanted) {
        return Some(p.clone());
    }
    let lower = name.to_lowercase().replace('\\', "/");
    if let Some(p) = audio.iter().find(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.to_lowercase() == lower)
    }) {
        return Some(p.clone());
    }
    let stem = Path::new(&lower).file_stem()?.to_str()?.to_owned();
    audio
        .iter()
        .find(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.to_lowercase() == stem)
        })
        .cloned()
}

/// Adds the tracks of every CUE sheet in the folder and returns the audio
/// files they split (which then aren't added as single tracks).
fn cue_tracks(
    files: &[FoundFile],
    audio: &[PathBuf],
    tags_by_file: &HashMap<PathBuf, TrackTags>,
    out: &mut DirRead,
    open: &impl Fn(&Path) -> std::io::Result<std::fs::File>,
) -> HashSet<PathBuf> {
    let mut split: HashSet<PathBuf> = HashSet::new();
    for sheet_path in files
        .iter()
        .filter(|f| f.kind == FileKind::Cue)
        .map(|f| &f.path)
    {
        let Some(dir) = sheet_path.parent() else {
            continue;
        };
        let sheet = match open(sheet_path)
            .and_then(|mut f| {
                let mut bytes = Vec::new();
                f.read_to_end(&mut bytes)?;
                Ok(bytes)
            })
            .map_err(|e| e.to_string())
            .and_then(|b| cue::parse(&cue::decode(&b)).map_err(|e| e.to_string()))
        {
            Ok(s) => s,
            Err(e) => {
                out.errors.insert(sheet_path.clone(), e);
                continue;
            }
        };
        for range in cue::ranges(&sheet) {
            let Some(file) = resolve_cue_file(dir, &range.file, audio) else {
                continue;
            };
            let Some(file_tags) = tags_by_file.get(&file) else {
                continue;
            };
            split.insert(file.clone());
            let start_ms = ms(range.start_ms());
            let total = ms(file_tags.audio.duration_ms);
            let end_ms = range.end_ms().map(ms);
            let duration_ms = end_ms.unwrap_or(total).saturating_sub(start_ms).max(0);
            let mut tags = file_tags.clone();
            tags.title = non_empty(range.title.as_deref());
            if start_ms != 0 || end_ms.is_some() {
                // A whole-disc identifier cannot identify an individual CUE slice.
                tags.acoustid_id = None;
                tags.acoustid_fingerprint = None;
                tags.musicbrainz_recording_id = None;
                tags.recording_tags.remove("isrc");
                tags.recording_tags.remove("releaseTrackId");
            }
            out.tracks.push(NewTrack {
                file: file.clone(),
                cue: Some(sheet_path.clone()),
                title: tags
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("Track {}", range.number)),
                artist: non_empty(range.performer.as_deref())
                    .or_else(|| file_tags.artist.clone())
                    .unwrap_or_else(|| UNKNOWN_ARTIST.into()),
                album: non_empty(sheet.title.as_deref())
                    .or_else(|| file_tags.album.clone())
                    .unwrap_or_else(|| UNKNOWN_ALBUM.into()),
                album_artist: non_empty(sheet.performer.as_deref())
                    .or_else(|| file_tags.album_artist.clone()),
                start_ms,
                end_ms,
                duration_ms,
                track_number: Some(range.number),
                tags: TrackTags {
                    year: file_tags
                        .year
                        .or_else(|| sheet.date.as_deref().and_then(|d| d.get(..4)?.parse().ok())),
                    genre: file_tags.genre.clone().or_else(|| sheet.genre.clone()),
                    ..tags
                },
            });
        }
    }
    split
}

/// Reads tags, CUE sheets and image names for one folder. Blocking.
pub fn read_dir_files(
    files: &[FoundFile],
    open: impl Fn(&Path) -> std::io::Result<std::fs::File>,
) -> DirRead {
    read_dir_with_tags(files, open, tags::read_file)
}

/// Reads the same directory using the caller's audio metadata reader. Device
/// scans can consult the playback decoder when a file's tags cannot be parsed.
pub fn read_dir_with_tags(
    files: &[FoundFile],
    open: impl Fn(&Path) -> std::io::Result<std::fs::File>,
    read_tags: impl Fn(&Path, std::fs::File) -> Result<TrackTags, tags::TagError>,
) -> DirRead {
    let mut out = DirRead::default();
    let audio: Vec<PathBuf> = files
        .iter()
        .filter(|f| f.kind == FileKind::Audio)
        .map(|f| f.path.clone())
        .collect();
    out.images = files
        .iter()
        .filter(|f| f.kind == FileKind::Image)
        .map(|f| f.path.clone())
        .collect();

    let mut tags_by_file: HashMap<PathBuf, TrackTags> = HashMap::new();
    for p in &audio {
        match open(p)
            .map_err(|e| e.to_string())
            .and_then(|f| read_tags(p, f).map_err(|e| e.message))
        {
            Ok(t) => {
                tags_by_file.insert(p.clone(), t);
            }
            Err(e) => {
                out.errors.insert(p.clone(), e);
            }
        }
    }

    // CUE sheets split the files they refer to.
    let split = cue_tracks(files, &audio, &tags_by_file, &mut out, &open);

    for p in &audio {
        if split.contains(p) {
            continue;
        }
        let Some(t) = tags_by_file.remove(p) else {
            continue;
        };
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        out.tracks.push(NewTrack {
            file: p.clone(),
            cue: None,
            title: t.title.clone().unwrap_or(stem),
            artist: t.artist.clone().unwrap_or_else(|| UNKNOWN_ARTIST.into()),
            album: t.album.clone().unwrap_or_else(|| UNKNOWN_ALBUM.into()),
            album_artist: t.album_artist.clone(),
            start_ms: 0,
            end_ms: None,
            duration_ms: ms(t.audio.duration_ms),
            track_number: t.track_number,
            tags: t,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_cue_file_names_loosely() {
        let dir = Path::new("/m/a");
        let audio = vec![
            PathBuf::from("/m/a/Album.flac"),
            PathBuf::from("/m/a/other.flac"),
        ];
        assert_eq!(
            resolve_cue_file(dir, "Album.flac", &audio),
            Some(PathBuf::from("/m/a/Album.flac"))
        );
        assert_eq!(
            resolve_cue_file(dir, "album.FLAC", &audio),
            Some(PathBuf::from("/m/a/Album.flac"))
        );
        assert_eq!(
            resolve_cue_file(dir, "Album.wav", &audio),
            Some(PathBuf::from("/m/a/Album.flac")),
            "a sheet naming the original WAV still finds the FLAC"
        );
        assert_eq!(resolve_cue_file(dir, "missing.wav", &audio), None);
    }
}
