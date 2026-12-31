use super::{Db, Error, Item, Json, Scope, Value, invalid, json, lists, name};
use crate::rules::{Field, SmartRules};

async fn key(db: &mut Db, scope: Scope, item: &Item) -> Result<(&'static str, String), Error> {
    let (kind, id, sql) = match item {
        Item::Track { id } => ("track", *id, "SELECT key FROM listening_tracks WHERE id=?"),
        Item::Album { id } => ("album", *id, "SELECT key FROM listening_albums WHERE id=?"),
        Item::Playlist { id } => {
            lists::access(db, scope.owner(), id).await?;
            return Ok(("playlist", id.clone()));
        }
    };
    let id = scope.private(id).ok_or(Error::NotFound(kind))?;
    Ok((
        kind,
        sqlx::query_scalar(sql)
            .bind(id)
            .fetch_optional(db)
            .await?
            .ok_or(Error::NotFound(kind))?,
    ))
}

pub(super) async fn tags(db: &mut Db, scope: Scope, item: Option<&Item>) -> Result<Value, Error> {
    let (kind, key) = if let Some(item) = item {
        key(db, scope, item).await?
    } else {
        ("", String::new())
    };
    let tags: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT id,name,EXISTS(SELECT 1 FROM tag_items WHERE tag_id=g.id AND kind=? AND item_key=?)
         FROM personal_tags g WHERE user_id=? ORDER BY name",
    )
    .bind(kind)
    .bind(key)
    .bind(scope.owner())
    .fetch_all(db)
    .await?;
    Ok(Value::Array(
        tags.into_iter()
            .map(|(id, name, on)| json!({"id":id,"name":name,"on":on}))
            .collect(),
    ))
}

pub(crate) async fn require_tag(db: &mut Db, user: i64, tag: &str) -> Result<(), Error> {
    sqlx::query("SELECT 1 FROM personal_tags WHERE user_id=? AND id=?")
        .bind(user)
        .bind(tag)
        .fetch_optional(db)
        .await?
        .ok_or(Error::NotFound("tag"))?;
    Ok(())
}

