BEGIN;
CREATE TABLE ai_report(
 id TEXT PRIMARY KEY,
 period TEXT NOT NULL CHECK(period IN ('daily','weekly','monthly','custom')),
 mode TEXT NOT NULL CHECK(mode IN ('auto','manual')),
 title TEXT NOT NULL,
 date_from TEXT NOT NULL,
 date_to TEXT NOT NULL,
 types_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(types_json)),
 tag TEXT NOT NULL DEFAULT '',
 include_done_tasks INTEGER NOT NULL DEFAULT 1,
 instruction TEXT NOT NULL DEFAULT '',
 source_ids_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(source_ids_json)),
 done_task_count INTEGER NOT NULL DEFAULT 0,
 content TEXT NOT NULL,
 created_at TEXT NOT NULL
);
CREATE INDEX ai_report_recent ON ai_report(created_at DESC, id DESC);
CREATE TABLE ai_report_run(
 period TEXT PRIMARY KEY CHECK(period IN ('daily','weekly','monthly')),
 last_slot TEXT NOT NULL,
 updated_at TEXT NOT NULL
);
PRAGMA user_version=6;
COMMIT;
