use super::{
    Curve, Error, HashSet, Json, Mode, Preview, Scope, SqliteConnection, Value, invalid, json,
};
use crate::{DAY_MS, radio::match_seed};
use sqlx::QueryBuilder;
use std::hash::{DefaultHasher, Hash, Hasher};
use tonearm_core::smart_fade::Profile;

#[derive(Clone, sqlx::FromRow)]
pub(super) struct Song {
    pub id: i64,
    pub album_id: i64,
    pub duration_ms: i64,
    artist_id: i64,
    genre: Option<String>,
    composer: Option<String>,
    year: Option<i64>,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    channels: Option<i64>,
    codec: String,
    favourite: bool,
    plays: i64,
    last_played: Option<i64>,
    skipped: bool,
    selected: bool,
    pub profile: Option<Json<Profile>>,
    #[sqlx(skip)]
    pub reasons: Vec<&'static str>,
    #[sqlx(skip)]
    score: i64,
}

impl Song {
    pub fn compatible(&self, other: &Self) -> bool {
        let pcm = |s: &Self| {
            !matches!(
                s.codec.to_lowercase().as_str(),
                "dsd" | "dsf" | "dff" | "dop"
            )
        };
        pcm(self)
            && pcm(other)
            && self.sample_rate.is_some()
            && self.sample_rate == other.sample_rate
            && self.channels == other.channels
            && self.bit_depth == other.bit_depth
    }

