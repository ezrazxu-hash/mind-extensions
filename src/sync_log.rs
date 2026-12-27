use super::*;
#[derive(Serialize, Deserialize)]
pub struct SyncEntry {
    pub id: String,
    pub at: String,
    pub device: String,
    pub title: String,
    pub incremental: bool,
    pub count: usize,
    pub details: Vec<(String, String)>,
}

// Read from the same pinned snapshot as the upload. Keep previews bounded even
// when a first backup contains thousands of items.
pub(super) fn details(db: &Connection, initial: bool) -> Result<Vec<(String, String)>, String> {
    let sql = if initial {
        "SELECT '收录', body FROM item ORDER BY updated_at DESC LIMIT 10"
    } else {
        "WITH changes AS (
            SELECT tbl, pk, owner, op, max(seq) AS seq FROM _sync_changelog GROUP BY tbl,pk
         )
         SELECT CASE WHEN c.tbl='item' THEN
             CASE WHEN i.id IS NULL THEN '删除' WHEN i.deleted_at IS NOT NULL THEN '移入回收站'
                  WHEN i.revision=1 THEN '新增' ELSE '更新' END
             WHEN c.tbl IN ('asset','image') THEN '附件'
             WHEN c.tbl IN ('item_tag','tag') THEN '标签'
             WHEN c.tbl='task' THEN '任务' WHEN c.tbl='reminder' THEN '提醒'
             WHEN c.tbl IN ('project','project_item') THEN '项目' ELSE '关联数据' END,
             i.body FROM changes c LEFT JOIN item i ON i.id=coalesce(c.owner,
             CASE WHEN c.tbl IN ('item','image','reminder','call_history') THEN c.pk
                  WHEN c.tbl='item_tag' THEN substr(c.pk,1,instr(c.pk,char(31))-1)
                  WHEN c.tbl='project_item' THEN substr(c.pk,instr(c.pk,char(31))+1) END)
         ORDER BY c.tbl='item' DESC,c.seq DESC LIMIT 10"
    };
    let mut stmt = db.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            let body: Option<String> = r.get(1)?;
            Ok((
                r.get(0)?,
                body.map(|s| sync::item_title_and_preview(&s).0)
                    .unwrap_or_default(),
            ))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())
}

impl Manifest {
    pub(super) fn record_sync(
        &mut self,
        title: &str,
        details: Vec<(String, String)>,
        id: &str,
        at: &str,
        device: &str,
        count: usize,
        incremental: bool,
        key: Option<&[u8; 32]>,
    ) -> Result<(), String> {
        let title = if title.trim().is_empty() {
            match details.first() {
                Some((action, name)) if !name.is_empty() && incremental => format!(
                    "{action}《{name}》{}",
                    if count > 1 { "等变更" } else { "" }
                ),
                _ if incremental => format!("同步 {count} 项变更"),
                _ => format!("全量备份 · {count} 条记录"),
            }
        } else {
            title.trim().chars().take(50).collect()
        };
        let entry = serde_json::to_string(&SyncEntry {
            id: id.into(),
            at: at.into(),
            title,
            device: device.into(),
            count,
            incremental,
            details,
        })
        .map_err(|e| e.to_string())?;
        self.recent_syncs.truncate(9);
        if let Some(key) = key {
            if !self.encrypted {
                for old in &mut self.recent_syncs {
                    *old = STANDARD.encode(encrypt_bytes(key, old.as_bytes())?);
                }
            }
            self.recent_syncs
                .insert(0, STANDARD.encode(encrypt_bytes(key, entry.as_bytes())?));
        } else {
            self.recent_syncs.insert(0, entry);
        }
        Ok(())
    }

    pub fn sync_log(&self, password: &str) -> Result<Vec<SyncEntry>, String> {
        let key = if self.encrypted && !self.recent_syncs.is_empty() {
            Some(verify_restore_key(password, self)?)
        } else {
            None
        };
        let mut rows = Vec::<SyncEntry>::new();
        for raw in self.recent_syncs.iter().take(10) {
            let bytes = match &key {
                Some(k) => decrypt_bytes(k, &STANDARD.decode(raw).map_err(|e| e.to_string())?)?,
                None => raw.as_bytes().to_vec(),
            };
            rows.push(serde_json::from_slice(&bytes).map_err(|e| e.to_string())?);
        }
        // Pre-upgrade manifests only carry snapshot and delta metadata.
        for (id, at, device, count, incremental) in self
            .deltas
            .iter()
            .rev()
            .map(|d| (&d.id, &d.created_at, &d.device, d.change_count, true))
            .chain(self.snapshots.iter().map(|s| {
                (
                    &s.id,
                    &s.created_at,
                    &s.device,
                    s.item_count as usize,
                    false,
                )
            }))
        {
            if rows.iter().any(|r| r.id == *id) {
                continue;
            }
            rows.push(SyncEntry {
                id: id.clone(),
                at: at.clone(),
                device: device.clone(),
                count,
                incremental,
                title: if incremental {
                    "增量同步"
                } else {
                    "全量备份"
                }
                .into(),
                details: vec![],
            });
        }
        rows.sort_by(|a, b| b.at.cmp(&a.at));
        rows.truncate(10);
        Ok(rows)
    }
}
