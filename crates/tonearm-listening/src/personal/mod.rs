//! Account-scoped library tools shared by the server and device catalog.
mod exchange;
mod inbox;
mod lists;
mod marks;
pub(crate) use marks::require_tag;
mod search;

use crate::{Catalog, Error, Scope, invalid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{SqliteConnection as Db, types::Json};

pub const SCHEMA: &str = include_str!("schema.sql");

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Item {
    Track { id: i64 },
    Album { id: i64 },
    Playlist { id: String },
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    Folders,
    SaveFolder {
        id: Option<String>,
        name: String,
    },
    DeleteFolder {
        id: String,
    },
    MovePlaylist {
        playlist: String,
        folder: Option<String>,
    },
    PlaylistHistory {
        playlist: String,
        before: Option<i64>,
    },
    PlaylistVersion {
        playlist: String,
        version: i64,
    },
    RestorePlaylist {
        playlist: String,
        version: i64,
        expected_updated_at: i64,
    },
    ReviewImport {
        format: exchange::Format,
        text: String,
    },
    ExportPlaylist {
        playlist: String,
        format: exchange::Format,
    },
    Tagged {
        tag: String,
    },
    Tags {
        item: Option<Item>,
    },
    SaveTag {
        id: Option<String>,
        name: String,
    },
    DeleteTag {
        id: String,
    },
    MergeTags {
        from: String,
        into: String,
    },
    TagItem {
        item: Item,
        tag: String,
        on: bool,
    },
    Notes {
        item: Item,
    },
    SaveNote {
        item: Item,
        text: String,
        #[serde(default)]
        published: bool,
    },
    Bookmarks {
        track: i64,
    },
    SaveBookmark {
        track: i64,
        id: Option<String>,
        position_ms: i64,
        name: String,
    },
    DeleteBookmark {
        id: String,
    },
    Search {
        query: String,
        offset: Option<u32>,
        limit: Option<u32>,
    },
    Digest {
        after: i64,
    },
    Inbox {
        before: Option<i64>,
    },
    InboxTracks {
        first: i64,
        last: i64,
        offset: Option<u32>,
    },
    SetSources {
        roots: Option<Vec<i64>>,
    },
    MarkRead {
        through: i64,
    },
}

impl Action {
    pub(crate) fn writes(&self) -> bool {
        matches!(
            self,
            Self::SaveFolder { .. }
                | Self::DeleteFolder { .. }
                | Self::MovePlaylist { .. }
                | Self::RestorePlaylist { .. }
                | Self::SaveTag { .. }
                | Self::DeleteTag { .. }
                | Self::MergeTags { .. }
                | Self::TagItem { .. }
                | Self::SaveNote { .. }
                | Self::SaveBookmark { .. }
                | Self::DeleteBookmark { .. }
                | Self::SetSources { .. }
                | Self::MarkRead { .. }
        )
    }
}

fn name(s: &str) -> Result<&str, Error> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > 120 || s.chars().any(char::is_control) {
        return Err(invalid("Enter a name between 1 and 120 characters."));
    }
    Ok(s)
}

async fn save_label(
    db: &mut Db,
    user: i64,
    folder: bool,
    id: Option<String>,
    text: &str,
) -> Result<Value, Error> {
    let label = name(text)?;
    let query = match (folder, id.is_some()) {
        (true, true) => "UPDATE playlist_folders SET name=? WHERE user_id=? AND id=? RETURNING id",
        (false, true) => "UPDATE personal_tags SET name=? WHERE user_id=? AND id=? RETURNING id",
        (true, false) => "INSERT INTO playlist_folders(name,user_id) VALUES(?,?) RETURNING id",
        (false, false) => "INSERT INTO personal_tags(name,user_id) VALUES(?,?) RETURNING id",
    };
    let mut q = sqlx::query_scalar::<_, String>(query)
        .bind(label)
        .bind(user);
    if let Some(id) = id {
        q = q.bind(id);
    }
    let id = q
        .fetch_optional(db)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(d) if d.is_unique_violation() => {
                invalid("That name is already in use.")
            }
            _ => Error::Database(e),
        })?
        .ok_or(Error::NotFound(if folder { "folder" } else { "tag" }))?;
    Ok(json!({"id":id,"name":label}))
}

