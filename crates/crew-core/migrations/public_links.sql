-- The two addresses of a server that are asked without a sign-in. A Mac on its own writes none of
-- these rows.
CREATE TABLE public_allowed (
    workspace TEXT PRIMARY KEY REFERENCES workspaces ON DELETE CASCADE,
    hooks INTEGER NOT NULL DEFAULT 0,
    pages INTEGER NOT NULL DEFAULT 0
);
-- A web address that starts a schedule. No key is kept: it is made again from the server's secret
-- and `nonce`, so a new nonce ends the old key.
CREATE TABLE outside_hooks (
    id TEXT PRIMARY KEY,
    schedule TEXT NOT NULL UNIQUE,
    workspace TEXT NOT NULL,
    owner TEXT NOT NULL,
    nonce TEXT NOT NULL,
    made INTEGER NOT NULL
);
-- The messages of the last hour: each is taken once, and only so many.
CREATE TABLE outside_seen (
    hook TEXT NOT NULL,
    signature TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (hook, signature)
);
-- A published page, as the closed document it was when it was published.
CREATE TABLE public_pages (
    token TEXT PRIMARY KEY,
    page TEXT NOT NULL,
    workspace TEXT NOT NULL,
    owner TEXT NOT NULL,
    title TEXT NOT NULL,
    document TEXT NOT NULL,
    made INTEGER NOT NULL,
    until INTEGER NOT NULL
);
CREATE TRIGGER outside_hook_seen_ends AFTER DELETE ON outside_hooks
BEGIN
    DELETE FROM outside_seen WHERE hook=OLD.id;
END;
CREATE TRIGGER outside_links_end_with_their_entry AFTER DELETE ON entries
BEGIN
    DELETE FROM outside_hooks WHERE schedule=OLD.id;
    DELETE FROM public_pages WHERE page=OLD.id;
END;
-- Somebody who leaves takes their links with them, also if they are invited again.
CREATE TRIGGER outside_links_end_with_their_member AFTER DELETE ON members
BEGIN
    DELETE FROM outside_hooks WHERE workspace=OLD.workspace AND owner=OLD.address;
    DELETE FROM public_pages WHERE workspace=OLD.workspace AND owner=OLD.address;
END;
CREATE TRIGGER outside_links_end_when_switched_off AFTER INSERT ON credentials WHEN NEW.disabled=1
BEGIN
    DELETE FROM outside_hooks WHERE owner IN (SELECT address FROM accounts WHERE instance=NEW.account);
    DELETE FROM public_pages WHERE owner IN (SELECT address FROM accounts WHERE instance=NEW.account);
END;
CREATE TRIGGER outside_links_end_when_switched_off_again AFTER UPDATE OF disabled ON credentials WHEN NEW.disabled=1
BEGIN
    DELETE FROM outside_hooks WHERE owner IN (SELECT address FROM accounts WHERE instance=NEW.account);
    DELETE FROM public_pages WHERE owner IN (SELECT address FROM accounts WHERE instance=NEW.account);
END;
