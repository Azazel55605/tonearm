//! Device authorization and per-user token rotation. The device code and
//! bearer tokens never leave the server. Client credentials are deployment
//! secrets, never part of a database backup.
use axum::{Json, extract::State};
use ring::{aead, hmac};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use utoipa::ToSchema;

use super::super::{Provider, enabled, manage};
use super::{Access, Client, http};
use crate::{
    AppState,
    auth::Principal,
    db,
    error::{ApiError, ApiResult},
};

// Collection access is read-only. Do not request subscription or account writes.
const SCOPE: &str = "r_usr";
const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const RELINK: &str = "Link your TIDAL account again.";

#[derive(Serialize, Deserialize)]
struct Pending {
    code: String,
    interval: i64,
    next: i64,
    expires: i64,
}

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Tokens {
    pub token: String,
    pub refresh: Option<String>,
    pub country: String,
    pub session_id: Option<String>,
    expires: i64,
}

impl Tokens {
    fn valid(&self, rejected: Option<&str>) -> bool {
        self.expires > db::now() + 60 && Some(self.token.as_str()) != rejected
    }
}

fn crypto_error() -> ApiError {
    ApiError::Internal("Could not protect provider credentials".into())
}

impl Client {
    fn key(&self) -> ApiResult<aead::LessSafeKey> {
        let secret = hmac::Key::new(hmac::HMAC_SHA256, self.secret.as_bytes());
        let key = hmac::sign(&secret, format!("tonearm/tidal/v1/{}", self.id).as_bytes());
        Ok(aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, key.as_ref()).map_err(|_| crypto_error())?,
        ))
    }

    fn seal(&self, user: i64, purpose: &str, data: &impl Serialize) -> ApiResult<Vec<u8>> {
        let mut nonce = [0; 12];
        getrandom::fill(&mut nonce).map_err(|_| crypto_error())?;
        let mut body = serde_json::to_vec(data).map_err(|_| crypto_error())?;
        self.key()?
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(format!("{user}:{purpose}").as_bytes()),
                &mut body,
            )
            .map_err(|_| crypto_error())?;
        Ok([nonce.as_slice(), body.as_slice()].concat())
    }

    fn open<T: DeserializeOwned>(
        &self,
        user: i64,
        purpose: &str,
        mut bytes: Vec<u8>,
    ) -> ApiResult<T> {
        let invalid = || ApiError::Conflict(RELINK.into());
        let (nonce, body) = bytes.split_at_mut_checked(12).ok_or_else(invalid)?;
        let plain = self
            .key()?
            .open_in_place(
                aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| invalid())?,
                aead::Aad::from(format!("{user}:{purpose}").as_bytes()),
                body,
            )
            .map_err(|_| invalid())?;
        serde_json::from_slice(plain).map_err(|_| invalid())
    }

    fn token_request(&self, s: &AppState) -> reqwest::RequestBuilder {
        s.providers
            .http
            .api
            .post(format!("{}/token", self.auth))
            .basic_auth(&self.id, Some(&self.secret))
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::api::providers) struct DeviceLogin {
    user_code: String,
    verification_uri: &'static str,
    expires_at: i64,
    interval: i64,
}

fn field<'a>(data: &'a Value, name: &str) -> ApiResult<&'a str> {
    data[name]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(http::malformed)
}

/// Start device login for this user. Only a client approved for the device grant can use this.
#[utoipa::path(post,path="/providers/tidal/login",tag="providers",responses((status=200,body=DeviceLogin)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub(in crate::api::providers) async fn start(
    State(s): State<AppState>,
    p: Principal,
) -> ApiResult<Json<DeviceLogin>> {
    manage(&p)?;
    enabled(&s, Provider::Tidal).await?;
    let client = s.providers.tidal()?;
    let _lock = s.providers.account(p.user_id).lock().await;
    let (status, data) = http::document(
        s.providers
            .http
            .api
            .post(format!("{}/device_authorization", client.auth))
            .form(&[("client_id", client.id.as_str()), ("scope", SCOPE)]),
    )
    .await?;
    if !status.is_success() || !data["deviceCode"].is_string() {
        return Err(ApiError::Provider(
            "TIDAL declined device login. Check that the configured client supports device authorization.",
        ));
    }
    let now = db::now();
    let interval = data["interval"].as_i64().unwrap_or(5).clamp(1, 600);
    let expires = now + data["expiresIn"].as_i64().unwrap_or(300).clamp(1, 3600);
    let pending = Pending {
        code: field(&data, "deviceCode")?.into(),
        interval,
        next: now + interval,
        expires,
    };
    let user_code = field(&data, "userCode")?.to_owned();
    sqlx::query(
        "INSERT INTO provider_accounts(user_id,provider,challenge) VALUES(?,'tidal',?)
        ON CONFLICT(user_id,provider) DO UPDATE SET challenge=excluded.challenge",
    )
    .bind(p.user_id)
    .bind(client.seal(p.user_id, "challenge", &pending)?)
    .execute(&s.db)
    .await?;
    Ok(Json(DeviceLogin {
        user_code,
        verification_uri: "https://link.tidal.com",
        expires_at: expires,
        interval,
    }))
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::api::providers) struct LoginProgress {
    linked: bool,
    retry_after: i64,
}

