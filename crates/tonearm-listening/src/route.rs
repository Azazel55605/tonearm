use serde_json::Value;

use crate::{Error, Kind, NewPlays, Period, Preview, Request};

fn segment_ok(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(k, v)| (k == name).then_some(v))
}

fn number(query: &str, name: &str) -> Result<Option<i64>, Error> {
    param(query, name)
        .map(|v| v.parse().map_err(|_| Error::Route))
        .transpose()
}

/// Parses a request the way both the server routes and the device bridge receive it.
///
/// # Errors
/// [`Error::Route`] for unknown paths, methods or parameters; [`Error::Body`] for a
/// malformed body.
pub fn request(method: &str, path: &str, body: Option<Value>) -> Result<Request, Error> {
    use crate::discovery::Action as D;
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let segments: Vec<&str> = path.split('/').collect();
    if !segments.iter().all(|s| segment_ok(s)) {
        return Err(Error::Route);
    }
    let allowed: &[&str] = match (method, segments.as_slice()) {
        ("GET", ["plays"]) => &["limit", "before"],
        ("GET", ["stats"]) => &["period"],
        ("GET", ["favourites"]) => &["kind"],
        _ => &[],
    };
    if !query.is_empty() {
        let mut seen = Vec::new();
        for pair in query.split('&') {
            let (name, value) = pair.split_once('=').ok_or(Error::Route)?;
            if !allowed.contains(&name) || seen.contains(&name) || !segment_ok(value) {
                return Err(Error::Route);
            }
            seen.push(name);
        }
    }
    let body = body.unwrap_or(Value::Null);
    let id = |s: &str| s.to_owned();
    Ok(match (method, segments.as_slice()) {
        ("POST", ["personal"]) => Request::Personal(serde_json::from_value(body)?),
        ("POST", ["discovery", "map"]) => Request::Discovery(D::Map(serde_json::from_value(body)?)),
        ("POST", ["discovery", "universe"]) => {
            Request::Discovery(D::Universe(serde_json::from_value(body)?))
        }
        ("PUT", ["discovery", "origin"]) => {
            Request::Discovery(D::Origin(serde_json::from_value(body)?))
        }
        ("POST", ["discovery", "picks"]) => {
            Request::Discovery(D::Picks(serde_json::from_value(body)?))
        }
        ("POST", ["discovery", "preview"]) => {
            Request::Discovery(D::Preview(serde_json::from_value(body)?))
        }
        ("GET", ["discovery", "recipes"]) => Request::Discovery(D::List),
        ("GET", ["discovery", "recipes", s]) => Request::Discovery(D::Get(id(s))),
        ("POST", ["discovery", "recipes"]) => {
            Request::Discovery(D::Save(None, serde_json::from_value(body)?))
        }
        ("PUT", ["discovery", "recipes", s]) => {
            Request::Discovery(D::Save(Some(id(s)), serde_json::from_value(body)?))
        }
        ("DELETE", ["discovery", "recipes", s]) => Request::Discovery(D::Delete(id(s))),
        ("GET", ["favourites", "ids"]) => Request::FavouriteIds,
        ("GET", ["favourites"]) => {
            Request::Favourites(Kind::parse(param(query, "kind").ok_or(Error::Route)?)?)
        }
        ("PUT" | "DELETE", ["favourites", kind, item]) => Request::Favourite {
            kind: Kind::parse(kind)?,
            id: item.parse().map_err(|_| Error::Route)?,
            on: method == "PUT",
        },
        ("POST", ["plays"]) => {
            Request::RecordPlays(serde_json::from_value::<NewPlays>(body)?.plays)
        }
        ("GET", ["plays"]) => Request::Plays {
            before: number(query, "before")?,
            limit: number(query, "limit")?,
        },
        ("DELETE", ["plays"]) => Request::ClearPlays,
        ("DELETE", ["plays", play]) => Request::RemovePlay(id(play)),
        ("GET", ["stats"]) => {
            Request::Stats(Period::parse(param(query, "period").unwrap_or("week"))?)
        }
        ("GET", ["radio", "stations"]) => Request::Stations,
        ("GET", ["radio", "stations", s]) => Request::Station(id(s)),
        ("POST", ["radio", "stations"]) => {
            Request::SaveStation(None, serde_json::from_value(body)?)
        }
        ("PUT", ["radio", "stations", s]) => {
            Request::SaveStation(Some(id(s)), serde_json::from_value(body)?)
        }
        ("DELETE", ["radio", "stations", s]) => Request::DeleteStation(id(s)),
        ("POST", ["radio", "next"]) => Request::RadioNext(serde_json::from_value(body)?),
        ("GET", ["mixes"]) => Request::Mixes,
        ("GET", ["mixes", mix]) => Request::Mix(id(mix)),
        ("POST", ["smart-playlists", "preview"]) => {
            Request::Preview(serde_json::from_value::<Preview>(body)?.rules)
        }
        ("POST", ["smart-playlists"]) => Request::CreateSmart(serde_json::from_value(body)?),
        ("GET", ["smart-playlists", s]) => Request::Smart(id(s)),
        ("PUT", ["smart-playlists", s]) => {
            Request::UpdateSmart(id(s), serde_json::from_value(body)?)
        }
        ("DELETE", ["smart-playlists", s]) => Request::DeleteSmart(id(s)),
        _ => return Err(Error::Route),
    })
}

/// Paths the listening crate answers, on the server and here.
#[must_use]
pub fn is_listening_path(path: &str) -> bool {
    let head = path.split(['/', '?']).next().unwrap_or_default();
    matches!(
        head,
        "favourites"
            | "plays"
            | "stats"
            | "mixes"
            | "smart-playlists"
            | "radio"
            | "discovery"
            | "personal"
    )
}
