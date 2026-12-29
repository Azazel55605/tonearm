//! Library radio. A fresh selection uses the current library and listening history.
use serde::{Deserialize, Serialize};
use std::sync::{Arc, mpsc};

/// Private station state. Upcoming and recent IDs travel in the ordered queue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Continuation {
    pub station: Station,
    pub continuing: bool,
}
impl Continuation {
    #[must_use]
    pub fn server_valid(&self) -> bool {
        self.station.library == Library::Server && self.station.valid()
    }
}

pub const BATCH: usize = 10;
pub const HISTORY: usize = 60;
pub const LOW: usize = 3;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub enum Library {
    #[default]
    Server,
    Device,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(
    rename_all = "camelCase",
    tag = "kind",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Seed {
    Track { id: i64 },
    Artist { id: i64 },
    Album { id: i64 },
    Folder { root_id: i64, path: String },
    Playlist { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Station {
    #[serde(default)]
    pub library: Library,
    pub seed: Seed,
    #[serde(default = "balanced")]
    pub discovery: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub discovery: u8,
    pub continuing: bool,
    pub pending: bool,
    pub exhausted: bool,
    pub error: Option<String>,
}

#[must_use]
pub const fn balanced() -> u8 {
    50
}

impl Station {
    #[must_use]
    pub fn from_track(id: i64, discovery: u8) -> Option<Self> {
        let station = Self {
            library: if id < 0 {
                Library::Device
            } else {
                Library::Server
            },
            seed: Seed::Track { id },
            discovery,
        };
        station.valid().then_some(station)
    }

    #[must_use]
    pub fn valid(&self) -> bool {
        let valid_id = |id: i64| match self.library {
            Library::Device => id < 0 && id != i64::MIN && !crate::ambient::is_local(id),
            Library::Server => id > 0 && !crate::is_provider_id(id),
        };
        self.discovery <= 100
            && match &self.seed {
                Seed::Track { id } | Seed::Artist { id } | Seed::Album { id } => valid_id(*id),
                Seed::Folder { root_id, path } => {
                    valid_id(*root_id)
                        && path.len() <= 4096
                        && !path.contains('\0')
                        && (path.is_empty()
                            || path.split('/').all(|v| !matches!(v, "" | "." | "..")))
                }
                Seed::Playlist { id } => {
                    (1..=128).contains(&id.len())
                        && id
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
                }
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Next {
    pub station: Station,
    /// Never suggest the current track or one already waiting.
    #[serde(default)]
    pub exclude: Vec<i64>,
    /// Oldest first. Small libraries may recycle the oldest only when necessary.
    #[serde(default)]
    pub recent: Vec<i64>,
}

impl Next {
    #[must_use]
    pub fn start(station: Station) -> Self {
        Self {
            station,
            exclude: Vec::new(),
            recent: Vec::new(),
        }
    }
    #[must_use]
    pub fn valid(&self) -> bool {
        self.station.valid() && self.exclude.len() <= 100 && self.recent.len() <= HISTORY
    }
}

pub type Source<T> = Arc<dyn Fn(Option<i64>, Next) -> Result<Vec<T>, String> + Send + Sync>;

/// Dropping the receiver invalidates in-flight results even on a reload of
/// exactly the same queue. Only the playback worker mutates this state.
pub struct Runner<T> {
    version: u64,
    pub source: Option<Source<T>>,
    active: Option<Active>,
    request: Option<mpsc::Receiver<Result<Vec<T>, String>>>,
    attempted: bool,
}
impl<T> std::fmt::Debug for Runner<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field("active", &self.active.is_some())
            .finish_non_exhaustive()
    }
}
struct Active {
    selector: Station,
    owner: Option<i64>,
    status: Status,
}
impl<T> Default for Runner<T> {
    fn default() -> Self {
        Self {
            source: None,
            active: None,
            version: 0,
            request: None,
            attempted: false,
        }
    }
}

impl<T: Send + 'static> Runner<T> {
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn start(&mut self, selector: Station, owner: Option<i64>, continuing: bool) {
        self.invalidate();
        self.version = self.version.wrapping_add(1);
        self.active = Some(Active {
            owner,
            status: Status {
                discovery: selector.discovery,
                continuing,
                pending: false,
                exhausted: false,
                error: None,
            },
            selector,
        });
    }

    #[must_use]
    pub fn continuation(&self) -> Option<Continuation> {
        self.active.as_ref().map(|a| Continuation {
            station: a.selector.clone(),
            continuing: a.status.continuing,
        })
    }

    pub fn clear(&mut self) {
        self.active = None;
        self.invalidate();
    }

    pub fn advance(&mut self) {
        // An empty selection for the previous position may no longer be
        // empty now. In a two-song library the old head is eligible again.
        self.attempted = false;
        if self.request.is_none() {
            self.invalidate();
        }
    }

    pub fn invalidate(&mut self) {
        self.request = None;
        self.attempted = false;
        if let Some(active) = &mut self.active {
            active.status.pending = false;
            active.status.exhausted = false;
            active.status.error = None;
        }
    }

    pub fn balance(&mut self, discovery: u8) {
        if let Some(a) = &mut self.active {
            a.selector.discovery = discovery.min(100);
            a.status.discovery = a.selector.discovery;
            self.invalidate();
        }
    }

    #[must_use]
    pub fn status(&self) -> Option<&Status> {
        self.active.as_ref().map(|a| &a.status)
    }

    /// At most one fetch per queue position. Never block playback or restart
    /// after a pause. An edit supersedes any fetch made for the old queue.
    pub fn poll(&mut self, index: usize, len: usize, id: impl Fn(usize) -> i64) -> Option<Vec<T>> {
        let a = self.active.as_mut()?;
        if let Some(rx) = &self.request {
            let result = match rx.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("Radio selection was interrupted.".into())
                }
            };
            self.request = None;
            a.status.pending = false;
            match result {
                Ok(items) if !items.is_empty() => {
                    self.attempted = true;
                    return Some(items);
                }
                Ok(_) => a.status.exhausted = true,
                Err(error) => a.status.error = Some(error),
            }
        }
        if self.attempted || index >= len || len - index > LOW + 1 {
            return None;
        }
        self.attempted = true;
        let source = self.source.clone()?;
        a.status.error = None;
        a.status.exhausted = false;
        let owner = a.owner;
        let next = Next {
            station: a.selector.clone(),
            exclude: (index..len).map(&id).collect(),
            recent: (index.saturating_sub(HISTORY)..index).map(id).collect(),
        };
        let (tx, rx) = mpsc::channel();
        if std::thread::Builder::new()
            .name("tonearm-radio".into())
            .spawn(move || {
                let _ = tx.send(source(owner, next));
            })
            .is_err()
        {
            a.status.error = Some("Couldn't start radio selection.".into());
            return None;
        }
        a.status.pending = true;
        self.request = Some(rx);
        None
    }
}