async fn save(s: &AppState, user: i64, session: &Tokens, complete: bool) -> ApiResult<()> {
    let count = sqlx::query(
        "UPDATE provider_accounts SET credentials=?,
           challenge=CASE WHEN ? THEN NULL ELSE challenge END
         WHERE user_id=? AND provider='tidal'",
    )
    .bind(s.providers.tidal()?.seal(user, "session", session)?)
    .bind(complete)
    .bind(user)
    .execute(&s.db)
    .await?;
    if count.rows_affected() == 0 {
        return Err(ApiError::Conflict(RELINK.into()));
    }
    Ok(())
}

fn expiry(data: &Value) -> i64 {
    db::now() + data["expires_in"].as_i64().unwrap_or(3600).clamp(1, 86400)
}

async fn finish(s: &AppState, user: i64, tokens: &Value) -> ApiResult<()> {
    let token = field(tokens, "access_token")?;
    let refresh = field(tokens, "refresh_token")?;
    let (code, info) = http::document(
        s.providers
            .http
            .api
            .get(format!("{}/sessions", s.providers.tidal()?.playback))
            .bearer_auth(token),
    )
    .await?;
    if !code.is_success() {
        return Err(ApiError::Provider(
            "Couldn't read the TIDAL account. Try linking again.",
        ));
    }
    let session = Tokens {
        token: token.into(),
        refresh: Some(refresh.into()),
        country: field(&info, "countryCode")?.into(),
        session_id: info["sessionId"].as_str().map(str::to_owned),
        expires: expiry(tokens),
    };
    save(s, user, &session, true).await
}

/// Poll at the returned interval. Early polls never contact TIDAL.
#[utoipa::path(post,path="/providers/tidal/login/poll",tag="providers",responses((status=200,body=LoginProgress)),
    security(("bearer"=["read","stream"]),("cookie"=[])))]
pub(in crate::api::providers) async fn poll(
    State(s): State<AppState>,
    p: Principal,
) -> ApiResult<Json<LoginProgress>> {
    manage(&p)?;
    enabled(&s, Provider::Tidal).await?;
    let client = s.providers.tidal()?;
    let user = p.user_id;
    let _lock = s.providers.account(user).lock().await;
    let blob: Vec<u8> = sqlx::query_scalar(
        "SELECT challenge FROM provider_accounts
         WHERE user_id=? AND provider='tidal' AND challenge IS NOT NULL",
    )
    .bind(user)
    .fetch_optional(&s.db)
    .await?
    .ok_or_else(|| ApiError::Conflict("Start TIDAL login first.".into()))?;
    let mut pending: Pending = client.open(user, "challenge", blob)?;
    let now = db::now();
    if now < pending.expires {
        if now < pending.next {
            return Ok(Json(LoginProgress {
                linked: false,
                retry_after: pending.next - now,
            }));
        }
        let (status, data) = http::document(client.token_request(&s).form(&[
            ("grant_type", GRANT),
            ("device_code", &pending.code),
            ("client_id", &client.id),
            ("scope", SCOPE),
        ]))
        .await?;
        if status.is_success() {
            finish(&s, user, &data).await?;
            return Ok(Json(LoginProgress {
                linked: true,
                retry_after: 0,
            }));
        }
        let error = data["error"].as_str();
        if matches!(error, Some("authorization_pending" | "slow_down")) {
            if error == Some("slow_down") {
                pending.interval += 5;
            }
            pending.next = db::now() + pending.interval;
            sqlx::query(
                "UPDATE provider_accounts SET challenge=? WHERE provider='tidal' AND user_id=?",
            )
            .bind(client.seal(user, "challenge", &pending)?)
            .bind(user)
            .execute(&s.db)
            .await?;
            return Ok(Json(LoginProgress {
                linked: false,
                retry_after: pending.interval,
            }));
        }
        if status.is_server_error() {
            return Err(http::unreachable());
        }
    }
    sqlx::query("UPDATE provider_accounts SET challenge=NULL WHERE provider='tidal' AND user_id=?")
        .bind(user)
        .execute(&s.db)
        .await?;
    Err(ApiError::Conflict(
        "TIDAL login expired or was declined. Start again.".into(),
    ))
}

