DROP TRIGGER IF EXISTS search_insert;
DROP TRIGGER IF EXISTS search_update;
DROP TRIGGER IF EXISTS search_delete;
DROP TABLE IF EXISTS search_text;
DROP TABLE IF EXISTS search_key;
CREATE TABLE search_key(k INTEGER PRIMARY KEY, item_id TEXT NOT NULL);
CREATE UNIQUE INDEX search_format_v1 ON search_key(item_id);
CREATE VIRTUAL TABLE search_text USING fts5(body, tokenize='trigram', content='', contentless_delete=1);
INSERT INTO search_key(item_id) SELECT id FROM item;
INSERT INTO search_text(rowid,body) SELECT k,body FROM search_key JOIN item ON item.id=item_id;
CREATE TRIGGER search_insert AFTER INSERT ON item BEGIN
  INSERT INTO search_key(item_id) VALUES(new.id);
  INSERT INTO search_text(rowid,body) VALUES((SELECT k FROM search_key WHERE item_id=new.id),new.body);
END;
CREATE TRIGGER search_update AFTER UPDATE OF body ON item WHEN old.body<>new.body BEGIN
  DELETE FROM search_text WHERE rowid=(SELECT k FROM search_key WHERE item_id=new.id);
  INSERT INTO search_text(rowid,body) VALUES((SELECT k FROM search_key WHERE item_id=new.id),new.body);
END;
CREATE TRIGGER search_delete AFTER DELETE ON item BEGIN
  DELETE FROM search_text WHERE rowid=(SELECT k FROM search_key WHERE item_id=old.id);
  DELETE FROM search_key WHERE item_id=old.id;
END;
