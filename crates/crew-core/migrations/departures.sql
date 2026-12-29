-- People removed from a workspace. Their private entries stay closed until this is thirty days old.
CREATE TABLE departures (
    workspace TEXT NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    address TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (workspace, address)
);
