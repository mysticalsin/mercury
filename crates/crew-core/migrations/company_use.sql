-- What a server has used, for its limits. A Mac on its own writes none of these rows. No text of
-- anybody is kept here: when, whose account, and either one started run or a number of tokens.
CREATE TABLE model_use (
    -- accounts.instance, or empty when a request was nobody's own.
    account TEXT NOT NULL,
    at INTEGER NOT NULL,
    runs INTEGER NOT NULL,
    tokens INTEGER NOT NULL
);
CREATE INDEX model_use_at ON model_use(at);
