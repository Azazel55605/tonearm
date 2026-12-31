use super::{Catalog, Db, Error, Json, Scope, Value, invalid, json};

pub(super) async fn sources(
    db: &mut Db,
    scope: Scope,
    roots: Option<Vec<i64>>,
) -> Result<(), Error> {
    let roots = if let Some(ids) = roots {
        let mut keys = Vec::new();
        for id in ids {
            keys.push(scope.private(id).ok_or(Error::NotFound("source"))?);
        }
        keys.sort_unstable();
        keys.dedup();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM personal_roots WHERE id IN (SELECT value FROM json_each(?))",
        )
        .bind(Json(&keys))
        .fetch_one(&mut *db)
        .await?;
        if usize::try_from(count).ok() != Some(keys.len()) {
            return Err(Error::NotFound("source"));
        }
        Some(Json(keys))
    } else {
        None
    };
    sqlx::query(
        "INSERT INTO inbox_settings(user_id,sources) VALUES(?,?)
        ON CONFLICT(user_id) DO UPDATE SET sources=excluded.sources",
    )
    .bind(scope.owner())
    .bind(roots)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn read(db: &mut Db, user: i64, through: i64) -> Result<(), Error> {
    if through < 0 {
        return Err(invalid("Invalid inbox position."));
    }
    sqlx::query(
        "INSERT INTO inbox_settings(user_id,read_through)
        VALUES(?,min(?,coalesce((SELECT max(id) FROM library_additions),0)))
        ON CONFLICT(user_id) DO UPDATE SET read_through=max(read_through,excluded.read_through)",
    )
    .bind(user)
    .bind(through)
    .execute(db)
    .await?;
    Ok(())
}

// The cursor is an insertion id. Re-adding a known path only relinks it.
// Group in 15-minute windows across all selected sources to keep pages disjoint.
macro_rules! arrivals { ($start:literal,$end:literal) => {concat!($start," FROM library_additions a JOIN personal_files f ON a.track_id=f.id
    LEFT JOIN inbox_settings i ON i.user_id=?1
    WHERE a.added_at>0 AND (i.sources IS NULL OR f.root IN (SELECT value FROM json_each(i.sources)))",$end)};}

pub(super) async fn list(db: &mut Db, scope: Scope, before: Option<i64>) -> Result<Value, Error> {
    let user = scope.owner();
    let (selected, read): (Option<Json<Vec<i64>>>, i64) =
        sqlx::query_as("SELECT sources,read_through FROM inbox_settings WHERE user_id=?")
            .bind(user)
            .fetch_optional(&mut *db)
            .await?
            .unwrap_or_default();
    let sources: Vec<(i64, String)> =
        sqlx::query_as("SELECT id,name FROM personal_roots ORDER BY name")
            .fetch_all(&mut *db)
            .await?;
    let sources: Vec<_> = sources
        .into_iter()
        .map(|(id, name)| {
            let name = name
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default();
            json!({"id":scope.public(id),"name":name})
        })
        .collect();
    let selected = selected.map(|ids| ids.iter().map(|&id| scope.public(id)).collect::<Vec<_>>());
    let unread: i64 = sqlx::query_scalar(arrivals!("SELECT count(*)", " AND a.id>?2"))
        .bind(user)
        .bind(read)
        .fetch_one(&mut *db)
        .await?;
    let mut groups: Vec<(i64, i64, i64, i64, i64)> = sqlx::query_as(arrivals!(
        "SELECT min(a.id),max(a.id),max(a.added_at),count(*),sum(a.id>?3)
       ",
        " AND a.id<?2 GROUP BY a.added_at/900000 ORDER BY max(a.id) DESC LIMIT 31"
    ))
    .bind(user)
    .bind(before.unwrap_or(i64::MAX))
    .bind(read)
    .fetch_all(db)
    .await?;
    let more = groups.len() > 30;
    groups.truncate(30);
    let next = groups.last().filter(|_| more).map(|g| g.0);
    let entries: Vec<_> = groups
        .into_iter()
        .map(|(first, last, added, count, unread)| {
            json!({
                "first":first,"last":last,"addedAt":added,"trackCount":count,"unread":unread
            })
        })
        .collect();
    Ok(
        json!({"sources":sources,"roots":selected,"readThrough":read,"unread":unread,"entries":entries,"next":next}),
    )
}

pub(super) async fn tracks<C: Catalog>(
    db: &mut Db,
    scope: Scope,
    catalog: &C,
    first: i64,
    last: i64,
    offset: u32,
) -> Result<Value, Error> {
    let mut ids: Vec<i64> = sqlx::query_scalar(arrivals!(
        "SELECT a.track_id",
        " AND a.id BETWEEN ?2 AND ?3 ORDER BY a.id DESC LIMIT 101 OFFSET ?4"
    ))
    .bind(scope.owner())
    .bind(first)
    .bind(last)
    .bind(offset)
    .fetch_all(&mut *db)
    .await?;
    let more = ids.len() > 100;
    ids.truncate(100);
    let mut details = catalog.tracks(db, &ids).await?;
    let tracks: Vec<_> = ids.iter().filter_map(|id| details.remove(id)).collect();
    Ok(json!({"tracks":tracks,"next":more.then(||offset.saturating_add(100))}))
}
// The per-install notification cursor is independent of the user's server read state.
pub(super) async fn digest(db: &mut Db, user: i64, after: i64) -> Result<Value, Error> {
    let latest: i64 = sqlx::query_scalar("SELECT coalesce(max(id),0) FROM library_additions")
        .fetch_one(&mut *db)
        .await?;
    let count: i64 = sqlx::query_scalar(arrivals!(
        "SELECT count(*)",
        " AND a.id>?2 AND a.id>coalesce(i.read_through,0)"
    ))
    .bind(user)
    .bind(after)
    .fetch_one(db)
    .await?;
    Ok(json!({"latest":latest,"count":count}))
}
