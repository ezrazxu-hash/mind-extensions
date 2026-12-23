BEGIN IMMEDIATE;
CREATE TABLE IF NOT EXISTS call_history(
    item_id TEXT PRIMARY KEY REFERENCES item(id) ON DELETE CASCADE,
    uses INTEGER NOT NULL,
    last_used INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS question_recent ON item(created_at DESC,id DESC)
    WHERE deleted_at IS NULL AND body->>'$.question'='open';
CREATE INDEX IF NOT EXISTS discovery_prefix ON item(substr(trim(body->>'$.content'),1,96),created_at,id)
    WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS discovery_tag ON item_tag(tag_id,item_id);
CREATE INDEX IF NOT EXISTS discovery_picks ON item(
    (body->>'$.next_review'), id
) WHERE deleted_at IS NULL AND status!='archived' AND body->>'$.next_review' IS NOT NULL;
CREATE INDEX IF NOT EXISTS discovery_star ON item(id)
    WHERE deleted_at IS NULL AND status!='archived' AND body->>'$.starred'=1;
PRAGMA user_version=9;
COMMIT;
