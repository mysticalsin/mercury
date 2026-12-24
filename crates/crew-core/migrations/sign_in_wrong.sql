-- When a wrong password was typed for an account and how often, one line for each hour. Never the
-- word. An empty account counts the tries at addresses nobody has, which are shown to nobody.
CREATE TABLE sign_in_wrong (
    account TEXT NOT NULL,
    hour INTEGER NOT NULL,
    times INTEGER NOT NULL,
    PRIMARY KEY (account, hour)
);
CREATE TRIGGER sign_in_wrong_ends AFTER DELETE ON accounts
BEGIN
    DELETE FROM sign_in_wrong WHERE account=OLD.instance;
END;
