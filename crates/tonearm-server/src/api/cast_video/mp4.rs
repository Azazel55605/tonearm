//! A fragmented MP4 whose layout is known before it is encoded: a header, one
//! fixed-size slot per segment and a table with the position of each slot.
//! Players read and seek it like a finished file. The unused end of a slot is
//! a `free` box, which most of them skip without downloading it.
use std::io;
use std::ops::Range;
use std::process::Stdio;
use std::sync::Weak;

use axum::body::{Body, Bytes};
use futures_util::stream;
use tokio::io::AsyncWriteExt;
use tonearm_cast::Video;

use super::SEGMENT_MS;

/// The boxes directly within `range`, each with its position in `data`.
fn boxes(data: &[u8], mut range: Range<usize>) -> Vec<([u8; 4], Range<usize>)> {
    let mut found = Vec::new();
    while let Some(head) = data
        .get(range.start..range.end)
        .and_then(|d| d.first_chunk::<8>())
    {
        let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if size < 8 || size > range.len() {
            break;
        }
        found.push((
            [head[4], head[5], head[6], head[7]],
            range.start..range.start + size,
        ));
        range.start += size;
    }
    found
}

fn children(data: &[u8], range: &Range<usize>, kind: [u8; 4]) -> Vec<Range<usize>> {
    boxes(data, range.start + 8..range.end)
        .into_iter()
        .filter_map(|(k, r)| (k == kind).then_some(r))
        .collect()
}

fn number(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// Each track's ID and clock rate.
fn clocks(head: &[u8]) -> Option<Vec<(u32, u32)>> {
    let (_, moov) = boxes(head, 0..head.len())
        .into_iter()
        .find(|(kind, _)| kind == b"moov")?;
    // Version 1 of either box has two 64-bit times before the field.
    let field = |r: &Range<usize>| {
        let long = *head.get(r.start + 8)? == 1;
        number(head, r.start + if long { 28 } else { 20 })
    };
    children(head, &moov, *b"trak")
        .iter()
        .map(|trak| {
            let id = field(children(head, trak, *b"tkhd").first()?)?;
            let mdia = children(head, trak, *b"mdia").into_iter().next()?;
            Some((id, field(children(head, &mdia, *b"mdhd").first()?)?))
        })
        .collect()
}

/// Move a fragment that starts at zero to where segment `index` belongs.
fn place(data: &mut [u8], clocks: &[(u32, u32)], index: u64) -> Option<()> {
    let moofs = boxes(data, 0..data.len())
        .into_iter()
        .filter(|(kind, _)| kind == b"moof");
    for (n, (_, moof)) in moofs.enumerate() {
        let sequence = u32::try_from(index * 16 + n as u64 + 1).ok()?;
        let header = children(data, &moof, *b"mfhd").first()?.start + 12;
        data.get_mut(header..header + 4)?
            .copy_from_slice(&sequence.to_be_bytes());
        for traf in children(data, &moof, *b"traf") {
            let track = number(data, children(data, &traf, *b"tfhd").first()?.start + 12)?;
            let (_, clock) = clocks.iter().find(|(id, _)| *id == track)?;
            let shift = index * SEGMENT_MS * u64::from(*clock) / 1000;
            let time = children(data, &traf, *b"tfdt").first()?.start + 8;
            if *data.get(time)? == 1 {
                let value = data.get_mut(time + 4..time + 12)?;
                let moved = u64::from_be_bytes((&*value).try_into().ok()?) + shift;
                value.copy_from_slice(&moved.to_be_bytes());
            } else {
                let moved = u64::from(number(data, time + 4)?) + shift;
                data.get_mut(time + 4..time + 8)?
                    .copy_from_slice(&u32::try_from(moved).ok()?.to_be_bytes());
            }
        }
    }
    Some(())
}

/// The position of every slot, for the end of the file.
fn table(clocks: &[(u32, u32)], head: u64, slot: u64, segments: u64) -> Option<Vec<u8>> {
    let mut tracks = Vec::new();
    for (id, clock) in clocks {
        let count = u32::try_from(segments).ok()?;
        tracks.extend_from_slice(&(24 + count.checked_mul(19)?).to_be_bytes());
        tracks.extend_from_slice(b"tfra");
        tracks.extend_from_slice(&[1, 0, 0, 0]);
        tracks.extend_from_slice(&id.to_be_bytes());
        tracks.extend_from_slice(&[0; 4]);
        tracks.extend_from_slice(&count.to_be_bytes());
        for index in 0..segments {
            let time = index * SEGMENT_MS * u64::from(*clock) / 1000;
            tracks.extend_from_slice(&time.to_be_bytes());
            tracks.extend_from_slice(&(head + index * slot).to_be_bytes());
            // The fragment's place among the tracks, and its first sample.
            tracks.extend_from_slice(&[u8::try_from(*id).ok()?, 1, 1]);
        }
    }
    let size = u32::try_from(tracks.len() + 24).ok()?.to_be_bytes();
    let mut out = size.to_vec();
    out.extend_from_slice(b"mfra");
    out.extend(tracks);
    out.extend_from_slice(&16_u32.to_be_bytes());
    out.extend_from_slice(b"mfro\0\0\0\0");
    out.extend_from_slice(&size);
    Some(out)
}

/// Repackage one transport stream segment without encoding it again. Returns
/// the file header and the fragment.
pub(super) async fn remux(ts: &[u8], hevc: bool) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let mut cmd = tokio::process::Command::new("ffmpeg");
    cmd.kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .args(["-nostdin", "-v", "error", "-f", "mpegts", "-i", "pipe:0"])
        .args(["-map", "0:v", "-map", "0:a", "-c", "copy"])
        .args(["-bsf:a", "aac_adtstoasc", "-movflags"])
        // Without delay_moov the header is written before the first audio
        // packet and lacks the AAC configuration. Players then stay silent.
        .arg("frag_keyframe+empty_moov+default_base_moof+delay_moov")
        // The header serves every segment, so it can't hold one's offsets.
        .args(["-use_editlist", "0"]);
    if hevc {
        cmd.args(["-tag:v", "hvc1"]);
    }
    let mut child = cmd.args(["-f", "mp4", "pipe:1"]).spawn()?;
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("Missing MP4 input."))?;
    let write = async move {
        input.write_all(ts).await?;
        input.shutdown().await
    };
    let (written, output) = tokio::join!(write, child.wait_with_output());
    let output = output?;
    written?;
    let data = output.stdout;
    let split = boxes(&data, 0..data.len());
    let first = split.iter().find(|(kind, _)| kind == b"moof");
    let Some(first) = first.filter(|_| output.status.success()) else {
        return Err(io::Error::other("Could not remux video."));
    };
    let fragment = split
        .iter()
        .filter(|(kind, _)| kind == b"moof" || kind == b"mdat")
        .flat_map(|(_, r)| &data[r.clone()])
        .copied()
        .collect();
    Ok((data[..first.1.start].to_vec(), fragment))
}

