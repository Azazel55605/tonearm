use super::{Db, Error, Json, Scope, Value, json};

pub(super) async fn access(db: &mut Db, user: i64, id: &str) -> Result<(i64, i64, String), Error> {
    sqlx::query_as(
        "SELECT p.user_id,p.updated_at,a.role FROM playlists p JOIN playlist_access a
      ON p.id=a.playlist_id WHERE p.id=? AND a.user_id=?",
    )
    .bind(id)
    .bind(user)
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotFound("playlist"))
}

pub(super) async fn folders(db: &mut Db, user: i64) -> Result<Value, Error> {
    let rows: Vec<(String, String, Json<Vec<String>>)> = sqlx::query_as(
        "SELECT f.id,f.name,(SELECT json_group_array(l.playlist_id) FROM playlist_locations l
         JOIN playlist_access a ON a.playlist_id=l.playlist_id AND a.user_id=l.user_id
         WHERE l.folder_id=f.id AND l.user_id=f.user_id)
         FROM playlist_folders f WHERE f.user_id=? ORDER BY f.name",
    )
    .bind(user)
    .fetch_all(db)
    .await?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(id, name, ids)| json!({"id":id,"name":name,"playlists":ids}))
            .collect(),
    ))
}

pub(super) async fn place(
    db: &mut Db,
    user: i64,
    id: &str,
    folder: Option<&str>,
) -> Result<(), Error> {
    access(db, user, id).await?;
    if let Some(folder) = folder {
        let changed = sqlx::query(
            "INSERT INTO playlist_locations(user_id,playlist_id,folder_id)
            SELECT user_id,?,id FROM playlist_folders WHERE id=? AND user_id=?
            ON CONFLICT(user_id,playlist_id) DO UPDATE SET folder_id=excluded.folder_id",
        )
        .bind(id)
        .bind(folder)
        .bind(user)
        .execute(db)
        .await?;
        if changed.rows_affected() == 0 {
            return Err(Error::NotFound("folder"));
        }
    } else {
        sqlx::query("DELETE FROM playlist_locations WHERE user_id=? AND playlist_id=?")
            .bind(user)
            .bind(id)
            .execute(db)
            .await?;
    }
    Ok(())
}

pub(super) async fn history(
    db: &mut Db,
    user: i64,
    id: &str,
    before: Option<i64>,
) -> Result<Value, Error> {
    let (_, current, role) = access(db, user, id).await?;
    let mut rows: Vec<Json<Value>>=sqlx::query_scalar(
        "SELECT json_object('version',version,'author',nullif(author,''),'operation',operation,'name',name,
        'description',description,'trackCount',json_array_length(entries)) FROM playlist_versions
        WHERE playlist_id=? AND version<? ORDER BY version DESC LIMIT 51")
        .bind(id).bind(before.unwrap_or(i64::MAX)).fetch_all(db).await?;
    let more = rows.len() > 50;
    rows.truncate(50);
    let next = rows.last().filter(|_| more).map(|r| &r.0["version"]);
    Ok(json!({"updatedAt":current,"canRestore":role!="viewer","versions":rows,"next":next}))
}

pub(super) async fn preview(
    db: &mut Db,
    scope: Scope,
    id: &str,
    version: i64,
) -> Result<Value, Error> {
    let (_, current, _) = access(db, scope.owner(), id).await?;
    let (name, description): (String, String) = sqlx::query_as(
        "SELECT name,description FROM playlist_versions WHERE playlist_id=? AND version=?",
    )
    .bind(id)
    .bind(version)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::NotFound("version"))?;
    let entries:Vec<Json<Value>>=sqlx::query_scalar(
        "SELECT json_object('entryId',e.id,'trackId',t.id*?,'title',coalesce(t.title,e.title),
        'artist',coalesce(t.artist,e.artist)) FROM playlist_versions v JOIN json_each(v.entries) j
        JOIN playlist_archive e ON e.id=j.value AND e.playlist_id=v.playlist_id
        LEFT JOIN playlist_tracks p ON p.file_path=e.file_path AND p.start_ms=e.start_ms
        LEFT JOIN listening_tracks t ON t.id=p.id WHERE v.playlist_id=? AND v.version=? ORDER BY j.key")
        .bind(scope.public(1)).bind(id).bind(version).fetch_all(db).await?;
    Ok(
        json!({"updatedAt":current,"version":version,"name":name,"description":description,"entries":entries}),
    )
}

/// Restore membership in the playlist, never its sharing policy or someone's private folders.
pub(super) async fn restore(
    db: &mut Db,
    user: i64,
    id: &str,
    version: i64,
    expected: i64,
) -> Result<Value, Error> {
    let (owner, current, role) = access(db, user, id).await?;
    if !matches!(role.as_str(), "owner" | "editor") {
        return Err(Error::Forbidden);
    }
    if current != expected {
        return Err(Error::Conflict);
    }
    let next = tonearm_playlists::next_version(db, owner).await?;
    let changed=sqlx::query("UPDATE playlists SET (name,description,updated_at)=(SELECT name,description,?1 FROM playlist_versions WHERE playlist_id=?2 AND version=?3)
        WHERE id=?2 AND EXISTS(SELECT 1 FROM playlist_versions WHERE playlist_id=?2 AND version=?3)")
        .bind(next).bind(id).bind(version).execute(&mut *db).await?;
    if changed.rows_affected() == 0 {
        return Err(Error::NotFound("version"));
    }
    sqlx::query("DELETE FROM playlist_entries WHERE playlist_id=?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO playlist_entries(id,playlist_id,position,track_id,last_track_id,file_path,start_ms,added_at)
      SELECT e.id,e.playlist_id,j.key,t.id,coalesce(t.id,e.last_track_id),e.file_path,e.start_ms,e.added_at
      FROM playlist_versions v JOIN json_each(v.entries) j JOIN playlist_archive e ON e.id=j.value AND e.playlist_id=v.playlist_id
      LEFT JOIN playlist_tracks t ON t.file_path=e.file_path AND t.start_ms=e.start_ms
      WHERE v.playlist_id=? AND v.version=?").bind(id).bind(version).execute(&mut *db).await?;
    tonearm_playlists::record_version(db, id, user, "restore").await?;
    Ok(json!({"updatedAt":next}))
}
