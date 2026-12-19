//! Small, encoded thumbnails survive a round trip from a TV rail to an album.
//! Share concurrent requests only within the same session. Never keep failures.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

type Image = Result<(Vec<u8>, Option<String>), String>;
const ENTRIES: usize = 64;
const MAX_BYTES: usize = 64 * 1024;
const TTL: Duration = Duration::from_secs(300);

struct Entry {
    key: (i64, u32),
    at: Instant,
    image: Arc<OnceLock<Image>>,
}

#[derive(Default)]
pub(crate) struct Thumbnails(Mutex<Cache>);

#[derive(Default)]
struct Cache {
    epoch: u64,
    entries: VecDeque<Entry>,
}

impl Thumbnails {
    pub fn clear(&self) {
        let mut cache = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        cache.epoch += 1;
        cache.entries.clear();
    }

    pub fn load(&self, id: i64, size: u32, fetch: impl FnOnce() -> Image) -> Image {
        let key = (id, size);
        let (epoch, image) = {
            let mut cache = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            let entries = &mut cache.entries;
            let existing = entries
                .iter()
                .position(|e| e.key == key)
                .and_then(|i| entries.remove(i))
                .filter(|e| e.at.elapsed() < TTL);
            let entry = existing.unwrap_or_else(|| Entry {
                key,
                at: Instant::now(),
                image: Arc::default(),
            });
            let image = entry.image.clone();
            entries.push_front(entry);
            entries.truncate(ENTRIES);
            (cache.epoch, image)
        };
        // No cache lock during disk or network I/O. Clearing drops the slot
        // itself, so a late reply cannot be installed into a new account.
        let result = image.get_or_init(fetch);
        let mut cache = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.epoch != epoch {
            return Err("The artwork request expired.".into());
        }
        if !matches!(result, Ok((data, _)) if data.len() <= MAX_BYTES) {
            cache.entries.retain(|e| !Arc::ptr_eq(&e.image, &image));
        }
        drop(cache);
        result.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_sizes_accounts_and_retries() {
        let art = Thumbnails::default();
        assert!(art.load(1, 96, || Err("offline".into())).is_err());
        assert_eq!(art.load(1, 96, || Ok((vec![1], None))).unwrap().0, [1]);
        assert_eq!(art.load(1, 96, || unreachable!()).unwrap().0, [1]);
        assert_eq!(art.load(1, 256, || Ok((vec![2], None))).unwrap().0, [2]);
        assert!(
            art.load(2, 256, || {
                art.clear();
                Ok((vec![3], None))
            })
            .is_err()
        );
        assert_eq!(art.load(1, 96, || Ok((vec![4], None))).unwrap().0, [4]);
    }

    #[test]
    fn size_and_number_of_retained_covers_are_bounded() {
        let art = Thumbnails::default();
        art.load(2, 96, || Ok((vec![0; MAX_BYTES + 1], None)))
            .unwrap();
        assert_eq!(art.load(2, 96, || Ok((vec![3], None))).unwrap().0, [3]);
        for id in 10..110 {
            art.load(id, 96, || Ok((vec![1], None))).unwrap();
        }
        assert_eq!(art.0.lock().unwrap().entries.len(), ENTRIES);
        assert!(art.load(2, 96, || Err("new fetch".into())).is_err());
    }
}
