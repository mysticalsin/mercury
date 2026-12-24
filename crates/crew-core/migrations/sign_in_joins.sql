-- The workspaces a link may join: those whose invitations were open when it was made. A link made
-- before this column accepts none, and its holder answers in the app.
ALTER TABLE join_codes ADD COLUMN joins TEXT NOT NULL DEFAULT '[]';
