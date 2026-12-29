DROP TRIGGER IF EXISTS search_insert;
DROP TRIGGER IF EXISTS search_update;
DROP TRIGGER IF EXISTS search_delete;
DROP TRIGGER IF EXISTS search_asset_insert;
DROP TRIGGER IF EXISTS search_asset_update;
DROP TRIGGER IF EXISTS search_asset_delete;
DROP TABLE IF EXISTS search_text;
DROP TABLE IF EXISTS search_key;
DROP TABLE IF EXISTS search_asset_text;
DROP TABLE IF EXISTS search_asset_key;
DROP TABLE IF EXISTS search_bigram;
DROP TABLE IF EXISTS search_bigram_dirty;

CREATE TABLE search_key(k INTEGER PRIMARY KEY, item_id TEXT NOT NULL);
CREATE UNIQUE INDEX search_format_v2 ON search_key(item_id);
CREATE VIRTUAL TABLE search_text USING fts5(body, tokenize='trigram', content='', contentless_delete=1);

CREATE TABLE search_asset_key(k INTEGER PRIMARY KEY, asset_id TEXT NOT NULL, item_id TEXT NOT NULL);
CREATE UNIQUE INDEX search_asset_id_idx ON search_asset_key(asset_id);
CREATE VIRTUAL TABLE search_asset_text USING fts5(content, tokenize='trigram', content='', contentless_delete=1);

CREATE TABLE search_bigram(
  gram TEXT NOT NULL,
  item_id TEXT NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  PRIMARY KEY(gram, item_id)
) WITHOUT ROWID;
CREATE TABLE search_bigram_dirty(
  item_id TEXT PRIMARY KEY REFERENCES item(id) ON DELETE CASCADE
);

INSERT INTO search_key(item_id) SELECT id FROM item;
INSERT INTO search_text(rowid,body) SELECT k,body FROM search_key JOIN item ON item.id=item_id;

INSERT INTO search_asset_key(asset_id,item_id) SELECT id,item_id FROM asset;
INSERT INTO search_asset_text(rowid,content)
  SELECT k, coalesce(a.name,'') || ' ' || coalesce(a.extracted,'')
  FROM search_asset_key sak JOIN asset a ON a.id=sak.asset_id;

INSERT OR IGNORE INTO search_bigram_dirty(item_id) SELECT id FROM item;

CREATE TRIGGER search_insert AFTER INSERT ON item BEGIN
  INSERT INTO search_key(item_id) VALUES(new.id);
  INSERT INTO search_text(rowid,body) VALUES((SELECT k FROM search_key WHERE item_id=new.id),new.body);
  INSERT OR IGNORE INTO search_bigram_dirty(item_id) VALUES(new.id);
END;

CREATE TRIGGER search_update AFTER UPDATE OF body ON item WHEN old.body<>new.body BEGIN
  DELETE FROM search_text WHERE rowid=(SELECT k FROM search_key WHERE item_id=new.id);
  INSERT INTO search_text(rowid,body) VALUES((SELECT k FROM search_key WHERE item_id=new.id),new.body);
  INSERT OR IGNORE INTO search_bigram_dirty(item_id) VALUES(new.id);
END;

CREATE TRIGGER search_delete AFTER DELETE ON item BEGIN
  DELETE FROM search_text WHERE rowid=(SELECT k FROM search_key WHERE item_id=old.id);
  DELETE FROM search_key WHERE item_id=old.id;
END;

CREATE TRIGGER search_asset_insert AFTER INSERT ON asset BEGIN
  INSERT INTO search_asset_key(asset_id,item_id) VALUES(new.id,new.item_id);
  INSERT INTO search_asset_text(rowid,content)
    VALUES((SELECT k FROM search_asset_key WHERE asset_id=new.id), coalesce(new.name,'') || ' ' || coalesce(new.extracted,''));
  INSERT OR IGNORE INTO search_bigram_dirty(item_id) SELECT id FROM item WHERE id=new.item_id;
END;

CREATE TRIGGER search_asset_update AFTER UPDATE OF name,extracted ON asset
WHEN coalesce(old.name,'')<>coalesce(new.name,'') OR coalesce(old.extracted,'')<>coalesce(new.extracted,'') BEGIN
  DELETE FROM search_asset_text WHERE rowid=(SELECT k FROM search_asset_key WHERE asset_id=new.id);
  INSERT INTO search_asset_text(rowid,content)
    VALUES((SELECT k FROM search_asset_key WHERE asset_id=new.id), coalesce(new.name,'') || ' ' || coalesce(new.extracted,''));
  INSERT OR IGNORE INTO search_bigram_dirty(item_id) SELECT id FROM item WHERE id=new.item_id;
END;

CREATE TRIGGER search_asset_delete AFTER DELETE ON asset BEGIN
  DELETE FROM search_asset_text WHERE rowid=(SELECT k FROM search_asset_key WHERE asset_id=old.id);
  DELETE FROM search_asset_key WHERE asset_id=old.id;
  INSERT OR IGNORE INTO search_bigram_dirty(item_id) SELECT id FROM item WHERE id=old.item_id;
END;
