//! CUE sheet parsing.
//!
//! A CUE sheet splits one or more audio files into tracks. Positions are in
//! CD frames (75 per second). Rules applied here:
//!
//! - A track starts at its `INDEX 01`. The pregap (`INDEX 00` up to `INDEX 01`)
//!   is played as the end of the previous track, as most players do, so playing
//!   an album straight through is gapless and identical to the source.
//! - A track ends where the next track in the same file starts (its `INDEX 00`
//!   if that is in the same file, otherwise its `INDEX 01`), or at the end of
//!   the file if it is the last track in that file.
//! - With several `FILE` entries, a track whose `INDEX 00` is at the end of one
//!   file and whose `INDEX 01` is in the next belongs to the next file; the
//!   pregap stays with the previous file's last track.
//! - Text may be UTF-8 (with or without BOM) or Latin-1/Windows-1252; the
//!   latter is common in older rips.

use std::fmt;

/// CD frames per second.
pub const FRAMES_PER_SECOND: u32 = 75;

/// A parsed CUE sheet, close to the file's structure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CueSheet {
    pub title: Option<String>,
    pub performer: Option<String>,
    pub genre: Option<String>,
    pub date: Option<String>,
    pub files: Vec<CueFile>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CueFile {
    /// File name as written in the sheet, relative to the sheet's folder.
    pub name: String,
    pub tracks: Vec<CueTrack>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CueTrack {
    pub number: u32,
    pub title: Option<String>,
    pub performer: Option<String>,
    pub isrc: Option<String>,
    /// `INDEX 00` position in frames, if it is in this file.
    pub pregap: Option<u32>,
    /// `INDEX 01` position in frames. `None` only while parsing; tracks
    /// without `INDEX 01` are dropped.
    pub start: Option<u32>,
}

/// A playable track resolved from a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CueRange {
    /// File name as written in the sheet.
    pub file: String,
    pub number: u32,
    pub title: Option<String>,
    pub performer: Option<String>,
    pub isrc: Option<String>,
    /// Start in frames.
    pub start: u32,
    /// End in frames (exclusive), or `None` for the end of the file.
    pub end: Option<u32>,
}

impl CueRange {
    /// Start in milliseconds.
    #[must_use]
    pub fn start_ms(&self) -> u64 {
        frames_to_ms(self.start)
    }

    /// End in milliseconds, if not the end of the file.
    #[must_use]
    pub fn end_ms(&self) -> Option<u64> {
        self.end.map(frames_to_ms)
    }
}

#[must_use]
pub fn frames_to_ms(frames: u32) -> u64 {
    u64::from(frames) * 1000 / u64::from(FRAMES_PER_SECOND)
}

/// Why a sheet could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CueError {
    /// No `FILE` with at least one track that has `INDEX 01`.
    NoTracks,
    /// A malformed line.
    Syntax { line: usize, message: String },
}

impl fmt::Display for CueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoTracks => write!(f, "CUE sheet has no playable tracks"),
            Self::Syntax { line, message } => write!(f, "CUE sheet line {line}: {message}"),
        }
    }
}

impl std::error::Error for CueError {}

/// Decodes sheet bytes: UTF-8 (BOM stripped) or, failing that, Windows-1252.
#[must_use]
pub fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    }
}

fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => HIGH[usize::from(b - 0x80)],
        _ => char::from(b),
    }
}

/// Splits a line into words, honouring double quotes.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut started = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            c => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}

/// Parses `mm:ss:ff` into frames.
fn parse_time(s: &str) -> Option<u32> {
    let mut parts = s.split(':');
    let m: u32 = parts.next()?.trim().parse().ok()?;
    let sec: u32 = parts.next()?.trim().parse().ok()?;
    let f: u32 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || sec >= 60 || f >= FRAMES_PER_SECOND {
        return None;
    }
    Some((m * 60 + sec) * FRAMES_PER_SECOND + f)
}

