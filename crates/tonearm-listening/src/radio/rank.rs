//! Both the SQL and offline paths use this bounded shortlist. IDs are public
//! (negative on the device). Affinity stays relevant even at full discovery.
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use tonearm_core::radio::{BATCH, Next, Seed};

#[derive(Debug, Clone, Default, sqlx::FromRow)]
pub struct Song {
    pub id: i64,
    pub artist_id: i64,
    pub album_artist_id: i64,
    pub album_id: i64,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub year: Option<i64>,
}

#[derive(Default, sqlx::FromRow)]
pub(super) struct Candidate {
    #[sqlx(flatten)]
    pub song: Song,
    pub favourite: bool,
    pub plays: i64,
    pub skips: i64,
    pub plays90: i64,
    pub last_played: Option<i64>,
}

#[derive(Default)]
struct Profile {
    ids: HashSet<i64>,
    artists: HashSet<i64>,
    albums: HashSet<i64>,
    genres: HashSet<String>,
    composers: HashSet<String>,
    decades: HashSet<i64>,
}
fn genres(track: &Song) -> impl Iterator<Item = String> + '_ {
    track
        .genre
        .as_deref()
        .unwrap_or_default()
        .split([';', ',', '/'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
}
impl Profile {
    fn add(&mut self, t: &Song) {
        self.ids.insert(t.id);
        self.artists.extend([t.artist_id, t.album_artist_id]);
        self.albums.insert(t.album_id);
        self.genres.extend(genres(t));
        if let Some(c) = t.composer.as_ref().filter(|v| !v.is_empty()) {
            self.composers.insert(c.to_lowercase());
        }
        if let Some(year) = t.year {
            self.decades.insert(year / 10);
        }
    }

    fn affinity(&self, t: &Song) -> i64 {
        let mut points = 0;
        if self.ids.contains(&t.id) {
            points += 30;
        }
        if self.albums.contains(&t.album_id) {
            points += 12;
        }
        if self.artists.contains(&t.artist_id) || self.artists.contains(&t.album_artist_id) {
            points += 30;
        }
        if genres(t).any(|g| self.genres.contains(&g)) {
            points += 35;
        }
        if t.year.is_some_and(|y| self.decades.contains(&(y / 10))) {
            points += 7;
        }
        if t.composer
            .as_ref()
            .is_some_and(|c| self.composers.contains(&c.to_lowercase()))
        {
            points += 22;
        }
        points
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Pick {
    freshness: i64,
    score: i64,
    id: i64,
    artist: i64,
    album: i64,
}

pub(super) struct Selector<'a> {
    next: &'a Next,
    now: i64,
    profile: Profile,
    recent: HashMap<i64, i64>,
    first: Option<Pick>,
    best: BinaryHeap<Reverse<Pick>>,
    salt: std::hash::RandomState,
}

impl<'a> Selector<'a> {
    pub fn new(next: &'a Next, seeds: &[Song], now: i64) -> Self {
        let mut profile = Profile::default();
        for t in seeds {
            profile.add(t);
        }
        let recent =
            next.recent
                .iter()
                .rev()
                .zip(1_i64..)
                .fold(HashMap::new(), |mut acc, (&id, age)| {
                    acc.entry(id).or_insert(age);
                    acc
                });
        Self {
            next,
            now,
            profile,
            recent,
            first: None,
            best: BinaryHeap::new(),
            salt: std::hash::RandomState::new(),
        }
    }

    pub fn consider(&mut self, c: &Candidate) {
        use std::hash::BuildHasher;
        let t = &c.song;
        if self.next.exclude.contains(&t.id) {
            return;
        }
        let seed = self.profile.ids.contains(&t.id);
        let first = self.next.exclude.is_empty() && self.next.recent.is_empty();
        let explicit = first && seed && matches!(self.next.station.seed, Seed::Track { .. });
        if !explicit && c.skips >= 3 && c.plays90 == 0 {
            return;
        }
        let discovery = i64::from(self.next.station.discovery);
        let familiar = if c.favourite { 50 } else { 0 } + c.plays.min(8) * 5;
        let novelty = if c.plays == 0 { 72 } else { 0 };
        let jitter = i64::try_from(self.salt.hash_one(t.id) % 37).unwrap_or_default();
        let mut score = self.profile.affinity(t) * (150 - discovery) / 100
            + jitter
            + (familiar * (100 - discovery) + novelty * discovery) / 100
            - c.skips.min(6) * 17;
        if c.last_played
            .is_some_and(|last| last > self.now - 7 * crate::DAY_MS)
        {
            score -= 24;
        }
        // Separate tiers for queued history and recently heard library tracks.
        let freshness = if explicit {
            1000
        } else if let Some(age) = self.recent.get(&t.id) {
            *age
        } else if c
            .last_played
            .is_some_and(|last| last > self.now - 6 * 3_600_000)
        {
            90
        } else {
            100
        };
        let mut pick = Pick {
            freshness,
            score,
            id: t.id,
            artist: t.artist_id,
            album: t.album_id,
        };
        // Reserve one opening track from the source even when all of its
        // tracks were played recently. Rank the rest against the whole library.
        if first && seed && self.first.as_ref().is_none_or(|old| pick > *old) {
            let Some(previous) = self.first.replace(pick) else {
                return;
            };
            pick = previous;
        }
        if self.best.len() < BATCH * 16 {
            self.best.push(Reverse(pick));
        } else if let Some(mut worst) = self.best.peek_mut()
            && pick > worst.0
        {
            *worst = Reverse(pick);
        }
    }
    pub fn finish(self) -> Vec<i64> {
        let mut candidates = self
            .best
            .into_iter()
            .map(|Reverse(v)| v)
            .collect::<Vec<_>>();
        if let Some(mut first) = self.first {
            first.freshness = 1000;
            candidates.push(first);
        }
        let mut selected = Vec::new();
        let mut last = None;
        let mut albums = HashMap::<i64, i64>::new();
        let mut artists = HashMap::<i64, i64>::new();
        while selected.len() < BATCH {
            let Some((i, _)) = candidates.iter().enumerate().max_by_key(|(_, p)| {
                let score = p.score
                    - artists.get(&p.artist).copied().unwrap_or(0) * 35
                    - albums.get(&p.album).copied().unwrap_or(0) * 24
                    - if last == Some(p.artist) { 65 } else { 0 };
                (p.freshness, score)
            }) else {
                break;
            };
            let pick = candidates.swap_remove(i);
            // Recycle at most one older item when all fresh choices ran out.
            if pick.freshness < 90 && !selected.is_empty() {
                break;
            }
            *albums.entry(pick.album).or_default() += 1;
            *artists.entry(pick.artist).or_default() += 1;
            last = Some(pick.artist);
            selected.push(pick.id);
        }
        selected
    }
}
