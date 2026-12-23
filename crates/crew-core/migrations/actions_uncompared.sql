-- The first row added while the Keychain could not be read. A difference found from there on is a
-- question for the person and no sign of tampering.
CREATE TABLE action_record_uncompared (person TEXT PRIMARY KEY, seq INTEGER NOT NULL);
