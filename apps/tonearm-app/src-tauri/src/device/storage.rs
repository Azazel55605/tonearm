//! A display path is only a library key. Open the recorded native path or SAF URI.
use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use tonearm_library::scan::{FileKind, FoundFile};

use super::Result;

#[derive(Debug, Deserialize)]
pub(super) struct Folder {
    pub locator: String,
    pub name: String,
    pub location: String,
}

pub(super) struct Walk {
    pub files: Vec<FoundFile>,
    pub locators: BTreeMap<PathBuf, String>,
}

fn kind(path: &Path) -> Option<FileKind> {
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("lrc"))
    {
        Some(FileKind::Lyrics)
    } else if tonearm_library::materials::document(path) {
        Some(FileKind::Document)
    } else {
        FileKind::of(path)
    }
}

#[cfg(target_os = "linux")]
pub(super) async fn pick(app: tauri::AppHandle) -> Result<Option<Folder>> {
    use gtk::prelude::*;
    use tauri::Manager;
    let (send, recv) = tokio::sync::oneshot::channel();
    let window = app
        .get_webview_window("main")
        .ok_or("Open Tonearm to choose a music folder.")?;
    app.run_on_main_thread(move || {
        gtk::glib::MainContext::default().spawn_local(async move {
            let parent = window.gtk_window().ok();
            let dialog = gtk::FileChooserNative::new(
                Some("Add a folder with music"),
                parent.as_ref(),
                gtk::FileChooserAction::SelectFolder,
                Some("Add folder"),
                Some("Cancel"),
            );
            dialog.set_modal(true);
            let folder = if dialog.run_future().await == gtk::ResponseType::Accept {
                dialog.filename()
            } else {
                None
            };
            let _ = send.send(folder);
        });
    })?;
    recv.await?.as_deref().map(desktop_folder).transpose()
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) async fn pick(app: tauri::AppHandle) -> Result<Option<Folder>> {
    use tauri::Manager;
    let parent = app
        .get_webview_window("main")
        .ok_or("Open Tonearm to choose a music folder.")?;
    let Some(folder) = rfd::AsyncFileDialog::new()
        .set_title("Add a folder with music")
        .set_parent(&parent)
        .pick_folder()
        .await
    else {
        return Ok(None);
    };
    Ok(Some(desktop_folder(folder.path())?))
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(super) fn desktop_folder(path: &Path) -> Result<Folder> {
    let path = path.canonicalize()?;
    let location = path
        .to_str()
        .ok_or("The folder name isn't valid UTF-8.")?
        .to_owned();
    Ok(Folder {
        name: path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&location)
            .to_owned(),
        locator: location.clone(),
        location,
    })
}

#[cfg(not(any(
    target_os = "android",
    target_os = "linux",
    windows,
    target_os = "macos"
)))]
pub(super) async fn pick(_app: tauri::AppHandle) -> Result<Option<Folder>> {
    Err("Folder picking is available on desktop and Android.".into())
}

#[cfg(target_os = "android")]
pub(super) async fn pick(_app: tauri::AppHandle) -> Result<Option<Folder>> {
    let value = tauri::async_runtime::spawn_blocking(crate::android::pick_folder).await??;
    Ok(serde_json::from_str(&value)?)
}

#[cfg(not(target_os = "android"))]
pub(super) fn walk(root: &str) -> Result<Walk> {
    let root = Path::new(root);
    let (mut files, errors) = tonearm_library::scan::walk_with(root, &[], kind);
    // An unmounted drive or unreadable subtree is not evidence that music was deleted.
    if let Some(e) = errors.first() {
        return Err(e.clone().into());
    }
    let mut locators = BTreeMap::new();
    for f in &mut files {
        let locator = f
            .path
            .to_str()
            .ok_or("The file name isn't valid UTF-8.")?
            .to_owned();
        f.path = f.path.strip_prefix(root)?.to_path_buf();
        locators.insert(f.path.clone(), locator);
    }
    Ok(Walk { files, locators })
}

#[cfg(target_os = "android")]
pub(super) fn walk(root: &str) -> Result<Walk> {
    #[derive(Deserialize)]
    struct Document {
        name: String,
        uri: String,
        directory: bool,
        size: u64,
        mtime: i64,
    }
    let mut dirs = vec![(PathBuf::new(), root.to_owned())];
    let mut seen = std::collections::HashSet::new();
    let mut walk = Walk {
        files: Vec::new(),
        locators: BTreeMap::new(),
    };
    while let Some((parent, uri)) = dirs.pop() {
        if !seen.insert(uri.clone()) {
            continue;
        }
        let page = crate::android::folder_children(&uri)?;
        for doc in serde_json::from_str::<Vec<Document>>(&page)? {
            if doc.name.starts_with('.') || doc.name.is_empty() || doc.name.contains('/') {
                continue;
            }
            let path = parent.join(&doc.name);
            if doc.directory {
                dirs.push((path, doc.uri));
            } else if let Some(kind) = kind(&path) {
                walk.locators.insert(path.clone(), doc.uri);
                walk.files.push(FoundFile {
                    path,
                    kind,
                    size: doc.size,
                    mtime: doc.mtime,
                });
            }
        }
    }
    walk.files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(walk)
}

#[cfg(not(target_os = "android"))]
pub(super) fn open(root: &str, locator: &str, _cache: &Path) -> io::Result<File> {
    let path = Path::new(locator).canonicalize()?;
    if !path.starts_with(root) {
        return Err(io::Error::other("File is outside the chosen folder."));
    }
    File::open(path)
}

#[cfg(target_os = "android")]
pub(super) fn open(_root: &str, locator: &str, cache: &Path) -> io::Result<File> {
    use std::io::Seek;
    let mut file = crate::android::open_document(locator).map_err(io::Error::other)?;
    match file.stream_position() {
        Ok(_) => Ok(file),
        Err(e) if e.kind() == io::ErrorKind::NotSeekable => {
            // Some document providers return a pipe. The decoder and receiver ranges both need
            // random access. This anonymous file lives only as long as the one open document.
            let mut seekable = tempfile::tempfile_in(cache)?;
            io::copy(&mut file, &mut seekable)?;
            seekable.rewind()?;
            Ok(seekable)
        }
        Err(e) => Err(e),
    }
}

pub(super) fn relative(path: &Path) -> String {
    path.iter()
        .map(|n| n.to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
