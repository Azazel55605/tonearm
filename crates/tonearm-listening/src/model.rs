use serde::{Deserialize, Serialize};

use crate::{DAY_MS, Error};

/// What can be a favourite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Track,
    Album,
    Artist,
}

impl Kind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Artist => "artist",
        }
    }

    /// The index view with this kind's keys.
    pub(crate) fn view(self) -> &'static str {
        match self {
            Self::Track => "listening_tracks",
            Self::Album => "listening_albums",
            Self::Artist => "listening_artists",
        }
    }

    /// # Errors
    /// Rejects anything but `track`, `album` and `artist`.
    pub fn parse(s: &str) -> Result<Self, Error> {
        match s {
            "track" => Ok(Self::Track),
            "album" => Ok(Self::Album),
            "artist" => Ok(Self::Artist),
            _ => Err(Error::Route),
        }
    }
}

/// A stats period, counted back from now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    Week,
    Month,
    Year,
    All,
}

impl Period {
    /// # Errors
    /// Rejects unknown periods.
    pub fn parse(s: &str) -> Result<Self, Error> {
        match s {
            "week" => Ok(Self::Week),
            "month" => Ok(Self::Month),
            "year" => Ok(Self::Year),
            "all" => Ok(Self::All),
            _ => Err(Error::Route),
        }
    }

    #[must_use]
    pub fn since(self, now_ms: i64) -> i64 {
        match self {
            Self::Week => now_ms - 7 * DAY_MS,
            Self::Month => now_ms - 30 * DAY_MS,
            Self::Year => now_ms - 365 * DAY_MS,
            Self::All => i64::MIN,
        }
    }
}

/// A play an app or receiver reports. `id` is made by the reporter, so a batch sent twice
/// records each play once. The text is used when the track isn't in the library.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewPlay {
    pub id: String,
    pub track_id: i64,
    pub started_at: i64,
    pub played_ms: i64,
    pub counted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
}

impl From<crate::count::Finished> for NewPlay {
    fn from(play: crate::count::Finished) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            track_id: play.track_id,
            started_at: play.started_at,
            played_ms: i64::try_from(play.played_ms).unwrap_or(i64::MAX),
            counted: play.counted,
            title: None,
            artist: None,
            album: None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct NewPlays {
    pub plays: Vec<NewPlay>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SmartInput {
    pub name: String,
    pub rules: crate::rules::SmartRules,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Preview {
    pub rules: crate::rules::SmartRules,
}
