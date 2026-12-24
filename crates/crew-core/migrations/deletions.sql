-- What was deleted, so that putting back an older backup of a server does not bring it back. Ids
-- only: no name and no address of a person who is gone.
CREATE TABLE deletions (
    kind TEXT NOT NULL,
    -- accounts.instance, or a workspace id.
    key TEXT NOT NULL,
    -- For 'member': the accounts.instance of the person who left that workspace.
    who TEXT NOT NULL DEFAULT '',
    at INTEGER NOT NULL,
    PRIMARY KEY(kind,key,who)
);
CREATE TRIGGER deletions_account AFTER DELETE ON accounts
BEGIN
    INSERT OR REPLACE INTO deletions VALUES('account',OLD.instance,'',CAST(strftime('%s','now') AS INTEGER)*1000);
END;
CREATE TRIGGER deletions_workspace AFTER DELETE ON workspaces
BEGIN
    INSERT OR REPLACE INTO deletions VALUES('workspace',OLD.id,'',CAST(strftime('%s','now') AS INTEGER)*1000);
END;
CREATE TRIGGER deletions_member AFTER DELETE ON members
BEGIN
    INSERT OR REPLACE INTO deletions SELECT 'member',OLD.workspace,instance,CAST(strftime('%s','now') AS INTEGER)*1000
        FROM accounts WHERE address=OLD.address;
END;
CREATE TRIGGER deletions_back AFTER INSERT ON members
BEGIN
    DELETE FROM deletions WHERE kind='member' AND key=NEW.workspace
        AND who=(SELECT instance FROM accounts WHERE address=NEW.address);
END;
CREATE TRIGGER deletions_off AFTER INSERT ON credentials WHEN NEW.disabled=1
BEGIN
    INSERT OR REPLACE INTO deletions VALUES('off',NEW.account,'',CAST(strftime('%s','now') AS INTEGER)*1000);
END;
CREATE TRIGGER deletions_off_again AFTER UPDATE OF disabled ON credentials WHEN NEW.disabled=1
BEGIN
    INSERT OR REPLACE INTO deletions VALUES('off',NEW.account,'',CAST(strftime('%s','now') AS INTEGER)*1000);
END;
CREATE TRIGGER deletions_on AFTER UPDATE OF disabled ON credentials WHEN NEW.disabled=0
BEGIN
    DELETE FROM deletions WHERE kind='off' AND key=NEW.account;
END;
CREATE TRIGGER deletions_joined AFTER INSERT ON credentials WHEN NEW.disabled=0
BEGIN
    DELETE FROM deletions WHERE kind='off' AND key=NEW.account;
END;
