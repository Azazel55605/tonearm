//! Album extras are opt-in reads. A public item contains no filesystem path or document URI.
use crate::tags::{self, EmbeddedPicture};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::path::Path;

pub const MAX_ITEMS: usize = 256;
pub const MAX_PDF: u64 = 48 * 1024 * 1024;
const MAX_IMAGE: u64 = 24 * 1024 * 1024;
const MAX_NOTES: u64 = 512 * 1024;

#[must_use]
pub fn key(value: &str) -> String {
    use std::fmt::Write;
    let mut id = String::with_capacity(32);
    for b in &Sha256::digest(value.as_bytes())[..16] {
        let _ = write!(id, "{b:02x}");
    }
    id
}
#[must_use]
pub fn valid_key(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Back,
    Disc,
    Booklet,
    Scan,
    Notes,
    Pdf,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub label: String,
    pub mime: String,
    pub bytes: Option<u64>,
    pub source: String,
    pub source_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Local {
    pub item: Item,
    pub root: String,
    pub locator: String,
    pub picture: Option<usize>,
}

#[must_use]
pub fn is_disc(dir: &Path) -> bool {
    let name = dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    ["cd", "disc", "disk"].iter().any(|prefix| {
        name.strip_prefix(prefix)
            .and_then(|n| n.trim_start_matches([' ', '-', '_']).parse::<u16>().ok())
            .is_some()
    })
}

#[must_use]
pub fn art_folder(dir: &Path) -> bool {
    matches!(
        dir.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .as_str(),
        "art"
            | "artwork"
            | "booklet"
            | "booklets"
            | "covers"
            | "scans"
            | "scan"
            | "images"
            | "liner notes"
            | "digital booklet"
    )
}

fn label(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect()
}

fn tokens(value: &str) -> String {
    value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_lowercase()
}

fn is_notes(stem: &str) -> bool {
    matches!(
        tokens(stem).as_str(),
        "notes"
            | "linernotes"
            | "booklet"
            | "credits"
            | "albumcredits"
            | "sleevenotes"
            | "albuminfo"
    )
}

#[must_use]
pub fn document(path: &Path) -> bool {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
    {
        "pdf" => true,
        "txt" | "md" => is_notes(&label(path)),
        _ => false,
    }
}

fn classify(path: &Path, in_art: bool, album: &str) -> Option<(Kind, &'static str)> {
    let stem = label(path).to_lowercase();
    let words: Vec<_> = stem
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    let word = |options: &[&str]| words.iter().any(|w| options.contains(w));
    let booklet = word(&["booklet", "book", "page", "pages", "leaflet", "booklets"]);
    let mime = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "txt" | "md" if is_notes(&stem) => return Some((Kind::Notes, "text/plain")),
        "pdf"
            if in_art
                || booklet
                || is_notes(&stem)
                || word(&["liner", "sleeve", "notes", "credits"])
                || !album.trim().is_empty()
                    && (stem == album.to_lowercase()
                        || stem.ends_with(&format!(" - {}", album.to_lowercase()))) =>
        {
            return Some((Kind::Pdf, "application/pdf"));
        }
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return None,
    };
    let kind = if word(&["back", "rear", "backcover"]) {
        Kind::Back
    } else if booklet
        || (in_art
            && path
                .parent()?
                .file_name()?
                .to_str()?
                .to_lowercase()
                .contains("booklet"))
    {
        Kind::Booklet
    } else if word(&["disc", "disk", "cd", "dvd", "media", "label", "vinyl"]) {
        Kind::Disc
    } else if in_art
        || word(&[
            "inlay", "inside", "tray", "matrix", "spine", "scan", "scans", "sleeve", "liner",
            "insert", "gatefold",
        ])
    {
        Kind::Scan
    } else {
        return None;
    };
    Some((kind, mime))
}

