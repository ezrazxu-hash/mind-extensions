BEGIN;
CREATE TABLE llm_job(
 id TEXT PRIMARY KEY,
 kind TEXT NOT NULL CHECK(kind IN ('auto_title')),
 item_id TEXT REFERENCES item(id) ON DELETE CASCADE,
 base_revision INTEGER,
 payload TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(payload)),
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','running','done','failed')),
 attempts INTEGER NOT NULL DEFAULT 0,
 next_run_at TEXT NOT NULL,
 last_error TEXT,
 created_at TEXT NOT NULL,
 updated_at TEXT NOT NULL
);
CREATE INDEX llm_job_queue ON llm_job(status, next_run_at, created_at);
CREATE INDEX llm_job_item ON llm_job(item_id) WHERE item_id IS NOT NULL;
PRAGMA user_version=5;
COMMIT;
