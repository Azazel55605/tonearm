//! External catalogues stay separate from the file scanner. An item is addressed
//! by (provider, kind, id). Playback URLs are resolved only when playing it.
pub(super) mod ambient;
mod archive;
pub(crate) mod credentials;
mod http;
mod integrations;
use integrations::podcasts;
pub(crate) use integrations::start as start_integrations;
pub(crate) mod library;
mod radio;
pub(crate) mod receiver;
mod replay;
mod tidal;
mod tunein;
mod ytmusic;

#[cfg(test)]
mod tests;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::auth::{Principal, Scope};
use crate::error::{ApiError, ApiResult};
use crate::{AppState, StartError};

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(integrations::handle))
        .routes(routes!(radio::now))
        .routes(routes!(ambient::mix))
        .routes(routes!(ambient::catalogue))
        .routes(routes!(enable))
        .routes(routes!(configure, disconnect))
        .routes(routes!(ytmusic::login))
        .routes(routes!(tidal::auth::start, tidal::auth::progress))
        .routes(routes!(tidal::auth::cancel))
        .routes(routes!(tidal::auth::poll))
        .routes(routes!(search))
        .routes(routes!(search_all))
        .routes(routes!(browse))
        .routes(routes!(stream))
        // Catalogue pages can contain personal collections, even when
        // accessed through the same URL on a shared reverse proxy.
        .layer(axum::middleware::map_response(
            |mut res: Response| async move {
                res.headers_mut().insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("private, no-store"),
                );
                res
            },
        ))
}

pub(crate) async fn resume_logins(s: &AppState) -> Result<(), sqlx::Error> {
    if s.providers.tidal.is_some() {
        tidal::auth::restore(s).await?;
    }
    Ok(())
}

pub(crate) struct Providers {
    http: http::Http,
    workers: std::sync::Once,
    brainz: String,
    discogs: String,
    discogs_gate: Mutex<integrations::discogs::Cache>,
    tunein: String,
    archive: String,
    orf: String,
    ard: String,
    radio: radio::NowPlaying,
    ambient: ambient::Readers,
    tidal: Option<tidal::Client>,
    ytmusic: Option<ytmusic::Client>,
    // Serialize link, unlink and token rotation without holding a database
    // transaction over a network call. Keep the lock table bounded.
    accounts: [Mutex<()>; 64],
    // Network refreshes must not block a music provider renewing its login.
    feeds: [Mutex<()>; 64],
    listens: [Mutex<()>; 64],
    covers: [Mutex<()>; 16],
}

impl Providers {
    pub(crate) fn new() -> Result<Self, StartError> {
        Ok(Self {
            http: http::Http::new()?,
            workers: std::sync::Once::new(),
            brainz: "https://api.listenbrainz.org/1".into(),
            discogs: "https://api.discogs.com".into(),
            discogs_gate: Mutex::default(),
            tunein: "https://opml.radiotime.com".into(),
            archive: "https://archive.org".into(),
            orf: "https://audioapi.orf.at".into(),
            ard: "https://api.ardaudiothek.de".into(),
            radio: radio::NowPlaying::default(),
            ambient: ambient::Readers::default(),
            tidal: tidal::Client::from_env(),
            ytmusic: ytmusic::Client::from_env(),
            accounts: std::array::from_fn(|_| Mutex::new(())),
            feeds: std::array::from_fn(|_| Mutex::new(())),
            listens: std::array::from_fn(|_| Mutex::new(())),
            covers: std::array::from_fn(|_| Mutex::new(())),
        })
    }

    fn account(&self, user: i64) -> &Mutex<()> {
        &self.accounts[usize::from(user.to_le_bytes()[0]) % self.accounts.len()]
    }

    fn feeds(&self, user: i64) -> &Mutex<()> {
        &self.feeds[usize::from(user.to_le_bytes()[0]) % self.feeds.len()]
    }

    fn listens(&self, user: i64) -> &Mutex<()> {
        &self.listens[usize::from(user.to_le_bytes()[0]) % self.listens.len()]
    }

    fn tidal(&self) -> ApiResult<&tidal::Client> {
        self.tidal.as_ref().ok_or_else(|| {
            ApiError::Conflict(
                "Set TONEARM_TIDAL_CLIENT_ID and TONEARM_TIDAL_CLIENT_SECRET on the server first."
                    .into(),
            )
        })
    }

