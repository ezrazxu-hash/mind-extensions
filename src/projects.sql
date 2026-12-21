BEGIN;
CREATE TABLE project(
 id TEXT PRIMARY KEY,
 name TEXT NOT NULL,
 description TEXT NOT NULL DEFAULT '',
 color TEXT NOT NULL DEFAULT '#6366f1',
 summary TEXT NOT NULL DEFAULT '',
 created_at TEXT NOT NULL,
 updated_at TEXT NOT NULL
);
CREATE TABLE project_item(
 project_id TEXT NOT NULL REFERENCES project(id) ON DELETE CASCADE,
 item_id TEXT NOT NULL REFERENCES item(id) ON DELETE CASCADE,
 position INTEGER NOT NULL DEFAULT 0,
 added_at TEXT NOT NULL,
 PRIMARY KEY(project_id, item_id)
);
CREATE INDEX idx_project_item_order ON project_item(project_id, position, added_at);
CREATE INDEX idx_project_item_item ON project_item(item_id);
PRAGMA user_version=8;
COMMIT;
