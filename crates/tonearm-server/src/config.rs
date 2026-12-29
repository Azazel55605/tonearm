//! Server configuration: `tonearm.toml` in the config folder, overridden by
//! environment variables (which is how containers are usually configured).
//!
//! | Variable | Overrides |
//! |---|---|
//! | `TONEARM_CONFIG_DIR` | config folder (default `./config`; `/config` in the image) |
//! | `TONEARM_BACKUP_DIR` | optional existing private snapshot directory (default `<config>/backups`) |
//! | `TONEARM_CACHE_DIR` | artwork cache (default `<config>/cache`) |
//! | `TONEARM_BIND`, `TONEARM_PORT` | `server.bind`, `server.port` |
//! | `TONEARM_MUSIC_DIR` | adds a library folder if it exists (`/music` in the image) |
//! | `TONEARM_LIBRARY` | adds library folders, separated like `PATH` |
//! | `TONEARM_SCAN_ON_STARTUP` | `library.scan_on_startup` |
//! | `TONEARM_MDNS`, `TONEARM_MDNS_NAME` | `mdns.enabled`, `mdns.name` |
//! | `TONEARM_SESSION_DAYS` | `auth.session_days` |
//! | `TONEARM_ADMIN_USER`, `TONEARM_ADMIN_PASSWORD` | first admin account, if none exists |
//! | `TONEARM_TIDAL_CLIENT_ID`, `TONEARM_TIDAL_CLIENT_SECRET` | optional server credentials read directly by the provider |
//! | `TONEARM_TIDAL_COUNTRY` | optional two-letter country for catalogue access before login |
//!
//! `TONEARM_LOG` sets the log filter (e.g. `info`, `tonearm_server=debug`).

use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 8350;
pub const CONFIG_FILE: &str = "tonearm.toml";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub server: ServerConfig,
    pub library: LibraryConfig,
    pub auth: AuthConfig,
    pub mdns: MdnsConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerConfig {
    /// Receiver-reachable server origin, e.g. when published through Docker or a proxy.
    pub cast_base_url: Option<String>,
    pub bind: IpAddr,
    pub port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LibraryConfig {
    /// Folders added to the library on startup (others can be added in the admin UI).
    pub roots: Vec<PathBuf>,
    pub scan_on_startup: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthConfig {
    /// How long a login lasts without being used.
    pub session_days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MdnsConfig {
    /// Announce the server on the local network so apps can find it.
    pub enabled: bool,
    pub name: String,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            cast_base_url: None,
            bind: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            port: DEFAULT_PORT,
        }
    }
}

impl Default for LibraryConfig {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            scan_on_startup: true,
        }
    }
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self { session_days: 30 }
    }
}

impl Default for MdnsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            name: "Tonearm".into(),
        }
    }
}

/// Where the server keeps its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub database: PathBuf,
}

/// First admin account from the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitialAdmin {
    pub username: String,
    pub password: String,
}

/// Everything needed to start the server.
#[derive(Debug, Clone)]
pub struct Settings {
    pub config: Config,
    pub paths: Paths,
    pub initial_admin: Option<InitialAdmin>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path}: {source}")]
    Parse {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    #[error("{name}: {message}")]
    Env { name: &'static str, message: String },
}

const TEMPLATE: &str = r#"# Tonearm server settings. Environment variables override these
# (see the documentation); restart the server after editing.

[server]
# bind = "0.0.0.0"
# port = 8350

[library]
# Folders scanned for music, in addition to those added in the admin UI.
# roots = ["/music"]
# scan_on_startup = true

[auth]
# session_days = 30

[mdns]
# Announce the server on the local network so apps can find it.
# enabled = true
# name = "Tonearm"
"#;

fn parse_bool(name: &'static str, v: &str) -> Result<bool, ConfigError> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(ConfigError::Env {
            name,
            message: format!("expected true or false, got {v:?}"),
        }),
    }
}

fn parse_num<T: std::str::FromStr>(name: &'static str, v: &str) -> Result<T, ConfigError> {
    v.trim().parse().map_err(|_| ConfigError::Env {
        name,
        message: format!("not a valid number: {v:?}"),
    })
}

fn add_root(roots: &mut Vec<PathBuf>, p: PathBuf) {
    if !roots.contains(&p) {
        roots.push(p);
    }
}

/// Locate the live data and cache without parsing settings. An operator can
/// still recover a corrupt configuration from the offline CLI.
#[must_use]
pub fn paths(env: &dyn Fn(&str) -> Option<String>) -> Paths {
    let config_dir = PathBuf::from(env("TONEARM_CONFIG_DIR").unwrap_or_else(|| "config".into()));
    let cache_dir =
        env("TONEARM_CACHE_DIR").map_or_else(|| config_dir.join("cache"), PathBuf::from);
    Paths {
        database: config_dir.join("tonearm.db"),
        config_dir,
        cache_dir,
    }
}