#[allow(clippy::too_many_lines)] // Exhaustive dispatch of the shared request contract.
pub(super) async fn run<C: Catalog>(
    db: &mut Db,
    scope: Scope,
    catalog: &C,
    action: Action,
    now: i64,
) -> Result<Option<Value>, Error> {
    use Action as A;
    let user = scope.owner();
    let result = match action {
        A::Folders => lists::folders(db, user).await?,
        A::SaveFolder { id, name } => save_label(db, user, true, id, &name).await?,
        A::DeleteFolder { id } => {
            sqlx::query("DELETE FROM playlist_folders WHERE id=? AND user_id=?")
                .bind(id)
                .bind(user)
                .execute(db)
                .await?;
            return Ok(None);
        }
        A::MovePlaylist { playlist, folder } => {
            lists::place(db, user, &playlist, folder.as_deref()).await?;
            return Ok(None);
        }
        A::PlaylistHistory { playlist, before } => {
            lists::history(db, user, &playlist, before).await?
        }
        A::PlaylistVersion { playlist, version } => {
            lists::preview(db, scope, &playlist, version).await?
        }
        A::RestorePlaylist {
            playlist,
            version,
            expected_updated_at,
        } => lists::restore(db, user, &playlist, version, expected_updated_at).await?,
        A::ReviewImport { format, text } => exchange::review(db, scope, format, &text).await?,
        A::ExportPlaylist { playlist, format } => {
            exchange::export(db, user, &playlist, format).await?
        }
        A::Tagged { tag } => marks::tagged(db, scope, &tag).await?,
        A::Tags { item } => marks::tags(db, scope, item.as_ref()).await?,
        A::SaveTag { id, name } => save_label(db, user, false, id, &name).await?,
        A::DeleteTag { id } => {
            marks::remove(db, user, &id, None, now).await?;
            return Ok(None);
        }
        A::MergeTags { from, into } => {
            marks::remove(db, user, &from, Some(&into), now).await?;
            return Ok(None);
        }
        A::TagItem { item, tag, on } => {
            marks::assign(db, scope, &item, &tag, on).await?;
            return Ok(None);
        }
        A::Notes { item } => marks::notes(db, scope, &item).await?,
        A::SaveNote {
            item,
            text,
            published,
        } => {
            marks::save_note(db, scope, &item, &text, published, now).await?;
            return Ok(None);
        }
        A::Bookmarks { track } => marks::bookmarks(db, scope, track).await?,
        A::SaveBookmark {
            track,
            id,
            position_ms,
            name,
        } => marks::save_mark(db, scope, track, id.as_deref(), position_ms, &name).await?,
        A::DeleteBookmark { id } => {
            sqlx::query("DELETE FROM bookmarks WHERE id=? AND user_id=?")
                .bind(id)
                .bind(user)
                .execute(db)
                .await?;
            return Ok(None);
        }
        A::Search {
            query,
            offset,
            limit,
        } => {
            search::find(
                db,
                scope,
                catalog,
                &query,
                offset.unwrap_or(0),
                limit.unwrap_or(50),
            )
            .await?
        }
        A::Digest { after } => inbox::digest(db, user, after).await?,
        A::Inbox { before } => inbox::list(db, scope, before).await?,
        A::InboxTracks {
            first,
            last,
            offset,
        } => inbox::tracks(db, scope, catalog, first, last, offset.unwrap_or(0)).await?,
        A::SetSources { roots } => {
            inbox::sources(db, scope, roots).await?;
            return Ok(None);
        }
        A::MarkRead { through } => {
            inbox::read(db, user, through).await?;
            return Ok(None);
        }
    };
    Ok(Some(result))
}

#[cfg(test)]
#[test]
fn shared_schema_matches_migration() {
    assert!(
        include_str!("../../../tonearm-server/migrations/20270105000000_personal.sql")
            .contains(SCHEMA)
    );
}
