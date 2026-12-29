-- The first version of an entry that had its present audience. Earlier versions are not handed to
-- whoever takes it over. What existed before this table has a history of unknown audience.
CREATE TABLE shared_since (
    entry TEXT PRIMARY KEY REFERENCES entries ON DELETE CASCADE,
    version INTEGER NOT NULL
);
INSERT INTO shared_since SELECT id, version FROM entries;
CREATE TRIGGER audience_changed AFTER UPDATE OF scope ON entries WHEN old.scope <> new.scope
BEGIN
    INSERT OR REPLACE INTO shared_since VALUES (new.id, new.version);
END;
