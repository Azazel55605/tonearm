//! The TV keeps a single open detail view in Rust. Album, folder, playlist
//! and mix APIs can return thousands of rows. Only the visible page crosses
//! into the `WebView`, even when starting the entire collection.
pub(crate) mod art;
#[cfg(target_os = "android")]
pub(crate) mod commands;
pub(crate) mod feed;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, PoisonError};

const STALE: &str = "This collection has changed. Open it again.";
fn page_size(limit: usize) -> usize {
    limit.clamp(1, 32)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Collection {
    Album {
        id: i64,
    },
    Artist {
        id: i64,
    },
    Folder {
        root_id: Option<i64>,
        path: Option<String>,
    },
    Playlist {
        id: String,
    },
    Mix {
        id: String,
    },
    Favourites,
}

impl Collection {
    pub(crate) fn path(&self) -> Result<String, String> {
        let segment = |id: &str| {
            if id.is_empty()
                || !id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            {
                return Err("Invalid collection ID.".to_owned());
            }
            Ok(id.to_owned())
        };
        Ok(match self {
            Self::Album { id } => format!("albums/{id}"),
            Self::Artist { id } => format!("artists/{id}/tracks"),
            Self::Playlist { id } => format!("playlists/{}", segment(id)?),
            Self::Mix { id } => format!("mixes/{}", segment(id)?),
            Self::Favourites => "favourites?kind=track".into(),
            Self::Folder { root_id: None, .. } => "library/folders".into(),
            Self::Folder {
                root_id: Some(root),
                path,
            } => {
                let query = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("root", &root.to_string())
                    .append_pair("path", path.as_deref().unwrap_or_default())
                    .finish();
                format!("library/folders?{query}")
            }
        })
    }

    pub(crate) fn decode(&self, mut body: Value) -> Result<Rows, String> {
        let mut rows = Rows::default();
        rows.tracks = match self {
            Self::Album { .. } | Self::Mix { .. } => array(take(&mut body, "tracks"))?,
            Self::Artist { .. } => array(body)?,
            Self::Folder { .. } => {
                rows.folders = array(take(&mut body, "folders"))?;
                array(take(&mut body, "tracks"))?
            }
            Self::Playlist { .. } => {
                let entries = array(take(&mut body, "entries"))?;
                let count = entries.len();
                let tracks: Vec<_> = entries
                    .into_iter()
                    .filter_map(|mut e| {
                        let track = take(&mut e, "track");
                        (!track.is_null()).then_some(track)
                    })
                    .collect();
                rows.unavailable = count - tracks.len();
                tracks
            }
            Self::Favourites => array(take(&mut body, "items"))?
                .into_iter()
                .map(|mut e| take(&mut e, "item"))
                .collect(),
        };
        if rows.tracks.iter().any(|t| t["id"].as_i64().is_none()) {
            return Err("Invalid track list.".into());
        }
        Ok(rows)
    }
}

fn take(value: &mut Value, field: &str) -> Value {
    value.get_mut(field).map(Value::take).unwrap_or_default()
}

fn array(value: Value) -> Result<Vec<Value>, String> {
    match value {
        Value::Array(items) => Ok(items),
        _ => Err("Invalid collection response.".into()),
    }
}

#[derive(Default, Debug)]
pub(crate) struct Rows {
    pub(crate) folders: Vec<Value>,
    pub(crate) tracks: Vec<Value>,
    unavailable: usize,
}

impl Rows {
    /// Folders precede playable tracks. Playback indices are always relative
    /// to the first playable track, independent of which page is in view.
    fn page(&self, handle: u64, offset: usize, limit: usize) -> Value {
        let limit = page_size(limit);
        let folder_count = self.folders.len();
        let folders = self.folders.get(offset..).unwrap_or_default();
        let folders = &folders[..limit.min(folders.len())];
        let tracks = self
            .tracks
            .get(offset.saturating_sub(folder_count)..)
            .unwrap_or_default();
        let tracks = &tracks[..(limit - folders.len()).min(tracks.len())];
        json!({"handle":handle,"offset":offset,"limit":limit,"folderCount":folder_count,
            "trackCount":self.tracks.len(),"unavailable":self.unavailable,
            "folders":folders,"tracks":tracks})
    }
}

#[derive(Default)]
pub(crate) struct Browser(Mutex<Current>);

#[derive(Default)]
struct Current {
    handle: u64,
    rows: Option<Arc<Rows>>,
}

impl Browser {
    fn lock(&self) -> std::sync::MutexGuard<'_, Current> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reserve before starting I/O. A late reply cannot replace a newer
    /// selection or restore a previous account's view after signing out.
    pub fn clear(&self) -> u64 {
        let mut current = self.lock();
        current.handle += 1;
        current.rows = None;
        current.handle
    }

    fn install(&self, handle: u64, rows: Rows) -> Result<Arc<Rows>, String> {
        let mut current = self.lock();
        if current.handle != handle {
            return Err(STALE.into());
        }
        let rows = Arc::new(rows);
        current.rows = Some(rows.clone());
        Ok(rows)
    }

    fn get(&self, handle: u64) -> Result<Arc<Rows>, String> {
        let current = self.lock();
        if current.handle == handle
            && let Some(data) = &current.rows
        {
            return Ok(data.clone());
        }
        Err(STALE.into())
    }

    fn close(&self, handle: u64) {
        let mut current = self.lock();
        if current.handle == handle {
            current.handle += 1;
            current.rows = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_of_a_large_album_crosses_into_the_webview() {
        let album = Collection::Album { id: 5 };
        assert_eq!(album.path().unwrap(), "albums/5");
        let tracks: Vec<_> = (0..5000)
            .map(|id| json!({"id":id,"album":{"id":5}}))
            .collect();
        let rows = album.decode(json!({"tracks":tracks})).unwrap();
        let data = rows.page(10, 0, usize::MAX);
        assert_eq!(data["tracks"].as_array().unwrap().len(), 32);
        assert_eq!(data["trackCount"], 5000);
        let end = rows.page(10, 4999, 12);
        assert_eq!(end["tracks"][0]["id"], 4999);
        assert_eq!(end["tracks"].as_array().unwrap().len(), 1);
        assert_eq!(rows.page(10, usize::MAX, 0)["tracks"], json!([]));
    }

    #[test]
    fn folder_pages_can_cross_from_children_to_device_tracks() {
        let browse: Collection =
            serde_json::from_value(json!({"kind":"folder","rootId":-1,"path":"Björk / A&B"}))
                .unwrap();
        assert_eq!(
            browse.path().unwrap(),
            "library/folders?root=-1&path=Bj%C3%B6rk+%2F+A%26B"
        );
        let rows = browse
            .decode(json!({"folders":[{"name":"A"},{"name":"B"}],"tracks":[{"id":-3},{"id":-2}]}))
            .unwrap();
        let page = rows.page(3, 1, 2);
        assert_eq!(page["folderCount"], 2);
        assert_eq!(page["folders"], json!([{"name":"B"}]));
        assert_eq!(page["tracks"], json!([{"id":-3}]));
        assert_eq!(rows.page(3, 3, 2)["tracks"], json!([{"id":-2}]));
    }

    #[test]
    fn unavailable_entries_are_counted_but_do_not_shift_playable_indices() {
        let list = Collection::Playlist { id: "a-b".into() };
        let rows = list
            .decode(json!({"entries":[{"track":null},{"track":{"id":2}},{"track":{"id":7}}]}))
            .unwrap();
        assert_eq!(rows.page(2, 1, 4)["unavailable"], 1);
        assert_eq!(rows.tracks[1]["id"], 7);
        let fav = Collection::Favourites
            .decode(json!({"items":[{"item":{"id":-9}}]}))
            .unwrap();
        assert_eq!(fav.tracks[0]["id"], -9);
        assert!(
            Collection::Mix {
                id: "../account".into()
            }
            .path()
            .is_err()
        );
        assert!(Collection::Artist { id: 5 }.decode(json!({})).is_err());
    }

    #[test]
    fn later_navigation_and_account_changes_invalidate_old_handles() {
        let browser = Browser::default();
        let late = browser.clear();
        let new = browser.clear();
        browser.install(new, Rows::default()).unwrap();
        assert!(browser.install(late, Rows::default()).is_err());
        browser.close(late);
        assert!(browser.get(late).is_err());
        assert!(browser.get(new).is_ok());
        browser.clear();
        assert!(browser.get(new).is_err());
        let next = browser.clear();
        browser.close(next);
        assert!(browser.install(next, Rows::default()).is_err());
    }
}
