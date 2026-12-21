//! Authenticated encryption bound to the Tonearm account and use of the secret.
use crate::error::{ApiError, ApiResult};
use ring::aead;
use serde::{Serialize, de::DeserializeOwned};
use std::io::Write;

pub(super) fn crypto_error() -> ApiError {
    ApiError::Internal("Could not protect provider credentials".into())
}

pub(crate) fn seal(
    key: &aead::LessSafeKey,
    user: i64,
    purpose: &str,
    data: &impl Serialize,
) -> ApiResult<Vec<u8>> {
    let mut nonce = [0; 12];
    getrandom::fill(&mut nonce).map_err(|_| crypto_error())?;
    let mut body = serde_json::to_vec(data).map_err(|_| crypto_error())?;
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::from(format!("{user}:{purpose}").as_bytes()),
        &mut body,
    )
    .map_err(|_| crypto_error())?;
    Ok([nonce.as_slice(), body.as_slice()].concat())
}

pub(crate) fn open<T: DeserializeOwned>(
    key: &aead::LessSafeKey,
    relink: &str,
    user: i64,
    purpose: &str,
    mut bytes: Vec<u8>,
) -> ApiResult<T> {
    let invalid = || ApiError::Conflict(relink.into());
    let (nonce, body) = bytes.split_at_mut_checked(12).ok_or_else(invalid)?;
    let plain = key
        .open_in_place(
            aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| invalid())?,
            aead::Aad::from(format!("{user}:{purpose}").as_bytes()),
            body,
        )
        .map_err(|_| invalid())?;
    serde_json::from_slice(plain).map_err(|_| invalid())
}

// Store the key separately from SQLite. A new key is created only on the
// first successful link, with owner-only permissions and atomic no-clobber.
pub(crate) fn file_key(
    dir: &std::path::Path,
    name: &str,
    create: bool,
    relink: &str,
) -> ApiResult<aead::LessSafeKey> {
    let path = dir.join(name);
    if create && !path.try_exists()? {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|_| crypto_error())?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        if let Err(e) = temp.persist_noclobber(&path)
            && e.error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return Err(e.error.into());
        }
    }
    let bytes = std::fs::read(path).map_err(|_| ApiError::Conflict(relink.into()))?;
    Ok(aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, &bytes).map_err(|_| crypto_error())?,
    ))
}
