//! The connection to a Tonearm server: sign-in, saved session, API reads,
//! artwork, and streams for the engine.
//!
//! The session token stays on the Rust side and is saved in the app's config
//! folder (`server.json`), so the web UI never handles it.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use tonearm_client::{Client, RangeReader, User};
use tonearm_engine::{StreamOpener, StreamReader};

/// What the UI shows about the connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub url: String,
    pub username: String,
    pub role: String,
}

/// Saved between runs.
#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    url: String,
    token: String,
    user: User,
}

#[derive(Debug, Clone)]
struct Connection {
    client: Client,
    user: User,
}

/// The current connection, if any.
#[derive(Debug)]
pub struct Server {
    file: PathBuf,
    conn: RwLock<Option<Connection>>,
}

fn host_of(url: &str) -> &str {
    url.split("://").nth(1).unwrap_or(url)
}

impl Server {
    /// Loads a saved session from `config_dir`, if there is one.
    pub fn load(config_dir: &Path) -> Self {
        let file = config_dir.join("server.json");
        let conn = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
            .and_then(|s| {
                Some(Connection {
                    client: Client::new(&s.url).ok()?.with_token(s.token),
                    user: s.user,
                })
            });
        Self {
            file,
            conn: RwLock::new(conn),
        }
    }

    fn read(&self) -> Option<Connection> {
        self.conn
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn client(&self) -> Result<Client, String> {
        self.read()
            .map(|c| c.client)
            .ok_or_else(|| "Connect to a server first.".to_owned())
    }

    pub fn info(&self) -> Option<ServerInfo> {
        self.read().map(|c| ServerInfo {
            url: c.client.base_url().to_owned(),
            username: c.user.username,
            role: c.user.role,
        })
    }

    /// Checks the address, signs in and saves the session.
    pub fn connect(&self, url: &str, username: &str, password: &str) -> Result<ServerInfo, String> {
        let mut client = Client::new(url).map_err(|e| e.to_string())?;
        client.health().map_err(|e| e.to_string())?;
        let user = client
            .login(username.trim(), password)
            .map_err(|e| e.to_string())?;
        let saved = Saved {
            url: client.base_url().to_owned(),
            token: client.token().unwrap_or_default().to_owned(),
            user: user.clone(),
        };
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        write_private(
            &self.file,
            &serde_json::to_vec_pretty(&saved).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("Signed in, but the session couldn't be saved: {e}"))?;
        *self
            .conn
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Connection { client, user });
        Ok(self.info().expect("just connected"))
    }

    /// Signs out on the server (best effort) and forgets the session.
    pub fn disconnect(&self) {
        let conn = self
            .conn
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(mut c) = conn {
            c.client.logout();
        }
        let _ = std::fs::remove_file(&self.file);
    }

    /// Reads an API path as JSON. Only reads are possible from the UI.
    pub fn get(&self, path: &str) -> Result<serde_json::Value, String> {
        if path.contains("..") {
            return Err("That path isn't allowed.".into());
        }
        self.client()?.get_json(path).map_err(|e| e.to_string())
    }

    /// Fetches artwork bytes and their content type.
    pub fn artwork(&self, id: i64, size: Option<u32>) -> Result<(Vec<u8>, Option<String>), String> {
        let path = match size {
            Some(s) => format!("artwork/{id}?size={s}"),
            None => format!("artwork/{id}"),
        };
        self.client()?.get_bytes(&path).map_err(|e| e.to_string())
    }

    /// A stream opener for a track, for the engine's queue.
    pub fn track(&self, id: i64, file_name: &str) -> Result<ServerTrack, String> {
        let client = self.client()?;
        Ok(ServerTrack {
            host: host_of(client.base_url()).to_owned(),
            client,
            id,
            extension: Path::new(file_name)
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase),
        })
    }
}

/// Writes a file readable only by the current user where the OS supports it:
/// it holds a session token.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(bytes)
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, bytes)
    }
}

/// A server track the engine can open.
#[derive(Debug)]
pub struct ServerTrack {
    client: Client,
    host: String,
    id: i64,
    extension: Option<String>,
}

struct ServerStream(RangeReader);

impl Read for ServerStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for ServerStream {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

impl StreamReader for ServerStream {
    fn byte_len(&self) -> Option<u64> {
        Some(self.0.len())
    }
}

impl StreamOpener for ServerTrack {
    fn open(&self) -> tonearm_core::Result<Box<dyn StreamReader>> {
        self.client
            .stream(self.id)
            .map(|r| Box::new(ServerStream(r)) as Box<dyn StreamReader>)
            .map_err(|e| tonearm_core::Error::Decode(e.to_string()))
    }

    fn extension(&self) -> Option<String> {
        self.extension.clone()
    }

    fn describe(&self) -> String {
        format!("Streamed from {} · original file", self.host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_shown_without_scheme() {
        assert_eq!(host_of("http://nas.local:8350"), "nas.local:8350");
    }

    #[test]
    fn missing_session_file_means_not_connected() {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::load(dir.path());
        assert_eq!(s.info(), None);
        assert!(s.get("albums").is_err());
    }
}
