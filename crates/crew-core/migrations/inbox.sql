-- Things in connected apps that need the person. All of it belongs to a person, not to a workspace.
CREATE TABLE inbox_watch(person TEXT NOT NULL, account TEXT NOT NULL, app TEXT NOT NULL, cloud INTEGER NOT NULL DEFAULT 0,
  tried INTEGER NOT NULL DEFAULT 0, looked INTEGER NOT NULL DEFAULT 0, asked INTEGER NOT NULL DEFAULT 0,
  why TEXT NOT NULL DEFAULT '', seen INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(person, account));
CREATE TABLE inbox_item(id INTEGER PRIMARY KEY AUTOINCREMENT, person TEXT NOT NULL, key TEXT NOT NULL, account TEXT NOT NULL,
  app TEXT NOT NULL, about TEXT NOT NULL, sender TEXT NOT NULL, name TEXT NOT NULL, title TEXT NOT NULL,
  excerpt TEXT NOT NULL, link TEXT NOT NULL, reply TEXT NOT NULL, talk TEXT NOT NULL, at INTEGER NOT NULL, state TEXT NOT NULL,
  version INTEGER NOT NULL DEFAULT 1, UNIQUE(person, key));
CREATE TABLE inbox_muted(person TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY(person, value));
CREATE TABLE inbox_dismissed(person TEXT NOT NULL, key TEXT NOT NULL, sender TEXT NOT NULL, PRIMARY KEY(person, key));
CREATE TABLE inbox_checks(person TEXT PRIMARY KEY, last INTEGER NOT NULL, day INTEGER NOT NULL, count INTEGER NOT NULL);
