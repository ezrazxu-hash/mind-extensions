CREATE TABLE IF NOT EXISTS journal_receipt(
    request TEXT PRIMARY KEY, digest BLOB NOT NULL,
    item_id TEXT NOT NULL REFERENCES item(id) ON DELETE CASCADE
);
CREATE INDEX journal_by_day ON item(body->>'$.journal_day')
    WHERE deleted_at IS NULL AND body->>'$.type'='日记';
ALTER TABLE llm_job RENAME TO old_llm_job;
DROP INDEX llm_job_queue;
DROP INDEX llm_job_item;

CREATE TABLE llm_job(
 id TEXT PRIMARY KEY,
 kind TEXT NOT NULL CHECK(kind IN ('auto_title','journal_summary')),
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
INSERT INTO llm_job
SELECT id, CASE WHEN payload->>'$.task'='journal_summary' THEN 'journal_summary' ELSE kind END,
       item_id,base_revision,json_remove(payload,'$.task'),status,attempts,next_run_at,last_error,created_at,updated_at
FROM old_llm_job;
DROP TABLE old_llm_job;
CREATE TABLE journal_schema(version INTEGER NOT NULL);
INSERT INTO journal_schema VALUES(1);