async fn catalog_session(
    s: &AppState,
    client: &Client,
    country: &str,
    rejected: Option<&str>,
) -> ApiResult<Tokens> {
    let mut cache = client.app_token.lock().await;
    if let Some(session) = cache.as_ref().filter(|v| v.valid(rejected)) {
        return Ok(session.clone());
    }
    let (status, data) = http::document(
        client
            .token_request(s)
            .form(&[("grant_type", "client_credentials")]),
    )
    .await?;
    if !status.is_success() {
        return Err(ApiError::Provider(
            "TIDAL rejected the server's catalogue credentials.",
        ));
    }
    let session = Tokens {
        token: field(&data, "access_token")?.into(),
        refresh: None,
        country: country.into(),
        session_id: None,
        expires: expiry(&data),
    };
    *cache = Some(session.clone());
    Ok(session)
}

pub(super) async fn session(
    s: &AppState,
    user: i64,
    access: Access,
    rejected: Option<&str>,
) -> ApiResult<Tokens> {
    let client = s.providers.tidal()?;
    let _lock = s.providers.account(user).lock().await;
    let blob: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT credentials FROM provider_accounts
         WHERE user_id=? AND provider='tidal' AND credentials IS NOT NULL",
    )
    .bind(user)
    .fetch_optional(&s.db)
    .await?;
    let Some(blob) = blob else {
        if access == Access::Catalog
            && let Some(country) = &client.country
        {
            return catalog_session(s, client, country, rejected).await;
        }
        return Err(ApiError::Conflict("Link your TIDAL account first.".into()));
    };
    let mut session: Tokens = client.open(user, "session", blob)?;
    if !session.valid(rejected) {
        let refresh = session
            .refresh
            .as_deref()
            .ok_or_else(|| ApiError::Conflict(RELINK.into()))?;
        let (status, data) = http::document(client.token_request(s).form(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh),
            ("client_id", &client.id),
            ("scope", SCOPE),
        ]))
        .await?;
        if status.is_server_error() {
            return Err(http::unreachable());
        }
        if !status.is_success() {
            return Err(ApiError::Conflict(RELINK.into()));
        }
        session.token = field(&data, "access_token")?.into();
        if let Some(new) = data["refresh_token"].as_str() {
            session.refresh = Some(new.to_string());
        }
        session.expires = expiry(&data);
        save(s, user, &session, false).await?;
    }
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::providers::tests::Fixture;

    #[test]
    fn credentials_are_bound_to_client_account_and_purpose() {
        let client = Client::fixture("https://example.test");
        let blob = client.seal(7, "session", &"secret").unwrap();
        assert_ne!(blob, client.seal(7, "session", &"secret").unwrap());
        assert_eq!(
            client.open::<String>(7, "session", blob.clone()).unwrap(),
            "secret"
        );
        assert!(client.open::<String>(8, "session", blob.clone()).is_err());
        assert!(client.open::<String>(7, "challenge", blob.clone()).is_err());
        let rotated = Client::new("client".into(), "another-secret".into(), None);
        assert!(rotated.open::<String>(7, "session", blob).is_err());
    }

    #[tokio::test]
    async fn device_poll_respects_slow_down_and_forgets_expired_codes() {
        let f = Fixture::new().await;
        let s = &f.state;
        let client = s.providers.tidal().unwrap();
        f.admin("PUT", "/tidal", serde_json::json!({"enabled":true}), 204)
            .await;
        for expire in [false, true] {
            let code = Pending {
                code: "wait".into(),
                interval: 3,
                next: 0,
                expires: if expire { 0 } else { db::now() + 60 },
            };
            sqlx::query(
                "INSERT OR REPLACE INTO provider_accounts(user_id,provider,challenge)
                VALUES(1,'tidal',?)",
            )
            .bind(client.seal(1, "challenge", &code).unwrap())
            .execute(&s.db)
            .await
            .unwrap();
            let url = "/tidal/login/poll";
            let result = f
                .admin("POST", url, Value::Null, if expire { 409 } else { 200 })
                .await;
            if expire {
                let left: i64 =
                    sqlx::query_scalar("SELECT COUNT(challenge) FROM provider_accounts")
                        .fetch_one(&s.db)
                        .await
                        .unwrap();
                assert_eq!(left, 0);
            } else {
                assert_eq!(result["retryAfter"], 8);
                let early = f.admin("POST", url, Value::Null, 200).await;
                assert!(
                    early["retryAfter"]
                        .as_i64()
                        .is_some_and(|t| (1..=8).contains(&t))
                );
            }
        }
    }
}
