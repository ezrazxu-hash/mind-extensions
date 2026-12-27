DROP TRIGGER IF EXISTS advance_base;
DROP TRIGGER IF EXISTS base_text;
DROP TRIGGER IF EXISTS clear_base;
CREATE TABLE IF NOT EXISTS text_base(item TEXT PRIMARY KEY,head TEXT,fp TEXT,body TEXT,metadata TEXT);
CREATE TRIGGER base_text BEFORE UPDATE ON item
 WHEN NOT EXISTS(SELECT 1 FROM _sync_changelog WHERE tbl='item' AND pk=OLD.id)
 BEGIN
 INSERT OR REPLACE INTO text_base SELECT OLD.id,head,remote_fp,OLD.body,
 json_array(OLD.status,OLD.stage,OLD.reviewed,OLD.deleted_at) FROM _backup_state WHERE head<>'';
 END;
CREATE TRIGGER clear_base AFTER DELETE ON item BEGIN DELETE FROM text_base WHERE item=OLD.id; END;
UPDATE text_schema SET tracked=2;