/// Loads settings. `env` looks up an environment variable (injected for tests).
/// Creates the config folder and a commented `tonearm.toml` if missing.
///
/// # Errors
/// Returns [`ConfigError`] when files can't be read or written, the TOML is
/// invalid, or an environment variable has an invalid value.
pub fn load(env: &dyn Fn(&str) -> Option<String>) -> Result<Settings, ConfigError> {
    let paths = paths(env);
    let config_dir = &paths.config_dir;
    let io = |path: &Path| {
        let path = path.to_path_buf();
        move |source| ConfigError::Io { path, source }
    };
    std::fs::create_dir_all(config_dir).map_err(io(config_dir))?;

    let file = config_dir.join(CONFIG_FILE);
    if !file.exists() {
        std::fs::write(&file, TEMPLATE).map_err(io(&file))?;
    }
    let text = std::fs::read_to_string(&file).map_err(io(&file))?;
    let mut config: Config = toml::from_str(&text).map_err(|e| ConfigError::Parse {
        path: file.clone(),
        source: Box::new(e),
    })?;

    if let Some(v) = env("TONEARM_BIND") {
        config.server.bind = v.trim().parse().map_err(|_| ConfigError::Env {
            name: "TONEARM_BIND",
            message: format!("not an IP address: {v:?}"),
        })?;
    }
    if let Some(v) = env("TONEARM_CAST_BASE_URL") {
        config.server.cast_base_url = Some(v);
    }
    if let Some(base) = &config.server.cast_base_url {
        let url = url::Url::parse(base).ok();
        if !url.is_some_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
                && u.query().is_none()
                && u.fragment().is_none()
        }) {
            return Err(ConfigError::Env {
                name: "TONEARM_CAST_BASE_URL",
                message: "expected an HTTP(S) base URL without credentials".into(),
            });
        }
    }
    if let Some(v) = env("TONEARM_PORT") {
        config.server.port = parse_num("TONEARM_PORT", &v)?;
    }
    if let Some(v) = env("TONEARM_MUSIC_DIR") {
        let p = PathBuf::from(v);
        // The image sets this by default; only use it when something is mounted.
        if p.is_dir() {
            add_root(&mut config.library.roots, p);
        }
    }
    if let Some(v) = env("TONEARM_LIBRARY") {
        for p in std::env::split_paths(&v).filter(|p| !p.as_os_str().is_empty()) {
            add_root(&mut config.library.roots, p);
        }
    }
    if let Some(v) = env("TONEARM_SCAN_ON_STARTUP") {
        config.library.scan_on_startup = parse_bool("TONEARM_SCAN_ON_STARTUP", &v)?;
    }
    if let Some(v) = env("TONEARM_MDNS") {
        config.mdns.enabled = parse_bool("TONEARM_MDNS", &v)?;
    }
    if let Some(v) = env("TONEARM_MDNS_NAME") {
        config.mdns.name = v;
    }
    if let Some(v) = env("TONEARM_SESSION_DAYS") {
        config.auth.session_days = parse_num("TONEARM_SESSION_DAYS", &v)?;
    }

    std::fs::create_dir_all(&paths.cache_dir).map_err(io(&paths.cache_dir))?;

    let initial_admin = match (env("TONEARM_ADMIN_USER"), env("TONEARM_ADMIN_PASSWORD")) {
        (Some(username), Some(password)) if !username.trim().is_empty() => Some(InitialAdmin {
            username: username.trim().to_owned(),
            password,
        }),
        _ => None,
    };

    Ok(Settings {
        config,
        paths,
        initial_admin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn creates_template_and_uses_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("cfg");
        let s = load(&env_of(&[("TONEARM_CONFIG_DIR", cfg.to_str().unwrap())])).unwrap();
        assert_eq!(s.config, Config::default());
        assert!(cfg.join(CONFIG_FILE).is_file());
        assert!(cfg.join("cache").is_dir());
        assert_eq!(s.paths.database, cfg.join("tonearm.db"));
        assert_eq!(s.initial_admin, None);
        // The template parses back to the defaults.
        let again = load(&env_of(&[("TONEARM_CONFIG_DIR", cfg.to_str().unwrap())])).unwrap();
        assert_eq!(again.config, Config::default());
    }

    #[test]
    fn file_values_then_environment_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        std::fs::create_dir(&music).unwrap();
        std::fs::write(
            dir.path().join(CONFIG_FILE),
            "[server]\nport = 9000\n[library]\nroots = [\"/srv/a\"]\nscan_on_startup = false\n",
        )
        .unwrap();
        let cfg = dir.path().to_str().unwrap();
        let s = load(&env_of(&[
            ("TONEARM_CONFIG_DIR", cfg),
            ("TONEARM_PORT", "8400"),
            ("TONEARM_MUSIC_DIR", music.to_str().unwrap()),
            ("TONEARM_LIBRARY", "/srv/a:/srv/b"),
            ("TONEARM_MDNS", "off"),
            ("TONEARM_ADMIN_USER", " admin "),
            ("TONEARM_ADMIN_PASSWORD", "pw"),
        ]))
        .unwrap();
        assert_eq!(s.config.server.port, 8400);
        assert!(!s.config.library.scan_on_startup);
        assert_eq!(
            s.config.library.roots,
            [PathBuf::from("/srv/a"), music, PathBuf::from("/srv/b")]
        );
        assert!(!s.config.mdns.enabled);
        assert_eq!(s.initial_admin.unwrap().username, "admin");
    }

    #[test]
    fn missing_music_dir_is_ignored_and_bad_values_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().to_str().unwrap();
        let s = load(&env_of(&[
            ("TONEARM_CONFIG_DIR", cfg),
            ("TONEARM_MUSIC_DIR", "/definitely/not/here"),
        ]))
        .unwrap();
        assert_eq!(s.config.library.roots, Vec::<PathBuf>::new());

        let err = load(&env_of(&[
            ("TONEARM_CONFIG_DIR", cfg),
            ("TONEARM_PORT", "eighty"),
        ]));
        assert!(matches!(
            err,
            Err(ConfigError::Env {
                name: "TONEARM_PORT",
                ..
            })
        ));

        std::fs::write(dir.path().join(CONFIG_FILE), "[server]\nprot = 1\n").unwrap();
        let err = load(&env_of(&[("TONEARM_CONFIG_DIR", cfg)]));
        assert!(
            matches!(err, Err(ConfigError::Parse { .. })),
            "unknown keys are rejected"
        );
    }
}
