//! Both transports use the same conflict classifier and validate inside the write transaction.
use super::*;

#[derive(Default)]
pub(in crate::backup) struct Review {
    pub changes: Vec<Value>,
    pub added: usize,
    pub updated: usize,
    pub deleted: usize,
    pub kept: usize,
    pub conflicts: Vec<ItemConflict>,
    pub removals: HashSet<String>,
    pub incoming_updates: HashSet<String>,
}

fn deleted_conflict(row: &ItemRow, local_missing: bool, at: &str) -> ItemConflict {
    let (title, preview) = item_title_and_preview(&row.body);
    let missing = "（已彻底删除）".to_string();
    let sides = |value: String, other: String| {
        if local_missing {
            (other, value)
        } else {
            (value, other)
        }
    };
    let (left, right) = sides(row.body.clone(), missing.clone());
    let (local_preview, remote_preview) = sides(preview, missing);
    let (local_updated_at, remote_updated_at) = sides(row.updated_at.clone(), at.to_owned());
    ItemConflict {
        id: row.id.clone(),
        title,
        text_plan: None,
        local_preview,
        remote_preview,
        local_updated_at,
        remote_updated_at,
        differences: vec![("记录".into(), left, right)],
        local_deleted: local_missing,
        remote_deleted: !local_missing,
        conflict_kind: if local_missing {
            "local_purged_remote_present"
        } else {
            "remote_deleted_local_modified"
        }
        .into(),
    }
}

impl Review {
    fn preview(&mut self, kind: &str, row: &ItemRow, local: Option<&ItemRow>, related: bool) {
        if self.changes.len() >= 100 { return; }
        let (title, preview) = item_title_and_preview(&row.body);
        let fields = local.map(|l| preview_fields(l, row, related)).unwrap_or_default();
        self.changes.push(json!({"kind":kind,"title":title,"preview":preview,"fields":fields}));
    }

    fn compare(
        &mut self,
        db: &Connection,
        id: &str,
        remote: Option<&ItemRow>,
        dirty: bool,
        related: bool,
        at: &str,
        allow_text: bool,
    ) -> Result<(), String> {
        let local = read_item_row(db, id)?;
        match (local, remote) {
            (None, None) => {}
            (None, Some(r)) if dirty && purged(db, id)? => {
                self.conflicts.push(deleted_conflict(r, true, at))
            }
            (None, Some(r)) => { self.added += 1; self.preview("云端新增",r,None,false); }
            (Some(l), None) => {
                self.removals.insert(id.to_owned());
                if dirty {
                    self.conflicts.push(deleted_conflict(&l, false, at))
                } else {
                    self.preview("云端删除",&l,None,false);
                    self.deleted += 1
                }
            }
            (Some(l), Some(r)) => {
                if !related && items_meaningfully_equal(&l, r) {
                    return Ok(());
                }
                if !dirty {
                    self.incoming_updates.insert(id.to_owned());
                    self.preview(if r.deleted_at.is_some() && l.deleted_at.is_none() { "云端移入回收站" } else { "云端更新" }, r, Some(&l), related);
                    if r.deleted_at.is_some() && l.deleted_at.is_none() {
                        self.deleted += 1
                    } else {
                        self.updated += 1
                    }
                    return Ok(());
                }
                let (title, local_preview) = item_title_and_preview(&l.body);
                let (_, mut remote_preview) = item_title_and_preview(&r.body);
                if related && items_meaningfully_equal(&l, r) {
                    remote_preview = "任务、提醒、附件、标签或项目有变化".into()
                }
                let kind = match (l.deleted_at.is_some(), r.deleted_at.is_some()) {
                    (true, false) => "local_deleted_remote_modified",
                    (false, true) => "remote_deleted_local_modified",
                    _ => "both_modified",
                };
                self.conflicts.push(ItemConflict {
                    text_plan: if allow_text {
                        text_plan(db, &l, r, related)
                    } else {
                        None
                    },
                    differences: conflict_fields(&l, r, related),
                    id: id.into(),
                    title,
                    local_updated_at: l.updated_at,
                    remote_updated_at: r.updated_at.clone(),
                    local_preview,
                    remote_preview,
                    local_deleted: l.deleted_at.is_some(),
                    remote_deleted: r.deleted_at.is_some(),
                    conflict_kind: kind.into(),
                });
            }
        }
        Ok(())
    }

