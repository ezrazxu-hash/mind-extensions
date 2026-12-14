BEGIN;
ALTER TABLE item ADD COLUMN stage TEXT NOT NULL DEFAULT 'inbox';
ALTER TABLE item ADD COLUMN reviewed TEXT;
CREATE TABLE tag(id TEXT PRIMARY KEY,name TEXT UNIQUE COLLATE NOCASE NOT NULL);
CREATE TABLE item_tag(item_id TEXT REFERENCES item ON DELETE CASCADE,
 tag_id TEXT REFERENCES tag ON DELETE CASCADE, PRIMARY KEY(item_id,tag_id));
CREATE TABLE task(id TEXT PRIMARY KEY,item_id TEXT REFERENCES item ON DELETE CASCADE,
 description TEXT NOT NULL,state TEXT NOT NULL DEFAULT 'pending',created TEXT NOT NULL,completed TEXT);
CREATE INDEX task_source ON task(item_id);
CREATE TABLE reminder(item_id TEXT PRIMARY KEY REFERENCES item ON DELETE CASCADE,due TEXT,state TEXT);
CREATE TABLE asset(id TEXT PRIMARY KEY,item_id TEXT REFERENCES item ON DELETE CASCADE,
 name TEXT,kind TEXT,extracted TEXT,data BLOB NOT NULL);
CREATE INDEX asset_source ON asset(item_id);
CREATE TABLE IF NOT EXISTS image(item_id TEXT PRIMARY KEY REFERENCES item ON DELETE CASCADE,png BLOB NOT NULL);
CREATE TABLE review_prompt(day TEXT PRIMARY KEY);
CREATE VIEW records AS SELECT i.id,author,body,created_at,updated_at,deleted_at,revision,stage,reviewed,
 CASE WHEN status='archived' THEN status ELSE stage END AS status,
 (SELECT json_group_array(name) FROM item_tag JOIN tag ON tag_id=tag.id WHERE item_id=i.id) tags,
 (SELECT json_group_array(json_object('id',id,'name',name,'kind',kind,'text',extracted))
  FROM asset WHERE item_id=i.id) assets,
 (SELECT json_group_array(json_object('id',id,'description',description,'state',state,'created',created,'completed',completed))
  FROM task WHERE item_id=i.id) tasks,
 (SELECT json_object('due',due,'state',state) FROM reminder WHERE item_id=i.id) reminder
 FROM item i;
PRAGMA user_version=2;
COMMIT;
