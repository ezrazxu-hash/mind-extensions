PRAGMA journal_mode=WAL;
PRAGMA user_version=1;
CREATE TABLE library(id TEXT PRIMARY KEY);
CREATE TABLE item(
 id TEXT PRIMARY KEY,
 author TEXT NOT NULL, request TEXT NOT NULL, digest BLOB NOT NULL,
 body TEXT NOT NULL CHECK(json_valid(body)),
 created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
 revision INTEGER NOT NULL DEFAULT 1,
 status TEXT NOT NULL DEFAULT 'inbox' CHECK(status IN ('inbox','archived')),
 deleted_at TEXT,
 UNIQUE(author,request)
);
CREATE INDEX recent ON item(created_at DESC,id DESC) WHERE deleted_at IS NULL;
CREATE INDEX trash ON item(deleted_at DESC,id DESC) WHERE deleted_at IS NOT NULL;