    fn ytmusic(&self) -> ApiResult<&ytmusic::Client> {
        self.ytmusic
            .as_ref()
            .ok_or_else(|| ApiError::Conflict(ytmusic::SETUP.into()))
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Provider {
    Tunein,
    Tidal,
    Ytmusic,
    Sunshine,
    Orf,
    Ard,
    Archive,
    Ambient,
    Podcasts,
}

impl Provider {
    const ALL: [Self; 9] = [
        Self::Tunein,
        Self::Tidal,
        Self::Ytmusic,
        Self::Sunshine,
        Self::Orf,
        Self::Ard,
        Self::Archive,
        Self::Ambient,
        Self::Podcasts,
    ];

    fn parse(name: &str) -> ApiResult<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.key() == name)
            .ok_or_else(invalid)
    }
    fn live(self, id: &str) -> bool {
        matches!(self, Self::Tunein | Self::Sunshine | Self::Orf | Self::Ard)
            && !replay::recording(self, id)
    }
    fn capabilities(self) -> Vec<&'static str> {
        match self {
            Self::Tunein => vec!["queue", "live", "artwork", "nowPlaying"],
            Self::Sunshine => vec!["queue", "live", "nowPlaying", "quality"],
            Self::Orf => vec![
                "queue",
                "live",
                "nowPlaying",
                "quality",
                "replay",
                "artwork",
            ],
            Self::Ard => vec![
                "queue",
                "live",
                "nowPlaying",
                "regional",
                "replay",
                "artwork",
            ],
            Self::Archive => vec!["queue", "artwork", "formats", "attribution"],
            Self::Podcasts => vec!["queue", "artwork", "subscriptions"],
            Self::Ambient => vec!["queue", "mix"],
            Self::Ytmusic => vec!["queue", "artwork", "lyrics", "trackDetails"],
            Self::Tidal => vec![],
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Tunein => "TuneIn Radio",
            Self::Tidal => "TIDAL",
            Self::Ytmusic => "YouTube Music",
            Self::Sunshine => "SUNSHINE LIVE",
            Self::Orf => "ORF Sound",
            Self::Ard => "ARD Sounds",
            Self::Archive => "Internet Archive",
            Self::Podcasts => "Podcasts",
            Self::Ambient => "Ambient sound",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Tunein => "tunein",
            Self::Tidal => "tidal",
            Self::Ytmusic => "ytmusic",
            Self::Sunshine => "sunshine",
            Self::Orf => "orf",
            Self::Ard => "ard",
            Self::Archive => "archive",
            Self::Podcasts => "podcasts",
            Self::Ambient => "ambient",
        }
    }

    fn configured(self, providers: &Providers) -> ApiResult<()> {
        match self {
            Self::Tidal => {
                providers.tidal()?;
            }
            Self::Ytmusic => {
                providers.ytmusic()?;
            }
            _ => (),
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
enum ProviderQuality {
    Normal,
    High,
    Lossless,
    Max,
}

impl ProviderQuality {
    fn key(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::High => "high",
            Self::Lossless => "lossless",
            Self::Max => "max",
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
enum ProviderAccess {
    Off,
    Login,
    Catalog,
    Playback,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct ProviderStatus {
    provider: Provider,
    /// Features understood by the app when access is playback.
    capabilities: Vec<&'static str>,
    enabled: bool,
    configured: bool,
    access: ProviderAccess,
    linked: bool,
    username: Option<String>,
    quality: Option<ProviderQuality>,
    /// Entry points for the browse endpoint.
    collections: Vec<&'static str>,
}

async fn enabled(s: &AppState, provider: Provider) -> ApiResult<()> {
    check_enabled(&s.db, &s.providers, provider).await
}

async fn check_enabled(
    db: &sqlx::SqlitePool,
    providers: &Providers,
    provider: Provider,
) -> ApiResult<()> {
    let on: bool = sqlx::query_scalar("SELECT enabled FROM providers WHERE provider=?")
        .bind(provider.key())
        .fetch_one(db)
        .await?;
    if !on {
        return Err(ApiError::Conflict(
            "This provider is disabled on this server.".into(),
        ));
    }
    provider.configured(providers)
}

#[derive(sqlx::FromRow)]
struct Account {
    enabled: bool,
    username: Option<String>,
    quality: Option<String>,
    linked: bool,
}

async fn status(s: &AppState, user: i64, provider: Provider) -> ApiResult<ProviderStatus> {
    let account: Account = sqlx::query_as(
        "SELECT enabled, username, quality, credentials IS NOT NULL AS linked
         FROM providers p LEFT JOIN provider_accounts a ON p.provider=a.provider AND a.user_id=?
         WHERE p.provider=?",
    )
    .bind(user)
    .bind(provider.key())
    .fetch_one(&s.db)
    .await?;
    let (configured, linked, collections, quality) = match provider {
        Provider::Sunshine => (true, false, vec!["stations"], None),
        Provider::Orf => (
            true,
            false,
            vec!["stations", "regions", "replay", "podcasts"],
            None,
        ),
        Provider::Ard => (
            true,
            false,
            vec!["stations", "broadcasters", "programmes"],
            None,
        ),
        Provider::Archive => (true, false, vec!["audio", "concerts"], None),
        Provider::Podcasts => (true, false, vec!["subscriptions"], None),
        Provider::Ambient => (true, false, vec!["sounds"], None),
        Provider::Tunein => {
            let mut rows = vec!["trending", "music", "local", "talk", "sports"];
            if account.username.is_some() {
                rows.push("presets");
            }
            (true, account.username.is_some(), rows, None)
        }
        Provider::Tidal => (
            s.providers.tidal.is_some(),
            account.linked,
            if account.linked {
                vec!["tracks", "albums", "artists", "playlists"]
            } else {
                vec![]
            },
            Some(tidal::quality(account.quality.as_deref())),
        ),
        Provider::Ytmusic => (
            s.providers.ytmusic.is_some(),
            account.linked,
            if account.linked {
                vec!["tracks", "liked", "albums", "artists", "playlists"]
            } else {
                vec![]
            },
            Some(ytmusic::quality(account.quality.as_deref())),
        ),
    };
    Ok(ProviderStatus {
        provider,
        capabilities: provider.capabilities(),
        enabled: account.enabled,
        configured,
        linked,
        access: if !account.enabled || !configured {
            ProviderAccess::Off
        } else if !matches!(provider, Provider::Ytmusic | Provider::Tidal) || linked {
            ProviderAccess::Playback
        } else if provider == Provider::Tidal
            && s.providers
                .tidal
                .as_ref()
                .is_some_and(tidal::Client::public_catalog)
        {
            ProviderAccess::Catalog
        } else {
            ProviderAccess::Login
        },
        username: account.username,
        quality,
        collections,
    })
}

/// Shows server availability and this account's settings. Never makes an outbound request.
#[utoipa::path(get,path="/providers",tag="providers",responses((status=200,body=Vec<ProviderStatus>)),
    security(("bearer"=["read"]),("cookie"=[])))]
async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<ProviderStatus>>> {
    p.require(Scope::Read)?;
    let mut items = vec![];
    for provider in Provider::ALL {
        items.push(status(&s, p.user_id, provider).await?);
    }
    Ok(Json(items))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Toggle {
    enabled: bool,
}

/// Allow or disable this source for the whole server. Saved accounts are retained.
#[utoipa::path(put,path="/providers/{provider}",tag="providers",request_body=Toggle,
    params(("provider"=Provider,Path)), responses((status=204)),security(("bearer"=["admin"]),("cookie"=[])))]
async fn enable(
    State(s): State<AppState>,
    p: Principal,
    Path(provider): Path<Provider>,
    Json(input): Json<Toggle>,
) -> ApiResult<StatusCode> {
    p.require(Scope::Admin)?;
    if input.enabled {
        provider.configured(&s.providers)?;
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("UPDATE providers SET enabled=? WHERE provider=?")
        .bind(input.enabled)
        .bind(provider.key())
        .execute(&mut *tx)
        .await?;
    if !input.enabled && provider == Provider::Tidal {
        sqlx::query("UPDATE provider_accounts SET challenge=NULL WHERE provider='tidal'")
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct Preferences {
    /// Public `TuneIn` username for saved stations.
    username: Option<String>,
    quality: Option<ProviderQuality>,
}

fn manage(p: &Principal) -> ApiResult<()> {
    p.require(Scope::Read)?;
    p.require(Scope::Stream)
}

/// Set this user's public radio profile or preferred streaming quality.
#[utoipa::path(put,path="/providers/{provider}/account",tag="providers",request_body=Preferences,
    params(("provider"=Provider,Path)), responses((status=204)),security(("bearer"=["read","stream"]),("cookie"=[])))]
async fn configure(
    State(s): State<AppState>,
    p: Principal,
    Path(provider): Path<Provider>,
    Json(input): Json<Preferences>,
) -> ApiResult<StatusCode> {
    manage(&p)?;
    enabled(&s, provider).await?;
    let _lock = s.providers.account(p.user_id).lock().await;
    let username = input.username.as_deref().map(str::trim);
    match (provider, username, input.quality) {
        (Provider::Tunein, Some(name), None)
            if !name.is_empty()
                && name.len() <= 100
                && !name.contains(['@', '/', '?', '#'])
                && !name.chars().any(char::is_control) => {}
        (
            Provider::Tidal,
            None,
            Some(ProviderQuality::High | ProviderQuality::Lossless | ProviderQuality::Max),
        )
        | (Provider::Ytmusic, None, Some(ProviderQuality::Normal | ProviderQuality::High)) => (),
        _ => {
            return Err(ApiError::Unprocessable(
                "Enter a public TuneIn username without an email address, or a quality this provider supports."
                    .into(),
            ));
        }
    }
    sqlx::query(
        "INSERT INTO provider_accounts(user_id,provider,username,quality) VALUES(?,?,?,?)
         ON CONFLICT(user_id,provider) DO UPDATE SET username=COALESCE(excluded.username,provider_accounts.username),quality=excluded.quality"
    )
    .bind(p.user_id)
    .bind(provider.key())
    .bind(username)
    .bind(input.quality.map(ProviderQuality::key))
    .execute(&s.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Forget this account, including pending authorisation, even when the provider is disabled.
#[utoipa::path(delete,path="/providers/{provider}/account",tag="providers",
    params(("provider"=Provider,Path)), responses((status=204)),security(("bearer"=["read","stream"]),("cookie"=[])))]
async fn disconnect(
    State(s): State<AppState>,
    p: Principal,
    Path(provider): Path<Provider>,
) -> ApiResult<StatusCode> {
    manage(&p)?;
    let _lock = s.providers.account(p.user_id).lock().await;
    sqlx::query("DELETE FROM provider_accounts WHERE user_id=? AND provider=?")
        .bind(p.user_id)
        .bind(provider.key())
        .execute(&s.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum ItemKind {
    Station,
    Category,
    Artist,
    Album,
    Track,
    Playlist,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
struct ProviderItem {
    provider: Provider,
    kind: ItemKind,
    id: String,
    title: String,
    subtitle: Option<String>,
    artwork: Option<String>,
    duration_ms: Option<u64>,
    /// Publication time of a podcast episode, in Unix milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    published_at: Option<i64>,
    live: bool,
    /// Relative, authenticated Tonearm URL. Absent for folders and unplayable items.
    stream: Option<String>,
    /// Use the app's normal authenticated artwork loader.
    artwork_id: Option<i64>,
    /// Ready to queue. Null for containers and unavailable items.
    track: Option<super::dto::Track>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    formats: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<archive::Source>,
    #[serde(skip)]
    details: library::Details,
}

impl ProviderItem {
    fn new(provider: Provider, kind: ItemKind, id: String, title: String) -> Self {
        Self {
            provider,
            kind,
            live: kind == ItemKind::Station,
            stream: matches!(kind, ItemKind::Station | ItemKind::Track)
                .then(|| format!("/api/v1/providers/{}/stream/{id}", provider.key())),
            id,
            title,
            subtitle: None,
            artwork: None,
            duration_ms: None,
            published_at: None,
            artwork_id: None,
            track: None,
            formats: Vec::new(),
            source: None,
            details: library::Details::default(),
        }
    }
}

#[derive(Serialize, ToSchema, Default)]
struct ProviderPage {
    items: Vec<ProviderItem>,
    next: Option<String>,
}

#[derive(Deserialize, IntoParams)]
struct Search {
    q: String,
    cursor: Option<String>,
}

impl Search {
    fn term(&self) -> ApiResult<&str> {
        let q = self.q.trim();
        if q.is_empty() || q.len() > 256 {
            return Err(ApiError::BadRequest(
                "Enter a search term up to 256 bytes.".into(),
            ));
        }
        Ok(q)
    }
}

async fn find(s: &AppState, user: i64, provider: Provider, q: &str) -> ApiResult<ProviderPage> {
    enabled(s, provider).await?;
    let page = match provider {
        Provider::Archive => archive::search(&s.providers, Some(q), false, None).await?,
        Provider::Podcasts => return podcasts::page(s, user, None, Some(q)).await,
        Provider::Ambient => ambient::browse(None, Some(q))?,
        Provider::Orf | Provider::Ard => replay::search(&s.providers, provider, q).await?,
        Provider::Sunshine => radio::catalogue(provider, None, Some(q))?,
        Provider::Tunein => tunein::search(&s.providers, q).await?,
        Provider::Tidal => tidal::search(s, user, q).await?,
        Provider::Ytmusic => ytmusic::search(s, user, q).await?,
    };
    library::register(s, user, page).await
}

#[derive(Serialize, ToSchema)]
struct SearchGroup {
    provider: Provider,
    items: Vec<ProviderItem>,
    error: Option<String>,
}

/// Explicit opt-in search of available app sources. Failures are isolated.
/// The ordinary library search never sends terms outside Tonearm.
#[utoipa::path(get,path="/providers/search",tag="providers",params(Search),
    responses((status=200,body=Vec<SearchGroup>)),security(("bearer"=["read"]),("cookie"=[])))]
async fn search_all(
    State(s): State<AppState>,
    p: Principal,
    Query(query): Query<Search>,
) -> ApiResult<Json<Vec<SearchGroup>>> {
    p.require(Scope::Read)?;
    let term = query.term()?;
    let s = &s;
    let group = |provider| async move {
        let status = status(s, p.user_id, provider).await?;
        if !matches!(status.access, ProviderAccess::Playback) {
            return Ok::<_, ApiError>(None);
        }
        let (items, error) = match find(s, p.user_id, provider, term).await {
            Ok(page) => (page.items, None),
            Err(ApiError::Conflict(message)) => (vec![], Some(message)),
            Err(ApiError::Provider(message)) => (vec![], Some(message.into())),
            Err(_) => (vec![], Some("Couldn't search this provider.".into())),
        };
        Ok(Some(SearchGroup {
            provider,
            items,
            error,
        }))
    };
    let sources = [
        Provider::Ytmusic,
        Provider::Tunein,
        Provider::Sunshine,
        Provider::Orf,
        Provider::Ard,
        Provider::Archive,
        Provider::Ambient,
        Provider::Podcasts,
    ];
    let groups = futures_util::future::try_join_all(sources.into_iter().map(group)).await?;
    Ok(Json(groups.into_iter().flatten().collect()))
}

/// Search one source. Only sends the query to the selected provider.
#[utoipa::path(get,path="/providers/{provider}/search",tag="providers",params(("provider"=Provider,Path),Search),
    responses((status=200,body=ProviderPage)),security(("bearer"=["read"]),("cookie"=[])))]
async fn search(
    State(s): State<AppState>,
    p: Principal,
    Path(provider): Path<Provider>,
    Query(query): Query<Search>,
) -> ApiResult<Json<ProviderPage>> {
    p.require(Scope::Read)?;
    if let Some(cursor) = query.cursor.as_deref() {
        if provider == Provider::Podcasts {
            enabled(&s, provider).await?;
            let browse = Browse {
                kind: "search".into(),
                id: None,
                cursor: Some(cursor.into()),
                format: None,
            };
            return podcasts::page(&s, p.user_id, Some(&browse), Some(query.term()?))
                .await
                .map(Json);
        }
        if provider != Provider::Archive {
            return Err(invalid());
        }
        enabled(&s, provider).await?;
        let page = archive::search(&s.providers, Some(query.term()?), false, Some(cursor)).await?;
        return library::register(&s, p.user_id, page).await.map(Json);
    }
    find(&s, p.user_id, provider, query.term()?).await.map(Json)
}

#[derive(Deserialize, IntoParams)]
struct Browse {
    /// Select flac or mp3 for Internet Archive recordings.
    format: Option<String>,
    /// A collection from the provider status, or category, artist, album or playlist with an id.
    kind: String,
    id: Option<String>,
    cursor: Option<String>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn invalid() -> ApiError {
    ApiError::BadRequest("Invalid provider item or collection.".into())
}

/// Read a collection or open a container returned by search or browse.
#[utoipa::path(get,path="/providers/{provider}/browse",tag="providers",params(("provider"=Provider,Path),Browse),
    responses((status=200,body=ProviderPage)),security(("bearer"=["read"]),("cookie"=[])))]
async fn browse(
    State(s): State<AppState>,
    p: Principal,
    Path(provider): Path<Provider>,
    Query(query): Query<Browse>,
) -> ApiResult<Json<ProviderPage>> {
    p.require(Scope::Read)?;
    if query.id.as_deref().is_some_and(|id| {
        if provider == Provider::Archive {
            !archive::safe(id)
        } else {
            !valid_id(id)
        }
    }) || query.cursor.as_ref().is_some_and(|c| c.len() > 2048)
    {
        return Err(invalid());
    }
    enabled(&s, provider).await?;
    let page = match provider {
        Provider::Archive => archive::browse(&s.providers, &query).await?,
        Provider::Podcasts => {
            return podcasts::page(&s, p.user_id, Some(&query), None)
                .await
                .map(Json);
        }
        Provider::Ambient => ambient::browse(Some(&query), None)?,
        Provider::Orf | Provider::Ard if replay::collection(&query) => {
            replay::browse(&s.providers, provider, &query).await?
        }
        Provider::Orf | Provider::Sunshine | Provider::Ard => {
            radio::catalogue(provider, Some(&query), None)?
        }
        Provider::Tunein => tunein::browse(&s, p.user_id, &query).await?,
        Provider::Tidal => tidal::browse(&s, p.user_id, &query).await?,
        Provider::Ytmusic => ytmusic::browse(&s, p.user_id, &query).await?,
    };
    library::register(&s, p.user_id, page).await.map(Json)
}

#[derive(Deserialize, IntoParams)]
struct StreamOptions {
    /// Ask for MP3 first on players without AAC support.
    prefer: Option<String>,
}

/// Relay live audio or an authorised track, without exposing upstream credentials.
#[utoipa::path(get,path="/providers/{provider}/stream/{id}",tag="providers",params(("provider"=Provider,Path),("id"=String,Path),StreamOptions),
    responses((status=200,description="Audio"),(status=206,description="Partial track"),(status=502,description="Provider unavailable")),security(("bearer"=["stream"]),("cookie"=[])))]
async fn stream(
    State(s): State<AppState>,
    p: Principal,
    Path((provider, id)): Path<(Provider, String)>,
    Query(options): Query<StreamOptions>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    p.require(Scope::Stream)?;
    if !valid_id(&id) && provider != Provider::Archive {
        return Err(invalid());
    }
    enabled(&s, provider).await?;
    match provider {
        Provider::Orf | Provider::Ard if replay::recording(provider, &id) => {
            replay::stream(&s.providers, provider, &id, &headers).await
        }
        Provider::Sunshine | Provider::Orf | Provider::Ard | Provider::Tunein => {
            radio::stream(
                &s.providers,
                provider,
                &id,
                options.prefer.as_deref() == Some("mp3"),
            )
            .await
        }
        Provider::Archive => archive::stream(&s.providers, &id, &headers).await,
        Provider::Podcasts => {
            podcasts::stream(&library::Context::from(&s), p.user_id, &id, &headers).await
        }
        Provider::Ambient => ambient::by_key(&s, p.user_id, &id, &headers).await,
        Provider::Tidal => tidal::stream(&s, p.user_id, &id, &headers).await,
        Provider::Ytmusic => {
            ytmusic::stream(&library::Context::from(&s), p.user_id, &id, &headers).await
        }
    }
}