    pub(in crate::backup) fn validate(
        &self,
        choices: &HashMap<String, ConflictChoice>,
        strict: bool,
    ) -> Result<(), String> {
        let ids: HashSet<_> = self.conflicts.iter().map(|c| &c.id).collect();
        if choices.keys().any(|id| !ids.contains(id)) {
            return Err("合并选项不属于当前冲突，请重新分析".into());
        }
        for c in &self.conflicts {
            match choices.get(&c.id) {
                None if strict => return Err("有尚未确认的冲突，请重新分析".into()),
                Some(ConflictChoice::Text(_)) if c.text_plan.is_none() => {
                    return Err("无法验证共同原文".into())
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub(in crate::backup) fn resolve(
        &self,
        db: &Connection,
        id: &str,
        answers: &BTreeMap<String, String>,
        remote: &str,
        remote_rev: i64,
    ) -> Result<(String, i64), String> {
        let plan = self
            .conflicts
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.text_plan.as_ref())
            .ok_or("无法验证共同原文")?;
        let local = read_item_row(db, id)?.ok_or("本机记录不存在")?;
        let body = crate::text_merge::resolve(plan, answers, remote)?;
        let rev = local
            .revision
            .max(remote_rev)
            .checked_add(1)
            .ok_or("版本号过大")?;
        Ok((body, rev))
    }
}
fn purged(db: &Connection, id: &str) -> Result<bool, String> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM main._sync_changelog WHERE tbl='item' AND op='delete' AND pk=?1 UNION ALL SELECT 1 FROM main.text_tombstone WHERE item=?1)",[id],|r|r.get(0)).map_err(|e|e.to_string())
}

#[derive(Default)]
pub(super) struct DeltaBatch {
    pub count: usize,
    pub related: HashSet<String>,
    pub latest_rows: BTreeMap<String, Option<ItemRow>>,
    pub purges: HashSet<String>,
}

// A local purge removes the children needed to restore the remote side.
// Only fall back to a snapshot when the chain cannot prove independence.
pub(super) fn load_deltas(
    db: &Connection,
    storage: &dyn BackupStorage,
    manifest: &Manifest,
    head: &str,
    snapshot_id: Option<&str>,
    key: Option<&[u8; 32]>,
    mut on_payload: impl FnMut((bool, DeltaPayload)),
) -> Result<Option<DeltaBatch>, String> {
    if snapshot_id.is_some() {
        return Ok(None);
    }
    let Some(deltas) = manifest.deltas_after(head) else {
        return Ok(None);
    };
    let mut stmt = db
        .prepare("SELECT pk FROM _sync_changelog WHERE tbl='item' AND op='delete'")
        .map_err(|e| e.to_string())?;
    let deleted = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<HashSet<_>>>()
        .map_err(|e| e.to_string())?;
    drop(stmt);
    let mut batch = DeltaBatch::default();
    for d in deltas {
        let payload = download_delta(storage, d, key)?;
        for ch in &payload.changes {
            if let DeltaChange::Item { id, row, op } = ch {
                if deleted.contains(id) {
                    return Ok(None);
                }
                if op == "delete" {
                    batch.purges.insert(id.clone());
                }
                batch.latest_rows.insert(id.clone(), row.clone());
            } else if let Some(id) = related_owner(db, ch)? {
                if deleted.contains(&id) {
                    return Ok(None);
                }
                batch.related.insert(id);
            } else if !deleted.is_empty()
                && matches!(ch, DeltaChange::Task { .. } | DeltaChange::Asset { .. })
            {
                // A removed child may no longer have a locally identifiable owner.
                return Ok(None);
            }
        }
        batch.count += 1;
        on_payload((d.encrypted, payload));
    }
    Ok(Some(batch))
}

pub(super) fn delta(
    db: &Connection,
    rows: &BTreeMap<String, Option<ItemRow>>,
    related: &HashSet<String>,
    dirty: &HashSet<String>,
    at: &str,
) -> Result<Review, String> {
    let mut plan = Review::default();
    for (id, row) in rows {
        plan.compare(
            db,
            id,
            row.as_ref(),
            dirty.contains(id),
            related.contains(id),
            at,
            true,
        )?;
    }
    for id in related.iter().filter(|id| !rows.contains_key(*id)) {
        if let Some(mut r) = read_item_row(db, id)? {
            r.updated_at = at.into();
            plan.compare(db, id, Some(&r), dirty.contains(id), true, at, false)?;
        }
    }
    plan.kept = dirty
        .iter()
        .filter(|id| !rows.contains_key(*id) && !related.contains(*id))
        .count();
    Ok(plan)
}

pub(in crate::backup) fn snapshot(
    db: &Connection,
    schema: &str,
    historical: bool,
) -> Result<Review, String> {
    let dirty = collect_local_dirty_items(db)?;
    let first: bool = db
        .query_row("SELECT head='' FROM main._backup_state", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let mut plan = Review::default();
    let related_ids = related_changes(db, schema)?;
    let mut stmt = db
        .prepare(&format!("SELECT id FROM {schema}.item ORDER BY id"))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    for id in rows {
        let id = id.map_err(|e| e.to_string())?;
        let r = read_item_from_schema(db, &id, schema)?.ok_or("远端记录不存在")?;
        let related = related_ids.contains(&id);
        plan.compare(
            db,
            &id,
            Some(&r),
            historical || first || dirty.contains(&id),
            related,
            "",
            !historical,
        )?;
    }
    plan.kept=db.query_row(&format!("SELECT count(*) FROM main.item l WHERE NOT EXISTS(SELECT 1 FROM {schema}.item r WHERE r.id=l.id)"),[],|r|r.get(0)).map_err(|e|e.to_string())?;
    if !historical && !first {
        let mut stmt=db.prepare(&format!("SELECT t.item FROM {schema}.text_tombstone t JOIN main.item i ON i.id=t.item WHERE NOT EXISTS(SELECT 1 FROM {schema}.item r WHERE r.id=t.item)")).map_err(|e|e.to_string())?;
        for id in stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
        {
            let id = id.map_err(|e| e.to_string())?;
            plan.compare(db, &id, None, dirty.contains(&id), false, "", false)?;
            plan.kept = plan.kept.saturating_sub(1);
        }
    }
    Ok(plan)
}

pub(in crate::backup) fn write_text(
    db: &Connection,
    id: &str,
    body: &str,
    rev: i64,
) -> Result<(), String> {
    if db.execute("UPDATE main.item SET body=?,updated_at=?,revision=max(revision,?) WHERE id=? AND deleted_at IS NULL",params![body,crate::now(),rev,id]).map_err(|e|e.to_string())?!=1{return Err("原记录已变化".into())}
    Ok(())
}

pub(super) fn advance_delta(
    db: &Connection,
    head: &str,
    rows: &BTreeMap<String, Option<ItemRow>>,
) -> Result<(), String> {
    db.execute("UPDATE text_base SET head=? WHERE head=(SELECT head FROM _backup_state) AND fp=(SELECT remote_fp FROM _backup_state)",[head]).map_err(|e|e.to_string())?;
    for (id, row) in rows {
        db.execute("DELETE FROM text_base WHERE item=?", [id])
            .map_err(|e| e.to_string())?;
        if let Some(r) = row {
            db.execute("INSERT INTO text_base(item,head,fp,body,metadata) SELECT ?1,?2,remote_fp,?3,json_array(?4,?5,?6,?7) FROM _backup_state WHERE EXISTS(SELECT 1 FROM _sync_changelog WHERE tbl='item' AND pk=?1 AND op='upsert')",params![id,head,r.body,r.status,r.stage,r.reviewed,r.deleted_at]).map_err(|e|e.to_string())?;
        }
    }
    Ok(())
}
