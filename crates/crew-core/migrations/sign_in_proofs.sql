-- When a session last proved who the person is, after the sign-in that made it. It never makes the
-- session last longer: that still counts from `sessions.created`.
CREATE TABLE session_proofs (
    session TEXT PRIMARY KEY,
    at INTEGER NOT NULL
);
CREATE TRIGGER session_proof_ends AFTER DELETE ON sessions
BEGIN
    DELETE FROM session_proofs WHERE session=OLD.id;
END;
