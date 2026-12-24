-- Signing in to a server. A Mac on its own writes none of these rows.
-- Everything hangs on accounts.instance, the id of one lifetime of an account, so that a new account
-- with the same address inherits nothing. No password, code or session key is stored: only hashes.
CREATE TABLE credentials (
    account TEXT PRIMARY KEY,
    -- How the password was hashed, so that this can be replaced later.
    method TEXT NOT NULL DEFAULT '',
    rounds INTEGER NOT NULL DEFAULT 0,
    salt BLOB,
    hash BLOB,
    disabled INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    hash BLOB NOT NULL,
    account TEXT NOT NULL,
    device TEXT NOT NULL,
    created INTEGER NOT NULL,
    used INTEGER NOT NULL
);
-- One-time links. An empty account is the link for the server's first owner.
CREATE TABLE join_codes (
    id TEXT PRIMARY KEY,
    hash BLOB NOT NULL,
    account TEXT NOT NULL,
    ends INTEGER NOT NULL
);
-- Short codes for connecting a Mac, each tied to the session that made it.
CREATE TABLE device_codes (
    id TEXT PRIMARY KEY,
    hash BLOB NOT NULL,
    account TEXT NOT NULL,
    session TEXT NOT NULL,
    ends INTEGER NOT NULL,
    tries INTEGER NOT NULL
);
CREATE TABLE server_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
-- Failed tries, by a hash of the typed address, of where the request came from, or of both.
CREATE TABLE sign_in_waits (
    subject BLOB PRIMARY KEY,
    -- A hash of the typed address when the count is about one account, otherwise empty.
    about BLOB NOT NULL,
    failures INTEGER NOT NULL,
    until INTEGER NOT NULL,
    at INTEGER NOT NULL
);
CREATE TRIGGER sign_in_forgets AFTER DELETE ON accounts
BEGIN
    DELETE FROM credentials WHERE account=OLD.instance;
    DELETE FROM sessions WHERE account=OLD.instance;
    DELETE FROM join_codes WHERE account=OLD.instance;
    DELETE FROM device_codes WHERE account=OLD.instance;
    DELETE FROM server_settings WHERE key='owner' AND value=OLD.instance;
END;