    fn affinity(&self, anchor: &Self, mut note: impl FnMut(&'static str)) -> i64 {
        let mut points = 0;

        let mut add = |score, why| {
            points += score;
            note(why);
        };
        if self.artist_id == anchor.artist_id {
            add(25, "Same artist");
        }
        if self.genre.is_some() && self.genre == anchor.genre {
            add(20, "Shared genre");
        }
        if self.composer.is_some() && self.composer == anchor.composer {
            add(20, "Same composer");
        }
        if self
            .year
            .zip(anchor.year)
            .is_some_and(|(a, b)| a.abs_diff(b) <= 5)
        {
            add(5, "Similar era");
        }
        if let (Some(a), Some(b)) = (&self.profile, &anchor.profile) {
            if a.bpm.zip(b.bpm).is_some_and(|(x, y)| x.abs_diff(y) <= 6) {
                add(18, "Similar tempo");
            }
            if a.key.is_some() && a.key == b.key {
                add(14, "Same key");
            }
            if a.energy.abs_diff(b.energy) <= 10 {
                add(10, "Similar energy");
            }
            if a.rhythm.abs_diff(b.rhythm) <= 10 {
                add(10, "Similar rhythm");
            }
            if u16::from(a.bass.abs_diff(b.bass))
                + u16::from(a.brightness.abs_diff(b.brightness))
                + u16::from(a.tonal.abs_diff(b.tonal))
                <= 40
            {
                add(15, "Similar timbre");
            }
        }
        points
    }
}

fn target(curve: Curve, elapsed: i64, total: i64) -> Option<i64> {
    let pos = (elapsed * 100 / total).clamp(0, 100);
    Some(match curve {
        Curve::Balanced => return None,
        Curve::Rising => 20 + pos * 6 / 10,
        Curve::Falling => 80 - pos * 6 / 10,
        Curve::Peak => 80 - (pos - 50).abs() * 6 / 5,
        Curve::Steady => 50,
    })
}

fn jitter(id: i64, seed: u32) -> i64 {
    let mut hasher = DefaultHasher::new();
    (id, seed).hash(&mut hasher);
    i64::try_from(hasher.finish() % 27).unwrap_or_default()
}

async fn songs(
    db: &mut SqliteConnection,
    scope: Scope,
    input: &Preview,
    now: i64,
) -> Result<Vec<Song>, Error> {
    let mut q = QueryBuilder::new(
        "WITH history AS (
      SELECT track_id,sum(counted) plays,max(started_at) FILTER(WHERE counted=1) last_played,
      (sum(counted=0) FILTER (WHERE started_at>=",
    );
    q.push_bind(now-90*DAY_MS).push(")>=3 AND coalesce(max(started_at) FILTER(WHERE counted=1),0)<")
        .push_bind(now-90*DAY_MS).push(") skipped FROM plays WHERE user_id=")
        .push_bind(scope.owner()).push(" AND track_id IS NOT NULL GROUP BY track_id),
    fav AS (SELECT kind,item_id FROM favourites WHERE item_id IS NOT NULL AND user_id=").push_bind(scope.owner()).push(")
    SELECT t.id,t.album_id,t.artist_id,t.duration_ms,t.genre,t.composer,t.year,t.sample_rate,t.bit_depth,t.codec,
     a.channels,nullif(a.profile,'null') profile,
     coalesce(h.plays,0) plays,h.last_played,coalesce(h.skipped,0) skipped,
     (t.id IN (SELECT item_id FROM fav WHERE kind='track') OR t.album_id IN (SELECT item_id FROM fav WHERE kind='album')
      OR t.artist_id IN (SELECT item_id FROM fav WHERE kind='artist')) favourite, (0");
    for seed in &input.recipe.sources {
        q.push(" OR ");
        match_seed(&mut q, scope, seed);
    }
    q.push(
        ") selected FROM listening_tracks t LEFT JOIN discovery_audio a ON a.track_id=t.id
     LEFT JOIN history h ON h.track_id=t.id
     WHERE t.duration_ms>0 AND t.id NOT IN (SELECT id FROM discovery_exclusions) ORDER BY t.id",
    );
    Ok(q.build_query_as().fetch_all(db).await?)
}

fn examples(all: &[Song], sourced: bool, seed: u32) -> Result<Vec<Song>, Error> {
    let mut anchors: Vec<_> = all
        .iter()
        .filter(|s| {
            if sourced {
                s.selected
            } else {
                !s.skipped && (s.favourite || s.plays > 0)
            }
        })
        .collect();
    if sourced && anchors.is_empty() {
        return Err(Error::NotFound("mix source"));
    }
    if anchors.len() > 12 {
        anchors.select_nth_unstable_by_key(12, |s| {
            std::cmp::Reverse((
                s.favourite,
                s.plays.min(30),
                s.last_played,
                jitter(s.id, seed),
                s.id,
            ))
        });
        anchors.truncate(12);
    }
    Ok(anchors.into_iter().cloned().collect())
}

fn rate(s: &mut Song, examples: &[Song], recipe: &super::Recipe, now: i64, seed: u32) {
    let rediscover = s.last_played.is_some_and(|t| t < now - 90 * DAY_MS);
    let mut reasons = vec![];
    let mut points = examples
        .iter()
        .filter(|a| a.id != s.id)
        .max_by_key(|a| s.affinity(a, |_| {}))
        .map_or(0, |a| s.affinity(a, |why| reasons.push(why)));
    let discovery = i64::from(recipe.discovery);
    if s.selected {
        points += 34;
        reasons.insert(0, "From your sources");
    }
    if s.favourite {
        points += 25;
        reasons.insert(0, "Favourite");
    }
    if s.plays == 0 {
        points += discovery;
        reasons.insert(0, "Not played yet");
    } else {
        points += 100 - discovery + s.plays.min(15);
        if rediscover {
            points += 22;
            reasons.insert(0, "Last heard over 90 days ago");
        } else {
            reasons.push("Played before");
        }
    }
    if s.last_played.is_some_and(|t| t > now - 3 * DAY_MS) {
        points -= 35;
    }
    if s.profile.is_none() {
        reasons.push("Based on tags and listening history");
    }

    s.score = points + jitter(s.id, seed);
    s.reasons = reasons;
}

const POOL: usize = 8192;
fn trim_pool(pool: &mut Vec<Song>) {
    if pool.len() > POOL {
        pool.select_nth_unstable_by_key(POOL, |s| (std::cmp::Reverse(s.score), s.id));
        pool.truncate(POOL);
    }
}

fn order(
    mut pool: Vec<Song>,
    mut kept: std::collections::HashMap<i64, Song>,
    input: &Preview,
    picks: bool,
) -> Result<Vec<Song>, Error> {
    let recipe = &input.recipe;
    // Bound the expensive ordering pass for large collections.
    trim_pool(&mut pool);
    let mut elapsed = 0;
    let mut out: Vec<Song> = vec![];
    let total = i64::from(recipe.minutes) * 60_000;
    let ordered = !input.track_ids.is_empty();
    let max = if ordered {
        input.track_ids.len()
    } else if picks {
        30
    } else {
        250
    };
    for index in 0..max {
        if !picks && !ordered && elapsed >= total {
            break;
        }
        let expected = target(recipe.curve, elapsed, total);
        let next = if ordered && Some(input.track_ids[index]) != input.replace_id {
            kept.remove(&input.track_ids[index])
                .ok_or(Error::NotFound("mix track"))?
        } else {
            let choice = pool
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    picks || ordered || out.is_empty() || s.duration_ms < 2 * (total - elapsed)
                })
                .max_by_key(|(_, s)| {
                    let mut priority = s.score;
                    if let Some(target) = expected {
                        priority -= s
                            .profile
                            .as_ref()
                            .map_or(55, |p| (i64::from(p.energy) - target).abs() * 3);
                    }
                    if out.iter().rev().take(3).any(|p| p.artist_id == s.artist_id) {
                        priority -= 36;
                    }
                    if out.last().is_some_and(|p| p.album_id == s.album_id) {
                        priority -= 24;
                    }
                    if !picks && !ordered && s.duration_ms > total - elapsed {
                        priority -= (s.duration_ms - (total - elapsed)) / 2000;
                    }
                    priority
                })
                .map(|(i, _)| i);
            let Some(i) = choice else {
                if ordered {
                    return Err(invalid("No other track fits these settings."));
                }
                break;
            };
            let mut s = pool.swap_remove(i);
            if let Some(target) = expected
                && s.profile
                    .as_ref()
                    .is_some_and(|p| (i64::from(p.energy) - target).abs() <= 10)
            {
                s.reasons.insert(0, "Fits the energy curve");
            }
            s
        };
        elapsed += next.duration_ms;
        if let Some(last) = out.last()
            && last.album_id != next.album_id
            && last.compatible(&next)
            && last.duration_ms.min(next.duration_ms) >= i64::from(recipe.fade_seconds) * 2000
        {
            elapsed -= i64::from(recipe.fade_seconds) * 1000;
        }
        out.push(next);
    }

    Ok(out)
}

pub(super) async fn choose(
    db: &mut SqliteConnection,
    scope: Scope,
    input: &Preview,
    seed: u32,
    now: i64,
    picks: bool,
) -> Result<(Vec<Song>, Value), Error> {
    let recipe = &input.recipe;
    let all = songs(db, scope, input, now).await?;
    let coverage =
        json!({"total":all.len(),"analysed":all.iter().filter(|s|s.profile.is_some()).count()});
    let sourced = !recipe.sources.is_empty();
    let examples = examples(&all, sourced, seed)?;
    let mut pool = vec![];
    let mut kept = std::collections::HashMap::new();
    let blocked: HashSet<_> = input
        .exclude
        .iter()
        .chain(input.replace_id.iter())
        .copied()
        .collect();
    let fixed: HashSet<_> = input
        .track_ids
        .iter()
        .copied()
        .filter(|id| Some(*id) != input.replace_id)
        .collect();
    let old = now - 90 * DAY_MS;
    let recheck = !fixed.is_empty() && input.replace_id.is_none();
    for mut s in all {
        let public = scope.public(s.id);
        let rediscover = s.last_played.is_some_and(|t| t < old);
        let bpm = s.profile.as_ref().and_then(|p| p.bpm);
        if !fixed.contains(&public)
            && (recheck
                || s.skipped
                || blocked.contains(&public)
                || (sourced && recipe.only_sources && !s.selected)
                || (recipe.mode == Mode::Unheard && s.plays != 0)
                || (recipe.mode == Mode::Rediscover && !rediscover)
                || recipe
                    .min_bpm
                    .is_some_and(|min| bpm.is_none_or(|v| v < min))
                || recipe
                    .max_bpm
                    .is_some_and(|max| bpm.is_none_or(|v| v > max)))
        {
            continue;
        }
        rate(&mut s, &examples, recipe, now, seed);
        if fixed.contains(&public) {
            kept.insert(public, s);
        } else {
            pool.push(s);
            if pool.len() == POOL * 2 {
                trim_pool(&mut pool);
            }
        }
    }
    if kept.len() != fixed.len() {
        return Err(Error::NotFound("mix track"));
    }
    Ok((order(pool, kept, input, picks)?, coverage))
}
