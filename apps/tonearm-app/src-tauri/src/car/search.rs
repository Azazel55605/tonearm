//! Map structured Assistant requests to the same album, artist and track
//! queries as the phone. Falling back to a text query handles older hosts.
use super::{Catalog, Collection, Reply, Selection, Source, byline, rows, text};
use serde::Deserialize;
use serde_json::Value;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Voice {
    pub query: String,
    title: String,
    artist: String,
    album: String,
    playlist: String,
}

impl Voice {
    fn term(&self) -> &str {
        [
            &self.playlist,
            &self.title,
            &self.album,
            &self.artist,
            &self.query,
        ]
        .into_iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .unwrap_or_default()
    }

    pub fn empty(&self) -> bool {
        self.term().is_empty()
    }

    fn rank(&self, t: &Value) -> u8 {
        let term = self.term().to_lowercase();
        let title = text(t, "title").to_lowercase();
        let artist = text(&t["artist"], "name").to_lowercase();
        let album = text(&t["album"], "name").to_lowercase();
        if !artist.contains(&self.artist.trim().to_lowercase())
            || !album.contains(&self.album.trim().to_lowercase())
        {
            return 0;
        }
        if title == term {
            return 3;
        }
        if self.title.is_empty() && (artist == term || album == term) {
            return 2;
        }
        let haystack = if self.title.is_empty() {
            format!("{title} {}", byline(t).to_lowercase())
        } else {
            title
        };
        u8::from(term.split_whitespace().all(|word| haystack.contains(word)))
    }
}

fn best_track(request: &Voice, tracks: Vec<Value>) -> Option<(u8, Selection)> {
    let (index, rank) = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| (i, request.rank(t)))
        .filter(|(_, r)| *r > 0)
        .max_by_key(|(i, r)| (*r, std::cmp::Reverse(*i)))?;
    Some((rank, Selection::at(tracks, index).ok()?))
}

impl Catalog<'_> {
    fn fallback(&self) -> Reply<Selection> {
        if let Ok(tracks) = self.saved(None)
            && !tracks.is_empty()
        {
            return Selection::at(tracks, 0);
        }
        for src in [Source::Device, Source::Server] {
            if let Ok(data) = self.get(src, "tracks/random?limit=40")
                && let Ok(selection) = Selection::at(rows(data)?, 0)
            {
                return Ok(selection);
            }
        }
        Err("Add music on your phone first.".into())
    }

    pub fn search(&self, request: &Voice) -> Reply<Selection> {
        let mut term = request.term();
        if term.is_empty() {
            return self.fallback();
        }
        term = &term[..term.floor_char_boundary(256)];
        let encoded = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("q", term)
            .finish();
        let mut best = None;
        for src in [Source::Device, Source::Server] {
            if src == Source::Server && !self.online {
                continue;
            }
            if !request.playlist.is_empty() {
                if let Ok(data) = self.get(src, "playlists")
                    && let Some(p) = rows(data)?
                        .into_iter()
                        .find(|p| text(p, "name").to_lowercase() == term.to_lowercase())
                {
                    let collection = Collection::Playlist {
                        id: text(&p, "id").into(),
                    };
                    return Selection::at(
                        collection
                            .decode(self.get(src, &collection.path()?)?)?
                            .tracks,
                        0,
                    );
                }
                continue;
            }
            let Ok(mut results) = self.get(src, &format!("search?{encoded}")) else {
                continue;
            };
            if request.title.is_empty() {
                for (field, label) in [("albums", "title"), ("artists", "name")] {
                    if (field == "artists" && !request.album.is_empty())
                        || (field == "albums"
                            && !request.artist.is_empty()
                            && request.album.is_empty())
                    {
                        continue;
                    }
                    if let Some(id) = results[field]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|r| {
                            text(r, label).to_lowercase() == term.to_lowercase()
                                && (field == "artists"
                                    || text(&r["artist"], "name")
                                        .to_lowercase()
                                        .contains(&request.artist.to_lowercase()))
                        })
                        .and_then(|r| r["id"].as_i64())
                    {
                        let c = if field == "albums" {
                            Collection::Album { id }
                        } else {
                            Collection::Artist { id }
                        };
                        return Selection::at(c.decode(self.get(src, &c.path()?)?)?.tracks, 0);
                    }
                }
            }
            if let Some((rank, selection)) = best_track(request, rows(results["tracks"].take())?) {
                if rank >= 2 {
                    return Ok(selection);
                }
                best.get_or_insert(selection);
            }
        }
        if request.playlist.is_empty() {
            if let Ok(tracks) = self.saved(None) {
                let hits = tracks.into_iter().filter(|t| request.rank(t) > 0).collect();
                if let Some((_, selection)) = best_track(request, hits) {
                    return Ok(selection);
                }
            }
            if let Some(selection) = best {
                return Ok(selection);
            }
            if self.online
                && let Ok(groups) = self.get(Source::Server, &format!("providers/search?{encoded}"))
            {
                let tracks = rows(groups)?
                    .into_iter()
                    .flat_map(|mut g| rows(g["items"].take()).unwrap_or_default())
                    .filter_map(|mut item| {
                        item["track"]["id"].as_i64().map(|_| item["track"].take())
                    })
                    .collect();
                if let Some((_, selection)) = best_track(request, tracks) {
                    return Ok(selection);
                }
            }
        }
        Err("No matching music found.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_title_and_artist_beat_a_loose_match() {
        let voice = Voice {
            title: "HEROES".into(),
            artist: "Bowie".into(),
            ..Voice::default()
        };
        let hit = best_track(
            &voice,
            vec![
                json!({"title":"Heroes","artist":{"name":"Other"}}),
                json!({"title":"Heroes (live)","artist":{"name":"David Bowie"}}),
                json!({"title":"Heroes","artist":{"name":"David Bowie"}}),
            ],
        )
        .unwrap()
        .1;
        assert_eq!(hit.index, 2);
        assert!(Voice::default().empty());
    }
}
