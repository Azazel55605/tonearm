-- An empty registry is entirely local. Enabling a source never links an account.
CREATE TABLE providers (
    provider TEXT PRIMARY KEY NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0, 1))
) STRICT;
INSERT INTO providers(provider) VALUES ('tunein'), ('tidal');

CREATE TABLE provider_accounts (
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL REFERENCES providers(provider) ON DELETE CASCADE,
    username TEXT,
    quality TEXT,
    -- Authenticated ciphertext, bound to this account and purpose.
    credentials BLOB,
    challenge BLOB,
    PRIMARY KEY (user_id, provider)
) STRICT;
