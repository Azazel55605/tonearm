//! Private discovery and mixes. Both indices publish the same analysis view.
//! No audio or personal data leaves the index for ranking.
mod map;
mod recipes;
mod universe;
pub const ORIGINS: &str = include_str!("origins.sql");
mod select;
#[cfg(test)]
mod tests;

use crate::{Catalog, Error, Scope, invalid, values};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{SqliteConnection, types::Json};
use std::collections::{HashMap, HashSet};
use tonearm_core::{
    radio::{Library, Seed, Station},
    smart_fade::{Analysis, plan},
};

pub const SCHEMA: &str = include_str!("schema.sql");
pub use recipes::Save;

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Curve {
    #[default]
    Balanced,
    Rising,
    Falling,
    Peak,
    Steady,
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    ForYou,
    Unheard,
    Rediscover,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Recipe {
    pub sources: Vec<Seed>,
    pub only_sources: bool,
    pub minutes: u16,
    pub discovery: u8,
    pub mode: Mode,
    pub min_bpm: Option<u16>,
    pub max_bpm: Option<u16>,
    pub curve: Curve,
    pub fade_seconds: u8,
}
impl Default for Recipe {
    fn default() -> Self {
        Self {
            sources: vec![],
            only_sources: false,
            minutes: 45,
            discovery: 50,
            mode: Mode::ForYou,
            min_bpm: None,
            max_bpm: None,
            curve: Curve::Balanced,
            fade_seconds: 6,
        }
    }
}
impl Recipe {
    fn validate(&self, scope: Scope) -> Result<(), Error> {
        if self.minutes == 0 || self.minutes > 480 || self.discovery > 100 || self.fade_seconds > 15
        {
            return Err(invalid(
                "Choose 1–480 minutes, 0–100 discovery and a fade of 0–15 seconds.",
            ));
        }
        let (min, max) = (self.min_bpm.unwrap_or(30), self.max_bpm.unwrap_or(240));
        if min < 30 || max > 240 || min > max {
            return Err(invalid("Choose a tempo range from 30 to 240 BPM."));
        }
        if self.only_sources && self.sources.is_empty() {
            return Err(invalid(
                "Choose a source before restricting the mix to your selection.",
            ));
        }
        let library = if scope == Scope::Device {
            Library::Device
        } else {
            Library::Server
        };
        if self.sources.len() > 12
            || self.sources.iter().any(|seed| {
                !Station {
                    library,
                    seed: seed.clone(),
                    discovery: self.discovery,
                }
                .valid()
            })
        {
            return Err(invalid("Choose up to 12 sources from this library."));
        }
        Ok(())
    }
}

#[derive(Default, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Preview {
    recipe: Recipe,
    // Preserve this order when replacing an entry or rechecking manual edits.
    track_ids: Vec<i64>,
    replace_id: Option<i64>,
    exclude: Vec<i64>,
    seed: Option<u32>,
}

#[derive(Debug)]
pub enum Action {
    Map(map::Map),
    Universe(universe::Request),
    Origin(map::Correction),
    Picks(Recipe),
    Preview(Preview),
    List,
    Get(String),
    Save(Option<String>, Save),
    Delete(String),
}
impl Action {
    pub(crate) fn writes(&self) -> bool {
        matches!(self, Self::Origin(_) | Self::Save(..) | Self::Delete(_))
    }
}

pub(crate) async fn run<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    action: Action,
    now: i64,
) -> Result<Option<Value>, Error> {
    let out = match action {
        Action::Map(m) => map::page(db, scope, m).await?,
        Action::Universe(u) => universe::build(db, scope, u).await?,
        Action::Origin(c) => {
            map::save(db, scope, c).await?;
            return Ok(None);
        }
        Action::Picks(recipe) => {
            preview(
                db,
                scope,
                catalog,
                Preview {
                    recipe,
                    ..Preview::default()
                },
                now,
                true,
            )
            .await?
        }
        Action::Preview(input) => preview(db, scope, catalog, input, now, false).await?,
        Action::List => recipes::list(db, scope).await?,
        Action::Get(id) => recipes::get(db, scope, &id).await?,
        Action::Save(id, save) => recipes::save(db, scope, id, save, now).await?,
        Action::Delete(id) => {
            recipes::delete(db, scope, &id).await?;
            return Ok(None);
        }
    };
    Ok(Some(out))
}

async fn preview<C: Catalog>(
    db: &mut SqliteConnection,
    scope: Scope,
    catalog: &C,
    input: Preview,
    now: i64,
    picks: bool,
) -> Result<Value, Error> {
    input.recipe.validate(scope)?;
    let explicit: HashSet<_> = input.track_ids.iter().copied().collect();
    if explicit.len() != input.track_ids.len()
        || explicit.len() > 250
        || input.exclude.len() > 500
        || input.replace_id.is_some_and(|id| !explicit.contains(&id))
        || input
            .track_ids
            .iter()
            .chain(&input.exclude)
            .any(|&id| scope.private(id).is_none())
    {
        return Err(invalid("Check the track order and the track to replace."));
    }
    let seed = input.seed.unwrap_or_else(|| {
        if picks {
            u32::try_from(now.div_euclid(crate::DAY_MS)).unwrap_or_default()
        } else {
            uuid::Uuid::new_v4().as_fields().0
        }
    });
    let (chosen, coverage) = select::choose(db, scope, &input, seed, now, picks).await?;
    let ids: Vec<_> = chosen.iter().map(|t| t.id).collect();
    let mut tracks = values(catalog.tracks(db, &ids).await?)?;
    let mut entries = Vec::new();
    let mut duration: i64 = 0;
    for song in &chosen {
        let track = tracks.remove(&song.id).ok_or(Error::NotFound("track"))?;
        duration += song.duration_ms;
        entries
            .push(json!({"track":track,"reasons":song.reasons,"profile":song.profile.as_deref()}));
    }
    let mut transitions = vec![];
    if !picks {
        let max = u32::from(input.recipe.fade_seconds) * 1000;
        let fades: HashMap<i64, Json<Analysis>> = if max == 0 {
            HashMap::new()
        } else {
            sqlx::query_as(
                "SELECT track_id,fade FROM discovery_audio
                 WHERE track_id IN (SELECT value FROM json_each(?)) AND fade IS NOT NULL AND fade!='null'",
            )
            .bind(Json(&ids))
            .fetch_all(db)
            .await?
            .into_iter()
            .collect()
        };
        for pair in chosen.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let (reason, overlap, transition) = if max == 0 {
                ("off", 0, None)
            } else if a.album_id == b.album_id {
                ("album", 0, None)
            } else if !a.compatible(b) {
                ("format", 0, None)
            } else if a.duration_ms.min(b.duration_ms) < 2 * i64::from(max) {
                ("short", 0, None)
            } else if let Some(t) = fades
                .get(&a.id)
                .zip(fades.get(&b.id))
                .and_then(|(from, to)| plan(from, to, max))
            {
                ("smart", t.length_ms, Some(t))
            } else {
                ("fixed", max, None)
            };
            duration -= i64::from(overlap);
            transitions.push(json!({
                "from":scope.public(a.id), "to":scope.public(b.id),
                "reason":reason, "overlapMs":overlap, "plan":transition
            }));
        }
    }
    Ok(
        json!({"entries":entries,"seed":seed,"transitions":transitions,"durationMs":duration,"coverage":coverage}),
    )
}
