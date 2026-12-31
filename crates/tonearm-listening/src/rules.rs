//! Smart playlist rules: the JSON model, validation with the editor's messages, and
//! translation to SQL. Values are always bound; fields map to fixed column expressions.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

use crate::{DAY_MS, Error, invalid};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Artist,
    AlbumArtist,
    Album,
    Title,
    Genre,
    Tag,
    Composer,
    Year,
    Codec,
    SampleRate,
    BitDepth,
    Lossless,
    Favourite,
    PlayCount,
    LastPlayed,
    Skips,
    DateAdded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Op {
    Is,
    IsNot,
    Contains,
    NotContains,
    Before,
    After,
    Between,
    AtLeast,
    AtMost,
    InTheLast,
    NotInTheLast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Match {
    All,
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sort {
    Random,
    MostPlayed,
    LeastPlayed,
    RecentlyPlayed,
    RecentlyAdded,
    Title,
    Artist,
    Album,
    Year,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub field: Field,
    pub op: Op,
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartRules {
    pub r#match: Match,
    pub rules: Vec<Rule>,
    pub sort: Sort,
    pub limit: Option<u32>,
}

pub(crate) const MAX_RULES: usize = 20;
pub(crate) const MAX_TRACKS: u32 = 10_000;

/// A checked rule, ready to become SQL.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cond {
    Tag {
        id: String,
        on: bool,
    },
    Text {
        col: &'static str,
        op: Op,
        text: String,
    },
    Num {
        col: &'static str,
        op: Op,
        a: i64,
        b: i64,
    },
    Bool {
        col: &'static str,
        on: bool,
    },
    Since {
        col: &'static str,
        within: bool,
        ago_ms: i64,
    },
}

fn column(field: Field) -> &'static str {
    match field {
        Field::Artist => "t.artist",
        Field::AlbumArtist => "t.album_artist",
        Field::Album => "t.album",
        Field::Title => "t.title",
        Field::Tag => "t.id",
        Field::Genre => "t.genre",
        Field::Composer => "t.composer",
        Field::Year => "t.year",
        Field::Codec => "t.codec",
        Field::SampleRate => "t.sample_rate",
        Field::BitDepth => "t.bit_depth",
        Field::Lossless => "coalesce(t.lossless,0)",
        Field::Favourite => "(t.id IN (SELECT item_id FROM fav))",
        Field::PlayCount => "coalesce(s.plays,0)",
        Field::LastPlayed => "s.last_played",
        Field::Skips => "coalesce(s.skips,0)",
        Field::DateAdded => "t.added_at",
    }
}

fn int(v: &Value, range: std::ops::RangeInclusive<i64>, message: &str) -> Result<i64, Error> {
    v.as_i64()
        .filter(|n| range.contains(n))
        .ok_or_else(|| invalid(message))
}

const YEAR: &str = "Enter a year between 1000 and 2999.";
const COUNT: &str = "Enter a number between 0 and 100,000.";
const AGO: &str = "Enter a number of days, weeks or months.";

fn ago(v: &Value) -> Result<i64, Error> {
    let amount = v
        .get("amount")
        .and_then(Value::as_i64)
        .filter(|n| (1..=1000).contains(n));
    let unit = match v.get("unit").and_then(Value::as_str) {
        Some("days") => Some(DAY_MS),
        Some("weeks") => Some(7 * DAY_MS),
        Some("months") => Some(30 * DAY_MS),
        _ => None,
    };
    match (amount, unit) {
        (Some(a), Some(u)) => Ok(a * u),
        _ => Err(invalid(AGO)),
    }
}

fn check(rule: &Rule) -> Result<Cond, Error> {
    use Field as F;
    use Op as O;
    let col = column(rule.field);
    let unsupported = || invalid("That rule isn't supported.");
    let v = &rule.value;
    Ok(match (rule.field, rule.op) {
        (
            F::Artist | F::AlbumArtist | F::Album | F::Title | F::Genre | F::Composer,
            O::Is | O::IsNot | O::Contains | O::NotContains,
        ) => {
            let text = v
                .as_str()
                .map(str::trim)
                .filter(|t| !t.is_empty() && t.encode_utf16().count() <= 200)
                .ok_or_else(|| invalid("Enter some text to match."))?;
            Cond::Text {
                col,
                op: rule.op,
                text: text.to_owned(),
            }
        }
        (F::Tag, O::Is | O::IsNot) => Cond::Tag {
            id: v
                .as_str()
                .filter(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
                .ok_or_else(|| invalid("Choose a tag."))?
                .to_owned(),
            on: rule.op == O::Is,
        },
        (F::Codec, O::Is | O::IsNot) => {
            let text = v
                .as_str()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or_else(|| invalid("Choose a codec."))?;
            Cond::Text {
                col,
                op: rule.op,
                text: text.to_owned(),
            }
        }
        (F::Year, O::Is | O::IsNot | O::Before | O::After) => Cond::Num {
            col,
            op: rule.op,
            a: int(v, 1000..=2999, YEAR)?,
            b: 0,
        },
        (F::Year, O::Between) => {
            let pair = v
                .as_array()
                .filter(|a| a.len() == 2)
                .ok_or_else(|| invalid(YEAR))?;
            let (a, b) = (
                int(&pair[0], 1000..=2999, YEAR)?,
                int(&pair[1], 1000..=2999, YEAR)?,
            );
            Cond::Num {
                col,
                op: O::Between,
                a: a.min(b),
                b: a.max(b),
            }
        }
        (F::SampleRate, O::Is | O::AtLeast | O::AtMost) => Cond::Num {
            col,
            op: rule.op,
            a: int(v, 1..=1_000_000, "Choose a sample rate.")?,
            b: 0,
        },
        (F::BitDepth, O::Is | O::AtLeast | O::AtMost) => {
            let bits = v
                .as_i64()
                .filter(|b| matches!(b, 16 | 24 | 32))
                .ok_or_else(|| invalid("Choose a bit depth."))?;
            Cond::Num {
                col,
                op: rule.op,
                a: bits,
                b: 0,
            }
        }
        (F::Lossless | F::Favourite, O::Is) => Cond::Bool {
            col,
            on: v.as_bool().ok_or_else(|| invalid("Choose Yes or No."))?,
        },
        (F::PlayCount, O::Is | O::AtLeast | O::AtMost) | (F::Skips, O::AtLeast | O::AtMost) => {
            Cond::Num {
                col,
                op: rule.op,
                a: int(v, 0..=100_000, COUNT)?,
                b: 0,
            }
        }
        (F::LastPlayed | F::DateAdded, O::InTheLast | O::NotInTheLast) => Cond::Since {
            col,
            within: rule.op == O::InTheLast,
            ago_ms: ago(v)?,
        },
        _ => return Err(unsupported()),
    })
}

/// # Errors
/// Returns the first problem as the message the editor shows.
pub(crate) fn validate(r: &SmartRules) -> Result<Vec<Cond>, Error> {
    if r.rules.is_empty() {
        return Err(invalid("Add at least one rule."));
    }
    if r.rules.len() > MAX_RULES {
        return Err(invalid("A smart playlist can have at most 20 rules."));
    }
    if r.limit.is_some_and(|l| l == 0 || l > MAX_TRACKS) {
        return Err(invalid("Enter a limit between 1 and 10,000 tracks."));
    }
    r.rules.iter().map(check).collect()
}

/// Starts `WITH s0 … SELECT t.id, t.duration_ms, t.artwork_id FROM listening_tracks t … WHERE `.
/// `s` has per-track `plays`, `plays30`, `plays90`, `last_played` and `skips` (90 days);
/// `fav` lists favourite track ids.
pub(crate) fn push_base(qb: &mut QueryBuilder<Sqlite>, owner: i64, now: i64) {
    qb.push("WITH listener(id) AS (SELECT ").push_bind(owner).push("), s0 AS (SELECT track_id, sum(counted) AS plays, sum(CASE WHEN counted=1 AND started_at>=");
    qb.push_bind(now - 30 * DAY_MS);
    qb.push(" THEN 1 ELSE 0 END) AS plays30, sum(CASE WHEN counted=1 AND started_at>=");
    qb.push_bind(now - 90 * DAY_MS);
    qb.push(" THEN 1 ELSE 0 END) AS plays90, max(CASE WHEN counted=1 THEN started_at END) AS last_played,");
    qb.push(" sum(CASE WHEN counted=0 AND started_at>=");
    qb.push_bind(now - 90 * DAY_MS);
    qb.push(" THEN 1 ELSE 0 END) AS skips FROM plays WHERE user_id=");
    qb.push_bind(owner);
    qb.push(" AND track_id IS NOT NULL GROUP BY track_id), fav AS (SELECT item_id FROM favourites WHERE user_id=");
    qb.push_bind(owner);
    qb.push(" AND kind='track' AND item_id IS NOT NULL)");
    qb.push(" SELECT t.id, t.duration_ms, t.artwork_id FROM listening_tracks t LEFT JOIN s0 s ON s.track_id=t.id WHERE ");
}

fn push_cond(qb: &mut QueryBuilder<Sqlite>, c: &Cond, now: i64) {
    match c {
        Cond::Tag { id, on } => {
            qb.push(if *on {"t.id IN ("}else{"t.id NOT IN ("})
                .push("SELECT m.track_id FROM personal_tag_tracks m JOIN personal_tags g ON g.id=m.tag_id WHERE g.user_id=(SELECT id FROM listener) AND g.id=")
                .push_bind(id.clone()).push(")");
        }
        Cond::Text { col, op, text } => {
            let lowered = format!("lower(coalesce({col},''))");
            match op {
                Op::Contains | Op::NotContains => {
                    qb.push(format!("instr({lowered}, lower("));
                    qb.push_bind(text.clone());
                    qb.push(if *op == Op::Contains {
                        ")) > 0"
                    } else {
                        ")) = 0"
                    });
                }
                _ => {
                    qb.push(format!(
                        "{lowered} {} lower(",
                        if *op == Op::Is { "=" } else { "<>" }
                    ));
                    qb.push_bind(text.clone());
                    qb.push(")");
                }
            }
        }
        Cond::Num { col, op, a, b } => {
            match op {
                Op::IsNot => qb.push(format!("coalesce({col},-1) <> ")),
                Op::Before => qb.push(format!("{col} < ")),
                Op::After => qb.push(format!("{col} > ")),
                Op::AtLeast => qb.push(format!("{col} >= ")),
                Op::AtMost => qb.push(format!("{col} <= ")),
                Op::Between => qb.push(format!("{col} BETWEEN ")),
                _ => qb.push(format!("{col} = ")),
            };
            qb.push_bind(*a);
            if *op == Op::Between {
                qb.push(" AND ");
                qb.push_bind(*b);
            }
        }
        Cond::Bool { col, on } => {
            qb.push(format!("{col} = "));
            qb.push_bind(i64::from(*on));
        }
        Cond::Since {
            col,
            within,
            ago_ms,
        } => {
            if *within {
                qb.push(format!("{col} >= "));
            } else {
                qb.push(format!("({col} IS NULL OR {col} < "));
            }
            qb.push_bind(now - ago_ms);
            if !within {
                qb.push(")");
            }
        }
    }
}

pub(crate) fn push_conds(qb: &mut QueryBuilder<Sqlite>, conds: &[Cond], m: Match, now: i64) {
    qb.push("(");
    for (i, c) in conds.iter().enumerate() {
        if i > 0 {
            qb.push(if m == Match::All { " AND " } else { " OR " });
        }
        qb.push("(");
        push_cond(qb, c, now);
        qb.push(")");
    }
    qb.push(")");
}

/// A pseudo-random order that is stable for a day (SQLite has no XOR: a^b = (a|b)-(a&b)).
pub(crate) fn push_random(qb: &mut QueryBuilder<Sqlite>, seed: i64) {
    // Multiply by the signed equivalent of 2654435761 modulo 2^32.
    // The unsigned product can overflow SQLite's i64 and collapse a whole
    // day's sort keys to the same value.
    qb.push("(((((t.id | ");
    qb.push_bind(seed);
    qb.push(") - (t.id & ");
    qb.push_bind(seed);
    qb.push(")) & 4294967295) * -1640531535) & 4294967295)");
}

pub(crate) const TIE_BREAK: &str =
    ", t.album_artist COLLATE NOCASE, t.album COLLATE NOCASE, t.disc, t.number, t.id";

pub(crate) fn push_order(qb: &mut QueryBuilder<Sqlite>, sort: Sort, seed: i64) {
    qb.push(" ORDER BY ");
    match sort {
        Sort::Random => push_random(qb, seed),
        Sort::MostPlayed => {
            qb.push("coalesce(s.plays,0) DESC");
        }
        Sort::LeastPlayed => {
            qb.push("coalesce(s.plays,0) ASC");
        }
        Sort::RecentlyPlayed => {
            qb.push("s.last_played IS NULL, s.last_played DESC");
        }
        Sort::RecentlyAdded => {
            qb.push("t.added_at DESC");
        }
        Sort::Title => {
            qb.push("t.title COLLATE NOCASE");
        }
        Sort::Artist => {
            qb.push("t.artist COLLATE NOCASE");
        }
        Sort::Album => {
            qb.push("t.album COLLATE NOCASE");
        }
        Sort::Year => {
            qb.push("t.year IS NULL, t.year");
        }
    }
    qb.push(TIE_BREAK);
}

#[must_use]
pub(crate) fn daily_seed(now: i64) -> i64 {
    (now.div_euclid(DAY_MS).wrapping_mul(2_654_435_761)).rem_euclid(4_294_967_296)
}

/// A track in a list: id, duration and album artwork id.
pub(crate) type Row = (i64, i64, Option<i64>);

pub(crate) async fn check_tags(
    db: &mut SqliteConnection,
    owner: i64,
    r: &SmartRules,
) -> Result<(), Error> {
    for rule in &r.rules {
        if rule.field == Field::Tag {
            crate::personal::require_tag(db, owner, rule.value.as_str().unwrap_or_default())
                .await?;
        }
    }
    Ok(())
}
pub(crate) async fn tracks(
    db: &mut SqliteConnection,
    owner: i64,
    r: &SmartRules,
    now: i64,
) -> Result<Vec<Row>, Error> {
    let conds = validate(r)?;
    check_tags(db, owner, r).await?;
    let mut qb = QueryBuilder::new("");
    push_base(&mut qb, owner, now);
    push_conds(&mut qb, &conds, r.r#match, now);
    push_order(&mut qb, r.sort, daily_seed(now));
    if let Some(limit) = r.limit {
        qb.push(" LIMIT ");
        qb.push_bind(i64::from(limit));
    }
    Ok(qb.build_query_as::<Row>().fetch_all(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Track};
    use serde_json::json;

    fn rules(m: &str, list: serde_json::Value, sort: &str, limit: Option<u32>) -> SmartRules {
        let mut data = json!({"match": m, "sort": sort, "limit": limit});
        data["rules"] = list;
        serde_json::from_value(data).unwrap()
    }

    async fn titles(pool: &sqlx::SqlitePool, r: &SmartRules, now: i64) -> Vec<String> {
        let mut db = pool.acquire().await.unwrap();
        let rows = tracks(&mut db, 1, r, now).await.unwrap();
        let mut out = Vec::new();
        for (id, _, _) in rows {
            out.push(
                sqlx::query_scalar("SELECT title FROM tracks WHERE id=?")
                    .bind(id)
                    .fetch_one(&mut *db)
                    .await
                    .unwrap(),
            );
        }
        out
    }

    async fn library() -> sqlx::SqlitePool {
        let pool = testing::db().await;
        let mut jazz = Track::new(1, "Blue");
        jazz.genre = Some("Jazz");
        jazz.year = Some(1959);
        jazz.artist = "Miles";
        jazz.album_artist = "Miles";
        jazz.sample_rate = 96_000;
        jazz.bit_depth = Some(24);
        jazz.added_at = 10 * crate::DAY_MS;
        testing::add(&pool, &jazz).await;
        let mut rock = Track::new(2, "Loud");
        rock.genre = Some("Rock");
        rock.year = Some(1991);
        rock.codec = "mp3";
        rock.lossless = false;
        rock.bit_depth = None;
        rock.added_at = 95 * crate::DAY_MS;
        testing::add(&pool, &rock).await;
        let mut free = Track::new(3, "Free jazz");
        free.genre = Some("jazz fusion");
        free.year = Some(1975);
        free.added_at = 99 * crate::DAY_MS;
        testing::add(&pool, &free).await;
        pool
    }

    const NOW: i64 = 100 * crate::DAY_MS;

    #[tokio::test]
    async fn text_rules_ignore_case_and_any_or_all_combine() {
        let pool = library().await;
        let is = rules(
            "all",
            json!([{"field":"genre","op":"is","value":"jazz"}]),
            "title",
            None,
        );
        assert_eq!(titles(&pool, &is, NOW).await, ["Blue"]);
        let contains = rules(
            "all",
            json!([{"field":"genre","op":"contains","value":"JAZZ"}]),
            "title",
            None,
        );
        assert_eq!(titles(&pool, &contains, NOW).await, ["Blue", "Free jazz"]);
        let not = rules(
            "all",
            json!([{"field":"genre","op":"notContains","value":"jazz"}]),
            "title",
            None,
        );
        assert_eq!(titles(&pool, &not, NOW).await, ["Loud"]);
        let any = rules(
            "any",
            json!([
                {"field":"year","op":"before","value":1960},
                {"field":"codec","op":"is","value":"MP3"}
            ]),
            "title",
            None,
        );
        assert_eq!(titles(&pool, &any, NOW).await, ["Blue", "Loud"]);
        let all = rules(
            "all",
            json!([
                {"field":"lossless","op":"is","value":true},
                {"field":"year","op":"between","value":[1970, 1960]}
            ]),
            "title",
            None,
        );
        assert_eq!(titles(&pool, &all, NOW).await, Vec::<String>::new());
        let between = rules(
            "all",
            json!([{"field":"year","op":"between","value":[1950, 1980]}]),
            "year",
            Some(1),
        );
        assert_eq!(titles(&pool, &between, NOW).await, ["Blue"]);
    }

    #[tokio::test]
    async fn format_and_listening_rules() {
        let pool = library().await;
        let hires = rules(
            "all",
            json!([
                {"field":"sampleRate","op":"atLeast","value":88200},
                {"field":"bitDepth","op":"is","value":24}
            ]),
            "title",
            None,
        );
        assert_eq!(titles(&pool, &hires, NOW).await, ["Blue"]);
        testing::play(
            &pool,
            1,
            2,
            &[NOW - crate::DAY_MS, NOW - 2 * crate::DAY_MS],
            true,
        )
        .await;
        testing::play(&pool, 1, 3, &[NOW - 40 * crate::DAY_MS], true).await;
        testing::play(&pool, 1, 1, &[NOW - crate::DAY_MS; 1], false).await;
        sqlx::query(
            "INSERT INTO favourites SELECT 1,'track',id,key,1 FROM listening_tracks WHERE id=3",
        )
        .execute(&pool)
        .await
        .unwrap();
        let played = rules(
            "all",
            json!([{"field":"playCount","op":"atLeast","value":1}]),
            "mostPlayed",
            None,
        );
        assert_eq!(titles(&pool, &played, NOW).await, ["Loud", "Free jazz"]);
        let recent = rules(
            "all",
            json!([{"field":"lastPlayed","op":"inTheLast","value":{"amount":1,"unit":"weeks"}}]),
            "title",
            None,
        );
        assert_eq!(titles(&pool, &recent, NOW).await, ["Loud"]);
        let stale = rules(
            "all",
            json!([{"field":"lastPlayed","op":"notInTheLast","value":{"amount":1,"unit":"months"}}]),
            "title",
            None,
        );
        assert_eq!(
            titles(&pool, &stale, NOW).await,
            ["Blue", "Free jazz"],
            "never played counts as not recent"
        );
        let fav = rules(
            "all",
            json!([{"field":"favourite","op":"is","value":true}]),
            "title",
            None,
        );
        assert_eq!(titles(&pool, &fav, NOW).await, ["Free jazz"]);
        let skipped = rules(
            "all",
            json!([{"field":"skips","op":"atLeast","value":1}]),
            "title",
            None,
        );
        assert_eq!(titles(&pool, &skipped, NOW).await, ["Blue"]);
        let added = rules(
            "all",
            json!([{"field":"dateAdded","op":"inTheLast","value":{"amount":7,"unit":"days"}}]),
            "recentlyAdded",
            None,
        );
        assert_eq!(titles(&pool, &added, NOW).await, ["Free jazz", "Loud"]);
    }

    #[test]
    fn validation_messages() {
        let check = |list: serde_json::Value, limit: Option<u32>| match validate(&rules(
            "all", list, "random", limit,
        )) {
            Err(crate::Error::Invalid(m)) => m,
            other => panic!("expected an error, got {other:?}"),
        };
        assert_eq!(check(json!([]), None), "Add at least one rule.");
        let many: Vec<_> = (0..21)
            .map(|_| json!({"field":"title","op":"contains","value":"a"}))
            .collect();
        assert_eq!(
            check(json!(many), None),
            "A smart playlist can have at most 20 rules."
        );
        assert_eq!(
            check(json!([{"field":"title","op":"is","value":"a"}]), Some(0)),
            "Enter a limit between 1 and 10,000 tracks."
        );
        assert_eq!(
            check(json!([{"field":"title","op":"is","value":"  "}]), None),
            "Enter some text to match."
        );
        assert_eq!(
            check(json!([{"field":"year","op":"is","value":99}]), None),
            "Enter a year between 1000 and 2999."
        );
        assert_eq!(
            check(json!([{"field":"bitDepth","op":"is","value":20}]), None),
            "Choose a bit depth."
        );
        assert_eq!(
            check(json!([{"field":"lossless","op":"is","value":"yes"}]), None),
            "Choose Yes or No."
        );
        assert_eq!(
            check(
                json!([{"field":"playCount","op":"atLeast","value":-1}]),
                None
            ),
            "Enter a number between 0 and 100,000."
        );
        assert_eq!(
            check(
                json!([{"field":"lastPlayed","op":"inTheLast","value":{"amount":0,"unit":"days"}}]),
                None
            ),
            "Enter a number of days, weeks or months."
        );
        assert_eq!(
            check(json!([{"field":"title","op":"before","value":"a"}]), None),
            "That rule isn't supported."
        );
    }

    #[tokio::test]
    async fn high_daily_seeds_still_shuffle() {
        let pool = testing::db().await;
        let mut qb = QueryBuilder::new("WITH t(id) AS (VALUES(1),(2),(3)) SELECT COUNT(DISTINCT ");
        push_random(&mut qb, daily_seed(3 * DAY_MS));
        qb.push(") FROM t");
        assert_eq!(
            qb.build_query_scalar::<i64>()
                .fetch_one(&pool)
                .await
                .unwrap(),
            3
        );
    }

    #[test]
    fn the_daily_seed_changes_once_a_day() {
        assert_eq!(daily_seed(5), daily_seed(crate::DAY_MS - 1));
        assert_ne!(daily_seed(5), daily_seed(crate::DAY_MS + 5));
    }
}
