BEGIN;
ALTER TABLE task ADD COLUMN alarm_due TEXT;
ALTER TABLE task ADD COLUMN alarm_state TEXT;
ALTER TABLE task ADD COLUMN alarm_method TEXT NOT NULL DEFAULT 'default';
ALTER TABLE task ADD COLUMN alarm_repeat TEXT NOT NULL DEFAULT 'none';
DROP VIEW records;
CREATE VIEW records AS SELECT i.id,author,body,created_at,updated_at,deleted_at,revision,stage,reviewed,
 CASE WHEN status='archived' THEN status ELSE stage END AS status,
 (SELECT json_group_array(name) FROM item_tag JOIN tag ON tag_id=tag.id WHERE item_id=i.id) tags,
 (SELECT json_group_array(json_object('id',id,'name',name,'kind',kind,'text',extracted))
  FROM asset WHERE item_id=i.id) assets,
 (SELECT json_group_array(json_object(
   'id',id,'description',description,'state',state,'created',created,'completed',completed,
   'reminder',CASE WHEN alarm_due IS NOT NULL THEN json_object('due',alarm_due,'state',alarm_state,'method',alarm_method,'repeat',alarm_repeat) ELSE NULL END
  )) FROM task WHERE item_id=i.id) tasks,
 (SELECT json_object('due',due,'state',state,'method',method,'repeat',repeat) FROM reminder WHERE item_id=i.id) reminder
 FROM item i;
PRAGMA user_version=7;
COMMIT;
