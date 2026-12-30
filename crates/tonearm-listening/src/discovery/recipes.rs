use super::{Error, Json, Recipe, Scope, SqliteConnection, Value, invalid, json};
use crate::radio::saved::{key, resolve};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Save {
    name: String,
    recipe: Recipe,
}

type Row = (String, String, Json<Recipe>, Json<Vec<String>>, i64);

async fn object(
    db: &mut SqliteConnection,
    scope: Scope,
    (id, name, Json(mut recipe), Json(keys), updated): Row,
) -> Result<Value, Error> {
    let mut available = keys.len() == recipe.sources.len();
    for (seed, key) in recipe.sources.iter_mut().zip(keys) {
        available &= resolve(db, scope, seed, &key).await?;
    }
    Ok(json!({"id":id,"name":name,"recipe":recipe,"available":available,"updatedAt":updated}))
}
pub(super) async fn list(db: &mut SqliteConnection, scope: Scope) -> Result<Value, Error> {
    let rows=sqlx::query_as::<_,Row>(
        "SELECT id,name,recipe,identities,updated_at FROM mix_recipes WHERE user_id=? ORDER BY updated_at DESC,id",
    )
    .bind(scope.owner())
    .fetch_all(&mut *db)
    .await?;
    let mut out = vec![];
    for row in rows {
        out.push(object(db, scope, row).await?);
    }
    Ok(Value::Array(out))
}
pub(super) async fn get(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<Value, Error> {
    let row = sqlx::query_as::<_, Row>(
        "SELECT id,name,recipe,identities,updated_at FROM mix_recipes WHERE user_id=? AND id=?",
    )
    .bind(scope.owner())
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(Error::NotFound("recipe"))?;
    object(db, scope, row).await
}
pub(super) async fn save(
    db: &mut SqliteConnection,
    scope: Scope,
    id: Option<String>,
    save: Save,
    now: i64,
) -> Result<Value, Error> {
    let name = save.name.trim();
    if !(1..=200).contains(&name.chars().count()) {
        return Err(invalid("Enter a recipe name of 1–200 characters."));
    }
    let recipe = save.recipe;
    recipe.validate(scope)?;
    let mut keys = vec![];
    for seed in &recipe.sources {
        keys.push(
            key(db, scope, seed)
                .await?
                .ok_or(Error::NotFound("mix source"))?,
        );
    }
    let id = if let Some(id) = id {
        let changed=sqlx::query(
            "UPDATE mix_recipes SET name=?,recipe=?,identities=?,updated_at=max(updated_at+1,?) WHERE user_id=? AND id=?",
        )
        .bind(name)
        .bind(Json(recipe))
        .bind(Json(keys))
        .bind(now)
        .bind(scope.owner())
        .bind(&id)
        .execute(&mut *db).await?;
        if changed.rows_affected() == 0 {
            return Err(Error::NotFound("recipe"));
        }
        id
    } else {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let changed=sqlx::query(
            "INSERT INTO mix_recipes(id,user_id,name,recipe,identities,updated_at)
             SELECT ?1,?2,?3,?4,?5,?6 WHERE (SELECT count(*) FROM mix_recipes WHERE user_id=?2)<100",
        )
        .bind(&id)
        .bind(scope.owner())
        .bind(name)
        .bind(Json(recipe))
        .bind(Json(keys))
        .bind(now)
        .execute(&mut *db).await?;
        if changed.rows_affected() == 0 {
            return Err(invalid("You can save up to 100 recipes."));
        }
        id
    };
    get(db, scope, &id).await
}
pub(super) async fn delete(db: &mut SqliteConnection, scope: Scope, id: &str) -> Result<(), Error> {
    if sqlx::query("DELETE FROM mix_recipes WHERE user_id=? AND id=?")
        .bind(scope.owner())
        .bind(id)
        .execute(db)
        .await?
        .rows_affected()
        == 0
    {
        return Err(Error::NotFound("recipe"));
    }
    Ok(())
}