/// Parses sheet text.
///
/// # Errors
/// Returns [`CueError::Syntax`] for malformed `TRACK` or `INDEX` lines.
/// Unknown commands are ignored.
pub fn parse(text: &str) -> Result<CueSheet, CueError> {
    let mut sheet = CueSheet::default();
    // Index 00 seen for the upcoming track while the previous FILE was current.
    for (i, raw) in text.lines().enumerate() {
        let line_no = i + 1;
        let w = words(raw);
        let Some(cmd) = w.first() else { continue };
        let arg = |n: usize| w.get(n).cloned();
        let syntax = |message: &str| CueError::Syntax {
            line: line_no,
            message: message.to_owned(),
        };
        match cmd.to_ascii_uppercase().as_str() {
            "FILE" => sheet.files.push(CueFile {
                name: arg(1).ok_or_else(|| syntax("FILE without a name"))?,
                tracks: Vec::new(),
            }),
            "TRACK" => {
                let number = arg(1)
                    .and_then(|n| n.parse().ok())
                    .ok_or_else(|| syntax("TRACK without a number"))?;
                let file = sheet
                    .files
                    .last_mut()
                    .ok_or_else(|| syntax("TRACK before FILE"))?;
                file.tracks.push(CueTrack {
                    number,
                    ..CueTrack::default()
                });
            }
            "INDEX" => {
                let no: u32 = arg(1)
                    .and_then(|n| n.parse().ok())
                    .ok_or_else(|| syntax("INDEX without a number"))?;
                let at = arg(2)
                    .as_deref()
                    .and_then(parse_time)
                    .ok_or_else(|| syntax("INDEX with an invalid time"))?;
                // INDEX lines after a FILE line but before that file's first
                // TRACK belong to the last track of the previous file (a track
                // spanning two files).
                let current_file_has_tracks =
                    sheet.files.last().is_some_and(|f| !f.tracks.is_empty());
                let track = if current_file_has_tracks {
                    sheet.files.last_mut().and_then(|f| f.tracks.last_mut())
                } else {
                    let n = sheet.files.len();
                    if n >= 2 {
                        // Move that track into the new file: its INDEX 01 is here.
                        let moved = sheet.files[n - 2].tracks.last().cloned();
                        if no == 1 {
                            if let Some(mut t) = moved {
                                sheet.files[n - 2].tracks.pop();
                                t.pregap = None; // its pregap is in the previous file
                                sheet.files[n - 1].tracks.push(t);
                            }
                            sheet.files.last_mut().and_then(|f| f.tracks.last_mut())
                        } else {
                            // Other indexes in the new file before INDEX 01: ignore.
                            None
                        }
                    } else {
                        return Err(syntax("INDEX before TRACK"));
                    }
                };
                if let Some(t) = track {
                    match no {
                        0 => t.pregap = Some(at),
                        1 => t.start = Some(at),
                        _ => {}
                    }
                }
            }
            "TITLE" | "PERFORMER" | "ISRC" => {
                let value = w[1..].join(" ");
                let value = (!value.is_empty()).then_some(value);
                let track = sheet.files.last_mut().and_then(|f| f.tracks.last_mut());
                match (cmd.to_ascii_uppercase().as_str(), track) {
                    ("TITLE", Some(t)) => t.title = value,
                    ("PERFORMER", Some(t)) => t.performer = value,
                    ("ISRC", Some(t)) => t.isrc = value,
                    ("TITLE", None) => sheet.title = value,
                    ("PERFORMER", None) => sheet.performer = value,
                    _ => {}
                }
            }
            "REM" => {
                let value = w[2..].join(" ");
                let value = (!value.is_empty()).then_some(value);
                match arg(1).map(|k| k.to_ascii_uppercase()).as_deref() {
                    Some("GENRE") => sheet.genre = value,
                    Some("DATE") => sheet.date = value,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    for f in &mut sheet.files {
        f.tracks.retain(|t| t.start.is_some());
    }
    sheet.files.retain(|f| !f.tracks.is_empty());
    if sheet.files.is_empty() {
        return Err(CueError::NoTracks);
    }
    Ok(sheet)
}

/// Resolves a sheet into playable ranges, applying the rules in the module docs.
#[must_use]
pub fn ranges(sheet: &CueSheet) -> Vec<CueRange> {
    let mut out = Vec::new();
    for file in &sheet.files {
        for (i, t) in file.tracks.iter().enumerate() {
            let Some(start) = t.start else { continue };
            let end = file
                .tracks
                .get(i + 1)
                .and_then(|next| next.pregap.or(next.start));
            out.push(CueRange {
                file: file.name.clone(),
                number: t.number,
                title: t.title.clone(),
                performer: t.performer.clone().or_else(|| sheet.performer.clone()),
                isrc: t.isrc.clone(),
                start,
                end,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = r#"REM GENRE "Ambient pop"
REM DATE 2024
PERFORMER "Lena Osk"
TITLE "Quiet Machinery"
FILE "Quiet Machinery.flac" WAVE
  TRACK 01 AUDIO
    TITLE "Before the Needle Drops"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Copper Wire"
    PERFORMER "Lena Osk feat. Halvard"
    INDEX 00 03:12:40
    INDEX 01 03:14:00
  TRACK 03 AUDIO
    TITLE "Low Hum"
    INDEX 01 08:01:74
"#;

    #[test]
    fn parses_album_and_track_fields() {
        let s = parse(SIMPLE).unwrap();
        assert_eq!(s.title.as_deref(), Some("Quiet Machinery"));
        assert_eq!(s.performer.as_deref(), Some("Lena Osk"));
        assert_eq!(s.genre.as_deref(), Some("Ambient pop"));
        assert_eq!(s.date.as_deref(), Some("2024"));
        assert_eq!(s.files.len(), 1);
        assert_eq!(s.files[0].tracks.len(), 3);
        assert_eq!(s.files[0].tracks[1].title.as_deref(), Some("Copper Wire"));
    }

    #[test]
    fn pregap_ends_previous_track() {
        let r = ranges(&parse(SIMPLE).unwrap());
        assert_eq!(r[0].start, 0);
        // Track 1 ends where track 2's pregap (INDEX 00) begins.
        assert_eq!(r[0].end, Some((3 * 60 + 12) * 75 + 40));
        assert_eq!(r[1].start, (3 * 60 + 14) * 75);
        assert_eq!(r[1].end, Some((8 * 60 + 1) * 75 + 74));
        assert_eq!(r[2].end, None, "last track runs to the end of the file");
        assert_eq!(r[1].performer.as_deref(), Some("Lena Osk feat. Halvard"));
        assert_eq!(
            r[2].performer.as_deref(),
            Some("Lena Osk"),
            "falls back to album performer"
        );
    }

    #[test]
    fn hidden_track_one_audio_in_pregap() {
        // HTOA: track 1 has INDEX 00 at 0 and INDEX 01 later; the audio before
        // INDEX 01 is not part of any track's range.
        let text = "FILE a.wav WAVE\nTRACK 01 AUDIO\nINDEX 00 00:00:00\nINDEX 01 00:32:00\n";
        let r = ranges(&parse(text).unwrap());
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].start, 32 * 75);
        assert_eq!(r[0].start_ms(), 32_000);
    }

    #[test]
    fn multi_file_sheet_with_track_per_file() {
        let text = r#"FILE "01.flac" WAVE
  TRACK 01 AUDIO
    INDEX 01 00:00:00
FILE "02.flac" WAVE
  TRACK 02 AUDIO
    INDEX 01 00:00:00
"#;
        let r = ranges(&parse(text).unwrap());
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].file.as_str(), r[0].end), ("01.flac", None));
        assert_eq!((r[1].file.as_str(), r[1].start), ("02.flac", 0));
    }

    #[test]
    fn multi_file_gap_appended_to_previous_file() {
        // EAC "gaps appended to previous tracks": track 2's INDEX 00 is in
        // file 1, its INDEX 01 at the start of file 2.
        let text = r#"FILE "01.wav" WAVE
  TRACK 01 AUDIO
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    INDEX 00 04:10:00
FILE "02.wav" WAVE
    INDEX 01 00:00:00
  TRACK 03 AUDIO
    INDEX 01 03:00:00
"#;
        let s = parse(text).unwrap();
        assert_eq!(s.files[0].tracks.len(), 1);
        assert_eq!(s.files[1].tracks.len(), 2);
        let r = ranges(&s);
        assert_eq!(r.len(), 3);
        // Track 1 plays to the end of file 1, including track 2's pregap.
        assert_eq!((r[0].number, r[0].end), (1, None));
        assert_eq!(
            (r[1].number, r[1].file.as_str(), r[1].start),
            (2, "02.wav", 0)
        );
        assert_eq!(r[1].end, Some(3 * 60 * 75));
    }

    #[test]
    fn tracks_without_index_01_are_dropped() {
        let text = "FILE a.wav WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nTITLE x\n";
        let r = ranges(&parse(text).unwrap());
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].end, None);
    }

    #[test]
    fn rejects_bad_times_and_order() {
        assert!(matches!(
            parse("FILE a WAVE\nTRACK 01 AUDIO\nINDEX 01 00:61:00\n"),
            Err(CueError::Syntax { line: 3, .. })
        ));
        assert!(matches!(
            parse("TRACK 01 AUDIO\n"),
            Err(CueError::Syntax { line: 1, .. })
        ));
        assert_eq!(parse("REM nothing\n"), Err(CueError::NoTracks));
    }

    #[test]
    fn decodes_bom_crlf_and_latin1() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(
            b"TITLE \"Caf\xc3\xa9\"\r\nFILE a.wav WAVE\r\nTRACK 01 AUDIO\r\nINDEX 01 00:00:00\r\n",
        );
        let s = parse(&decode(&bytes)).unwrap();
        assert_eq!(s.title.as_deref(), Some("Café"));

        let latin = b"TITLE \"Caf\xe9 \x96 Br\xfccke\"\nFILE a.wav WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n";
        let s = parse(&decode(latin)).unwrap();
        assert_eq!(s.title.as_deref(), Some("Café – Brücke"));
    }

    #[test]
    fn unquoted_and_lowercase_commands() {
        let text = "file album.flac wave\ntrack 1 audio\ntitle Plain words here\nindex 1 1:00:00\n";
        let s = parse(text).unwrap();
        assert_eq!(s.files[0].name, "album.flac");
        assert_eq!(
            s.files[0].tracks[0].title.as_deref(),
            Some("Plain words here")
        );
        assert_eq!(ranges(&s)[0].start_ms(), 60_000);
    }
}
