//! Public broadcaster URLs only. IDs are matched against this directory
//! before constructing any request. See docs/phase-12-providers.md for sources.
use super::{ApiResult, Provider, Source, invalid};
use crate::api::providers::{Browse, ItemKind, ProviderItem, ProviderPage};

pub(in crate::api::providers) const ORF: &[(&str, &str)] = &[
    ("oe1", "Ö1"),
    ("oe3", "Hitradio Ö3"),
    ("fm4", "FM4"),
    ("bgl", "Radio Burgenland"),
    ("ktn", "Radio Kärnten"),
    ("noe", "Radio Niederösterreich"),
    ("ooe", "Radio Oberösterreich"),
    ("sbg", "Radio Salzburg"),
    ("stm", "Radio Steiermark"),
    ("tir", "Radio Tirol"),
    ("vbg", "Radio Vorarlberg"),
    ("wie", "Radio Wien"),
];

struct Station {
    key: &'static str,
    name: &'static str,
    group: &'static str,
    url: Option<&'static str>,
}

fn stations(provider: Provider) -> ApiResult<Vec<Station>> {
    Ok(match provider {
        Provider::Sunshine => include_str!("sunshine.txt")
            .lines()
            .filter_map(|line| {
                let (key, name) = line.split_once('|')?;
                Some(Station {
                    key,
                    name,
                    group: "SUNSHINE LIVE",
                    url: None,
                })
            })
            .collect(),
        Provider::Orf => ORF
            .iter()
            .enumerate()
            .map(|(i, &(key, name))| Station {
                key,
                name,
                group: if i < 3 { "ORF Sound" } else { "Regional" },
                url: None,
            })
            .collect(),
        Provider::Ard => include_str!("ard.txt")
            .lines()
            .filter_map(|line| {
                let mut columns = line.split('|');
                Some(Station {
                    key: columns.next()?,
                    name: columns.next()?,
                    group: columns.next()?,
                    url: Some(columns.next()?),
                })
            })
            .collect(),
        _ => return Err(invalid()),
    })
}

fn formats(provider: Provider) -> &'static [&'static str] {
    match provider {
        Provider::Sunshine => &["mp3-192", "mp3-128", "aac-64"],
        Provider::Orf => &["mp3-192", "mp3-128"],
        _ => &[],
    }
}

fn group_id(group: &str) -> String {
    group.to_ascii_lowercase().replace(' ', "-")
}

pub(super) fn sources(provider: Provider, id: &str) -> ApiResult<Vec<Source>> {
    let (key, quality) = id
        .split_once("--")
        .map_or((id, None), |(key, q)| (key, Some(q)));
    let station = stations(provider)?
        .into_iter()
        .find(|s| s.key == key)
        .ok_or_else(invalid)?;
    if let Some(q) = quality
        && !formats(provider).contains(&q)
    {
        return Err(invalid());
    }
    if let Some(url) = station.url {
        return Ok(vec![Source::new(url, "mp3")]);
    }
    let mut list = formats(provider).to_vec();
    list.sort_by_key(|q| Some(*q) != quality);
    Ok(list
        .into_iter()
        .map(|q| {
            let url = if provider == Provider::Sunshine {
                format!("https://stream.sunshine-live.de/{key}/{q}/stream.sunshine-live.de/")
            } else {
                let code = if q == "mp3-192" { "q2a" } else { "q1a" };
                format!("https://orf-live.ors-shoutcast.at/{key}-{code}")
            };
            Source::new(&url, q)
        })
        .collect())
}

pub(in crate::api::providers) fn catalogue(
    provider: Provider,
    query: Option<&Browse>,
    term: Option<&str>,
) -> ApiResult<ProviderPage> {
    let stations = stations(provider)?;
    if query.is_some_and(|q| q.cursor.is_some() || q.format.is_some()) {
        return Err(invalid());
    }
    let (kind, id) = query.map_or(("stations", None), |q| (q.kind.as_str(), q.id.as_deref()));
    let term = term.unwrap_or_default().to_lowercase();
    let mut page = ProviderPage::default();
    for station in stations {
        let group = group_id(station.group);
        match (kind, id) {
            ("broadcasters", None) if provider == Provider::Ard => {
                if !page.items.iter().any(|i| i.id == group) {
                    page.items.push(ProviderItem::new(
                        provider,
                        ItemKind::Category,
                        group,
                        station.group.into(),
                    ));
                }
                continue;
            }
            ("category", Some(selected)) if provider == Provider::Ard => {
                if selected != group {
                    continue;
                }
            }
            ("regions", None) if provider == Provider::Orf => {
                if station.group != "Regional" {
                    continue;
                }
            }
            ("quality", Some(selected)) if !formats(provider).is_empty() => {
                if station.key != selected {
                    continue;
                }
            }
            ("stations", None) => {}
            _ => return Err(invalid()),
        }
        let title = if provider == Provider::Sunshine {
            format!("SUNSHINE LIVE · {}", station.name)
        } else {
            station.name.into()
        };
        if !format!(
            "{title} {} {} {}",
            station.key,
            station.group,
            provider.label()
        )
        .to_lowercase()
        .contains(&term)
        {
            continue;
        }
        let qualities = if kind == "quality" {
            formats(provider)
        } else {
            &[""][..]
        };
        for &q in qualities {
            let key = if q.is_empty() {
                station.key.to_owned()
            } else {
                format!("{}--{q}", station.key)
            };
            let mut item = ProviderItem::new(provider, ItemKind::Station, key, title.clone());
            item.subtitle = Some(if q.is_empty() {
                station.group.into()
            } else {
                q.to_ascii_uppercase().replace('-', " ") + " kbps"
            });
            item.details.bitrate = q.split_once('-').and_then(|(_, rate)| rate.parse().ok());
            item.formats = formats(provider).iter().map(|q| (*q).into()).collect();
            page.items.push(item);
        }
    }
    if id.is_some() && page.items.is_empty() {
        return Err(invalid());
    }
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn published_keys_are_unique_and_every_quality_can_be_resolved() {
        for (provider, count) in [
            (Provider::Sunshine, 68),
            (Provider::Orf, 12),
            (Provider::Ard, 30),
        ] {
            let page = catalogue(provider, None, None).unwrap();
            let mut ids = HashSet::new();
            for entry in page.items {
                assert!(ids.insert(entry.id.clone()));
                assert!(crate::api::providers::valid_id(&entry.id));
                assert!(!sources(provider, &entry.id).unwrap().is_empty());
                for format in entry.formats {
                    let selected = format!("{}--{format}", entry.id);
                    let choices = sources(provider, &selected).unwrap();
                    if provider == Provider::Sunshine {
                        assert!(choices[0].url.contains(&format));
                    } else {
                        let suffix = if format == "mp3-192" { "q2a" } else { "q1a" };
                        assert!(choices[0].url.ends_with(suffix));
                    }
                }
            }
            assert_eq!(ids.len(), count);
        }
    }
}
