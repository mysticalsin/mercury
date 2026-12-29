-- Keys for AI tools that a person made up to this moment no longer work. It stands here and not only in
-- the record of actions, because people choose how long that record is kept.
ALTER TABLE credentials ADD COLUMN keys_ended INTEGER NOT NULL DEFAULT 0;
