-- The changes to a member's private items. No window of anybody else has to load them.
ALTER TABLE members ADD COLUMN quiet INTEGER NOT NULL DEFAULT 0;
