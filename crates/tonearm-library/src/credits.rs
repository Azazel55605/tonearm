//! Structured file credits. Keep spelling, punctuation and separate tag values.
//! A name groups like credits locally. Only an explicit ID identifies a person online.
use crate::{materials::key, tags::valid_id};
use lofty::{
    file::{TaggedFile, TaggedFileExt},
    id3::v2::{Frame, Id3v2Tag},
    ogg::tag::VorbisComments,
    prelude::ItemKey,
    tag::{Tag, TagType},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credit {
    pub person_id: String,
    pub name: String,
    pub role: String,
    pub detail: Option<String>,
    pub music_brainz_id: Option<String>,
}

fn add(out: &mut Vec<Credit>, value: &str, role: &str, detail: Option<&str>, mbid: Option<&str>) {
    if out.len() >= 128 || value.len() > 512 || detail.is_some_and(|s| s.len() > 128) {
        return;
    }
    let name = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().any(char::is_control) {
        return;
    }
    let music_brainz_id = mbid.filter(|s| valid_id(s)).map(str::to_ascii_lowercase);
    let person_id = match &music_brainz_id {
        Some(id) => key(&format!("artist/{id}")),
        None => key(&format!("name/{}", name.to_lowercase())),
    };
    let credit = Credit {
        person_id,
        name,
        role: role.to_owned(),
        detail: detail
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        music_brainz_id,
    };
    if !out.contains(&credit) {
        out.push(credit);
    }
}

fn names(value: &str) -> impl Iterator<Item = &str> {
    value
        .split([';', '\0'])
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

fn performers(out: &mut Vec<Credit>, value: &str, instrument: Option<&str>) {
    for name in names(value).take(128) {
        if instrument.is_none()
            && let Some((person, part)) = name.strip_suffix(')').and_then(|v| v.rsplit_once(" ("))
        {
            add(out, person, "performer", Some(part), None);
        } else {
            add(out, name, "performer", instrument, None);
        }
    }
}

fn tagged(out: &mut Vec<Credit>, tag: &Tag) {
    let artists: Vec<_> = tag
        .get_strings(ItemKey::TrackArtists)
        .flat_map(names)
        .take(128)
        .collect();
    let artists = if artists.is_empty() {
        tag.get_strings(ItemKey::TrackArtist)
            .flat_map(names)
            .take(128)
            .collect()
    } else {
        artists
    };
    let ids: Vec<_> = tag
        .get_strings(ItemKey::MusicBrainzArtistId)
        .flat_map(names)
        .take(129)
        .collect();
    for (i, name) in artists.iter().enumerate() {
        let id = (ids.len() == artists.len()).then(|| ids[i]);
        add(out, name, "artist", None, id);
    }
    for (item, role) in [
        (ItemKey::Composer, "composer"),
        (ItemKey::Writer, "writer"),
        (ItemKey::Lyricist, "lyricist"),
        (ItemKey::Conductor, "conductor"),
        (ItemKey::Arranger, "arranger"),
        (ItemKey::Producer, "producer"),
        (ItemKey::Engineer, "engineer"),
        (ItemKey::MixEngineer, "mixEngineer"),
        (ItemKey::MixDj, "dj"),
        (ItemKey::Remixer, "remixer"),
        (ItemKey::Director, "director"),
    ] {
        for name in tag.get_strings(item).flat_map(names).take(128) {
            add(out, name, role, None, None);
        }
    }
    for value in tag.get_strings(ItemKey::Performer).take(128) {
        performers(out, value, None);
    }
}

// Format-specific fields left in Lofty's companion tag. Never expose arbitrary tags.
fn custom(out: &mut Vec<Credit>, field: &str, value: &str) {
    let k = field.to_ascii_lowercase();
    if let Some((prefix, part)) = field.split_once(':')
        && prefix.eq_ignore_ascii_case("performer")
    {
        performers(out, value, Some(part));
        return;
    }
    let role = match k.replace([' ', '_', '-'], "").as_str() {
        "mastering" | "masteringengineer" | "masteredby" => "masteringEngineer",
        "recordedby" | "recordingengineer" => "recordingEngineer",
        "mixingengineer" | "mixedby" | "mix" => "mixEngineer",
        "assistantengineer" => "assistantEngineer",
        "executiveproducer" => "executiveProducer",
        "coproducer" => "coProducer",
        "performer" => return performers(out, value, None),
        _ => return,
    };
    for name in names(value).take(128) {
        add(out, name, role, None, None);
    }
}

pub(crate) fn read(mut file: TaggedFile, out: &mut Vec<Credit>) {
    for tag in file.tags() {
        tagged(out, tag);
    }
    for kind in [TagType::VorbisComments, TagType::Id3v2] {
        let Some(mut tag) = file.remove(kind) else {
            continue;
        };
        // Conversion to the original format otherwise reprocesses large album covers.
        while !tag.pictures().is_empty() {
            tag.remove_picture(tag.pictures().len() - 1);
        }
        if kind == TagType::VorbisComments {
            for (field, value) in VorbisComments::from(tag).items() {
                custom(out, field, value);
            }
        } else {
            for frame in &Id3v2Tag::from(tag) {
                match frame {
                    Frame::KeyValue(f) => {
                        for (field, value) in f.key_value_pairs.iter() {
                            if frame.id_str() == "TMCL" {
                                performers(out, value, Some(field));
                            } else {
                                custom(out, field, value);
                            }
                        }
                    }
                    Frame::UserText(f) => custom(out, &f.description, &f.content),
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        tags,
        testing::{self, FixtureTags},
    };
    #[test]
    fn keeps_roles_and_names_and_honours_explicit_ids() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("track.flac");
        let mbid = "12345678-9abc-4def-8123-123456789abc";
        testing::write_flac(
            &p,
            &FixtureTags {
                title: "One",
                artist: "Name, First",
                album: "Record",
                extra: &[
                    ("MUSICBRAINZ_ARTISTID", mbid),
                    ("PERFORMER", "Joe (drums)"),
                    ("PERFORMER:guitar", "Jane"),
                    ("MASTERINGENGINEER", "Jane"),
                    ("PRODUCER", "Anne; Joe"),
                    ("ENGINEER", " JOE "),
                    ("SECRET", "Never"),
                ],
                ..Default::default()
            },
            48000,
            16,
            48000,
            None,
        );
        let c = tags::read(&p).unwrap().credits;
        assert!(
            c.iter()
                .any(|c| c.name == "Name, First" && c.music_brainz_id.as_deref() == Some(mbid)),
            "{c:?}"
        );
        assert!(
            c.iter()
                .any(|c| c.role == "masteringEngineer" && c.name == "Jane"),
            "{c:?}"
        );
        assert!(
            c.iter()
                .any(|c| c.detail.as_deref() == Some("guitar") && c.name == "Jane")
        );
        let joe = c
            .iter()
            .find(|c| c.detail.as_deref() == Some("drums"))
            .unwrap();
        assert_eq!(c.iter().filter(|c| c.person_id == joe.person_id).count(), 3);
        assert!(c.iter().all(|c| c.name != "Never"));
    }
}
