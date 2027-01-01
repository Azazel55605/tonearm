//! Clients prefetch generated audio in ranges. Carry the renderer forward
//! across adjacent requests to avoid synthesizing the same room tail each time.
use std::collections::VecDeque;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use super::{ApiResult, Body, Format, Mix, invalid};
use tonearm_core::ambient::Wave;

struct Cursor {
    user: i64,
    mix: Mix,
    format: Format,
    channels: u8,
    offset: u64,
    wave: Wave,
}

/// Keep only idle cursors. Concurrent reads never share a renderer, and
/// neither synthesis nor sending data to a receiver holds the lock.
#[derive(Clone, Default)]
pub(in crate::api::providers) struct Readers(Arc<Mutex<VecDeque<Box<Cursor>>>>);

impl Readers {
    fn resume(
        &self,
        user: i64,
        mix: &Mix,
        format: Format,
        channels: u8,
        offset: u64,
    ) -> Option<Box<Cursor>> {
        let mut idle = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let i = idle.iter().position(|c| {
            c.user == user
                && c.offset == offset
                && c.channels == channels
                && c.format == format
                && c.mix == *mix
        })?;
        idle.remove(i)
    }

    fn retain(&self, cursor: Box<Cursor>) {
        let mut idle = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Each cursor holds one block and up to two 128 KiB room histories during a timeline fade.
        if idle.len() == 8 {
            idle.pop_front();
        }
        idle.push_back(cursor);
    }

    pub(super) fn body(
        &self,
        user: i64,
        mix: &Mix,
        format: Format,
        channels: u8,
        range: Range<u64>,
    ) -> ApiResult<Body> {
        let cursor = if let Some(cursor) = self.resume(user, mix, format, channels, range.start) {
            cursor
        } else {
            let mut wave =
                Wave::with_channels(mix.clone(), format, channels).map_err(|_| invalid())?;
            wave.seek(SeekFrom::Start(range.start))?;
            Box::new(Cursor {
                user,
                mix: mix.clone(),
                format,
                channels,
                offset: range.start,
                wave,
            })
        };
        let readers = self.clone();
        let data = futures_util::stream::try_unfold(Some(cursor), move |cursor| {
            let readers = readers.clone();
            async move {
                let Some(mut cursor) = cursor else {
                    return Ok(None);
                };
                tokio::task::spawn_blocking(move || {
                    let n = usize::try_from((range.end - cursor.offset).min(65_536))
                        .map_err(io::Error::other)?;
                    let mut chunk = vec![0; n];
                    cursor.wave.read_exact(&mut chunk)?;
                    cursor.offset += n as u64;
                    let next = if cursor.offset == range.end {
                        if cursor.offset < cursor.wave.byte_len() {
                            readers.retain(cursor);
                        }
                        None
                    } else {
                        Some(cursor)
                    };
                    Ok::<_, io::Error>(Some((chunk, next)))
                })
                .await
                .map_err(io::Error::other)?
            }
        });
        Ok(Body::from_stream(data))
    }
}

#[tokio::test]
async fn only_matching_contiguous_ranges_can_reuse_a_renderer() {
    let readers = Readers::default();
    let mix = Mix::presets()[0].1.clone();
    let format = Format::STANDARD;
    let body = readers.body(1, &mix, format, 6, 0..65_537).unwrap();
    axum::body::to_bytes(body, 65_537).await.unwrap();
    let mut other = mix.clone();
    other.settings.seed += 1;
    assert!(readers.resume(2, &mix, format, 6, 65_537).is_none());
    assert!(readers.resume(1, &other, format, 6, 65_537).is_none());
    assert!(readers.resume(1, &mix, Format::HIGH, 6, 65_537).is_none());
    assert!(readers.resume(1, &mix, format, 2, 65_537).is_none());
    assert!(readers.resume(1, &mix, format, 6, 65_536).is_none());
    assert!(readers.resume(1, &mix, format, 6, 65_537).is_some());
    assert!(readers.resume(1, &mix, format, 6, 65_537).is_none());
}
