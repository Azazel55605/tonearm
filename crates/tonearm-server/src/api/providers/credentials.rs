//! Authenticated encryption bound to the Tonearm account and use of the secret.
use crate::error::{ApiError, ApiResult};
use ring::aead;
use serde::{Serialize, de::DeserializeOwned};

pub(super) fn crypto_error() -> ApiError {
    ApiError::Internal("Could not protect provider credentials".into())
}

pub(super) fn seal(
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

pub(super) fn open<T: DeserializeOwned>(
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
