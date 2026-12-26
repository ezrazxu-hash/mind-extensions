CREATE TABLE IF NOT EXISTS text_version(
 seq INTEGER PRIMARY KEY AUTOINCREMENT, uid TEXT UNIQUE NOT NULL,item TEXT NOT NULL,
 at TEXT NOT NULL,device TEXT NOT NULL,parent TEXT,depth INTEGER NOT NULL,
 prefix INTEGER NOT NULL,suffix INTEGER NOT NULL,bytes BLOB NOT NULL,hash TEXT NOT NULL,pending INTEGER NOT NULL);
 CREATE INDEX IF NOT EXISTS versions_item ON text_version(item,seq);
 CREATE INDEX IF NOT EXISTS versions_hash ON text_version(item,hash);
 CREATE INDEX IF NOT EXISTS versions_pending ON text_version(seq) WHERE pending=1;
 CREATE TABLE IF NOT EXISTS version_queue(seq INTEGER PRIMARY KEY,item TEXT,at TEXT,body TEXT);
 CREATE TRIGGER IF NOT EXISTS queue_text BEFORE UPDATE OF body ON item
 WHEN OLD.body IS NOT NEW.body AND (OLD.body->>'$.content' IS NOT NEW.body->>'$.content'
 OR OLD.body->>'$.title' IS NOT NEW.body->>'$.title' OR OLD.body->>'$.note' IS NOT NEW.body->>'$.note')
 BEGIN
 INSERT INTO version_queue(item,at,body) VALUES(OLD.id,OLD.updated_at,OLD.body),(NEW.id,NEW.updated_at,NEW.body);
 END;
 CREATE TRIGGER IF NOT EXISTS purge_text AFTER DELETE ON item BEGIN
 DELETE FROM version_queue WHERE item=OLD.id;
 DELETE FROM text_version WHERE item=OLD.id;
 END;
CREATE TABLE IF NOT EXISTS text_tombstone(item TEXT PRIMARY KEY,revision INTEGER NOT NULL);
CREATE TRIGGER IF NOT EXISTS remember_purge AFTER DELETE ON item BEGIN
 INSERT OR REPLACE INTO text_tombstone VALUES(OLD.id,OLD.revision);
END;
CREATE TRIGGER IF NOT EXISTS clear_purge AFTER INSERT ON item BEGIN
 DELETE FROM text_tombstone WHERE item=NEW.id;
END;
CREATE TABLE IF NOT EXISTS text_schema(version INTEGER NOT NULL,tracked INTEGER NOT NULL);
INSERT INTO text_schema SELECT 1,0 WHERE NOT EXISTS(SELECT 1 FROM text_schema);
