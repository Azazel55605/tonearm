//! Android Auto's native catalogue. Media IDs describe a typed collection and
//! track, never a URL, authentication token or arbitrary server API path.
mod search;
pub(crate) use search::Voice;
fn provider_name(key: &str) -> Option<&'static str> {
    match key {
        "tunein" => Some("TuneIn Radio"),
        "ytmusic" => Some("YouTube Music"),
        "sunshine" => Some("SUNSHINE LIVE"),
        "orf" => Some("ORF Sound"),
        "ard" => Some("ARD Sounds"),
        "archive" => Some("Internet Archive"),
        "podcasts" => Some("Podcasts"),
        "ambient" => Some("Ambient sound"),
        _ => None,
    }
}
#[cfg(test)]
mod tests;

use crate::{device::Library, server::Server, tv::Collection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const PAGE: usize = 40;
const STALE: &str = "This item has changed. Open the list again.";
type Reply<T> = Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
enum Source {
    Device,
    Server,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
enum Node {
    Artists,
    Albums,
    Playlists,
    Mixes,
    History,
    Detail(Collection),
    Downloads,
    Saved(Option<String>),
    Provider(String),
    Browse {
        provider: String,
        kind: String,
        id: Option<String>,
        cursor: Option<String>,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Page {
    source: Source,
    node: Node,
    offset: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct Item {
    id: String,
    title: String,
    subtitle: String,
    playable: bool,
    art: Option<i64>,
}

impl Item {
    fn link(id: &str, title: &str) -> Self {
        Self {
            id: id.into(),
            title: title.chars().take(180).collect(),
            subtitle: String::new(),
            playable: false,
            art: None,
        }
    }

    fn details(mut self, subtitle: &str, art: Option<i64>) -> Self {
        self.subtitle = subtitle.chars().take(180).collect();
        self.art = art;
        self
    }

    fn song(id: &str, track: &Value) -> Self {
        let mut item = Self::link(id, text(track, "title"))
            .details(&byline(track), track["artworkId"].as_i64());
        item.playable = true;
        item
    }
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().unwrap_or_default()
}

fn byline(track: &Value) -> String {
    [
        text(&track["artist"], "name"),
        text(&track["album"], "name"),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

fn rows(body: Value) -> Reply<Vec<Value>> {
    if let Value::Array(values) = body {
        Ok(values)
    } else {
        Err("Invalid music list.".into())
    }
}

#[derive(Default)]
struct Listing {
    links: Vec<Item>,
    tracks: Vec<Value>,
    more: Option<Page>,
}

pub(crate) struct Selection {
    pub tracks: Vec<Value>,
    pub index: usize,
    pub position: u64,
}

impl Selection {
    fn at(tracks: Vec<Value>, index: usize) -> Reply<Self> {
        if tracks.get(index).is_none() {
            return Err("No playable music found.".into());
        }
        Ok(Self {
            tracks,
            index,
            position: 0,
        })
    }
}

/// A bookmark is written by the native player, so a car can resume while
/// the phone UI (and its localStorage) has never started in this process.
#[derive(Serialize, Deserialize)]
pub(crate) struct Bookmark {
    pub account: String,
    pub track: Value,
    pub position: u64,
}

pub(crate) fn profile(server: &Server) -> String {
    server.history_connection().map_or_else(
        || "local".into(),
        |(key, _)| {
            use std::fmt::Write;
            Sha256::digest(key.as_bytes())
                .iter()
                .fold(String::with_capacity(64), |mut out, b| {
                    let _ = write!(out, "{b:02x}");
                    out
                })
        },
    )
}

pub(crate) struct Catalog<'a> {
    server: &'a Server,
    device: &'a Library,
    pub account: String,
    online: bool,
}

impl<'a> Catalog<'a> {
    pub fn new(server: &'a Server, device: &'a Library) -> Self {
        Self {
            server,
            device,
            account: profile(server),
            online: server.info().is_some_and(|s| !s.offline_mode),
        }
    }

    pub fn current(&self) -> bool {
        self.account == profile(self.server)
    }

    fn get(&self, src: Source, path: &str) -> Reply<Value> {
        if src == Source::Server {
            return if self.online {
                self.server.get(path)
            } else {
                Err("Choose music in Offline.".into())
            };
        }
        // Called only on the car's I/O workers, never the main or audio thread.
        let result = if tonearm_listening::is_listening_path(path) {
            tauri::async_runtime::block_on(self.device.listening_request("GET", path, None))
        } else if path == "playlists" || path.starts_with("playlists/") {
            tauri::async_runtime::block_on(self.device.playlist_request("GET", path, None))
        } else {
            self.device.get(path)
        };
        result.map_err(|e| e.to_string())
    }

    pub fn hearts(&self) -> crate::favourites::Reported {
        let ids = |source| {
            self.get(source, "favourites/ids").ok().and_then(|data| {
                Some(
                    data["tracks"]
                        .as_array()?
                        .iter()
                        .filter_map(Value::as_i64)
                        .collect::<Vec<_>>(),
                )
            })
        };
        let server = ids(Source::Server);
        crate::favourites::Reported {
            server_writable: server.is_some(),
            server: server.unwrap_or_default(),
            device: ids(Source::Device).unwrap_or_default(),
        }
    }

    fn id(&self, page: &Page, track: Option<i64>) -> String {
        format!("{}|{}", self.account, json!([page, track]))
    }

    fn decode(&self, id: &str) -> Reply<(Page, Option<i64>)> {
        let (account, key) = id.split_once('|').ok_or(STALE)?;
        if account != self.account || key.len() > 8192 {
            return Err(STALE.into());
        }
        let (page, track): (Page, Option<i64>) = serde_json::from_str(key).map_err(|_| STALE)?;
        if page.offset > 10_000_000 {
            return Err(STALE.into());
        }
        Ok((page, track))
    }

    fn link(&self, source: Source, node: Node, title: &str) -> Item {
        Item::link(
            &self.id(
                &Page {
                    source,
                    node,
                    offset: 0,
                },
                None,
            ),
            title,
        )
    }

    fn library(&self, src: Source) -> Vec<Item> {
        use Node::{Albums, Artists, Detail, Mixes, Playlists};
        [
            ("Artists", Artists),
            ("Albums", Albums),
            ("Playlists", Playlists),
            (
                "Folders",
                Detail(Collection::Folder {
                    root_id: None,
                    path: None,
                }),
            ),
            ("Mixes", Mixes),
        ]
        .into_iter()
        .map(|(name, node)| self.link(src, node, name))
        .collect()
    }

    pub fn browse(&self, id: &str, resume: Option<&Value>) -> Reply<Vec<Item>> {
        use Source::{Device, Server};
        let primary = if self.online { Server } else { Device };
        match id {
            "root" => Ok(vec![
                Item::link("home", "Home"),
                Item::link("library", "Library"),
                Item::link("offline", "Offline"),
                Item::link("streaming", "Streaming"),
            ]),
            "recent" | "home" => {
                let mut items = Vec::new();
                if let Some(track) = resume {
                    let mut row = Item::song("resume", track);
                    if id == "home" {
                        row.subtitle = row.title;
                        row.title = "Resume playback".into();
                    }
                    items.push(row);
                }
                if id == "home" {
                    items.push(self.link(
                        primary,
                        Node::Detail(Collection::Favourites),
                        "Favourites",
                    ));
                    items.push(self.link(primary, Node::History, "Recently played"));
                    items.push(self.link(primary, Node::Playlists, "Playlists"));
                    items.push(self.link(primary, Node::Mixes, "Mixes"));
                    if self.server.info().is_some() {
                        items.push(self.link(Server, Node::Downloads, "Downloads"));
                    }
                }
                Ok(items)
            }
            "library" => {
                let mut links = self.library(primary);
                if primary == Server {
                    links.push(Item::link("device", "This device"));
                }
                Ok(links)
            }
            "device" => {
                let mut links = self.library(Device);
                links.push(self.link(Device, Node::Detail(Collection::Favourites), "Favourites"));
                links.push(self.link(Device, Node::History, "Recently played"));
                Ok(links)
            }
            "offline" => {
                let mut links = Vec::new();
                if self.server.info().is_some() {
                    links.push(self.link(Server, Node::Downloads, "Downloads"));
                }
                links.push(Item::link("device", "This device"));
                Ok(links)
            }
            "streaming" if !self.online => Ok(Vec::new()),
            "streaming" => self.providers(None),
            _ => {
                let (page, track) = self.decode(id)?;
                if track.is_some() {
                    return Err(STALE.into());
                }
                let list = self.list(&page)?;
                Ok(self.render(&page, list))
            }
        }
    }

    fn render(&self, page: &Page, list: Listing) -> Vec<Item> {
        let api_paged = matches!(page.node, Node::Albums | Node::Artists);
        let offset = if api_paged { 0 } else { page.offset };
        let folder_count = list.links.len();
        let mut links = list.links.into_iter().skip(offset);
        let mut out: Vec<_> = links.by_ref().take(PAGE).collect();
        let start = offset.saturating_sub(folder_count);
        let end = (start + PAGE - out.len()).min(list.tracks.len());
        for track in list.tracks.get(start..end).unwrap_or_default() {
            if let Some(id) = track["id"].as_i64() {
                out.push(Item::song(&self.id(page, Some(id)), track));
            }
        }
        let more = if links.len() > 0 || end < list.tracks.len() {
            Some(Page {
                offset: page.offset + PAGE,
                ..page.clone()
            })
        } else {
            list.more
        };
        if let Some(next) = more {
            out.push(Item::link(&self.id(&next, None), "More"));
        }
        out
    }

    fn index(&self, page: &Page) -> Reply<Listing> {
        let src = page.source;
        let mut result = Listing::default();
        let albums = matches!(page.node, Node::Albums);
        let kind = if albums { "albums" } else { "artists" };
        let mut data = self.get(src, &format!("{kind}?offset={}&limit={PAGE}", page.offset))?;
        for item in rows(data["items"].take())? {
            let id = item["id"].as_i64().ok_or(STALE)?;
            let link = if albums {
                self.link(
                    src,
                    Node::Detail(Collection::Album { id }),
                    text(&item, "title"),
                )
                .details(
                    text(&item["artist"], "name"),
                    item["artwork"]["id"].as_i64(),
                )
            } else {
                self.link(
                    src,
                    Node::Detail(Collection::Artist { id }),
                    text(&item, "name"),
                )
                .details("", item["artworkId"].as_i64())
            };
            result.links.push(link);
        }
        let next = page.offset + result.links.len();
        if !result.links.is_empty() && data["total"].as_u64().unwrap_or(0) > next as u64 {
            result.more = Some(Page {
                offset: next,
                ..page.clone()
            });
        }

        Ok(result)
    }

    fn list(&self, page: &Page) -> Reply<Listing> {
        let src = page.source;
        let mut result = Listing::default();
        match &page.node {
            Node::Artists | Node::Albums => return self.index(page),
            Node::Playlists | Node::Mixes => {
                let mixes = matches!(page.node, Node::Mixes);
                for item in rows(self.get(src, if mixes { "mixes" } else { "playlists" })?)? {
                    let id = text(&item, "id").to_owned();
                    let detail = if mixes {
                        Collection::Mix { id }
                    } else {
                        Collection::Playlist { id }
                    };
                    result.links.push(
                        self.link(src, Node::Detail(detail), text(&item, "name"))
                            .details(text(&item, "description"), item["artworkIds"][0].as_i64()),
                    );
                }
            }
            Node::Detail(c) => {
                let data = c.decode(self.get(src, &c.path()?)?)?;
                result.tracks = data.tracks;
                for child in data.folders {
                    let folder = Collection::Folder {
                        root_id: Some(child["rootId"].as_i64().ok_or(STALE)?),
                        path: Some(text(&child, "path").to_owned()),
                    };
                    result.links.push(
                        self.link(src, Node::Detail(folder), text(&child, "name"))
                            .details("", child["artworkId"].as_i64()),
                    );
                }
            }
            Node::History => {
                let mut seen = HashSet::new();
                result.tracks = rows(self.get(src, "plays?limit=40")?["plays"].take())?
                    .into_iter()
                    .filter_map(|mut play| {
                        let t = play["track"].take();
                        seen.insert(t["id"].as_i64()?).then_some(t)
                    })
                    .collect();
            }
            Node::Downloads => {
                let store = self.server.downloads()?;
                result.links.push(self.link(
                    Source::Server,
                    Node::Saved(None),
                    "All downloaded music",
                ));
                for (id, name, subtitle, art) in store.car_entries() {
                    result.links.push(
                        self.link(Source::Server, Node::Saved(Some(id)), &name)
                            .details(&subtitle, art),
                    );
                }
            }
            Node::Saved(key) => result.tracks = self.saved(key.as_deref())?,
            Node::Provider(name) => result.links = self.providers(Some(name))?,
            Node::Browse {
                provider,
                kind,
                id,
                cursor,
            } => {
                result =
                    self.provider_page(src, provider, kind, id.as_deref(), cursor.as_deref())?;
            }
        }
        Ok(result)
    }

    fn provider_page(
        &self,
        src: Source,
        provider: &str,
        kind: &str,
        id: Option<&str>,
        cursor: Option<&str>,
    ) -> Reply<Listing> {
        let mut result = Listing::default();
        if provider_name(provider).is_none() {
            return Err(STALE.into());
        }
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("kind", kind);
        if let Some(id) = id {
            query.append_pair("id", id);
        }
        if let Some(c) = cursor {
            query.append_pair("cursor", c);
        }
        let mut data = self.get(
            Source::Server,
            &format!("providers/{provider}/browse?{}", query.finish()),
        )?;
        for mut item in rows(data["items"].take())? {
            if item["track"]["id"].as_i64().is_some() {
                result.tracks.push(item["track"].take());
            } else if matches!(
                text(&item, "kind"),
                "album" | "playlist" | "artist" | "category"
            ) {
                let node = Node::Browse {
                    provider: provider.to_owned(),
                    kind: text(&item, "kind").into(),
                    id: Some(text(&item, "id").into()),
                    cursor: None,
                };
                result.links.push(
                    self.link(Source::Server, node, text(&item, "title"))
                        .details(text(&item, "subtitle"), item["artworkId"].as_i64()),
                );
            }
        }
        if let Some(next) = data["next"].as_str().filter(|s| !s.is_empty()) {
            result.more = Some(Page {
                source: src,
                offset: 0,
                node: Node::Browse {
                    provider: provider.to_owned(),
                    kind: kind.to_owned(),
                    id: id.map(str::to_owned),
                    cursor: Some(next.into()),
                },
            });
        }
        Ok(result)
    }

    fn saved(&self, key: Option<&str>) -> Reply<Vec<Value>> {
        let store = self.server.downloads()?;
        store
            .saved_tracks(key)?
            .into_iter()
            .map(|t| serde_json::to_value(t).map_err(|e| e.to_string()))
            .collect()
    }

    fn providers(&self, selected: Option<&str>) -> Reply<Vec<Item>> {
        let mut out = vec![];
        for p in rows(self.get(Source::Server, "providers")?)? {
            let name = text(&p, "provider");
            let Some(label) = provider_name(name) else {
                continue;
            };
            if p["enabled"] != true
                || p["configured"] != true
                || p["access"] != "playback"
                || !p["capabilities"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|c| c == "queue"))
            {
                continue;
            }
            if selected.is_none() {
                out.push(self.link(Source::Server, Node::Provider(name.into()), label));
            } else if selected == Some(name) {
                for kind in p["collections"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    let title = match kind {
                        "tracks" => "Songs".to_owned(),
                        "liked" => "Liked music".into(),
                        "local" => "Local radio".into(),
                        "presets" => "Presets".into(),
                        "replay" => "Catch-up".into(),
                        _ => {
                            let mut s = kind.to_owned();
                            if let Some(c) = s.get_mut(..1) {
                                c.make_ascii_uppercase();
                            }
                            s
                        }
                    };
                    out.push(self.link(
                        Source::Server,
                        Node::Browse {
                            provider: name.into(),
                            kind: kind.into(),
                            id: None,
                            cursor: None,
                        },
                        &title,
                    ));
                }
            }
        }
        Ok(out)
    }

    pub fn select(&self, id: &str) -> Reply<Selection> {
        let (page, track) = self.decode(id)?;
        let id = track.ok_or(STALE)?;
        let tracks = self.list(&page)?.tracks;
        // A rescan or a changed playlist must never start a different song.
        let index = tracks
            .iter()
            .position(|t| t["id"].as_i64() == Some(id))
            .ok_or(STALE)?;
        Selection::at(tracks, index)
    }
}