pub(super) async fn assign(
    db: &mut Db,
    scope: Scope,
    item: &Item,
    tag: &str,
    on: bool,
) -> Result<(), Error> {
    require_tag(db, scope.owner(), tag).await?;
    let (kind, key) = key(db, scope, item).await?;
    sqlx::query(if on {
        "INSERT OR IGNORE INTO tag_items(tag_id,kind,item_key) VALUES(?,?,?)"
    } else {
        "DELETE FROM tag_items WHERE tag_id=? AND kind=? AND item_key=?"
    })
    .bind(tag)
    .bind(kind)
    .bind(key)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) async fn remove(
    db: &mut Db,
    user: i64,
    id: &str,
    into: Option<&str>,
    now: i64,
) -> Result<(), Error> {
    require_tag(db, user, id).await?;
    if let Some(to) = into {
        if to == id {
            return Err(invalid("Choose a different tag."));
        }
        require_tag(db, user, to).await?;
        sqlx::query(
            "INSERT OR IGNORE INTO tag_items SELECT ?,kind,item_key FROM tag_items WHERE tag_id=?",
        )
        .bind(to)
        .bind(id)
        .execute(&mut *db)
        .await?;
    }
    let playlists: Vec<(String, Json<SmartRules>)> =
        sqlx::query_as("SELECT id,rules FROM smart_playlists WHERE user_id=? AND instr(rules,?)>0")
            .bind(user)
            .bind(id)
            .fetch_all(&mut *db)
            .await?;
    for (playlist, Json(mut rules)) in playlists {
        let mut changed = false;
        for rule in &mut rules.rules {
            if rule.field == Field::Tag && rule.value == id {
                let target = into.ok_or_else(|| {
                    invalid(
                        "This tag is used in a smart playlist. Merge it or edit the rules first.",
                    )
                })?;
                rule.value = json!(target);
                changed = true;
            }
        }
        if changed {
            sqlx::query("UPDATE smart_playlists SET rules=?,updated_at=max(updated_at+1,?) WHERE id=? AND user_id=?")
                .bind(Json(rules)).bind(now).bind(playlist).bind(user).execute(&mut *db).await?;
        }
    }
    sqlx::query("DELETE FROM personal_tags WHERE user_id=? AND id=?")
        .bind(user)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

async fn note_key(db: &mut Db, scope: Scope, item: &Item) -> Result<(&'static str, String), Error> {
    if matches!(item, Item::Playlist { .. }) {
        return Err(invalid("Choose a track or album."));
    }
    key(db, scope, item).await
}

pub(super) async fn notes(db: &mut Db, scope: Scope, item: &Item) -> Result<Value, Error> {
    let (kind, key) = note_key(db, scope, item).await?;
    let rows: Vec<(String, String, i64, bool, bool)> = sqlx::query_as(
        "SELECT a.name,n.body,n.updated_at,n.published,n.user_id=?1
        FROM personal_notes n JOIN personal_authors a ON a.id=n.user_id
        WHERE n.kind=?2 AND n.item_key=?3 AND (n.user_id=?1 OR n.published=1)
        ORDER BY n.user_id=?1 DESC,n.updated_at DESC",
    )
    .bind(scope.owner())
    .bind(kind)
    .bind(key)
    .fetch_all(db)
    .await?;
    Ok(Value::Array(rows.into_iter().map(|(author,text,at,published,mine)|json!({"author":author,"text":text,"updatedAt":at,"published":published,"mine":mine})).collect()))
}

pub(super) async fn save_note(
    db: &mut Db,
    scope: Scope,
    item: &Item,
    body: &str,
    published: bool,
    now: i64,
) -> Result<(), Error> {
    if published && scope == Scope::Device {
        return Err(invalid("Only server notes can be published."));
    }
    let (kind, key) = note_key(db, scope, item).await?;
    let body = body.trim();
    if body.chars().count() > 5000 {
        return Err(invalid("A note can have at most 5,000 characters."));
    }
    if body.is_empty() {
        sqlx::query("DELETE FROM personal_notes WHERE user_id=? AND kind=? AND item_key=?")
            .bind(scope.owner())
            .bind(kind)
            .bind(key)
            .execute(db)
            .await?;
    } else {
        sqlx::query("INSERT INTO personal_notes(user_id,kind,item_key,body,published,updated_at) VALUES(?,?,?,?,?,?)
            ON CONFLICT(user_id,kind,item_key) DO UPDATE SET body=excluded.body,published=excluded.published,updated_at=excluded.updated_at")
            .bind(scope.owner()).bind(kind).bind(key).bind(body).bind(published).bind(now).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn bookmarks(db: &mut Db, scope: Scope, track: i64) -> Result<Value, Error> {
    let (_, key) = key(db, scope, &Item::Track { id: track }).await?;
    let rows:Vec<(String,String,i64)>=sqlx::query_as("SELECT id,name,position_ms FROM bookmarks WHERE user_id=? AND track_key=? ORDER BY position_ms,id")
        .bind(scope.owner()).bind(key).fetch_all(db).await?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(id, name, position)| json!({"id":id,"name":name,"positionMs":position}))
            .collect(),
    ))
}

pub(super) async fn save_mark(
    db: &mut Db,
    scope: Scope,
    track: i64,
    id: Option<&str>,
    position: i64,
    text: &str,
) -> Result<Value, Error> {
    let name = name(text)?;
    let (key, duration): (String, i64) =
        sqlx::query_as("SELECT key,duration_ms FROM listening_tracks WHERE id=?")
            .bind(scope.private(track))
            .fetch_optional(&mut *db)
            .await?
            .ok_or(Error::NotFound("track"))?;
    if !(0..duration).contains(&position) {
        return Err(invalid("Choose a position within the track."));
    }
    let id: String = if let Some(id) = id {
        sqlx::query_scalar("UPDATE bookmarks SET name=?,position_ms=? WHERE user_id=? AND track_key=? AND id=? RETURNING id")
            .bind(name).bind(position).bind(scope.owner()).bind(key).bind(id).fetch_optional(db).await?.ok_or(Error::NotFound("bookmark"))?
    } else {
        sqlx::query_scalar("INSERT INTO bookmarks(name,position_ms,user_id,track_key) VALUES(?,?,?,?) RETURNING id")
            .bind(name).bind(position).bind(scope.owner()).bind(key).fetch_one(db).await?
    };
    Ok(json!({"id":id,"name":name,"positionMs":position}))
}
/// Direct assignments for the tag detail screen. Smart rules additionally
/// expand the matching albums and playlists to the tracks they contain.
pub(super) async fn tagged(db: &mut Db, scope: Scope, tag: &str) -> Result<Value, Error> {
    require_tag(db, scope.owner(), tag).await?;
    let tracks: Vec<i64> = sqlx::query_scalar(
        "SELECT t.id*? FROM listening_tracks t
        JOIN tag_items i ON i.item_key=t.key WHERE i.tag_id=? AND i.kind='track' ORDER BY t.id",
    )
    .bind(scope.public(1))
    .bind(tag)
    .fetch_all(&mut *db)
    .await?;
    let albums: Vec<i64> = sqlx::query_scalar(
        "SELECT a.id*? FROM listening_albums a
        JOIN tag_items i ON i.item_key=a.key WHERE i.tag_id=? AND i.kind='album' ORDER BY a.id",
    )
    .bind(scope.public(1))
    .bind(tag)
    .fetch_all(&mut *db)
    .await?;
    let playlists:Vec<String>=sqlx::query_scalar("SELECT a.playlist_id FROM playlist_access a
        JOIN tag_items i ON i.item_key=a.playlist_id WHERE i.tag_id=? AND i.kind='playlist' AND a.user_id=? ORDER BY a.playlist_id")
        .bind(tag).bind(scope.owner()).fetch_all(db).await?;
    Ok(json!({"tracks":tracks,"albums":albums,"playlists":playlists}))
}
