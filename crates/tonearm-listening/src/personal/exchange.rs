//! Playlist files are inert input. Never dereference a location or return absolute paths.
use super::{Db, Error, Scope, Value, invalid, json, lists};
use futures_util::TryStreamExt;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    M3u,
    M3u8,
    Xspf,
}

struct Location {
    path: String,
    start: Option<i64>,
}

fn parse(format: Format, text: &str) -> Result<Vec<Location>, Error> {
    if text.len() > 1_500_000 {
        return Err(invalid("Choose a playlist smaller than 1.5 MB."));
    }
    let mut list = Vec::new();
    let text = text.trim_start_matches('\u{feff}');
    if format == Format::Xspf {
        let doc = roxmltree::Document::parse_with_options(
            text,
            roxmltree::ParsingOptions {
                nodes_limit: 100_000,
                ..Default::default()
            },
        )
        .map_err(|_| invalid("Could not read the XSPF playlist."))?;
        let root = doc.root_element();
        let tracks = root
            .children()
            .find(|c| c.tag_name().name() == "trackList")
            .filter(|_| root.tag_name().name() == "playlist")
            .ok_or_else(|| invalid("Missing XSPF track list."))?;
        for t in tracks.children().filter(|n| n.tag_name().name() == "track") {
            let raw = t
                .children()
                .find(|n| n.tag_name().name() == "location")
                .and_then(|n| n.text())
                .unwrap_or_default();
            let start = t
                .children()
                .find(|n| {
                    n.tag_name().name() == "meta"
                        && n.attribute("rel") == Some("urn:tonearm:startMs")
                })
                .and_then(|n| n.text()?.parse().ok());
            list.push(Location {
                path: decode(raw),
                start,
            });
        }
    } else {
        let mut start = None;
        for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(ms) = line.strip_prefix("#TONEARM-START:") {
                start = ms.parse().ok();
            } else if !line.starts_with('#') {
                let path = if line.starts_with("file:") {
                    decode(line)
                } else {
                    line.to_owned()
                };
                list.push(Location {
                    path,
                    start: start.take(),
                });
            }
            if list.len() > 10_000 {
                break;
            }
        }
    }
    if !(1..=10_000).contains(&list.len()) {
        return Err(invalid("Choose a playlist with 1 to 10,000 entries."));
    }
    if list.iter().any(|entry| entry.path.len() > 4096) {
        return Err(invalid("One of the playlist paths is too long."));
    }
    Ok(list)
}

fn decode(path: &str) -> String {
    percent_decode_str(path.trim().strip_prefix("file:").unwrap_or(path.trim()))
        .decode_utf8_lossy()
        .into_owned()
}

fn normalized(path: &str) -> String {
    path.replace('\\', "/")
        .split('/')
        .filter(|p| !matches!(*p, "" | "." | ".."))
        .collect::<Vec<_>>()
        .join("/")
        .to_lowercase()
}

type Candidates = HashMap<String, Vec<(i64, i64)>>;

fn matches(index: &Candidates, entry: &Location) -> Vec<i64> {
    if entry.path.contains("://") {
        return Vec::new();
    }
    let path = normalized(&entry.path);
    let mut parts = path.as_str();
    while !parts.is_empty() {
        if let Some(found) = index.get(parts) {
            return found
                .iter()
                .filter(|(_, ms)| entry.start.is_none_or(|n| n == *ms))
                .map(|(id, _)| *id)
                .take(21)
                .collect();
        }
        let Some((_, tail)) = parts.split_once('/') else {
            break;
        };
        parts = tail;
    }
    Vec::new()
}

pub(super) async fn review(
    db: &mut Db,
    scope: Scope,
    format: Format,
    text: &str,
) -> Result<Value, Error> {
    let entries = parse(format, text)?;
    let names: HashSet<_> = entries
        .iter()
        .map(|e| {
            normalized(&e.path)
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    let mut index = Candidates::new();
    let mut files =
        sqlx::query_as::<_, (i64, String, i64)>("SELECT id,rel,start_ms FROM personal_files")
            .fetch(db);
    while let Some((id, rel, ms)) = files.try_next().await? {
        let path = normalized(&rel);
        let Some(file) = path.rsplit('/').next().filter(|n| names.contains(*n)) else {
            continue;
        };
        index
            .entry(path.clone())
            .or_default()
            .push((scope.public(id), ms));
        if file != path {
            index
                .entry(file.to_owned())
                .or_default()
                .push((scope.public(id), ms));
        }
    }
    let mut seen = HashSet::new();
    let rows:Vec<_>=entries.into_iter().map(|entry|{
        let mut choices=matches(&index,&entry);
        let status=match &choices[..]{
            []=>"missing",
            [id] if seen.insert(*id)=>"matched",
            [_]=>"duplicate",
            _=>"ambiguous",
        };
        let more=choices.len()>20;
        choices.truncate(20);
        json!({"path":entry.path,"startMs":entry.start,"status":status,"candidates":choices,"more":more})
    }).collect();
    Ok(json!({"entries":rows}))
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(super) async fn export(
    db: &mut Db,
    user: i64,
    id: &str,
    format: Format,
) -> Result<Value, Error> {
    lists::access(db, user, id).await?;
    let name: String = sqlx::query_scalar("SELECT name FROM playlists WHERE id=?")
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    let rows: Vec<(Option<String>, i64)> = sqlx::query_as(
        "SELECT f.rel,e.start_ms FROM playlist_entries e
        LEFT JOIN personal_files f ON f.id=e.track_id WHERE e.playlist_id=? ORDER BY e.position",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    let xspf = format == Format::Xspf;
    let mut out = if xspf {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\"><title>{}</title><trackList>\n",
            xml(&name)
        )
    } else {
        String::from("#EXTM3U\n")
    };
    let mut skipped = 0;
    for (rel, start) in rows {
        let Some(rel) =
            rel.filter(|s| !s.contains(['\n', '\r']) && !s.starts_with('/') && !s.contains("://"))
        else {
            skipped += 1;
            continue;
        };
        if xspf {
            let path = rel
                .split('/')
                .map(|s| utf8_percent_encode(s, NON_ALPHANUMERIC).to_string())
                .collect::<Vec<_>>()
                .join("/");
            let _ = writeln!(
                out,
                "<track><location>./{path}</location><meta rel=\"urn:tonearm:startMs\">{start}</meta></track>"
            );
        } else {
            let _ = writeln!(out, "#TONEARM-START:{start}\n./{rel}");
        }
    }
    if xspf {
        out.push_str("</trackList></playlist>\n");
    }
    Ok(json!({"name":name,"text":out,"skipped":skipped}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inert_files_and_ambiguous_names() {
        let index = Candidates::from([("a b.flac".into(), vec![(1, 0), (2, 4500)])]);
        let entries=parse(Format::M3u8,"\u{feff}#EXTM3U\nfile:///D:/music/a%20b.flac\n#TONEARM-START:4500\nC:\\folder\\A B.flac\nhttps://host/a b.flac").unwrap();
        assert_eq!(matches(&index, &entries[0]), [1, 2]);
        assert_eq!(matches(&index, &entries[1]), [2]);
        assert_eq!(matches(&index, &entries[2]), Vec::<i64>::new());
        assert!(parse(Format::Xspf, "<!DOCTYPE playlist><playlist/>").is_err());
    }
}
