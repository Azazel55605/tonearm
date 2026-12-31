//! Tonearm media server: library index, REST API, streaming and admin UI.

mod analysis;
pub mod api;
pub mod artwork_store;
pub mod auth;
pub mod backup;
pub mod config;
pub mod db;
mod enrichment;
pub mod error;
pub mod mdns;
pub mod scanner;
pub mod ui;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use sqlx::SqlitePool;
use tower_http::trace::TraceLayer;

use crate::artwork_store::ArtworkStore;
use crate::auth::LoginLimiter;
use crate::config::Settings;
use crate::scanner::Scanner;

/// Shared by all request handlers.
#[derive(Clone)]
#[allow(missing_debug_implementations)] // holds a pool and channels
pub struct AppState {
    pub db: SqlitePool,
    pub(crate) backups: Arc<backup::Backups>,
    pub(crate) analysis: tokio::sync::mpsc::Sender<i64>,
    pub settings: Arc<Settings>,
    pub scanner: Arc<Scanner>,
    pub artwork: ArtworkStore,
    pub(crate) renditions: Arc<api::media::Renditions>,
    pub limiter: Arc<LoginLimiter>,
    /// Hash checked for unknown usernames, so login timing is the same.
    pub dummy_hash: String,
    /// What apps report they are playing.
    pub streams: Arc<api::playback::Streams>,
    pub(crate) sendspin: Arc<api::sendspin::Service>,
    pub connect: Arc<api::connect::Hub>,
    pub(crate) rooms: Arc<api::Rooms>,
    pub casting: Arc<api::casting::Casting>,
    pub(crate) lighting: Arc<tonearm_lights::Hub>,
    /// Time to wait for an encoded segment before trying a lower quality.
    pub cast_segment_timeout: std::time::Duration,
    pub(crate) enrichment: Arc<enrichment::Enrichment>,
    pub(crate) providers: Arc<api::providers::Providers>,
}

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Setup(String),
}

impl AppState {
    /// Opens the database, applies migrations, adds configured library
    /// folders and creates the first admin from the environment if asked.
    ///
    /// # Errors
    /// Returns [`StartError`] if any of that fails.
    pub async fn start(settings: Settings) -> Result<Self, StartError> {
        let db = db::open(&settings.paths.database).await?;
        let artwork = ArtworkStore::new(&settings.paths.cache_dir)?;
        let scanner = Scanner::new(db.clone(), artwork.clone());
        scanner.recover().await?;
        let dummy_hash = tokio::task::spawn_blocking(|| auth::hash_password("not a real password"))
            .await
            .map_err(|e| StartError::Setup(e.to_string()))?
            .map_err(|e| StartError::Setup(e.to_string()))?;
        let providers = Arc::new(api::providers::Providers::new()?);
        let sendspin = api::sendspin::Service::start(db.clone(), artwork.clone())
            .await
            .map_err(|e| StartError::Setup(e.to_string()))?;
        let state = Self {
            backups: backup::Backups::start(&db, &settings.paths, &scanner),
            lighting: Arc::new(tonearm_lights::Hub::new(&settings.paths.config_dir)),
            enrichment: enrichment::Enrichment::start(
                db.clone(),
                &scanner,
                &settings.paths.config_dir,
            )?,
            analysis: analysis::start(db.clone()),
            db,
            settings: Arc::new(settings),
            scanner,
            artwork,
            renditions: Arc::default(),
            limiter: Arc::new(LoginLimiter::default()),
            dummy_hash,
            streams: Arc::default(),
            casting: Arc::default(),
            cast_segment_timeout: std::time::Duration::from_secs(12),
            providers,
            connect: Arc::new(api::connect::Hub::with_sendspin(sendspin.clone())),
            sendspin,
            rooms: Arc::default(),
        };
        state.seed().await?;
        api::providers::resume_logins(&state).await?;
        tokio::spawn(api::connect::run_schedules(
            state.db.clone(),
            Arc::downgrade(&state.connect),
        ));
        tokio::spawn(api::casting::record_plays(
            state.db.clone(),
            Arc::downgrade(&state.casting),
        ));
        api::lighting::start(&state);
        Ok(state)
    }

