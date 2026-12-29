-- A finished archive is stored in pieces, so that saving a large one never keeps other writes waiting.
CREATE TABLE export_parts (
    export TEXT NOT NULL REFERENCES personal_exports(id) ON DELETE CASCADE,
    part INTEGER NOT NULL,
    data BLOB NOT NULL,
    PRIMARY KEY (export, part)
);
-- Archives saved in one value are asked for again.
UPDATE personal_exports SET state='expired',archive=NULL WHERE state='ready';