enum Part {
    Head,
    Slot(u64),
    Table,
    End,
}

/// The layout of one stream.
pub(super) struct File {
    head: Vec<u8>,
    clocks: Vec<(u32, u32)>,
    slot: u64,
    segments: u64,
    table: Vec<u8>,
    hevc: bool,
}

impl File {
    pub(super) fn new(head: &[u8], slot: u64, segments: u64, hevc: bool) -> Option<Self> {
        let clocks = clocks(head)?;
        Some(Self {
            table: table(&clocks, head.len() as u64, slot, segments)?,
            head: head.to_vec(),
            clocks,
            slot,
            segments,
            hevc,
        })
    }

    pub(super) fn len(&self) -> u64 {
        self.slot_start(self.segments) + self.table.len() as u64
    }

    pub(super) fn slot_start(&self, index: u64) -> u64 {
        self.head.len() as u64 + index * self.slot
    }

    fn part(&self, at: u64) -> (Part, u64) {
        let Some(slots) = at.checked_sub(self.head.len() as u64) else {
            return (Part::Head, at);
        };
        let index = slots / self.slot;
        if index < self.segments {
            return (Part::Slot(index), slots % self.slot);
        }
        let skip = at - self.slot_start(self.segments);
        if skip < self.table.len() as u64 {
            (Part::Table, skip)
        } else {
            (Part::End, 0)
        }
    }

    /// The fragment of segment `index`, and the header of the free space.
    async fn fragment(&self, video: &dyn Video, index: u64) -> io::Result<Vec<u8>> {
        let ts = video.segment(index).await.map_err(io::Error::other)?;
        let (_, mut data) = remux(&ts, self.hevc).await?;
        place(&mut data, &self.clocks, index)
            .ok_or_else(|| io::Error::other("Invalid MP4 fragment."))?;
        let free = self
            .slot
            .checked_sub(data.len() as u64)
            .filter(|free| *free >= 8)
            .and_then(|free| u32::try_from(free).ok())
            .ok_or_else(|| io::Error::other("A video segment exceeds its slot."))?;
        data.extend_from_slice(&free.to_be_bytes());
        data.extend_from_slice(b"free");
        Ok(data)
    }

    /// `length` bytes from `first`, after the header if `with_head` is set.
    pub(super) fn body(
        self,
        source: Weak<dyn Video>,
        first: u64,
        length: u64,
        with_head: bool,
    ) -> Body {
        static ZEROS: [u8; 65536] = [0; 65536];
        struct Reader {
            file: File,
            source: Weak<dyn Video>,
            at: u64,
            end: u64,
            // Free space left in the current slot.
            free: u64,
            head: bool,
        }
        let reader = Reader {
            file: self,
            source,
            at: first,
            end: first + length,
            free: 0,
            head: with_head,
        };
        Body::from_stream(stream::try_unfold(reader, |mut r| async move {
            if std::mem::take(&mut r.head) {
                return Ok(Some((Bytes::from(r.file.head.clone()), r)));
            }
            let left = r.end - r.at;
            if left == 0 {
                return Ok(None);
            }
            let mut data = if r.free > 0 {
                let count = r.free.min(ZEROS.len() as u64);
                r.free -= count;
                Bytes::from_static(&ZEROS).slice(..usize::try_from(count).unwrap_or_default())
            } else {
                let (part, skip) = r.file.part(r.at);
                let data = match part {
                    Part::Head => Bytes::copy_from_slice(&r.file.head),
                    Part::Table => Bytes::copy_from_slice(&r.file.table),
                    Part::End => return Ok(None),
                    Part::Slot(index) => {
                        let Some(video) = r.source.upgrade() else {
                            return Ok::<_, io::Error>(None);
                        };
                        let data = r.file.fragment(video.as_ref(), index).await?;
                        r.free = r.file.slot - skip.max(data.len() as u64);
                        data.into()
                    }
                };
                let skip = usize::try_from(skip).map_err(io::Error::other)?;
                data.slice(skip.min(data.len())..)
            };
            data.truncate(usize::try_from(left).unwrap_or(usize::MAX));
            r.at += data.len() as u64;
            Ok(Some((data, r)))
        }))
    }
}