fn limit(kind: Kind) -> u64 {
    match kind {
        Kind::Pdf => MAX_PDF,
        Kind::Notes => MAX_NOTES,
        _ => MAX_IMAGE,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Picture {
    pub item: Item,
    pub index: usize,
}

#[must_use]
pub fn pictures(pics: &[EmbeddedPicture]) -> Vec<Picture> {
    pics.iter()
        .enumerate()
        .filter_map(|(index, p)| {
            let kind = p.kind?;
            let bytes = p.data.len() as u64;
            if bytes > MAX_IMAGE {
                return None;
            }
            let mime = image_mime(&p.data)?;
            let label = match kind {
                Kind::Back => "Back cover",
                Kind::Disc => "Disc",
                _ => "Booklet",
            };
            let id = key(&format!("{kind:?}/{:?}", Sha256::digest(&p.data)));
            Some(Picture {
                index,
                item: Item {
                    id,
                    kind,
                    label: label.into(),
                    mime: mime.into(),
                    bytes: Some(bytes),
                    source: "embedded".into(),
                    source_url: None,
                },
            })
        })
        .take(MAX_ITEMS)
        .collect()
}

#[derive(Debug, Default)]
pub struct Collection(Vec<Local>);
impl Collection {
    pub fn file(
        &mut self,
        root: &str,
        locator: &str,
        path: &Path,
        album: &str,
        in_art: bool,
        version: (u64, i64),
    ) {
        let (size, modified) = version;
        let Some((kind, mime)) = classify(path, in_art, album) else {
            return;
        };
        if size > limit(kind) || self.0.len() >= MAX_ITEMS * 2 {
            return;
        }
        let id = key(&format!("file/{root}/{locator}/{size}/{modified}"));
        let item = Item {
            id,
            kind,
            label: label(path),
            mime: mime.into(),
            bytes: (size != 0).then_some(size),
            source: "file".into(),
            source_url: None,
        };
        self.0.push(Local {
            item,
            root: root.into(),
            locator: locator.into(),
            picture: None,
        });
    }

    pub fn embedded(&mut self, root: &str, locator: &str, pictures: Vec<Picture>) {
        for Picture { index, item } in pictures {
            if self.0.len() < MAX_ITEMS * 2 && !self.0.iter().any(|f| f.item.id == item.id) {
                self.0.push(Local {
                    item,
                    root: root.into(),
                    locator: locator.into(),
                    picture: Some(index),
                });
            }
        }
    }

    #[must_use]
    pub fn sorted(mut self) -> Vec<Local> {
        self.0
            .sort_by_cached_key(|f| (f.item.kind, f.picture.is_some(), natural(&f.item.label)));
        self.0.dedup_by(|a, b| a.item.id == b.item.id);
        self.0.truncate(MAX_ITEMS);
        self.0
    }
}
fn natural(label: &str) -> String {
    let mut key = String::new();
    let mut digits = String::new();
    for c in label.to_lowercase().chars().chain([' ']) {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            if !digits.is_empty() {
                use std::fmt::Write;
                let _ = write!(key, "{digits:0>16}");
                digits.clear();
            }
            key.push(c);
        }
    }
    key
}

#[must_use]
pub fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    use image::{ImageFormat, ImageReader};
    let reader = ImageReader::new(io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mime = match reader.format()? {
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::Png => "image/png",
        ImageFormat::WebP => "image/webp",
        _ => return None,
    };
    let (w, h) = reader.into_dimensions().ok()?;
    (w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 48_000_000).then_some(mime)
}

impl Item {
    /// Check real bytes before passing them to a client, including cached downloads.
    #[must_use]
    pub fn valid(&self, bytes: &[u8]) -> bool {
        if bytes.is_empty() || bytes.len() as u64 > limit(self.kind) {
            return false;
        }
        match self.kind {
            Kind::Pdf => bytes.starts_with(b"%PDF-") && self.mime == "application/pdf",
            Kind::Notes => {
                !bytes.contains(&0)
                    && std::str::from_utf8(bytes).is_ok()
                    && self.mime == "text/plain"
            }
            _ => image_mime(bytes) == Some(self.mime.as_str()),
        }
    }
}
impl Local {
    /// # Errors
    /// The indexed item changed, is oversized or is not the expected content type.
    pub fn read(&self, file: std::fs::File) -> io::Result<Vec<u8>> {
        let invalid = || io::Error::other("Album material changed or is unreadable.");
        let bytes = if let Some(index) = self.picture {
            let tags = tags::read_file(Path::new(&self.locator), file).map_err(|_| invalid())?;
            if !pictures(&tags.pictures)
                .iter()
                .any(|p| p.index == index && p.item.id == self.item.id)
            {
                return Err(invalid());
            }
            tags.pictures
                .into_iter()
                .nth(index)
                .ok_or_else(invalid)?
                .data
        } else {
            let mut bytes = Vec::new();
            file.take(limit(self.item.kind) + 1)
                .read_to_end(&mut bytes)?;
            bytes
        };
        if !self.item.valid(&bytes) {
            return Err(invalid());
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn embedded_booklet_pages_keep_tag_order_and_repeated_pages_collapse() {
        let pages: Vec<_> = (0..5)
            .map(|i| EmbeddedPicture {
                front_cover: false,
                kind: Some(Kind::Booklet),
                mime: Some("image/png".into()),
                data: testing::png(10, 10, [i, 20, 30]),
            })
            .collect();
        let indices = pictures(&pages);
        let mut collection = Collection::default();
        collection.embedded("root", "file1", indices.clone());
        collection.embedded("root", "file2", indices);
        assert_eq!(
            collection
                .sorted()
                .iter()
                .filter_map(|f| f.picture)
                .collect::<Vec<_>>(),
            [0, 1, 2, 3, 4]
        );
    }

    #[test]
    fn embedded_flac_back_cover_is_read_and_verified_against_index() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.flac");
        let bytes = testing::png(32, 32, [22, 33, 44]);
        testing::write_flac(
            &path,
            &testing::FixtureTags::default(),
            44100,
            16,
            44100,
            Some(&bytes),
        );
        // Change just the fixture's FLAC picture type from front (3) to back (4).
        let mut data = std::fs::read(&path).unwrap();
        let mark = b"\0\0\0\x03\0\0\0\x09image/png";
        let start = data.windows(mark.len()).position(|v| v == mark).unwrap();
        data[start + 3] = 4;
        std::fs::write(&path, &data).unwrap();
        let pics = pictures(&tags::read(&path).unwrap().pictures);
        let mut collection = Collection::default();
        collection.embedded("root", path.to_str().unwrap(), pics);
        let item = collection.sorted().remove(0);
        assert_eq!(item.item.kind, Kind::Back);
        assert_eq!(
            item.read(std::fs::File::open(&path).unwrap()).unwrap(),
            bytes
        );
        data[start + 3] = 3;
        std::fs::write(&path, &data).unwrap();
        assert!(item.read(std::fs::File::open(&path).unwrap()).is_err());
    }

    #[test]
    fn documents_must_have_a_recognized_name_size_and_content() {
        let mut collection = Collection::default();
        for (name, size) in [
            ("booklet.pdf", 101),
            ("lyrics.pdf", 512),
            ("notes.txt", 257),
            ("liner notes.txt", MAX_NOTES + 1),
        ] {
            collection.file("root", name, Path::new(name), "Album", false, (size, 0));
        }
        let items = collection.sorted();
        assert_eq!(items.len(), 2);
        assert!(!items[0].item.valid(b"text\0binary"));
        assert!(!items[1].item.valid(b"<html>not a PDF</html>"));
        assert!(!valid_key("../booklet.pdf"));
    }
}
