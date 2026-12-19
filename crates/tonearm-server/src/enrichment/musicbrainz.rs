//! Avoid selecting an edition based on the search score. An untagged
//! release needs a unique match and a matching track list.
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::albums::{Album, LocalTrack};
use super::http::Remote;
use super::same;
use crate::error::{ApiError, ApiResult};
use crate::scanner::{UNKNOWN_ALBUM, UNKNOWN_ARTIST};

pub(super) fn valid_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Candidate {
    pub id: String,
    title: String,
    artist: String,
    date: Option<String>,
    country: Option<String>,
    tracks: Option<i64>,
    format: Option<String>,
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Credit {
    name: String,
    #[serde(default)]
    joinphrase: String,
}

#[derive(Debug, Deserialize)]
struct Genre {
    name: String,
    count: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Group {
    id: String,
    first_release_date: Option<String>,
    #[serde(default)]
    genres: Vec<Genre>,
}

#[derive(Debug, Deserialize)]
struct Recording {
    id: String,
}

#[derive(Debug, Deserialize)]
struct Track {
    title: String,
    position: i64,
    length: Option<i64>,
    recording: Option<Recording>,
}

#[derive(Debug, Deserialize)]
struct Medium {
    #[serde(default)]
    position: i64,
    format: Option<String>,
    #[serde(default)]
    tracks: Vec<Track>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) struct Release {
    pub id: String,
    title: String,
    #[serde(default)]
    artist_credit: Vec<Credit>,
    country: Option<String>,
    date: Option<String>,
    disambiguation: Option<String>,
    track_count: Option<i64>,
    #[serde(rename = "release-group")]
    group: Option<Group>,
    #[serde(default)]
    genres: Vec<Genre>,
    #[serde(default)]
    media: Vec<Medium>,
}

fn year(date: &str) -> Option<i64> {
    date.get(..4)?
        .parse()
        .ok()
        .filter(|n| (1..=9999).contains(n))
}

impl Release {
    pub fn group(&self) -> Option<&str> {
        self.group
            .as_ref()
            .map(|g| g.id.as_str())
            .filter(|s| valid_id(s))
    }
    pub fn year(&self) -> Option<i64> {
        self.date.as_deref().and_then(year).or_else(|| {
            self.group
                .as_ref()?
                .first_release_date
                .as_deref()
                .and_then(year)
        })
    }
    pub fn genre(&self) -> Option<&str> {
        self.genres
            .iter()
            .chain(self.group.iter().flat_map(|g| &g.genres))
            .filter(|g| g.count > 0 && !g.name.trim().is_empty())
            .max_by_key(|g| g.count)
            .map(|g| g.name.as_str())
    }
    fn artist(&self) -> String {
        self.artist_credit
            .iter()
            .flat_map(|c| [c.name.as_str(), c.joinphrase.as_str()])
            .collect()
    }
    fn candidate(&self) -> Candidate {
        Candidate {
            id: self.id.clone(),
            title: self.title.clone(),
            artist: self.artist(),
            date: self.date.clone(),
            country: self.country.clone(),
            tracks: self.track_count,
            format: self.media.first().and_then(|m| m.format.clone()),
            note: self.disambiguation.clone(),
        }
    }

    /// Recording IDs are authoritative. Otherwise require a single compatible
    /// title, position and duration, including the disc for multi-disc sets.
    pub fn locate(&self, local: &LocalTrack) -> Option<(i64, i64, Option<&str>)> {
        let mut found = None;
        for disc in &self.media {
            for track in &disc.tracks {
                if disc.position <= 0
                    || track.position <= 0
                    || local.disc.is_some_and(|n| n != disc.position)
                    || local.number.is_some_and(|n| n != track.position)
                {
                    continue;
                }
                let id = track
                    .recording
                    .as_ref()
                    .map(|r| r.id.as_str())
                    .filter(|id| valid_id(id));
                if let Some(tag) = local.recording.as_deref().filter(|s| valid_id(s)) {
                    if !id.is_some_and(|s| s.eq_ignore_ascii_case(tag)) {
                        continue;
                    }
                } else if !same(&track.title, &local.title)
                    || track
                        .length
                        .is_some_and(|n| n.abs_diff(local.duration_ms) > 3000)
                {
                    continue;
                }
                if found.is_some() {
                    return None;
                }
                found = Some((disc.position, track.position, id));
            }
        }
        found
    }

    fn confirms(&self, album: &Album, tracks: &[LocalTrack]) -> bool {
        let count = self.media.iter().map(|m| m.tracks.len()).sum::<usize>();
        if tracks.is_empty()
            || count != tracks.len()
            || !same(&self.title, &album.title)
            || !same(&self.artist(), &album.artist)
            || album.year.is_some_and(|y| self.year() != Some(y))
        {
            return false;
        }
        let mut positions = std::collections::HashSet::new();
        tracks.iter().all(|t| {
            self.locate(t)
                .is_some_and(|(disc, n, _)| positions.insert((disc, n)))
        })
    }
}

pub(super) async fn lookup(remote: &Remote, id: &str) -> ApiResult<Option<Release>> {
    if !valid_id(id) {
        return Err(ApiError::BadRequest(
            "Enter a MusicBrainz release ID.".into(),
        ));
    }
    let release: Option<Release> = remote
        .json(
            &format!("/release/{id}"),
            &[
                ("fmt", "json"),
                ("inc", "artist-credits+recordings+release-groups+genres"),
            ],
        )
        .await?;
    if release.as_ref().is_some_and(|r| !valid_id(&r.id)) {
        return Err(ApiError::Provider(
            "MusicBrainz returned an invalid release ID.",
        ));
    }
    Ok(release)
}

#[derive(Deserialize)]
struct Search {
    #[serde(alias = "release-count")]
    count: Option<usize>,
    #[serde(default)]
    releases: Vec<Release>,
}

// Quote the whole term and prevent tags from changing the search expression.
fn phrase(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

pub(super) async fn search(
    remote: &Remote,
    album: &Album,
    tracks: &[LocalTrack],
) -> ApiResult<(Option<Release>, Vec<Candidate>)> {
    let result: Option<Search> = if let Some(recording) = tracks
        .iter()
        .filter_map(|t| t.recording.as_deref())
        .find(|s| valid_id(s))
    {
        remote
            .json(
                "/release",
                &[
                    ("fmt", "json"),
                    ("recording", recording),
                    ("limit", "15"),
                    ("inc", "artist-credits+media"),
                ],
            )
            .await?
    } else {
        if album.artist == UNKNOWN_ARTIST
            || album.title == UNKNOWN_ALBUM
            || album.artist.len() > 512
            || album.title.len() > 512
        {
            return Ok((None, Vec::new()));
        }
        let query = format!(
            "release:\"{}\" AND artist:\"{}\"",
            phrase(&album.title),
            phrase(&album.artist)
        );
        remote
            .json(
                "/release",
                &[("fmt", "json"), ("limit", "15"), ("query", &query)],
            )
            .await?
    };
    let Some(result) = result else {
        return Ok((None, Vec::new()));
    };
    let complete = result
        .count
        .is_some_and(|count| count <= result.releases.len());
    let mut candidates: Vec<_> = result
        .releases
        .iter()
        .filter(|r| valid_id(&r.id))
        .map(Release::candidate)
        .collect();
    let matches = |c: &Candidate| {
        same(&c.artist, &album.artist)
            && same(&c.title, &album.title)
            && album
                .year
                .is_none_or(|y| c.date.as_deref().and_then(year) == Some(y))
            && c.tracks
                .is_none_or(|n| usize::try_from(n) == Ok(tracks.len()))
    };
    candidates.sort_by_key(|c| !matches(c));
    let mut exact = candidates.iter().filter(|c| matches(c));
    if complete
        && let Some(candidate) = exact.next()
        && exact.next().is_none()
        && let Some(r) = lookup(remote, &candidate.id).await?
        && r.confirms(album, tracks)
    {
        return Ok((Some(r), Vec::new()));
    }
    candidates.truncate(10);
    Ok((None, candidates))
}
