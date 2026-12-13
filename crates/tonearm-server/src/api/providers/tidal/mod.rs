//! TIDAL is a music source, with separate catalogue and playback grants.
pub(super) mod auth;
mod catalog;
mod playback;

pub(super) use catalog::{browse, search};
pub(super) use playback::stream;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;
use utoipa::ToSchema;

use super::http;
use crate::AppState;
use crate::error::{ApiError, ApiResult};

#[derive(Deserialize, Serialize, ToSchema, Copy, Clone, Default)]
#[serde(rename_all = "lowercase")]
pub(super) enum TidalQuality {
    High,
    #[default]
    Lossless,
    Max,
}

impl TidalQuality {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Lossless => "lossless",
            Self::Max => "max",
        }
    }
    pub(super) fn stored(key: Option<&str>) -> Self {
        match key {
            Some("high") => Self::High,
            Some("max") => Self::Max,
            _ => Self::Lossless,
        }
    }
    fn request(self) -> &'static str {
        match self {
            Self::High => "HIGH",
            Self::Lossless => "LOSSLESS",
            Self::Max => "HI_RES_LOSSLESS",
        }
    }
}

pub(super) struct Client {
    id: String,
    secret: String,
    country: Option<String>,
    app_token: Mutex<Option<auth::Tokens>>,
    auth: String,
    catalog: String,
    playback: String,
}

impl Client {
    #[cfg(test)]
    pub(super) fn fixture(base: &str) -> Self {
        Self {
            auth: base.into(),
            catalog: base.into(),
            playback: base.into(),
            ..Self::new("client".into(), "client-secret".into(), Some("DE".into()))
        }
    }

    pub(super) fn from_env() -> Option<Self> {
        let value = |k| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        Some(Self::new(
            value("TONEARM_TIDAL_CLIENT_ID")?,
            value("TONEARM_TIDAL_CLIENT_SECRET")?,
            value("TONEARM_TIDAL_COUNTRY")
                .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_alphabetic()))
                .map(|s| s.to_ascii_uppercase()),
        ))
    }
    fn new(id: String, secret: String, country: Option<String>) -> Self {
        Self {
            id,
            secret,
            country,
            app_token: Mutex::new(None),
            auth: "https://auth.tidal.com/v1/oauth2".into(),
            catalog: "https://openapi.tidal.com/v2".into(),
            playback: "https://api.tidal.com/v1".into(),
        }
    }
    pub(super) fn public_catalog(&self) -> bool {
        self.country.is_some()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Catalog,
    Collection,
    Playback,
}

struct Reply {
    data: Value,
    personal: bool,
}

async fn get(
    s: &AppState,
    user: i64,
    access: Access,
    path: &str,
    params: &[(&str, &str)],
) -> ApiResult<Reply> {
    let client = s.providers.tidal()?;
    let mut rejected = None;
    for _ in 0..2 {
        let session = auth::session(s, user, access, rejected.as_deref()).await?;
        let base = if access == Access::Playback {
            &client.playback
        } else {
            &client.catalog
        };
        let mut req = s
            .providers
            .http
            .api
            .get(format!("{base}/{path}"))
            .bearer_auth(&session.token)
            .query(&[("countryCode", &session.country)])
            .query(params);
        if access == Access::Playback {
            if let Some(id) = &session.session_id {
                req = req.query(&[("sessionId", id)]);
            }
        } else {
            req = req.header("Accept", "application/vnd.api+json");
        }
        let (status, data) = http::document(req).await?;
        match status {
            StatusCode::UNAUTHORIZED => rejected = Some(session.token),
            StatusCode::NOT_FOUND => return Err(ApiError::NotFound("TIDAL item")),
            StatusCode::FORBIDDEN => {
                return Err(ApiError::Provider(
                    "TIDAL denied access. Check the subscription, country and client permissions.",
                ));
            }
            code if code.is_success() => {
                return Ok(Reply {
                    data,
                    personal: session.refresh.is_some(),
                });
            }
            _ => return Err(ApiError::Provider("TIDAL couldn't load this item.")),
        }
    }
    Err(ApiError::Provider(
        "TIDAL rejected the session. Link the account again.",
    ))
}
