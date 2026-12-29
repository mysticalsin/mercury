-- Devices that may fetch the newest backup by themselves, so that a Mac can keep a copy while nobody
-- is there. The right hangs on one session: whatever ends the session ends it.
CREATE TABLE session_copies (
    session TEXT PRIMARY KEY,
    at INTEGER NOT NULL
);
CREATE TRIGGER session_copies_end AFTER DELETE ON sessions
BEGIN
    DELETE FROM session_copies WHERE session=OLD.id;
END;
