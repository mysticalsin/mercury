-- The record of actions. Rows are only added, and removed from the old end. It has no foreign keys:
-- it stays when a chat or a workspace is deleted.
CREATE TABLE action_record (
    person TEXT NOT NULL,
    seq INTEGER NOT NULL,
    at INTEGER NOT NULL,
    agent TEXT NOT NULL,
    model TEXT NOT NULL,
    kind TEXT NOT NULL,
    destination TEXT NOT NULL,
    arguments TEXT NOT NULL,
    decision TEXT NOT NULL,
    outcome TEXT NOT NULL,
    previous TEXT NOT NULL,
    chain TEXT NOT NULL,
    PRIMARY KEY(person, seq)
);
CREATE INDEX action_record_age ON action_record(person, at);
-- How many days each person keeps their record. 0 is forever.
CREATE TABLE action_record_keep (person TEXT PRIMARY KEY, days INTEGER NOT NULL);
-- The computer this database was last written on.
CREATE TABLE action_record_home (id INTEGER PRIMARY KEY CHECK(id = 1), computer TEXT NOT NULL);
