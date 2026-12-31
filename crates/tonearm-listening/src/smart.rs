use serde_json::{Value, json};
use sqlx::SqliteConnection;

use crate::rules::{self, Row, SmartRules};
use crate::{Error, Scope, SmartInput, invalid};

pub(crate) const MAX_SMART: i64 = 200;

fn valid_name(name: &str) -> Result<String, Error> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(invalid("Enter a name for this smart playlist."));
    }
    Ok(name.to_owned())
}

type SmartRow = (String, String, String, i64, i64);

async fn row(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<SmartRow, Error> {
    sqlx::query_as(
        "SELECT id,name,rules,created_at,updated_at FROM smart_playlists WHERE id=? AND user_id=?",
    )
    .bind(id)
    .bind(scope.owner())
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotFound("smart playlist"))
}

fn to_json((id, name, rules, created_at, updated_at): SmartRow) -> Result<Value, Error> {
    Ok(json!({
        "id": id,
        "name": name,
        "rules": serde_json::from_str::<Value>(&rules)?,
        "createdAt": created_at,
        "updatedAt": updated_at,
    }))
}

pub(crate) async fn get(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<Value, Error> {
    to_json(row(db, scope, id).await?)
}

/// The stored rules and name of one smart playlist, for its track list.
pub(crate) async fn stored(
    db: &mut SqliteConnection,
    scope: Scope,
    id: &str,
) -> Result<(String, SmartRules), Error> {
    let (_, name, rules, _, _) = row(db, scope, id).await?;
    Ok((name, serde_json::from_str(&rules)?))
}

pub(crate) async fn create(
    db: &mut SqliteConnection,
    scope: Scope,
    input: SmartInput,
    now: i64,
) -> Result<Value, Error> {
    let name = valid_name(&input.name)?;
    rules::validate(&input.rules)?;
    rules::check_tags(db, scope.owner(), &input.rules).await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM smart_playlists WHERE user_id=?")
        .bind(scope.owner())
        .fetch_one(&mut *db)
        .await?;
    if count >= MAX_SMART {
        return Err(invalid("You can have at most 200 smart playlists."));
    }
    let id: String = sqlx::query_scalar(
        "INSERT INTO smart_playlists(user_id,name,rules,created_at,updated_at) VALUES(?,?,?,?,?) RETURNING id",
    )
    .bind(scope.owner())
    .bind(name)
    .bind(serde_json::to_string(&input.rules)?)
    .bind(now)
    .bind(now)
    .fetch_one(&mut *db)
    .await?;
    get(db, scope, &id).await
}

pub(crate) async fn update(
    db: &mut SqliteConnection,
    scope: Scope,
    id: &str,
    input: SmartInput,
    now: i64,
) -> Result<Value, Error> {
    let name = valid_name(&input.name)?;
    rules::validate(&input.rules)?;
    rules::check_tags(db, scope.owner(), &input.rules).await?;
    row(db, scope, id).await?;
    sqlx::query(
        "UPDATE smart_playlists SET name=?, rules=?, updated_at=? WHERE id=? AND user_id=?",
    )
    .bind(name)
    .bind(serde_json::to_string(&input.rules)?)
    .bind(now)
    .bind(id)
    .bind(scope.owner())
    .execute(&mut *db)
    .await?;
    get(db, scope, id).await
}

pub(crate) async fn delete(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<(), Error> {
    let done = sqlx::query("DELETE FROM smart_playlists WHERE id=? AND user_id=?")
        .bind(id)
        .bind(scope.owner())
        .execute(db)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound("smart playlist"));
    }
    Ok(())
}

pub(crate) async fn preview(
    db: &mut SqliteConnection,
    scope: Scope,
    r: &SmartRules,
    now: i64,
) -> Result<Value, Error> {
    let rows: Vec<Row> = rules::tracks(db, scope.owner(), r, now).await?;
    Ok(json!({
        "trackCount": rows.len(),
        "durationMs": rows.iter().map(|r| r.1).sum::<i64>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Track};
    use serde_json::json;

    fn input(name: &str) -> SmartInput {
        serde_json::from_value(json!({
            "name": name,
            "rules": {"match":"all","rules":[{"field":"title","op":"contains","value":"o"}],"sort":"title","limit":null}
        })).unwrap()
    }

    #[tokio::test]
    async fn create_edit_preview_and_delete() {
        let pool = testing::db().await;
        testing::add(&pool, &Track::new(1, "One")).await;
        testing::add(&pool, &Track::new(2, "Two")).await;
        testing::add(&pool, &Track::new(3, "Three")).await;
        let mut db = pool.acquire().await.unwrap();
        let me = Scope::Server(1);
        assert!(
            matches!(create(&mut db, me, input("  "), 1).await, Err(Error::Invalid(m)) if m == "Enter a name for this smart playlist.")
        );
        let made = create(&mut db, me, input("  With o  "), 1).await.unwrap();
        assert_eq!(made["name"], "With o");
        let id = made["id"].as_str().unwrap().to_owned();
        let preview = preview(&mut db, me, &input("x").rules, 1).await.unwrap();
        assert_eq!(preview, json!({"trackCount": 2, "durationMs": 400_000}));
        let edited = update(&mut db, me, &id, input("Renamed"), 2).await.unwrap();
        assert_eq!(edited["name"], "Renamed");
        assert_eq!(edited["updatedAt"], 2);
        assert_eq!(edited["createdAt"], 1);
        assert!(matches!(
            get(&mut db, Scope::Server(2), &id).await,
            Err(Error::NotFound("smart playlist"))
        ));
        delete(&mut db, me, &id).await.unwrap();
        assert!(matches!(
            delete(&mut db, me, &id).await,
            Err(Error::NotFound("smart playlist"))
        ));
    }

    #[tokio::test]
    async fn at_most_200() {
        let pool = testing::db().await;
        let mut db = pool.acquire().await.unwrap();
        for n in 0..200 {
            sqlx::query("INSERT INTO smart_playlists(user_id,name,rules,created_at,updated_at) VALUES(1,?,'{}',0,0)")
                .bind(format!("s{n}")).execute(&mut *db).await.unwrap();
        }
        let full = create(&mut db, Scope::Server(1), input("One more"), 1).await;
        assert!(
            matches!(full, Err(Error::Invalid(m)) if m == "You can have at most 200 smart playlists.")
        );
    }
}