    async fn seed(&self) -> Result<(), StartError> {
        for root in &self.settings.config.library.roots {
            let path = root.to_string_lossy();
            match api::library::add_root_path(self, &path).await {
                Ok(r) => tracing::info!(path = %r.path, "library folder added from configuration"),
                Err(error::ApiError::Conflict(_)) => {}
                Err(e) => {
                    tracing::warn!(%path, error = %e, "library folder from configuration not added");
                }
            }
        }
        if let Some(admin) = &self.settings.initial_admin {
            let users = sqlx::query_scalar!("SELECT COUNT(*) FROM users")
                .fetch_one(&self.db)
                .await?;
            if users == 0 {
                auth::check_username(&admin.username)
                    .map_err(|e| StartError::Setup(e.to_string()))?;
                auth::check_new_password(&admin.password)
                    .map_err(|e| StartError::Setup(format!("TONEARM_ADMIN_PASSWORD: {e}")))?;
                let hash = auth::hash_password_async(admin.password.clone())
                    .await
                    .map_err(|e| StartError::Setup(e.to_string()))?;
                let now = db::now();
                sqlx::query!(
                    "INSERT INTO users (username, password_hash, role, created_at, updated_at) VALUES (?, ?, 'admin', ?, ?)",
                    admin.username,
                    hash,
                    now,
                    now
                )
                .execute(&self.db)
                .await?;
                tracing::info!(username = %admin.username, "admin account created from the environment");
            }
        }
        Ok(())
    }
}

/// All routes: API, health, OpenAPI document and the admin UI.
pub fn router(state: AppState) -> Router {
    api::providers::start_integrations(&state);
    let (api, _) = api::routes();
    api.fallback(ui::serve)
        .layer(TraceLayer::new_for_http())
        // A renderer URL contains its track capability. Keep it out of request logs.
        .route(
            "/cast/media/{key}",
            axum::routing::get(api::cast_media::granted).options(api::cast_media::preflight),
        )
        .route(
            "/cast/media/{key}/cover",
            axum::routing::get(api::cast_media::cover).options(api::cast_media::preflight),
        )
        .route(
            "/cast/media/{key}/video/{file}",
            axum::routing::get(api::cast_media::video).options(api::cast_media::preflight),
        )
        .route("/sendspin", axum::routing::get(api::sendspin::incoming))
        .route(
            "/api/v1/sendspin/browser",
            axum::routing::get(api::sendspin::browser),
        )
        .route(
            "/kiosk-media/{ticket}/{track}/{kind}",
            axum::routing::get(api::sendspin::media),
        )
        .with_state(state)
}

/// Runs the server until Ctrl-C or SIGTERM.
///
/// # Errors
/// Returns [`StartError`] if startup or binding fails.
pub async fn run(settings: Settings) -> Result<(), StartError> {
    let addr = SocketAddr::new(settings.config.server.bind, settings.config.server.port);
    let mdns = settings.config.mdns.clone();
    let scan_on_startup = settings.config.library.scan_on_startup;
    let state = AppState::start(settings).await?;
    tracing::info!(
        config = %state.settings.paths.config_dir.display(),
        database = %state.settings.paths.database.display(),
        "data folders"
    );

    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "tonearm-server listening");
    let announcement = mdns
        .enabled
        .then(|| mdns::announce(&mdns.name, addr.port()))
        .flatten();

    if let Some(daemon) = &announcement {
        api::sendspin::discover(daemon, &state, addr.port());
    }
    if scan_on_startup {
        let has_roots = sqlx::query_scalar!("SELECT COUNT(*) FROM library_roots")
            .fetch_one(&state.db)
            .await?
            > 0;
        if has_roots && let Err(e) = state.scanner.start(false, None).await {
            tracing::warn!(error = %e, "startup scan not started");
        }
    }

    let lighting = state.lighting.clone();
    // Connection info gives Now streaming the listener's address.
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        // A live HTTP stream may outlast the container's grace period.
        lighting.shutdown();
    })
    .await?;
    Ok(())
}

/// Resolves on Ctrl-C, or on SIGTERM (what container runtimes send) on Unix.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = term => {},
    }
    tracing::info!("shutting down");
}
