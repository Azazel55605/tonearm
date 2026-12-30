CREATE TABLE IF NOT EXISTS mix_recipes (
    id TEXT PRIMARY KEY NOT NULL,
    user_id INTEGER NOT NULL,
    name TEXT NOT NULL,
    recipe TEXT NOT NULL CHECK(json_valid(recipe)),
    identities TEXT NOT NULL CHECK(json_valid(identities)),
    updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS mix_recipe_owner ON mix_recipes(user_id,updated_at DESC);
