//! Walking library folders and working out what changed since the last scan.
//!
//! A file counts as unchanged when its size and modification time match what
//! was recorded. That avoids reading every file on each scan; editing tags
//! changes the modification time, so edits are picked up.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use walkdir::WalkDir;

/// Extensions read as audio. Lower case.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "m4a", "m4b", "mp4", "aac", "alac", "ogg", "oga", "opus", "wav", "wave", "aif",
    "aiff", "aifc", "wv", "ape", "mpc", "spx",
];

/// What a file is, by extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Audio,
    Cue,
    Image,
    Lyrics,
    Document,
}

impl FileKind {
    #[must_use]
    pub fn of(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        if AUDIO_EXTENSIONS.contains(&ext.as_str()) {
            Some(Self::Audio)
        } else if ext == "cue" {
            Some(Self::Cue)
        } else if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
            Some(Self::Image)
        } else {
            None
        }
    }
}

/// A file found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundFile {
    pub path: PathBuf,
    pub kind: FileKind,
    pub size: u64,
    /// Modification time in whole seconds since the Unix epoch.
    pub mtime: i64,
}

/// What the index already knows about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownFile {
    pub size: u64,
    pub mtime: i64,
}

/// Lists audio, CUE and image files under `root`, following no symlinks
/// out of it and skipping hidden files and folders, and the folders in
/// `exclude` with everything inside them. Unreadable entries are returned as
/// errors alongside the files that could be read.
#[must_use]
pub fn walk(root: &Path, exclude: &[PathBuf]) -> (Vec<FoundFile>, Vec<String>) {
    walk_with(root, exclude, FileKind::of)
}

/// Walk with an application-specific selection of sidecar types.
pub fn walk_with(
    root: &Path,
    exclude: &[PathBuf],
    classify: impl Fn(&Path) -> Option<FileKind>,
) -> (Vec<FoundFile>, Vec<String>) {
    let mut files = Vec::new();
    let mut errors = Vec::new();
    let entries = WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || !(e.file_name().to_string_lossy().starts_with('.')
                    || (e.file_type().is_dir() && exclude.iter().any(|x| x == e.path())))
        });
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                errors.push(e.to_string());
                continue;
            }
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(kind) = classify(entry.path()) else {
            continue;
        };
        match entry.metadata() {
            Ok(meta) => files.push(FoundFile {
                path: entry.into_path(),
                kind,
                size: meta.len(),
                mtime: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX)),
            }),
            Err(e) => errors.push(format!("{}: {e}", entry.path().display())),
        }
    }
    (files, errors)
}

/// The result of comparing a walk with the index.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub added: Vec<FoundFile>,
    pub changed: Vec<FoundFile>,
    pub removed: Vec<PathBuf>,
    pub unchanged: usize,
}

impl Changes {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.changed.is_empty() && self.removed.is_empty()
    }
}

/// Compares files found on disk with what the index knows about.
#[must_use]
pub fn diff<S: std::hash::BuildHasher>(
    known: &HashMap<PathBuf, KnownFile, S>,
    found: Vec<FoundFile>,
) -> Changes {
    let mut changes = Changes::default();
    let mut seen = std::collections::HashSet::with_capacity(found.len());
    for f in found {
        seen.insert(f.path.clone());
        match known.get(&f.path) {
            None => changes.added.push(f),
            Some(k) if k.size != f.size || k.mtime != f.mtime => changes.changed.push(f),
            Some(_) => changes.unchanged += 1,
        }
    }
    let mut removed: Vec<PathBuf> = known
        .keys()
        .filter(|p| !seen.contains(*p))
        .cloned()
        .collect();
    removed.sort();
    changes.removed = removed;
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn known_from(files: &[FoundFile]) -> HashMap<PathBuf, KnownFile> {
        files
            .iter()
            .map(|f| {
                (
                    f.path.clone(),
                    KnownFile {
                        size: f.size,
                        mtime: f.mtime,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn walk_finds_music_and_skips_hidden_and_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let album = dir.path().join("Artist/Album");
        fs::create_dir_all(&album).unwrap();
        fs::create_dir_all(dir.path().join(".trash")).unwrap();
        for name in [
            "01.flac",
            "02.MP3",
            "album.cue",
            "cover.jpg",
            "notes.txt",
            ".hidden.flac",
        ] {
            fs::write(album.join(name), b"x").unwrap();
        }
        fs::write(dir.path().join(".trash/x.flac"), b"x").unwrap();
        let (files, errors) = walk(dir.path(), &[]);
        assert_eq!(errors, Vec::<String>::new());
        let names: Vec<_> = files
            .iter()
            .map(|f| (f.path.file_name().unwrap().to_str().unwrap(), f.kind))
            .collect();
        assert_eq!(
            names,
            [
                ("01.flac", FileKind::Audio),
                ("02.MP3", FileKind::Audio),
                ("album.cue", FileKind::Cue),
                ("cover.jpg", FileKind::Image),
            ]
        );
    }

    #[test]
    fn walk_skips_excluded_folders() {
        let dir = tempfile::tempdir().unwrap();
        for sub in ["Keep", "Skip/Inner", "Skipped"] {
            fs::create_dir_all(dir.path().join(sub)).unwrap();
            fs::write(dir.path().join(sub).join("a.flac"), b"x").unwrap();
        }
        // "Skipped" shares a prefix with "Skip" but isn't inside it.
        let (files, _) = walk(dir.path(), &[dir.path().join("Skip")]);
        let rel: Vec<_> = files
            .iter()
            .map(|f| f.path.strip_prefix(dir.path()).unwrap().to_path_buf())
            .collect();
        assert_eq!(
            rel,
            [
                PathBuf::from("Keep/a.flac"),
                PathBuf::from("Skipped/a.flac")
            ]
        );
    }

    #[test]
    fn diff_reports_added_changed_removed_and_unchanged() {
        let f = |p: &str, size, mtime| FoundFile {
            path: PathBuf::from(p),
            kind: FileKind::Audio,
            size,
            mtime,
        };
        let before = vec![
            f("/m/a.flac", 10, 1),
            f("/m/b.flac", 20, 1),
            f("/m/c.flac", 30, 1),
        ];
        let known = known_from(&before);

        // No-op rescan.
        let same = diff(&known, before.clone());
        assert!(same.is_empty());
        assert_eq!(same.unchanged, 3);

        // b edited (mtime), c deleted, d added.
        let after = vec![
            f("/m/a.flac", 10, 1),
            f("/m/b.flac", 20, 2),
            f("/m/d.flac", 5, 3),
        ];
        let c = diff(&known, after);
        assert_eq!(c.unchanged, 1);
        assert_eq!(c.changed.len(), 1);
        assert_eq!(c.changed[0].path, PathBuf::from("/m/b.flac"));
        assert_eq!(c.added[0].path, PathBuf::from("/m/d.flac"));
        assert_eq!(c.removed, [PathBuf::from("/m/c.flac")]);

        // Same mtime but a different size also counts as changed.
        let resized = diff(&known, vec![f("/m/a.flac", 11, 1)]);
        assert_eq!(resized.changed.len(), 1);
    }
}
