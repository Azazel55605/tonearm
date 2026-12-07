//! Artwork cache: originals stored by content hash, thumbnails made on demand.
//!
//! ```text
//! <cache>/artwork/<sha256>            original bytes
//! <cache>/artwork/<sha256>-<size>.jpg thumbnail, longest side <size> px
//! ```

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::ApiError;

/// Thumbnail sizes served; requests round up to the next one.
pub const SIZES: &[u32] = &[64, 128, 256, 512, 1024];

#[derive(Debug, Clone)]
pub struct ArtworkStore {
    dir: PathBuf,
}

impl ArtworkStore {
    /// # Errors
    /// Returns an error if the folder can't be created.
    pub fn new(cache_dir: &Path) -> std::io::Result<Self> {
        let dir = cache_dir.join("artwork");
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    #[must_use]
    pub fn hash(bytes: &[u8]) -> String {
        use std::fmt::Write;
        Sha256::digest(bytes)
            .iter()
            .fold(String::with_capacity(64), |mut s, b| {
                let _ = write!(s, "{b:02x}");
                s
            })
    }

    fn valid_hash(hash: &str) -> bool {
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
    }

    #[must_use]
    pub fn original_path(&self, hash: &str) -> PathBuf {
        self.dir.join(hash)
    }

    /// Stores original bytes (no-op if already stored). Blocking.
    ///
    /// # Errors
    /// Returns an error if the file can't be written.
    pub fn put(&self, hash: &str, bytes: &[u8]) -> std::io::Result<()> {
        let path = self.original_path(hash);
        if path.exists() {
            return Ok(());
        }
        // Write then rename, so readers never see a partial file.
        let tmp = self.dir.join(format!(".{hash}.tmp"));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, path)
    }

    /// Removes an original and its thumbnails. Blocking.
    pub fn remove(&self, hash: &str) {
        if !Self::valid_hash(hash) {
            return;
        }
        let _ = std::fs::remove_file(self.original_path(hash));
        for s in SIZES {
            let _ = std::fs::remove_file(self.thumb_path(hash, *s));
        }
    }

    fn thumb_path(&self, hash: &str, size: u32) -> PathBuf {
        self.dir.join(format!("{hash}-{size}.jpg"))
    }

    /// The smallest served size at least `requested`, capped at the largest.
    #[must_use]
    pub fn round_size(requested: u32) -> u32 {
        SIZES
            .iter()
            .copied()
            .find(|s| *s >= requested)
            .unwrap_or(SIZES[SIZES.len() - 1])
    }

    /// Returns the original, or a JPEG thumbnail of the given size, creating
    /// it on first request.
    ///
    /// # Errors
    /// Returns not-found if the original is missing, or an internal error if
    /// a thumbnail can't be made.
    pub async fn read(&self, hash: &str, size: Option<u32>) -> Result<Vec<u8>, ApiError> {
        if !Self::valid_hash(hash) {
            return Err(ApiError::NotFound("artwork"));
        }
        let original = self.original_path(hash);
        let Some(size) = size else {
            return tokio::fs::read(&original)
                .await
                .map_err(|_| ApiError::NotFound("artwork"));
        };
        let size = Self::round_size(size);
        let thumb = self.thumb_path(hash, size);
        if let Ok(bytes) = tokio::fs::read(&thumb).await {
            return Ok(bytes);
        }
        let bytes = tokio::fs::read(&original)
            .await
            .map_err(|_| ApiError::NotFound("artwork"))?;
        let dir = self.dir.clone();
        let hash = hash.to_owned();
        tokio::task::spawn_blocking(move || {
            let out = tonearm_library::artwork::thumbnail(&bytes, size)
                .map_err(|e| ApiError::Internal(e.to_string()))?;
            let tmp = dir.join(format!(".{hash}-{size}.tmp"));
            std::fs::write(&tmp, &out)?;
            std::fs::rename(&tmp, thumb)?;
            Ok(out)
        })
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_sizes_up() {
        assert_eq!(ArtworkStore::round_size(1), 64);
        assert_eq!(ArtworkStore::round_size(200), 256);
        assert_eq!(ArtworkStore::round_size(5000), 1024);
    }

    #[tokio::test]
    async fn stores_originals_and_makes_thumbnails() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArtworkStore::new(dir.path()).unwrap();
        let png = tonearm_library::testing::png(800, 800, [10, 20, 30]);
        let hash = ArtworkStore::hash(&png);
        store.put(&hash, &png).unwrap();
        assert_eq!(store.read(&hash, None).await.unwrap(), png);
        let thumb = store.read(&hash, Some(100)).await.unwrap();
        let info = tonearm_library::artwork::inspect(&thumb).unwrap();
        assert_eq!((info.width, info.mime), (128, "image/jpeg"));
        assert!(store.thumb_path(&hash, 128).exists());
        // Path traversal and unknown hashes are rejected.
        assert!(store.read("../../etc/passwd", None).await.is_err());
        assert!(store.read(&"0".repeat(64), Some(64)).await.is_err());
        store.remove(&hash);
        assert!(!store.original_path(&hash).exists());
    }
}
