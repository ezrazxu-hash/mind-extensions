use super::*;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictChoice {
    KeepBoth,
    KeepLocal,
    KeepRemote,
    Text(BTreeMap<String,String>),
}

impl Default for ConflictChoice {
    fn default() -> Self {
        Self::KeepBoth
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItemConflict {
    pub text_plan: Option<Value>,
    pub id: String,
    pub title: String,
    pub local_updated_at: String,
    pub remote_updated_at: String,
    pub differences: Vec<(String, String, String)>,
    pub local_preview: String,
    pub remote_preview: String,
    pub local_deleted: bool,
    pub remote_deleted: bool,
    pub conflict_kind: String, // "both_modified" | "local_deleted_remote_modified" | "remote_deleted_local_modified"
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergePlan {
    #[serde(default)]
    pub changes: Vec<Value>,
    pub target_id: String,
    pub local_rev: i64,
    pub target_device: String,
    pub target_created_at: String,
    pub incremental: bool,
    pub delta_count: usize,
    pub remote_added: usize,
    pub remote_updated: usize,
    pub remote_deleted: usize,
    pub local_kept: usize,
    pub conflicts: Vec<ItemConflict>,
    pub ms: u64,
}
impl MergePlan {
    pub fn draft_key(&self, cfg: &BackupConfig) -> Result<String, String> {
        let mut conflicts: Vec<_> = self.conflicts.iter().collect();
        conflicts.sort_by_key(|c| &c.id);
        let data = serde_json::to_vec(&(
            remote_fingerprint(cfg), &self.target_id, self.local_rev, self.incremental, conflicts,
        )).map_err(|e| e.to_string())?;
        Ok(sha256_hex(&data))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PullResult {
    pub summary: PullSummary,
    pub head_id: String,
    pub incremental: bool,
    pub applied_deltas: usize,
    pub applied_changes: usize,
    pub downloaded_blobs: usize,
    pub skipped_blobs: usize,
    pub item_count: i64,
    pub library_id: String,
    pub ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergeApplyResult {
    pub head_id: String,
    pub library_id: String,
    pub item_count: i64,
    pub incremental: bool,
    pub added_items: usize,
    pub updated_items: usize,
    pub conflict_copies: usize,
    pub downloaded_blobs: usize,
    pub safety_backup: Option<String>,
    pub pushed: bool,
    pub push_error: Option<String>,
    pub pending: bool,
    pub push_result: Option<BackupResult>,
    pub ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
struct DeltaPayload {
    history: Vec<crate::versions::Entry>,
    version: u32,
    id: String,
    parent_id: String,
    created_at: String,
    device: String,
    changes: Vec<DeltaChange>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ItemRow {
    id: String,
    author: String,
    request: String,
    digest_b64: String,
    body: String,
    created_at: String,
    updated_at: String,
    revision: i64,
    status: String,
    deleted_at: Option<String>,
    stage: String,
    reviewed: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TaskRow {
    id: String,
    item_id: String,
    description: String,
    state: String,
    created: String,
    completed: Option<String>,
    alarm_due: Option<String>,
    alarm_state: Option<String>,
    alarm_method: String,
    alarm_repeat: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ReminderRow {
    item_id: String,
    due: Option<String>,
    state: Option<String>,
    method: String,
    repeat: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AssetMetaRow {
    id: String,
    item_id: String,
    name: Option<String>,
    kind: Option<String>,
    extracted: Option<String>,
    sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ProjectRow {
    id: String,
    name: String,
    description: String,
    color: String,
    summary: String,
    created_at: String,
    updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ProjectItemRow {
    project_id: String,
    item_id: String,
    position: i64,
    added_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AiReportRow {
    id: String,
    period: String,
    mode: String,
    title: String,
    date_from: String,
    date_to: String,
    types_json: String,
    tag: String,
    include_done_tasks: i64,
    instruction: String,
    source_ids_json: String,
    done_task_count: i64,
    content: String,
    created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AiReportRunRow {
    period: String,
    last_slot: String,
    updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CallHistoryRow {
    item_id: String,
    uses: i64,
    last_used: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "tbl", rename_all = "snake_case")]
enum DeltaChange {
    Item {
        op: String,
        id: String,
        row: Option<ItemRow>,
    },
    Tag {
        op: String,
        id: String,
        name: Option<String>,
    },
    ItemTag {
        op: String,
        item_id: String,
        tag_id: String,
        tag_name: Option<String>,
    },
    Task {
        op: String,
        id: String,
        row: Option<TaskRow>,
    },
    Reminder {
        op: String,
        item_id: String,
        row: Option<ReminderRow>,
    },
    Asset {
        op: String,
        id: String,
        row: Option<AssetMetaRow>,
    },
    Image {
        op: String,
        item_id: String,
        sha256: Option<String>,
    },
    ReviewPrompt {
        op: String,
        day: String,
    },
    Project {
        op: String,
        id: String,
        row: Option<ProjectRow>,
    },
    ProjectItem {
        op: String,
        project_id: String,
        item_id: String,
        row: Option<ProjectItemRow>,
    },
    AiReport {
        op: String,
        id: String,
        row: Option<AiReportRow>,
    },
    AiReportRun {
        op: String,
        period: String,
        row: Option<AiReportRunRow>,
    },
    CallHistory {
        op: String,
        item_id: String,
        row: Option<CallHistoryRow>,
    },
}

pub(super) fn find_local_blob_bytes(
    db: &Connection,
    kind: &str,
    ref_id: &str,
    expected_sha256: &str,
) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = match kind {
        "asset" => db
            .query_row("SELECT data FROM asset WHERE id = ?1 AND length(data) > 0", [ref_id], |r| {
                r.get(0)
            })
            .ok()?,
        "image" => db
            .query_row(
                "SELECT png FROM image WHERE item_id = ?1 AND length(png) > 0",
                [ref_id],
                |r| r.get(0),
            )
            .ok()?,
        _ => return None,
    };
    if sha256_hex(&bytes) == expected_sha256 {
        Some(bytes)
    } else {
        None
    }
}

fn split_composite_pk(pk: &str) -> Option<(&str, &str)> {
    pk.split_once(PK_SEP)
}

fn read_item_row(db: &Connection, id: &str) -> std::result::Result<Option<ItemRow>, String> {
    read_item_from(db, id, false)
}

fn read_item_from(db: &Connection, id: &str, incoming: bool) -> Result<Option<ItemRow>, String> {
    let schema = if incoming { "incoming" } else { "main" };
    read_item_from_schema(db,id,schema)
}
fn read_item_from_schema(db:&Connection,id:&str,schema:&str)->Result<Option<ItemRow>,String>{
    db.query_row(
        &format!("SELECT id, author, request, digest, body, created_at, updated_at,
                revision, status, deleted_at, stage, reviewed
         FROM {schema}.item WHERE id = ?1"),
        [id],
        |r| {
            let digest: Vec<u8> = r.get(3)?;
            Ok(ItemRow {
                id: r.get(0)?,
                author: r.get(1)?,
                request: r.get(2)?,
                digest_b64: STANDARD.encode(digest),
                body: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
                revision: r.get(7)?,
                status: r.get(8)?,
                deleted_at: r.get(9)?,
                stage: r.get(10)?,
                reviewed: r.get(11)?,
            })
        },
    )
    .optional()
    .map_err(|e| format!("读取 item 失败: {e}"))
}

fn upload_pending_blobs(
    storage: &dyn BackupStorage,
    enc_key: Option<&[u8; 32]>,
    pending: Vec<(String, Vec<u8>)>,
) -> std::result::Result<(usize, usize), String> {
    if pending.is_empty() {
        return Ok((0, 0));
    }
    let total = pending.len();
    let mut iter = pending.into_iter();
    let mut uploaded = 0usize;
    let mut skipped = 0usize;
    let mut done = 0usize;
    while iter.len() > 0 {
        let mut batch = Vec::new();
        let mut bytes = 0usize;
        while batch.len() < 3 && bytes < 8 * 1024 * 1024 {
            let Some((key, data)) = iter.next() else { break };
            bytes += data.len();
            batch.push((key, data));
        }
        done += batch.len();
        report_progress("上传附件块", done, total);
        std::thread::scope(|scope| -> std::result::Result<(), String> {
            let mut jobs = Vec::with_capacity(batch.len());
            for (key, data) in batch {
                jobs.push(scope.spawn(move || -> std::result::Result<bool, String> {
                    if storage.exists(&key)? {
                        return Ok(false);
                    }
                    let payload = match enc_key {
                        Some(k) => encrypt_bytes(k, &data)?,
                        None => data,
                    };
                    storage.put(&key, &payload)?;
                    Ok(true)
                }));
            }
            for job in jobs {
                if job.join().map_err(|_| "附件上传线程中断".to_owned())?? {
                    uploaded += 1;
                } else {
                    skipped += 1;
                }
            }
            Ok(())
        })?;
    }
    Ok((uploaded, skipped))
}

pub(super) fn push_delta(
    src_db: &Connection,
    storage: &dyn BackupStorage,
    manifest: &mut Manifest,
    remote_fp: &str,
    parent_head: &str,
    enc_key: Option<&[u8; 32]>,
    remote_known_blobs: &HashSet<String>,
    sync_title: &str,
    started: Instant,
) -> std::result::Result<BackupOutcome, String> {
    let encrypted = enc_key.is_some();
    let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| encrypted));

    // Phase 1: Pin revision, changelog and row contents in a short local read snapshot
    // WITHOUT performing any network I/O while holding the SQLite read mark.
    let read = src_db.unchecked_transaction().map_err(|e| format!("读取增量快照失败: {e}"))?;
    let (snapshot_rev, max_seq, collapsed): (i64, i64, Vec<(String, String, String)>) = {
        let rev: i64 = src_db
            .query_row("SELECT rev FROM _backup_state", [], |r| r.get(0))
            .map_err(|e| format!("读取本地版本失败: {e}"))?;
        let mut stmt = src_db
            .prepare("SELECT MAX(seq), tbl, pk, op FROM _sync_changelog GROUP BY tbl, pk")
            .map_err(|e| format!("读取变更日志失败: {e}"))?;
        let mut collapsed = Vec::new();
        let mut max_seq = 0i64;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| format!("遍历变更日志失败: {e}"))?;
        for row in rows {
            let (seq, tbl, pk, op) = row.map_err(|e| format!("读取变更行失败: {e}"))?;
            if seq > max_seq {
                max_seq = seq;
            }
            collapsed.push((tbl, pk, op));
        }
        (rev, max_seq, collapsed)
    };

    if collapsed.is_empty() {
        return Ok(BackupOutcome::Unchanged);
    }

    let mut changes: Vec<DeltaChange> = Vec::with_capacity(collapsed.len());
    let mut skipped_blobs = 0usize;
    let mut blob_keys_set: HashSet<String> = HashSet::new();
    let mut pending_blobs: Vec<(String, Vec<u8>)> = Vec::new();

    let total = collapsed.len();
    for (index, (tbl, pk, op)) in collapsed.into_iter().enumerate() {
        report_progress("打包增量", index + 1, total);
        match tbl.as_str() {
            "item" => {
                if op == "delete" {
                    changes.push(DeltaChange::Item { op, id: pk, row: None });
                } else if let Some(row) = read_item_row(src_db, &pk)? {
                    changes.push(DeltaChange::Item { op: "upsert".into(), id: pk, row: Some(row) });
                } else {
                    changes.push(DeltaChange::Item { op: "delete".into(), id: pk, row: None });
                }
            }
            "tag" => {
                if op == "delete" {
                    changes.push(DeltaChange::Tag { op, id: pk, name: None });
                } else {
                    let name: Option<String> = src_db
                        .query_row("SELECT name FROM tag WHERE id = ?1", [&pk], |r| r.get(0))
                        .optional()
                        .map_err(|e| format!("读取标签失败: {e}"))?;
                    if let Some(n) = name {
                        changes.push(DeltaChange::Tag { op: "upsert".into(), id: pk, name: Some(n) });
                    } else {
                        changes.push(DeltaChange::Tag { op: "delete".into(), id: pk, name: None });
                    }
                }
            }
            "item_tag" => {
                let Some((item_id, tag_id)) = split_composite_pk(&pk) else {
                    continue;
                };
                let tag_name: Option<String> = src_db
                    .query_row("SELECT name FROM tag WHERE id = ?1", [tag_id], |r| r.get(0))
                    .optional()
                    .unwrap_or(None);
                let exists: bool = if op == "delete" {
                    false
                } else {
                    src_db
                        .query_row(
                            "SELECT COUNT(*) > 0 FROM item_tag WHERE item_id = ?1 AND tag_id = ?2",
                            params![item_id, tag_id],
                            |r| r.get(0),
                        )
                        .unwrap_or(false)
                };
                changes.push(DeltaChange::ItemTag {
                    op: if exists { "upsert".into() } else { "delete".into() },
                    item_id: item_id.to_owned(),
                    tag_id: tag_id.to_owned(),
                    tag_name,
                });
            }
            "task" => {
                if op == "delete" {
                    changes.push(DeltaChange::Task { op, id: pk, row: None });
                } else {
                    let row = src_db
                        .query_row(
                            "SELECT id, item_id, description, state, created, completed,
                                    alarm_due, alarm_state, alarm_method, alarm_repeat
                             FROM task WHERE id = ?1",
                            [&pk],
                            |r| {
                                Ok(TaskRow {
                                    id: r.get(0)?,
                                    item_id: r.get(1)?,
                                    description: r.get(2)?,
                                    state: r.get(3)?,
                                    created: r.get(4)?,
                                    completed: r.get(5)?,
                                    alarm_due: r.get(6)?,
                                    alarm_state: r.get(7)?,
                                    alarm_method: r.get(8)?,
                                    alarm_repeat: r.get(9)?,
                                })
                            },
                        )
                        .optional()
                        .map_err(|e| format!("读取待办失败: {e}"))?;
                    if let Some(r) = row {
                        changes.push(DeltaChange::Task { op: "upsert".into(), id: pk, row: Some(r) });
                    } else {
                        changes.push(DeltaChange::Task { op: "delete".into(), id: pk, row: None });
                    }
                }
            }
            "reminder" => {
                if op == "delete" {
                    changes.push(DeltaChange::Reminder { op, item_id: pk, row: None });
                } else {
                    let row = src_db
                        .query_row(
                            "SELECT item_id, due, state, method, repeat FROM reminder WHERE item_id = ?1",
                            [&pk],
                            |r| {
                                Ok(ReminderRow {
                                    item_id: r.get(0)?,
                                    due: r.get(1)?,
                                    state: r.get(2)?,
                                    method: r.get(3)?,
                                    repeat: r.get(4)?,
                                })
                            },
                        )
                        .optional()
                        .map_err(|e| format!("读取提醒失败: {e}"))?;
                    if let Some(r) = row {
                        changes.push(DeltaChange::Reminder {
                            op: "upsert".into(),
                            item_id: pk,
                            row: Some(r),
                        });
                    } else {
                        changes.push(DeltaChange::Reminder {
                            op: "delete".into(),
                            item_id: pk,
                            row: None,
                        });
                    }
                }
            }
            "asset" => {
                if op == "delete" {
                    changes.push(DeltaChange::Asset { op, id: pk, row: None });
                } else {
                    let row: Option<(String, String, Option<String>, Option<String>, Option<String>, Vec<u8>)> = src_db
                        .query_row(
                            "SELECT id, item_id, name, kind, extracted, data FROM asset WHERE id = ?1",
                            [&pk],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                        )
                        .optional()
                        .map_err(|e| format!("读取附件失败: {e}"))?;
                    if let Some((id, item_id, name, kind, extracted, data)) = row {
                        let sha = if data.is_empty() {
                            String::new()
                        } else {
                            let h = sha256_hex(&data);
                            let key = blob_object_key(&blob_dir, &h, encrypted);
                            if blob_keys_set.insert(key.clone()) {
                                if remote_known_blobs.contains(&key) {
                                    skipped_blobs += 1;
                                } else {
                                    pending_blobs.push((key, data));
                                }
                            }
                            h
                        };
                        changes.push(DeltaChange::Asset {
                            op: "upsert".into(),
                            id: id.clone(),
                            row: Some(AssetMetaRow {
                                id,
                                item_id,
                                name,
                                kind,
                                extracted,
                                sha256: sha,
                            }),
                        });
                    } else {
                        changes.push(DeltaChange::Asset { op: "delete".into(), id: pk, row: None });
                    }
                }
            }
            "image" => {
                if op == "delete" {
                    changes.push(DeltaChange::Image { op, item_id: pk, sha256: None });
                } else {
                    let png: Option<Vec<u8>> = src_db
                        .query_row("SELECT png FROM image WHERE item_id = ?1", [&pk], |r| r.get(0))
                        .optional()
                        .map_err(|e| format!("读取图片失败: {e}"))?;
                    if let Some(data) = png {
                        let sha = if data.is_empty() {
                            String::new()
                        } else {
                            let h = sha256_hex(&data);
                            let key = blob_object_key(&blob_dir, &h, encrypted);
                            if blob_keys_set.insert(key.clone()) {
                                if remote_known_blobs.contains(&key) {
                                    skipped_blobs += 1;
                                } else {
                                    pending_blobs.push((key, data));
                                }
                            }
                            h
                        };
                        changes.push(DeltaChange::Image {
                            op: "upsert".into(),
                            item_id: pk,
                            sha256: Some(sha),
                        });
                    } else {
                        changes.push(DeltaChange::Image { op: "delete".into(), item_id: pk, sha256: None });
                    }
                }
            }
            "review_prompt" => {
                changes.push(DeltaChange::ReviewPrompt { op, day: pk });
            }
            "project" => {
                if op == "delete" {
                    changes.push(DeltaChange::Project { op, id: pk, row: None });
                } else {
                    let row = src_db
                        .query_row(
                            "SELECT id, name, description, color, summary, created_at, updated_at
                             FROM project WHERE id = ?1",
                            [&pk],
                            |r| {
                                Ok(ProjectRow {
                                    id: r.get(0)?,
                                    name: r.get(1)?,
                                    description: r.get(2)?,
                                    color: r.get(3)?,
                                    summary: r.get(4)?,
                                    created_at: r.get(5)?,
                                    updated_at: r.get(6)?,
                                })
                            },
                        )
                        .optional()
                        .map_err(|e| format!("读取项目失败: {e}"))?;
                    if let Some(r) = row {
                        changes.push(DeltaChange::Project { op: "upsert".into(), id: pk, row: Some(r) });
                    } else {
                        changes.push(DeltaChange::Project { op: "delete".into(), id: pk, row: None });
                    }
                }
            }
            "project_item" => {
                let Some((project_id, item_id)) = split_composite_pk(&pk) else {
                    continue;
                };
                if op == "delete" {
                    changes.push(DeltaChange::ProjectItem {
                        op,
                        project_id: project_id.to_owned(),
                        item_id: item_id.to_owned(),
                        row: None,
                    });
                } else {
                    let row = src_db
                        .query_row(
                            "SELECT project_id, item_id, position, added_at
                             FROM project_item WHERE project_id = ?1 AND item_id = ?2",
                            params![project_id, item_id],
                            |r| {
                                Ok(ProjectItemRow {
                                    project_id: r.get(0)?,
                                    item_id: r.get(1)?,
                                    position: r.get(2)?,
                                    added_at: r.get(3)?,
                                })
                            },
                        )
                        .optional()
                        .map_err(|e| format!("读取项目关联失败: {e}"))?;
                    if let Some(r) = row {
                        changes.push(DeltaChange::ProjectItem {
                            op: "upsert".into(),
                            project_id: project_id.to_owned(),
                            item_id: item_id.to_owned(),
                            row: Some(r),
                        });
                    } else {
                        changes.push(DeltaChange::ProjectItem {
                            op: "delete".into(),
                            project_id: project_id.to_owned(),
                            item_id: item_id.to_owned(),
                            row: None,
                        });
                    }
                }
            }
            "ai_report" => {
                if op == "delete" {
                    changes.push(DeltaChange::AiReport { op, id: pk, row: None });
                } else {
                    let row = src_db
                        .query_row(
                            "SELECT id, period, mode, title, date_from, date_to, types_json, tag,
                                    include_done_tasks, instruction, source_ids_json, done_task_count, content, created_at
                             FROM ai_report WHERE id = ?1",
                            [&pk],
                            |r| {
                                Ok(AiReportRow {
                                    id: r.get(0)?,
                                    period: r.get(1)?,
                                    mode: r.get(2)?,
                                    title: r.get(3)?,
                                    date_from: r.get(4)?,
                                    date_to: r.get(5)?,
                                    types_json: r.get(6)?,
                                    tag: r.get(7)?,
                                    include_done_tasks: r.get(8)?,
                                    instruction: r.get(9)?,
                                    source_ids_json: r.get(10)?,
                                    done_task_count: r.get(11)?,
                                    content: r.get(12)?,
                                    created_at: r.get(13)?,
                                })
                            },
                        )
                        .optional()
                        .map_err(|e| format!("读取 AI 报告失败: {e}"))?;
                    if let Some(r) = row {
                        changes.push(DeltaChange::AiReport { op: "upsert".into(), id: pk, row: Some(r) });
                    } else {
                        changes.push(DeltaChange::AiReport { op: "delete".into(), id: pk, row: None });
                    }
                }
            }
            "ai_report_run" => {
                if op == "delete" {
                    changes.push(DeltaChange::AiReportRun { op, period: pk, row: None });
                } else {
                    let row = src_db
                        .query_row(
                            "SELECT period, last_slot, updated_at FROM ai_report_run WHERE period = ?1",
                            [&pk],
                            |r| {
                                Ok(AiReportRunRow {
                                    period: r.get(0)?,
                                    last_slot: r.get(1)?,
                                    updated_at: r.get(2)?,
                                })
                            },
                        )
                        .optional()
                        .map_err(|e| format!("读取报告调度状态失败: {e}"))?;
                    if let Some(r) = row {
                        changes.push(DeltaChange::AiReportRun {
                            op: "upsert".into(),
                            period: pk,
                            row: Some(r),
                        });
                    } else {
                        changes.push(DeltaChange::AiReportRun {
                            op: "delete".into(),
                            period: pk,
                            row: None,
                        });
                    }
                }
            }
            "call_history" => {
                if op == "delete" {
                    changes.push(DeltaChange::CallHistory { op, item_id: pk, row: None });
                } else {
                    let row = src_db
                        .query_row(
                            "SELECT item_id, uses, last_used FROM call_history WHERE item_id = ?1",
                            [&pk],
                            |r| {
                                Ok(CallHistoryRow {
                                    item_id: r.get(0)?,
                                    uses: r.get(1)?,
                                    last_used: r.get(2)?,
                                })
                            },
                        )
                        .optional()
                        .map_err(|e| format!("读取调用历史失败: {e}"))?;
                    if let Some(r) = row {
                        changes.push(DeltaChange::CallHistory {
                            op: "upsert".into(),
                            item_id: pk,
                            row: Some(r),
                        });
                    } else {
                        changes.push(DeltaChange::CallHistory {
                            op: "delete".into(),
                            item_id: pk,
                            row: None,
                        });
                    }
                }
            }
            _ => return Err(format!("不支持的增量表: {tbl}")),
        }
    }

    let item_count: i64 = src_db
        .query_row("SELECT COUNT(*) FROM item WHERE deleted_at IS NULL", [], |r| {
            r.get(0)
        })
        .unwrap_or(0);
    let asset_count: i64 = src_db
        .query_row("SELECT COUNT(*) FROM asset", [], |r| r.get(0))
        .unwrap_or(0);
    let image_count: i64 = src_db
        .query_row("SELECT COUNT(*) FROM image", [], |r| r.get(0))
        .unwrap_or(0);

    // Release SQLite read lock BEFORE any network blob / delta / manifest uploads.
    let (history_seq,history)=crate::versions::outgoing(&read)?;
    let sync_details = sync_log::details(src_db, false)?;
    read.commit().map_err(|e| e.to_string())?;

    // Phase 2: Lock-free concurrent blob uploads + delta upload + idempotent manifest commit.
    let (uploaded_blobs, extra_skipped) = upload_pending_blobs(storage, enc_key, pending_blobs)?;
    skipped_blobs += extra_skipped;

    report_progress("上传增量包", 0, 0);
    let change_count = changes.len();
    let ts = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let delta_id = format!("d-{ts}-{}", &uuid()[..8]);
    let created_at = now_rfc3339();
    let device = device_name();

    let payload = DeltaPayload {
        history,
        version: 1,
        id: delta_id.clone(),
        parent_id: parent_head.to_owned(),
        created_at: created_at.clone(),
        device: device.clone(),
        changes,
    };
    let json_bytes =
        serde_json::to_vec(&payload).map_err(|e| format!("序列化增量包失败: {e}"))?;
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(&json_bytes)
        .map_err(|e| format!("压缩增量包失败: {e}"))?;
    let gz_bytes = encoder
        .finish()
        .map_err(|e| format!("完成压缩增量包失败: {e}"))?;
    let plain_sha256 = sha256_hex(&gz_bytes);
    let upload_bytes = match enc_key {
        Some(k) => encrypt_bytes(k, &gz_bytes)?,
        None => gz_bytes,
    };

    let ext = if encrypted { "json.gz.enc" } else { "json.gz" };
    let delta_key = format!("deltas/{delta_id}.{ext}");
    storage.put(&delta_key, &upload_bytes)?;

    let mut blob_keys: Vec<String> = blob_keys_set.into_iter().collect();
    blob_keys.sort();

    let delta_meta = DeltaMeta {
        id: delta_id.clone(),
        parent_id: parent_head.to_owned(),
        key: delta_key.clone(),
        created_at: created_at.clone(),
        device: device.clone(),
        change_count,
        bytes: upload_bytes.len() as u64,
        uploaded_blobs,
        encrypted,
        sha256: plain_sha256.clone(),
        blob_keys: blob_keys.clone(),
    };

    manifest.version = 2;
    manifest.updated_at = created_at.clone();
    manifest.latest_id = Some(delta_id.clone());
    manifest.record_sync(sync_title, sync_details, &delta_id, &created_at,
        &device, change_count, true, enc_key)?;
    manifest.deltas.push(delta_meta);

    commit_manifest_idempotent(
        src_db,
        storage,
        manifest,
        remote_fp,
        &delta_id,
        snapshot_rev,
        max_seq,
    )?;
    src_db.execute("UPDATE text_version SET pending=0 WHERE pending=1 AND seq<=?",[history_seq]).map_err(|e|e.to_string())?;

    let snap_view = SnapshotMeta {
        id: delta_id,
        key: delta_key,
        created_at,
        device,
        item_count,
        asset_count,
        image_count,
        db_bytes: upload_bytes.len() as u64,
        uploaded_blobs,
        encrypted,
        sha256: plain_sha256,
        blob_keys,
        pending_changes: 0,
    };

    Ok(BackupOutcome::Saved(BackupResult {
        snapshot: snap_view,
        snapshots: manifest.snapshots.clone(),
        uploaded_blobs,
        skipped_blobs,
        pruned: 0,
        cleanup_failed: 0,
        ms: started.elapsed().as_millis() as u64,
        incremental: true,
        change_count,
        delta_count: manifest.deltas.len(),
    }))
}

fn download_delta(
    storage: &dyn BackupStorage,
    meta: &DeltaMeta,
    enc_key: Option<&[u8; 32]>,
) -> std::result::Result<DeltaPayload, String> {
    let raw = storage
        .get(&meta.key)?
        .ok_or_else(|| format!("增量包缺失: {}", meta.key))?;
    let gz = match enc_key {
        Some(k) if meta.encrypted => decrypt_bytes(k, &raw)?,
        _ => raw,
    };
    if !meta.sha256.is_empty() && sha256_hex(&gz) != meta.sha256 {
        return Err(format!("增量包校验失败: {}", meta.id));
    }
    let mut decoder = GzDecoder::new(&gz[..]);
    let payload: DeltaPayload = serde_json::from_reader(&mut decoder).map_err(|e| format!("解析增量包失败: {e}"))?;
    if payload.id != meta.id || payload.parent_id != meta.parent_id {
        return Err("增量包版本与清单不符".into());
    }
    Ok(payload)
}

fn fetch_blob_or_local(
    dst_db: &Connection,
    local_ro: Option<&Connection>,
    storage: &dyn BackupStorage,
    blob_dir: &str,
    encrypted: bool,
    enc_key: Option<&[u8; 32]>,
    kind: &str,
    ref_id: &str,
    sha256: &str,
) -> std::result::Result<(Vec<u8>, bool), String> {
    if sha256.is_empty() {
        return Ok((Vec::new(), false));
    }
    if let Some(bytes) = find_local_blob_bytes(dst_db, kind, ref_id, sha256) {
        return Ok((bytes, false));
    }
    if let Some(ro) = local_ro {
        if let Some(bytes) = find_local_blob_bytes(ro, kind, ref_id, sha256) {
            return Ok((bytes, false));
        }
    }
    let blob_key = blob_object_key(blob_dir, sha256, encrypted);
    let payload = storage
        .get(&blob_key)?
        .ok_or_else(|| format!("缺少附件数据块: {blob_key}"))?;
    let plain = match enc_key {
        Some(k) if encrypted => decrypt_bytes(k, &payload)?,
        _ => payload,
    };
    if sha256_hex(&plain) != sha256 {
        return Err(format!("附件数据块校验失败: {sha256}"));
    }
    Ok((plain, true))
}

fn apply_change_list(
    tx: &Connection,
    local_ro: Option<&Connection>,
    storage: &dyn BackupStorage,
    blob_dir: &str,
    encrypted: bool,
    enc_key: Option<&[u8; 32]>,
    changes: &[DeltaChange],
    skip_items: &HashSet<String>,
) -> std::result::Result<(usize, usize, usize), String> {
    let mut applied = 0usize;
    let mut downloaded_blobs = 0usize;
    let mut skipped_blobs = 0usize;

    // Pass 1: independent parent entities (item, tag, project, review_prompt, ai_report, ai_report_run)
    for ch in changes {
        match ch {
            DeltaChange::Item { op, id, row } => {
                if skip_items.contains(id) {
                    continue;
                }
                if op == "delete" {
                    tx.execute("DELETE FROM item WHERE id = ?1", [id])
                        .map_err(|e| format!("应用删除记录失败: {e}"))?;
                    applied += 1;
                } else if let Some(r) = row {
                    let digest = STANDARD.decode(&r.digest_b64).unwrap_or_default();
                    let exists: bool = tx
                        .query_row("SELECT COUNT(*) > 0 FROM item WHERE id = ?1", [&r.id], |row| {
                            row.get(0)
                        })
                        .unwrap_or(false);
                    if exists {
                        tx.execute(
                            "UPDATE item SET digest=?2, body=?3, updated_at=?4, revision=max(revision,?5)+1,
                                             status=?6, deleted_at=?7, stage=?8, reviewed=?9
                             WHERE id=?1",
                            params![
                                &r.id, digest, &r.body, &r.updated_at, r.revision, &r.status,
                                &r.deleted_at, &r.stage, &r.reviewed
                            ],
                        )
                        .map_err(|e| format!("应用更新记录失败: {e}"))?;
                    } else {
                        // Guard UNIQUE(author, request)
                        let collision: Option<String> = tx
                            .query_row(
                                "SELECT id FROM item WHERE author=?1 AND request=?2",
                                params![&r.author, &r.request],
                                |row| row.get(0),
                            )
                            .optional()
                            .unwrap_or(None);
                        if let Some(existing_id) = collision {
                            if skip_items.contains(&existing_id) {
                                continue;
                            }
                            tx.execute(
                                "UPDATE item SET digest=?2, body=?3, updated_at=?4, revision=max(revision,?5)+1,
                                                 status=?6, deleted_at=?7, stage=?8, reviewed=?9
                                 WHERE id=?1",
                                params![
                                    &existing_id, digest, &r.body, &r.updated_at, r.revision,
                                    &r.status, &r.deleted_at, &r.stage, &r.reviewed
                                ],
                            )
                            .map_err(|e| format!("应用更新同请求记录失败: {e}"))?;
                        } else {
                            tx.execute(
                                "INSERT INTO item(id, author, request, digest, body, created_at, updated_at, revision, status, deleted_at, stage, reviewed)
                                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                                params![
                                    &r.id, &r.author, &r.request, digest, &r.body, &r.created_at,
                                    &r.updated_at, r.revision, &r.status, &r.deleted_at, &r.stage,
                                    &r.reviewed
                                ],
                            )
                            .map_err(|e| format!("应用新增记录失败: {e}"))?;
                        }
                    }
                    applied += 1;
                }
            }
            DeltaChange::Tag { op, id, name } => {
                if op == "delete" {
                    let _ = tx.execute("DELETE FROM tag WHERE id = ?1", [id]);
                    applied += 1;
                } else if let Some(n) = name {
                    let existing_by_name: Option<String> = tx
                        .query_row("SELECT id FROM tag WHERE name = ?1 COLLATE NOCASE", [n], |r| {
                            r.get(0)
                        })
                        .optional()
                        .unwrap_or(None);
                    match existing_by_name.as_deref() {
                        None => {
                            // Never use INSERT OR REPLACE on tag: REPLACE deletes the parent row
                            // and triggers ON DELETE CASCADE, wiping all item_tag links!
                            tx.execute(
                                "INSERT INTO tag(id, name) VALUES(?1, ?2)
                                 ON CONFLICT(id) DO UPDATE SET name = excluded.name",
                                params![id, n],
                            )
                            .map_err(|e| format!("应用标签失败: {e}"))?;
                        }
                        Some(same_id) if same_id == id => {
                            tx.execute("UPDATE tag SET name = ?2 WHERE id = ?1", params![id, n])
                                .map_err(|e| format!("更新标签大小写失败: {e}"))?;
                        }
                        Some(other_id) => {
                            let other_vacating = changes.iter().any(|c| match c {
                                DeltaChange::Tag {
                                    op: cop,
                                    id: cid,
                                    name: cname,
                                } if cid == other_id => {
                                    cop == "delete"
                                        || cname
                                            .as_deref()
                                            .is_none_or(|cn| cn.to_lowercase() != n.to_lowercase())
                                }
                                _ => false,
                            });
                            if other_vacating {
                                // `other_id` is being renamed away or deleted in the same delta batch
                                // (e.g. swapping two tag names): park `other_id` under a temporary name
                                // so `id` can claim `n` without merging or losing either tag's links!
                                let tmp_name = format!("__swap__{}", uuid());
                                tx.execute(
                                    "UPDATE tag SET name = ?2 WHERE id = ?1",
                                    params![other_id, &tmp_name],
                                )
                                .map_err(|e| format!("暂存互换标签名失败: {e}"))?;
                                tx.execute(
                                    "INSERT INTO tag(id, name) VALUES(?1, ?2)
                                     ON CONFLICT(id) DO UPDATE SET name = excluded.name",
                                    params![id, n],
                                )
                                .map_err(|e| format!("应用互换标签失败: {e}"))?;
                            } else {
                                // Genuine cross-device same-name tag collision: migrate any local
                                // item_tag links from `id` to `other_id` before removing `id`.
                                let id_exists: bool = tx
                                    .query_row(
                                        "SELECT EXISTS(SELECT 1 FROM tag WHERE id = ?1)",
                                        [id],
                                        |r| r.get(0),
                                    )
                                    .unwrap_or(false);
                                if id_exists {
                                    tx.execute(
                                        "INSERT OR IGNORE INTO item_tag(item_id, tag_id)
                                         SELECT item_id, ?1 FROM item_tag WHERE tag_id = ?2",
                                        params![other_id, id],
                                    )
                                    .map_err(|e| format!("迁移同名标签关联失败: {e}"))?;
                                    tx.execute("DELETE FROM tag WHERE id = ?1", [id])
                                        .map_err(|e| format!("合并同名标签失败: {e}"))?;
                                }
                            }
                        }
                    }
                    applied += 1;
                }
            }
            DeltaChange::Project { op, id, row } => {
                if op == "delete" {
                    let _ = tx.execute("DELETE FROM project WHERE id = ?1", [id]);
                    applied += 1;
                } else if let Some(r) = row {
                    tx.execute(
                        "INSERT INTO project(id, name, description, color, summary, created_at, updated_at)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(id) DO UPDATE SET
                           name=excluded.name, description=excluded.description,
                           color=excluded.color, summary=excluded.summary, updated_at=excluded.updated_at",
                        params![&r.id, &r.name, &r.description, &r.color, &r.summary, &r.created_at, &r.updated_at],
                    )
                    .map_err(|e| format!("应用项目失败: {e}"))?;
                    applied += 1;
                }
            }
            DeltaChange::ReviewPrompt { op, day } => {
                if op == "delete" {
                    let _ = tx.execute("DELETE FROM review_prompt WHERE day = ?1", [day]);
                } else {
                    let _ = tx.execute("INSERT OR IGNORE INTO review_prompt(day) VALUES(?1)", [day]);
                }
                applied += 1;
            }
            DeltaChange::AiReport { op, id, row } => {
                if op == "delete" {
                    let _ = tx.execute("DELETE FROM ai_report WHERE id = ?1", [id]);
                    applied += 1;
                } else if let Some(r) = row {
                    tx.execute(
                        "INSERT INTO ai_report(
                            id, period, mode, title, date_from, date_to, types_json, tag,
                            include_done_tasks, instruction, source_ids_json, done_task_count, content, created_at
                         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
                         ON CONFLICT(id) DO UPDATE SET
                           period=excluded.period, mode=excluded.mode, title=excluded.title,
                           date_from=excluded.date_from, date_to=excluded.date_to,
                           types_json=excluded.types_json, tag=excluded.tag,
                           include_done_tasks=excluded.include_done_tasks,
                           instruction=excluded.instruction,
                           source_ids_json=excluded.source_ids_json,
                           done_task_count=excluded.done_task_count,
                           content=excluded.content, created_at=excluded.created_at",
                        params![
                            &r.id, &r.period, &r.mode, &r.title, &r.date_from, &r.date_to,
                            &r.types_json, &r.tag, r.include_done_tasks, &r.instruction,
                            &r.source_ids_json, r.done_task_count, &r.content, &r.created_at
                        ],
                    )
                    .map_err(|e| format!("应用 AI 报告失败: {e}"))?;
                    applied += 1;
                }
            }
            DeltaChange::AiReportRun { op, period, row } => {
                if op == "delete" {
                    let _ = tx.execute("DELETE FROM ai_report_run WHERE period = ?1", [period]);
                    applied += 1;
                } else if let Some(r) = row {
                    tx.execute(
                        "INSERT INTO ai_report_run(period, last_slot, updated_at) VALUES(?1,?2,?3)
                         ON CONFLICT(period) DO UPDATE SET
                           last_slot=CASE WHEN excluded.updated_at > ai_report_run.updated_at THEN excluded.last_slot ELSE ai_report_run.last_slot END,
                           updated_at=CASE WHEN excluded.updated_at > ai_report_run.updated_at THEN excluded.updated_at ELSE ai_report_run.updated_at END",
                        params![&r.period, &r.last_slot, &r.updated_at],
                    )
                    .map_err(|e| format!("应用报告调度状态失败: {e}"))?;
                    applied += 1;
                }
            }
            _ => {}
        }
    }

    // Pass 2: child entities depending on item / tag / project
    for ch in changes {
        match ch {
            DeltaChange::ItemTag { op, item_id, tag_id, tag_name } => {
                if skip_items.contains(item_id) {
                    continue;
                }
                let resolved_tag_id = if let Some(name) = tag_name {
                    tx.query_row("SELECT id FROM tag WHERE name = ?1 COLLATE NOCASE", [name], |r| {
                        r.get::<_, String>(0)
                    })
                    .optional()
                    .unwrap_or(None)
                    .unwrap_or_else(|| tag_id.clone())
                } else {
                    tag_id.clone()
                };
                if op == "delete" {
                    let _ = tx.execute(
                        "DELETE FROM item_tag WHERE item_id = ?1 AND tag_id = ?2",
                        params![item_id, &resolved_tag_id],
                    );
                    if resolved_tag_id != *tag_id {
                        let _ = tx.execute(
                            "DELETE FROM item_tag WHERE item_id = ?1 AND tag_id = ?2",
                            params![item_id, tag_id],
                        );
                    }
                    applied += 1;
                } else {
                    if let Some(name) = tag_name {
                        let _ = tx.execute(
                            "INSERT OR IGNORE INTO tag(id, name) VALUES(?1, ?2)",
                            params![&resolved_tag_id, name],
                        );
                    }
                    let _ = tx.execute(
                        "INSERT OR IGNORE INTO item_tag(item_id, tag_id) VALUES(?1, ?2)",
                        params![item_id, &resolved_tag_id],
                    );
                    applied += 1;
                }
            }
            DeltaChange::Task { op, id, row } => {
                if let Some(r) = row {
                    if skip_items.contains(&r.item_id) {
                        continue;
                    }
                }
                if op == "delete" {
                    let owner: Option<String> = tx
                        .query_row("SELECT item_id FROM task WHERE id = ?1", [id], |r| r.get(0))
                        .optional()
                        .unwrap_or(None);
                    if owner.as_deref().is_some_and(|oid| skip_items.contains(oid)) {
                        continue;
                    }
                    let _ = tx.execute("DELETE FROM task WHERE id = ?1", [id]);
                    applied += 1;
                } else if let Some(r) = row {
                    let item_exists: bool = tx
                        .query_row("SELECT COUNT(*) > 0 FROM item WHERE id = ?1", [&r.item_id], |x| {
                            x.get(0)
                        })
                        .unwrap_or(false);
                    if !item_exists {
                        continue;
                    }
                    tx.execute(
                        "INSERT INTO task(id, item_id, description, state, created, completed, alarm_due, alarm_state, alarm_method, alarm_repeat)
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                         ON CONFLICT(id) DO UPDATE SET
                           item_id=excluded.item_id, description=excluded.description,
                           state=excluded.state, created=excluded.created,
                           completed=excluded.completed, alarm_due=excluded.alarm_due,
                           alarm_state=excluded.alarm_state, alarm_method=excluded.alarm_method,
                           alarm_repeat=excluded.alarm_repeat",
                        params![
                            &r.id, &r.item_id, &r.description, &r.state, &r.created, &r.completed,
                            &r.alarm_due, &r.alarm_state, &r.alarm_method, &r.alarm_repeat
                        ],
                    )
                    .map_err(|e| format!("应用待办失败: {e}"))?;
                    applied += 1;
                }
            }
            DeltaChange::Reminder { op, item_id, row } => {
                if skip_items.contains(item_id) {
                    continue;
                }
                if op == "delete" {
                    let _ = tx.execute("DELETE FROM reminder WHERE item_id = ?1", [item_id]);
                    applied += 1;
                } else if let Some(r) = row {
                    let item_exists: bool = tx
                        .query_row("SELECT COUNT(*) > 0 FROM item WHERE id = ?1", [&r.item_id], |x| {
                            x.get(0)
                        })
                        .unwrap_or(false);
                    if !item_exists {
                        continue;
                    }
                    tx.execute(
                        "INSERT INTO reminder(item_id, due, state, method, repeat)
                         VALUES(?1,?2,?3,?4,?5)
                         ON CONFLICT(item_id) DO UPDATE SET
                           due=excluded.due, state=excluded.state,
                           method=excluded.method, repeat=excluded.repeat",
                        params![&r.item_id, &r.due, &r.state, &r.method, &r.repeat],
                    )
                    .map_err(|e| format!("应用提醒失败: {e}"))?;
                    applied += 1;
                }
            }
            DeltaChange::Asset { op, id, row } => {
                if let Some(r) = row {
                    if skip_items.contains(&r.item_id) {
                        continue;
                    }
                }
                if op == "delete" {
                    let owner: Option<String> = tx
                        .query_row("SELECT item_id FROM asset WHERE id = ?1", [id], |r| r.get(0))
                        .optional()
                        .unwrap_or(None);
                    if owner.as_deref().is_some_and(|oid| skip_items.contains(oid)) {
                        continue;
                    }
                    let _ = tx.execute("DELETE FROM asset WHERE id = ?1", [id]);
                    applied += 1;
                } else if let Some(r) = row {
                    let item_exists: bool = tx
                        .query_row("SELECT COUNT(*) > 0 FROM item WHERE id = ?1", [&r.item_id], |x| {
                            x.get(0)
                        })
                        .unwrap_or(false);
                    if !item_exists {
                        continue;
                    }
                    let (data, downloaded) = fetch_blob_or_local(
                        tx,
                        local_ro,
                        storage,
                        blob_dir,
                        encrypted,
                        enc_key,
                        "asset",
                        &r.id,
                        &r.sha256,
                    )?;
                    if downloaded {
                        downloaded_blobs += 1;
                    } else if !r.sha256.is_empty() {
                        skipped_blobs += 1;
                    }
                    tx.execute(
                        "INSERT INTO asset(id, item_id, name, kind, extracted, data)
                         VALUES(?1,?2,?3,?4,?5,?6)
                         ON CONFLICT(id) DO UPDATE SET
                           item_id=excluded.item_id, name=excluded.name, kind=excluded.kind,
                           extracted=excluded.extracted, data=excluded.data",
                        params![&r.id, &r.item_id, &r.name, &r.kind, &r.extracted, data],
                    )
                    .map_err(|e| format!("应用附件失败: {e}"))?;
                    applied += 1;
                }
            }
            DeltaChange::Image { op, item_id, sha256 } => {
                if skip_items.contains(item_id) {
                    continue;
                }
                if op == "delete" {
                    let _ = tx.execute("DELETE FROM image WHERE item_id = ?1", [item_id]);
                    applied += 1;
                } else if let Some(sha) = sha256 {
                    let item_exists: bool = tx
                        .query_row("SELECT COUNT(*) > 0 FROM item WHERE id = ?1", [item_id], |x| {
                            x.get(0)
                        })
                        .unwrap_or(false);
                    if !item_exists {
                        continue;
                    }
                    let (png, downloaded) = fetch_blob_or_local(
                        tx,
                        local_ro,
                        storage,
                        blob_dir,
                        encrypted,
                        enc_key,
                        "image",
                        item_id,
                        sha,
                    )?;
                    if downloaded {
                        downloaded_blobs += 1;
                    } else if !sha.is_empty() {
                        skipped_blobs += 1;
                    }
                    tx.execute(
                        "INSERT INTO image(item_id, png) VALUES(?1, ?2)
                         ON CONFLICT(item_id) DO UPDATE SET png = excluded.png",
                        params![item_id, png],
                    )
                    .map_err(|e| format!("应用图片失败: {e}"))?;
                    applied += 1;
                }
            }
            DeltaChange::ProjectItem { op, project_id, item_id, row } => {
                if skip_items.contains(item_id) {
                    continue;
                }
                if op == "delete" {
                    let _ = tx.execute(
                        "DELETE FROM project_item WHERE project_id = ?1 AND item_id = ?2",
                        params![project_id, item_id],
                    );
                    applied += 1;
                } else if let Some(r) = row {
                    let parents_exist: bool = tx
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM project WHERE id = ?1)
                                AND EXISTS(SELECT 1 FROM item WHERE id = ?2)",
                            params![&r.project_id, &r.item_id],
                            |x| x.get(0),
                        )
                        .unwrap_or(false);
                    if !parents_exist {
                        continue;
                    }
                    tx.execute(
                        "INSERT INTO project_item(project_id, item_id, position, added_at)
                         VALUES(?1,?2,?3,?4)
                         ON CONFLICT(project_id, item_id) DO UPDATE SET
                           position=excluded.position, added_at=excluded.added_at",
                        params![&r.project_id, &r.item_id, r.position, &r.added_at],
                    )
                    .map_err(|e| format!("应用项目关联失败: {e}"))?;
                    applied += 1;
                }
            }
            DeltaChange::CallHistory { op, item_id, row } => {
                if skip_items.contains(item_id) {
                    continue;
                }
                if !tx.table_exists(None, "call_history").unwrap_or(false) {
                    continue;
                }
                if op == "delete" {
                    let _ = tx.execute("DELETE FROM call_history WHERE item_id = ?1", [item_id]);
                    applied += 1;
                } else if let Some(r) = row {
                    let item_exists: bool = tx
                        .query_row("SELECT COUNT(*) > 0 FROM item WHERE id = ?1", [&r.item_id], |x| {
                            x.get(0)
                        })
                        .unwrap_or(false);
                    if !item_exists {
                        continue;
                    }
                    tx.execute(
                        "INSERT INTO call_history(item_id, uses, last_used) VALUES(?1, ?2, ?3)
                         ON CONFLICT(item_id) DO UPDATE SET
                           uses = MAX(call_history.uses, excluded.uses),
                           last_used = MAX(call_history.last_used, excluded.last_used)
                         WHERE excluded.uses > call_history.uses
                            OR excluded.last_used > call_history.last_used",
                        params![&r.item_id, r.uses, r.last_used],
                    )
                    .map_err(|e| format!("应用调用记录失败: {e}"))?;
                    applied += 1;
                }
            }
            _ => {}
        }
    }

    Ok((applied, downloaded_blobs, skipped_blobs))
}

pub(super) fn replay_deltas_onto_db(
    dst_db: &Connection,
    local_ro: Option<&Connection>,
    storage: &dyn BackupStorage,
    manifest: &Manifest,
    deltas: &[DeltaMeta],
    enc_key: Option<&[u8; 32]>,
) -> std::result::Result<(usize, usize), String> {
    let encrypted = enc_key.is_some();
    let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| encrypted));
    let empty_skip = HashSet::new();
    let mut total_changes = 0usize;
    let mut total_blobs = 0usize;
    for d in deltas {
        let payload = download_delta(storage, d, enc_key)?;
        crate::versions::receive(dst_db,&payload.history)?;
        let (applied, dl, _) = apply_change_list(
            dst_db,
            local_ro,
            storage,
            &blob_dir,
            d.encrypted,
            enc_key,
            &payload.changes,
            &empty_skip,
        )?;
        crate::versions::replayed(dst_db)?;
        total_changes += applied;
        total_blobs += dl;
    }
    Ok((total_changes, total_blobs))
}

/// Fast-forward pull when local has no unpushed changes (RemoteAhead).
/// Uses incremental deltas whenever local `head` is on the current delta chain;
/// otherwise falls back to full restore (still skipping locally cached blobs).
pub fn pull_latest(
    settings: &Settings,
    cfg: &BackupConfig,
) -> std::result::Result<PullResult, String> {
    pull_checked(settings, cfg, false)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PullSummary {
    pub added: usize,
    pub updated: usize,
    pub deleted: usize,
    pub details: Vec<(String, String, String)>,
    pub other: BTreeMap<String, usize>,
}

type Touched = BTreeMap<String, (Option<ItemRow>, Vec<String>)>;

impl PullSummary {
    fn collect(&mut self, db: &Connection, touched: &mut Touched, ch: &DeltaChange) -> Result<(), String> {
        let kind = match ch {
            DeltaChange::Item { .. } => "",
            DeltaChange::ItemTag { .. } | DeltaChange::Tag { .. } => "标签",
            DeltaChange::Task { .. } => "任务",
            DeltaChange::Reminder { .. } => "提醒",
            DeltaChange::Asset { .. } => "附件",
            DeltaChange::Image { .. } => "图片",
            DeltaChange::ProjectItem { .. } | DeltaChange::Project { .. } => "项目",
            DeltaChange::ReviewPrompt { .. } => "回顾",
            DeltaChange::AiReport { .. } | DeltaChange::AiReportRun { .. } => "报告",
            DeltaChange::CallHistory { .. } => {
                *self.other.entry("调用记录".into()).or_default() += 1;
                return Ok(());
            }
        };
        let owner = match ch {
            DeltaChange::Item { id, .. } => Some(id.clone()),
            _ => related_owner(db, ch)?,
        };
        if let Some(id) = owner {
            if !touched.contains_key(&id) {
                touched.insert(id.clone(), (read_item_row(db, &id)?, Vec::new()));
            }
            let fields = &mut touched.get_mut(&id).unwrap().1;
            if !kind.is_empty() && !fields.iter().any(|k| k == kind) {
                fields.push(kind.into());
            }
        } else {
            *self.other.entry(kind.into()).or_default() += 1;
        }
        Ok(())
    }

    fn compare(&mut self, before: Option<ItemRow>, after: Option<ItemRow>, mut fields: Vec<String>) {
        let action = match (&before, &after) {
            (None, None) => return,
            (None, Some(row)) => {
                self.added += 1;
                if row.deleted_at.is_some() { "新增至回收站" } else { "新增" }
            }
            (Some(_), None) => { self.deleted += 1; "彻底删除" }
            (Some(a), Some(b)) if a.deleted_at.is_none() && b.deleted_at.is_some() => {
                self.deleted += 1;
                "移入回收站"
            }
            (Some(a), Some(b)) => {
                if fields.is_empty() && items_meaningfully_equal(a, b) { return; }
                if a.body != b.body { fields.push("内容".into()); }
                if a.status != b.status || a.stage != b.stage { fields.push("状态".into()); }
                if a.reviewed != b.reviewed { fields.push("回顾".into()); }
                self.updated += 1;
                if a.deleted_at.is_some() && b.deleted_at.is_none() { "恢复" } else { "更新" }
            }
        };
        if self.details.len() < 100 {
            let row = after.as_ref().or(before.as_ref()).unwrap();
            self.details.push((action.into(), item_title_and_preview(&row.body).0, fields.join("、")));
        }
    }

    pub(super) fn full(db: &Connection) -> Result<Self, String> {
        let mut summary = Self::default();
        let related = related_changes(db, "incoming")?;
        let mut stmt = db.prepare("SELECT id FROM main.item UNION SELECT id FROM incoming.item")
            .map_err(|e| e.to_string())?;
        let ids = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
        for id in ids {
            let id = id.map_err(|e| e.to_string())?;
            let before = read_item_row(db, &id)?;
            let mut fields = Vec::new();
            if before.is_some() && related.contains(&id) { fields.push("关联数据".into()); }
            summary.compare(before, read_item_from(db, &id, true)?, fields);
        }
        for (table, label) in [
            ("tag", "标签"), ("project", "项目"), ("review_prompt", "回顾"),
            ("ai_report", "报告"), ("ai_report_run", "报告运行记录"),
        ] {
            let sql = format!("SELECT
                (SELECT COUNT(*) FROM (SELECT * FROM main.{table} EXCEPT SELECT * FROM incoming.{table})) +
                (SELECT COUNT(*) FROM (SELECT * FROM incoming.{table} EXCEPT SELECT * FROM main.{table}))");
            let count: usize = db.query_row(&sql, [], |r| r.get(0)).map_err(|e| e.to_string())?;
            if count > 0 { summary.other.insert(format!("{label}差异行"), count); }
        }
        Ok(summary)
    }
}

pub fn pull_incremental(settings: &Settings, cfg: &BackupConfig) -> Result<PullResult, String> {
    pull_checked(settings, cfg, true)
}

fn pull_checked(settings: &Settings, cfg: &BackupConfig, incremental_only: bool) -> Result<PullResult, String> {
    report_progress("检查云端增量", 0, 0);
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    let fp = remote_fingerprint(cfg);
    let manifest = load_manifest_cached(storage.as_ref(), &fp)?
        .ok_or_else(|| "远端尚未找到任何备份记录".to_owned())?;
    let Some(remote_head) = manifest.current_head_id().map(str::to_owned) else {
        return Err("远端没有任何可拉取的版本".into());
    };

    let enc_key = if manifest.encrypted {
        Some(verify_restore_key(&cfg.password, &manifest)?)
    } else {
        None
    };

    let mut db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    ensure_remote_state(&db, &fp).map_err(|e| format!("初始化备份目标状态失败: {e}"))?;
    reconcile_pending_commit(&db, Some(&manifest), &fp)?;

    let (head, local_dirty, _, _, _, _) = read_local_sync_state(&db)?;

    if head == remote_head && !local_dirty {
        let item_count: i64 = db
            .query_row("SELECT COUNT(*) FROM item WHERE deleted_at IS NULL", [], |r| r.get(0))
            .unwrap_or(0);
        return Ok(PullResult {
            summary: PullSummary::default(),
            head_id: head,
            incremental: true,
            applied_deltas: 0,
            applied_changes: 0,
            downloaded_blobs: 0,
            skipped_blobs: 0,
            item_count,
            library_id: settings.library_id.clone(),
            ms: started.elapsed().as_millis() as u64,
        });
    }

    if local_dirty {
        return Err("本地存在未同步的修改，请使用冲突合并流程".into());
    }

    if let Some(deltas) = manifest.deltas_after(&head) {
        let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| manifest.encrypted));
        let mut payloads = Vec::with_capacity(deltas.len());
        for d in deltas {
            payloads.push((d.encrypted, download_delta(storage.as_ref(), d, enc_key.as_ref())?));
        }
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| format!("开启增量拉取事务失败: {e}"))?;
        check_pull_state(&tx, &head, &fp)?;
        crate::versions::flush(&tx)?;
        let empty_skip = HashSet::new();
        let mut applied_changes = 0usize;
        let mut downloaded_blobs = 0usize;
        let mut skipped_blobs = 0usize;
        let mut summary = PullSummary::default();
        let mut touched = Touched::new();
        for (enc, p) in &payloads {
            crate::versions::receive(&tx,&p.history)?;
            for change in &p.changes {
                summary.collect(&tx, &mut touched, change)?;
            }
            let (ap, dl, sk) = apply_change_list(
                &tx,
                None,
                storage.as_ref(),
                &blob_dir,
                *enc,
                enc_key.as_ref(),
                &p.changes,
                &empty_skip,
            )?;
            applied_changes += ap;
            downloaded_blobs += dl;
            skipped_blobs += sk;
        }
        crate::versions::replayed(&tx)?;
        for (id, (before, fields)) in touched {
            summary.compare(before, read_item_row(&tx, &id)?, fields);
        }
        // Clear trigger noise generated while replaying remote deltas, and mark synced at remote_head.
        tx.execute_batch("DELETE FROM text_base; DELETE FROM _sync_changelog;")
            .map_err(|e| format!("清理拉取日志失败: {e}"))?;
        tx.execute(
            "UPDATE _backup_state
             SET saved = rev, head = ?1, remote_fp = ?2,
                 pending_head = '', pending_rev = -1, pending_seq = 0",
            params![&remote_head, &fp],
        )
        .map_err(|e| format!("更新拉取状态失败: {e}"))?;
        let item_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM item WHERE deleted_at IS NULL", [], |r| r.get(0))
            .unwrap_or(0);
        tx.commit().map_err(|e| format!("提交增量拉取事务失败: {e}"))?;

        return Ok(PullResult {
            summary,
            head_id: remote_head,
            incremental: true,
            applied_deltas: deltas.len(),
            applied_changes,
            downloaded_blobs,
            skipped_blobs,
            item_count,
            library_id: settings.library_id.clone(),
            ms: started.elapsed().as_millis() as u64,
        });
    }

    if incremental_only { return Err("需要全量恢复，请手动拉取".into()); }
    drop(db);
    // Fallback: head was compacted or empty -> full overwrite restore (still reuses local blobs!)
    let restored = restore_checked(settings, cfg, None, RestoreMode::Overwrite, Some((&head, &remote_head)))?;
    Ok(PullResult {
        summary: restored.summary,
        head_id: restored.snapshot_id,
        incremental: false,
        applied_deltas: manifest.deltas.len(),
        applied_changes: restored.item_count as usize,
        downloaded_blobs: restored.restored_blobs,
        skipped_blobs: 0,
        item_count: restored.item_count,
        library_id: restored.library_id,
        ms: started.elapsed().as_millis() as u64,
    })
}

pub(super) fn item_title_and_preview(body_str: &str) -> (String, String) {
    let v: Value = serde_json::from_str(body_str).unwrap_or(Value::Null);
    let title = v["title"].as_str().unwrap_or("").trim();
    let content = v["content"].as_str().unwrap_or("").trim();
    let note = v["note"].as_str().unwrap_or("").trim();
    let display_title = if !title.is_empty() {
        title.chars().take(60).collect()
    } else if let Some(first) = content.lines().find(|l| !l.trim().is_empty()) {
        first.trim().chars().take(60).collect()
    } else {
        "无标题".to_owned()
    };
    let preview_src = if !content.is_empty() { content } else { note };
    let preview: String = preview_src.chars().take(160).collect();
    (display_title, preview)
}

fn clip_chars(s: &str, max: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn sync_change_json(
    kind: &str,
    row: &ItemRow,
    fields: Vec<(String, String, String)>,
    from_base: bool,
) -> Value {
    let (title, preview) = item_title_and_preview(&row.body);
    let v: Value = serde_json::from_str(&row.body).unwrap_or(Value::Null);
    let content = clip_chars(v["content"].as_str().unwrap_or("").trim(), 6000);
    let note = clip_chars(v["note"].as_str().unwrap_or("").trim(), 2000);
    let item_type = v["type"].as_str().unwrap_or("").trim();
    json!({
        "id": row.id,
        "kind": kind,
        "title": title,
        "preview": preview,
        "content": content,
        "note": note,
        "item_type": item_type,
        "status": row.status,
        "updated_at": row.updated_at,
        "fields": fields,
        "from_base": from_base,
    })
}

fn conflict_fields(a: &ItemRow, b: &ItemRow, related: bool) -> Vec<(String, String, String)> {
    let mut fields = Vec::new();
    let left: Value = serde_json::from_str(&a.body).unwrap_or(Value::Null);
    let right: Value = serde_json::from_str(&b.body).unwrap_or(Value::Null);
    let display = |v: &Value| match v {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        _ => v.to_string(),
    };
    let keys = [&left, &right].into_iter()
        .filter_map(Value::as_object).flat_map(|v| v.keys())
        .collect::<std::collections::BTreeSet<_>>();
    for key in keys {
        if left[key] != right[key] {
            let label = match key.as_str() {
                "title" => "标题", "content" => "正文", "note" => "备注",
                "url" => "链接", "source" => "来源", "summary" => "AI 总结",
                "starred" => "重点关注", "type" => "分类", _ => key.as_str(),
            };
            fields.push((label.into(), display(&left[key]), display(&right[key])));
        }
    }
    if fields.is_empty() && a.body != b.body {
        fields.push(("内容".into(), a.body.clone(), b.body.clone()));
    }
    for (label, l, r) in [
        ("状态", a.status.as_str(), b.status.as_str()),
        ("阶段", &a.stage, &b.stage),
        ("回顾", a.reviewed.as_deref().unwrap_or(""), b.reviewed.as_deref().unwrap_or("")),
        ("删除时间", a.deleted_at.as_deref().unwrap_or(""), b.deleted_at.as_deref().unwrap_or("")),
    ] {
        if l != r { fields.push((label.into(), l.into(), r.into())); }
    }
    if related {
        fields.push(("关联数据".into(), "本地版本".into(), "任务、提醒、附件、标签或项目有变化".into()));
    }
    fields
}

fn preview_fields(before: &ItemRow, after: &ItemRow, related: bool) -> Vec<(String,String,String)> {
    conflict_fields(before, after, related).into_iter().map(|(key,a,b)| {
        let shared = a.chars().zip(b.chars()).take_while(|(x,y)| x == y).count();
        let clip = |s: String| {
            if s.chars().take(6001).count() <= 6000 { return s; }
            let skip = shared.saturating_sub(600);
            let mut chars = s.chars().skip(skip);
            let part: String = chars.by_ref().take(6000).collect();
            format!("{}{}{}", if skip > 0 {"…"} else {""}, part, if chars.next().is_some() {"…"} else {""})
        };
        (key,clip(a),clip(b))
    }).collect()
}

fn text_plan(db:&Connection,l:&ItemRow,r:&ItemRow,related:bool)->Option<Value>{
    if related || l.deleted_at.is_some() || r.deleted_at.is_some() || l.status!=r.status || l.stage!=r.stage || l.reviewed!=r.reviewed { return None }
    let base:String=db.query_row("SELECT b.body FROM main.text_base b JOIN main._backup_state s ON b.fp=s.remote_fp AND b.head=s.head WHERE b.item=?",
        [&l.id],|row|row.get(0)).ok()?;
    crate::text_merge::plan(&base,&l.body,&r.body)
}

#[path = "sync_merge.rs"]
pub(super) mod review;

fn items_meaningfully_equal(a: &ItemRow, b: &ItemRow) -> bool {
    a.body == b.body
        && a.status == b.status
        && a.deleted_at == b.deleted_at
        && a.stage == b.stage
        && a.reviewed == b.reviewed
}

fn revision(db: &Connection) -> Result<i64, String> {
    db.query_row("SELECT rev FROM main._backup_state", [], |r| r.get(0)).map_err(|e| e.to_string())
}

pub(super) fn check_revision(db: &Connection, expected: i64) -> Result<(), String> {
    if revision(db)? != expected { return Err("本地数据已变化，请重新分析冲突".into()); }
    Ok(())
}

// Compare each table once, including deletions and rows moved between items.
fn related_changes(db: &Connection, schema: &str) -> Result<HashSet<String>, String> {
    let mut ids = HashSet::new();
    for table in ["task", "asset", "image", "reminder", "item_tag", "project_item"] {
        for (left, right) in [("main", schema), (schema, "main")] {
            let sql = format!("SELECT DISTINCT item_id FROM (
                SELECT * FROM {left}.{table} EXCEPT SELECT * FROM {right}.{table})");
            let mut stmt = db.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
            for id in rows {
                ids.insert(id.map_err(|e| e.to_string())?);
            }
        }
    }
    Ok(ids)
}

fn related_owner(db: &Connection, ch: &DeltaChange) -> Result<Option<String>, String> {
    Ok(match ch {
        DeltaChange::Task {row:Some(r),..} => Some(r.item_id.clone()),
        DeltaChange::Asset {row:Some(r),..} => Some(r.item_id.clone()),
        DeltaChange::Task {id,..} | DeltaChange::Asset {id,..} => {
            let table = if matches!(ch, DeltaChange::Task {..}) { "task" } else { "asset" };
            db.query_row(&format!("SELECT item_id FROM {table} WHERE id=?1"), [id], |r| r.get(0))
                .optional().map_err(|e| e.to_string())?
        }
        DeltaChange::Image {item_id,..} | DeltaChange::Reminder {item_id,..} |
        DeltaChange::ItemTag {item_id,..} | DeltaChange::ProjectItem {item_id,..} => Some(item_id.clone()),
        _ => None,
    })
}

fn collect_local_dirty_items(db: &Connection) -> Result<HashSet<String>, String> {
    let mut dirty = HashSet::new();
    visit_dirty_items(db, |id,_| { dirty.insert(id); })?;
    Ok(dirty)
}

fn visit_dirty_items(db:&Connection, mut visit: impl FnMut(String,&str)) -> Result<(),String> {
    // Legacy changelog rows have no owner. Resolve surviving task and asset rows
    // in one query, including their owners recorded before deletion on new clients.
    let mut stmt = db.prepare(
        "SELECT DISTINCT c.tbl,c.pk,coalesce(c.owner,t.item_id,a.item_id)
         FROM _sync_changelog c
         LEFT JOIN task t ON c.tbl='task' AND t.id=c.pk
         LEFT JOIN asset a ON c.tbl='asset' AND a.id=c.pk"
    ).map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,
        r.get::<_,Option<String>>(2)?))).map_err(|e| e.to_string())?;
    for row in rows {
        let (table,pk,owner) = row.map_err(|e| e.to_string())?;
        let id = match table.as_str() {
            "item" | "reminder" | "image" => Some(pk),
            "item_tag" => split_composite_pk(&pk).map(|(id,_)| id.to_owned()),
            "project_item" => split_composite_pk(&pk).map(|(_,id)| id.to_owned()),
            "call_history" => None,
            _ => owner,
        };
        if let Some(id) = id { visit(id,&table); }
    }
    Ok(())
}

/// Inspect both sides without applying changes or uploading a snapshot.
pub fn compare_latest(settings: &Settings, cfg: &BackupConfig) -> Result<Value,String> {
    let ((dirty, count, head, _, outcome), manifest) = probe_with_manifest(settings,cfg)?;
    let recent = manifest.unwrap_or_default().sync_log(&cfg.password);
    let db = settings.open().map_err(str::to_owned)?;
    let mut local = Vec::new();
    if dirty {
        let mut kinds = BTreeMap::new();
        visit_dirty_items(&db, |id, table| {
            let labels = kinds.entry(id).or_insert_with(std::collections::BTreeSet::new);
            match table {
                "item_tag" => { labels.insert("标签"); }
                "project_item" => { labels.insert("项目"); }
                "asset" | "image" => { labels.insert("附件"); }
                "task" => { labels.insert("任务"); }
                "reminder" => { labels.insert("提醒"); }
                _ => {}
            }
        })?;
        let mut ids = kinds.keys().take(100).cloned().collect::<Vec<_>>();
        if head.is_empty() {
            ids = db.prepare("SELECT id FROM item ORDER BY updated_at DESC LIMIT 100")
                .map_err(|e|e.to_string())?.query_map([], |r|r.get(0)).map_err(|e|e.to_string())?
                .collect::<rusqlite::Result<Vec<String>>>().map_err(|e|e.to_string())?;
        }
        for id in ids.iter().take(100) {
            if let Some(row) = read_item_row(&db,id)? {
                let base = db.query_row(
                    "SELECT b.body,b.metadata FROM text_base b JOIN _backup_state s
                     ON b.fp=s.remote_fp AND b.head=s.head WHERE b.item=?",
                    [id], |r| Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?))
                ).optional().map_err(|e|e.to_string())?;
                let base_missing = base.is_none();
                let mut fields = Vec::new();
                if let Some((body, metadata)) = base {
                    let mut old = ItemRow {body,..row.clone()};
                    if let Some(raw) = metadata {
                        (old.status,old.stage,old.reviewed,old.deleted_at) =
                            serde_json::from_str(&raw).map_err(|e|e.to_string())?;
                    } else {
                        fields.push(("状态与阶段".into(),"旧版未记录".into(),format!("{} · {}",row.status,row.stage)));
                    }
                    fields.extend(preview_fields(&old,&row,false));
                }
                if let Some(labels) = kinds.get(id).filter(|labels| !labels.is_empty()) {
                    fields.push(("关联数据".into(),"未记录明细".into(),
                        format!("{}有变化", labels.iter().copied().collect::<Vec<_>>().join("、"))));
                }
                let kind = if row.deleted_at.is_some() {
                    "本地回收站"
                } else if head.is_empty() || (base_missing && row.revision <= 1) {
                    "本地新增"
                } else {
                    "本地修改"
                };
                local.push(sync_change_json(kind, &row, fields, true));
            } else {
                local.push(json!({"id":id,"kind":"本地删除","title":id,"preview":"","content":"","note":"","item_type":"","status":"","updated_at":"","fields":[],"from_base":true}));
            }
        }
    }
    let mut result = json!({"ok":true,"recent":recent,"dirty":dirty,"count":count,"local":local,"initial":head.is_empty()});
    if !matches!(outcome,BackupOutcome::Unchanged) {
        let plan=analyze_merge(settings,cfg,None)?;
        result["draft_key"]=json!(plan.draft_key(cfg)?);
        result["plan"]=json!(plan);
    }
    Ok(result)
}

/// Dry-run 3-way conflict analysis before merging.
pub fn analyze_merge(
    settings: &Settings,
    cfg: &BackupConfig,
    snapshot_id: Option<&str>,
) -> std::result::Result<MergePlan, String> {
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    let fp = remote_fingerprint(cfg);
    let manifest = load_manifest_cached(storage.as_ref(), &fp)?
        .ok_or_else(|| "远端尚未找到任何备份记录".to_owned())?;

    let enc_key = if manifest.encrypted {
        Some(verify_restore_key(&cfg.password, &manifest)?)
    } else {
        None
    };

    let db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    ensure_remote_state(&db, &fp).map_err(|e| format!("初始化备份目标状态失败: {e}"))?;
    reconcile_pending_commit(&db, Some(&manifest), &fp)?;
    let head: String = db
        .query_row("SELECT head FROM _backup_state", [], |r| r.get(0))
        .unwrap_or_default();
    let local_rev = revision(&db)?;
    let local_dirty_items = collect_local_dirty_items(&db)?;

    if let Some(batch) = review::load_deltas(
        &db, storage.as_ref(), &manifest, &head, snapshot_id, enc_key.as_ref(), |_| {},
    )? {
        let latest = manifest.latest_head_meta().ok_or("远端版本信息缺失")?;
        let plan = review::delta(&db, &batch.latest_rows, &batch.related, &local_dirty_items, &latest.created_at)?;
        return Ok(MergePlan {
            local_rev,
            target_id: latest.id,
            target_device: latest.device,
            target_created_at: latest.created_at,
            incremental: true,
            delta_count: batch.count,
            remote_added:plan.added,
            remote_updated:plan.updated,
            remote_deleted:plan.deleted,
            local_kept:plan.kept,
            changes:plan.changes, conflicts:plan.conflicts,
            ms: started.elapsed().as_millis() as u64,
        });
    }

    // Full Snapshot Fallback Path (historical snapshot OR head not on delta chain)
    let staged = stage_restore(settings, cfg, storage.as_ref(), &manifest, snapshot_id)?;
    let target_meta = if snapshot_id.is_some() {
        manifest.snapshots.iter().find(|s| s.id == staged.final_head_id).cloned()
    } else { manifest.latest_head_meta() }.ok_or("未找到目标快照")?;
    let applied_deltas = if snapshot_id.is_some() { 0 } else { manifest.deltas.len() };
    let remote_db = Connection::open(&staged.file.0).map_err(|e| e.to_string())?;
    crate::library::migrate_connection(&remote_db).map_err(|e| e.to_string())?;
    db.execute("ATTACH DATABASE ?1 AS incoming", [staged.file.0.to_string_lossy().as_ref()])
        .map_err(|e| e.to_string())?;

    let plan=review::snapshot(&db,"incoming",snapshot_id.is_some())?;
    Ok(MergePlan {
        local_rev,
        target_id: target_meta.id,
        target_device: target_meta.device,
        target_created_at: target_meta.created_at,
        incremental: false,
        delta_count: applied_deltas,
        remote_added:plan.added,
        remote_updated:plan.updated,
        remote_deleted:plan.deleted,
        local_kept:plan.kept,
        changes:plan.changes, conflicts:plan.conflicts,
        ms: started.elapsed().as_millis() as u64,
    })
}

/// Clone a local item (including tags, tasks, assets, image, reminder) as a conflict copy
/// before overwriting the original item with the remote version.
pub(super) fn clone_local_item_as_conflict_copy(
    tx: &Connection,
    original_id: &str,
    local_device: &str,
) -> std::result::Result<Option<String>, String> {
    let Some(local) = read_item_row(tx, original_id)? else {
        return Ok(None);
    };
    if local.deleted_at.is_some() {
        // Don't create a conflict copy for an already-deleted local item.
        return Ok(None);
    }

    let copy_id = uuid();
    let ts = crate::now();
    let mut body_val: Value = serde_json::from_str(&local.body).unwrap_or_else(|_| json!({}));
    let (old_title, _) = item_title_and_preview(&local.body);
    let prefix = format!("[冲突副本 · {local_device}] ");
    let new_title = if old_title.starts_with("[冲突副本") {
        old_title
    } else {
        format!("{prefix}{old_title}")
    };
    body_val["title"] = json!(new_title);
    // A retained copy is a separate note, not another append target.
    if let Some(obj) = body_val.as_object_mut() { obj.remove("journal_day"); }
    body_val["conflict_of"] = json!(original_id);
    body_val["conflict_at"] = json!(ts);
    let body_str = body_val.to_string();
    let digest = STANDARD.decode(&local.digest_b64).unwrap_or_default();

    tx.execute(
        "INSERT INTO item(id, author, request, digest, body, created_at, updated_at, revision, status, deleted_at, stage, reviewed)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, NULL, ?9, ?10)",
        params![
            &copy_id,
            &local.author,
            uuid(),
            digest,
            &body_str,
            &local.created_at,
            &ts,
            &local.status,
            &local.stage,
            &local.reviewed
        ],
    )
    .map_err(|e| format!("创建冲突副本失败: {e}"))?;

    // Copy tags + attach "冲突副本" tag
    let tag_ids: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT tag_id FROM item_tag WHERE item_id = ?1")
            .map_err(|e| format!("读取原记录标签失败: {e}"))?;
        let rows = stmt
            .query_map([original_id], |r| r.get(0))
            .map_err(|e| format!("遍历原记录标签失败: {e}"))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| format!("收集原记录标签失败: {e}"))?
    };
    for tid in tag_ids {
        tx.execute(
            "INSERT OR IGNORE INTO item_tag(item_id, tag_id) VALUES(?1, ?2)",
            params![&copy_id, &tid],
        ).map_err(|e| format!("复制冲突数据失败: {e}"))?;
    }
    let conflict_tag_id: String = match tx
        .query_row("SELECT id FROM tag WHERE name = '冲突副本' COLLATE NOCASE", [], |r| r.get(0))
        .optional()
        .unwrap_or(None)
    {
        Some(id) => id,
        None => {
            let tid = uuid();
            tx.execute("INSERT INTO tag(id, name) VALUES(?1, '冲突副本')", [&tid]).map_err(|e| format!("复制冲突数据失败: {e}"))?;
            tid
        }
    };
    tx.execute(
        "INSERT OR IGNORE INTO item_tag(item_id, tag_id) VALUES(?1, ?2)",
        params![&copy_id, &conflict_tag_id],
    ).map_err(|e| format!("复制冲突数据失败: {e}"))?;

    for (table, fields) in [("reminder", "due,state,method,repeat"), ("project_item", "project_id,position,added_at")] {
        tx.execute(&format!("INSERT INTO {table}(item_id,{fields}) SELECT ?1,{fields} FROM {table} WHERE item_id=?2"),
            params![&copy_id,original_id]).map_err(|e| format!("复制关联数据失败: {e}"))?;
    }
    // Copy tasks
    let tasks: Vec<(String, String, String, Option<String>, Option<String>, Option<String>, String, String)> = {
        let mut stmt = tx
            .prepare(
                "SELECT description, state, created, completed, alarm_due, alarm_state, alarm_method, alarm_repeat
                 FROM task WHERE item_id = ?1",
            )
            .map_err(|e| format!("读取原记录待办失败: {e}"))?;
        let rows = stmt
            .query_map([original_id], |r| {
                Ok((
                    r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?,
                    r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?,
                ))
            })
            .map_err(|e| format!("遍历原记录待办失败: {e}"))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| format!("收集原记录待办失败: {e}"))?
    };
    for (desc, state, created, completed, ad, ast, am, ar) in tasks {
        tx.execute(
            "INSERT INTO task(id, item_id, description, state, created, completed, alarm_due, alarm_state, alarm_method, alarm_repeat)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![uuid(), &copy_id, desc, state, created, completed, ad, ast, am, ar],
        ).map_err(|e| format!("复制冲突数据失败: {e}"))?;
    }

    // Copy assets & image
    let assets: Vec<(Option<String>, Option<String>, Option<String>, Vec<u8>)> = {
        let mut stmt = tx
            .prepare("SELECT name, kind, extracted, data FROM asset WHERE item_id = ?1")
            .map_err(|e| format!("读取原记录附件失败: {e}"))?;
        let rows = stmt
            .query_map([original_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|e| format!("遍历原记录附件失败: {e}"))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| format!("收集原记录附件失败: {e}"))?
    };
    for (name, kind, extracted, data) in assets {
        tx.execute(
            "INSERT INTO asset(id, item_id, name, kind, extracted, data) VALUES(?1,?2,?3,?4,?5,?6)",
            params![uuid(), &copy_id, name, kind, extracted, data],
        ).map_err(|e| format!("复制冲突数据失败: {e}"))?;
    }
    if let Ok(png) = tx.query_row("SELECT png FROM image WHERE item_id = ?1", [original_id], |r| {
        r.get::<_, Vec<u8>>(0)
    }) {
        tx.execute("INSERT INTO image(item_id, png) VALUES(?1, ?2)", params![&copy_id, png]).map_err(|e| format!("复制冲突数据失败: {e}"))?;
    }

    Ok(Some(copy_id))
}

/// Re-enqueue kept local items, their current children, and any skipped remote child keys
/// into `_sync_changelog` so the next push converges both devices via incremental delta
/// without forcing a full snapshot.
fn enqueue_kept_local_items(
    tx: &Connection,
    skip_items: &HashSet<String>,
    payloads: &[(bool, DeltaPayload)],
) -> std::result::Result<(), String> {
    let mut insert = tx
        .prepare("INSERT OR REPLACE INTO _sync_changelog(tbl, pk, op, owner) VALUES(?1, ?2, 'upsert', ?3)")
        .map_err(|e| format!("准备写入保留日志失败: {e}"))?;

    let has_call_history_tbl = tx.table_exists(None, "call_history").unwrap_or(false);
    for id in skip_items {
        insert
            .execute(params!["item", id, Option::<&str>::None])
            .map_err(|e| format!("记录保留条目失败: {e}"))?;

        if has_call_history_tbl {
            let has_ch: bool = tx
                .query_row("SELECT EXISTS(SELECT 1 FROM call_history WHERE item_id = ?1)", [id], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            if has_ch {
                insert
                    .execute(params!["call_history", id, Option::<&str>::None])
                    .map_err(|e| e.to_string())?;
            }
        }

        let has_reminder: bool = tx
            .query_row("SELECT EXISTS(SELECT 1 FROM reminder WHERE item_id = ?1)", [id], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if has_reminder {
            insert
                .execute(params!["reminder", id, Option::<&str>::None])
                .map_err(|e| e.to_string())?;
        }

        let has_image: bool = tx
            .query_row("SELECT EXISTS(SELECT 1 FROM image WHERE item_id = ?1)", [id], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if has_image {
            insert
                .execute(params!["image", id, Option::<&str>::None])
                .map_err(|e| e.to_string())?;
        }

        let task_ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM task WHERE item_id = ?1").map_err(|e| e.to_string())?;
            let rows = stmt.query_map([id], |r| r.get(0)).map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?
        };
        for tid in task_ids {
            insert.execute(params!["task", &tid, Some(id.as_str())]).map_err(|e| e.to_string())?;
        }

        let asset_ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM asset WHERE item_id = ?1").map_err(|e| e.to_string())?;
            let rows = stmt.query_map([id], |r| r.get(0)).map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?
        };
        for aid in asset_ids {
            insert.execute(params!["asset", &aid, Some(id.as_str())]).map_err(|e| e.to_string())?;
        }

        let tag_ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT tag_id FROM item_tag WHERE item_id = ?1").map_err(|e| e.to_string())?;
            let rows = stmt.query_map([id], |r| r.get(0)).map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?
        };
        for tid in tag_ids {
            insert.execute(params!["tag", &tid, Option::<&str>::None]).map_err(|e| e.to_string())?;
            let pk = format!("{id}{PK_SEP}{tid}");
            insert.execute(params!["item_tag", &pk, Option::<&str>::None]).map_err(|e| e.to_string())?;
        }

        let proj_ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT project_id FROM project_item WHERE item_id = ?1").map_err(|e| e.to_string())?;
            let rows = stmt.query_map([id], |r| r.get(0)).map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<_>>().map_err(|e| e.to_string())?
        };
        for pid in proj_ids {
            let pk = format!("{pid}{PK_SEP}{id}");
            insert.execute(params!["project_item", &pk, Option::<&str>::None]).map_err(|e| e.to_string())?;
        }
    }

    // Also enqueue every skipped remote child key so push_delta emits `delete` for remote-only children.
    for (_, payload) in payloads {
        for ch in &payload.changes {
            match ch {
                DeltaChange::Task { id, row, .. } => {
                    let owner = row.as_ref().map(|r| r.item_id.as_str());
                    if owner.is_some_and(|oid| skip_items.contains(oid)) {
                        insert.execute(params!["task", id, owner]).map_err(|e| e.to_string())?;
                    }
                }
                DeltaChange::Asset { id, row, .. } => {
                    let owner = row.as_ref().map(|r| r.item_id.as_str());
                    if owner.is_some_and(|oid| skip_items.contains(oid)) {
                        insert.execute(params!["asset", id, owner]).map_err(|e| e.to_string())?;
                    }
                }
                DeltaChange::Reminder { item_id, .. } if skip_items.contains(item_id) => {
                    insert.execute(params!["reminder", item_id, Option::<&str>::None]).map_err(|e| e.to_string())?;
                }
                DeltaChange::Image { item_id, .. } if skip_items.contains(item_id) => {
                    insert.execute(params!["image", item_id, Option::<&str>::None]).map_err(|e| e.to_string())?;
                }
                DeltaChange::ItemTag { item_id, tag_id, tag_name, .. } if skip_items.contains(item_id) => {
                    // If the local item already has a tag with the same name (different ID),
                    // skip enqueuing the remote tag_id so push_delta won't emit a conflicting delete.
                    let same_name_kept = if let Some(name) = tag_name {
                        tx.query_row(
                            "SELECT EXISTS(
                               SELECT 1 FROM item_tag it
                               JOIN tag t ON t.id = it.tag_id
                               WHERE it.item_id = ?1 AND t.name = ?2 COLLATE NOCASE
                             )",
                            params![item_id, name],
                            |r| r.get::<_, bool>(0),
                        )
                        .unwrap_or(false)
                    } else {
                        false
                    };
                    if !same_name_kept {
                        let pk = format!("{item_id}{PK_SEP}{tag_id}");
                        insert.execute(params!["item_tag", &pk, Option::<&str>::None]).map_err(|e| e.to_string())?;
                    }
                }
                DeltaChange::ProjectItem { project_id, item_id, .. } if skip_items.contains(item_id) => {
                    let pk = format!("{project_id}{PK_SEP}{item_id}");
                    insert.execute(params!["project_item", &pk, Option::<&str>::None]).map_err(|e| e.to_string())?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Apply merge using user-selected per-item conflict resolutions (defaulting to KeepBoth).
pub fn apply_merge_with_resolutions(
    settings: &Settings,
    cfg: &BackupConfig,
    snapshot_id: Option<&str>,
    resolutions: HashMap<String, ConflictChoice>,
    auto_push: bool,
) -> std::result::Result<MergeApplyResult, String> {
    apply_reviewed_merge(settings, cfg, snapshot_id, resolutions, auto_push, None)
}

pub fn apply_reviewed_merge(
    settings: &Settings, cfg: &BackupConfig, snapshot_id: Option<&str>,
    resolutions: HashMap<String, ConflictChoice>, auto_push: bool, expected: Option<(&str, i64)>,
) -> Result<MergeApplyResult, String> {
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    let fp = remote_fingerprint(cfg);
    let manifest = load_manifest_cached(storage.as_ref(), &fp)?
        .ok_or_else(|| "远端尚未找到任何备份记录".to_owned())?;
    let enc_key = if manifest.encrypted {
        Some(verify_restore_key(&cfg.password, &manifest)?)
    } else {
        None
    };

    if expected.is_some_and(|(id, _)| snapshot_id.or_else(|| manifest.current_head_id()) != Some(id)) {
        return Err("云端版本已变化，请重新分析冲突".into());
    }
    // Always create a safety backup before merging (rotates beyond MAX_SAFETY_BACKUPS)
    let target_db_path = settings.path.join("items.db");
    let safety_backup = create_safety_backup(&settings.path, &target_db_path, "合并")?;

    let db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    ensure_remote_state(&db, &fp).map_err(|e| format!("初始化备份目标状态失败: {e}"))?;
    reconcile_pending_commit(&db, Some(&manifest), &fp)?;
    let head: String = db
        .query_row("SELECT head FROM _backup_state", [], |r| r.get(0))
        .unwrap_or_default();
    let local_rev = revision(&db)?;
    let local_dirty_items = collect_local_dirty_items(&db)?;
    if let Some((_, rev)) = expected { check_revision(&db, rev)?; }
    let local_device = device_name();

    let mut payloads = Vec::new();
    let batch = review::load_deltas(
        &db, storage.as_ref(), &manifest, &head, snapshot_id, enc_key.as_ref(),
        |payload| payloads.push(payload),
    )?;
    let (head_id, incremental, added_items, updated_items, conflict_copies, downloaded_blobs, item_count) =
        if let Some(review::DeltaBatch { related, latest_rows, purges, .. }) = batch {
            let remote_head = manifest
                .current_head_id()
                .ok_or_else(|| "远端版本信息缺失".to_owned())?
                .to_owned();
            let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| manifest.encrypted));

            let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
            check_revision(&tx, local_rev)?;
            let plan=review::delta(&tx,&latest_rows,&related,&local_dirty_items,"")?;
            plan.validate(&resolutions,expected.is_some())?;
            let added_items=plan.added;
            let mut updated_items=plan.updated+plan.deleted+plan.conflicts.len();
            let mut skip_items=HashSet::new();
            let mut keep_both_ids=Vec::new();
            for c in &plan.conflicts{
                match resolutions.get(&c.id).unwrap_or(&ConflictChoice::KeepBoth){
                    ConflictChoice::KeepLocal=>{
                        skip_items.insert(c.id.clone());
                        updated_items=updated_items.saturating_sub(1);
                    }
                    ConflictChoice::KeepBoth=>keep_both_ids.push(c.id.clone()),
                    _=>{}
                }
            }
            crate::versions::flush(&tx)?;
            let mut merged=Vec::new();
            for (id,choice) in &resolutions {
                if let ConflictChoice::Text(answers)=choice {
                    let remote=latest_rows.get(id).and_then(Option::as_ref).ok_or("远端记录不存在")?;
                    let (body,rev)=plan.resolve(&tx,id,answers,&remote.body,remote.revision)?;
                    merged.push((id,body,rev));
                }
                if let Some(Some(row))=latest_rows.get(id){
                    // Preserve both sides even when an older peer sent no history.
                    if let Some(local)=read_item_row(&tx,id)?{
                        crate::versions::remember_once(&tx,id,&local.updated_at,&local.body,&local_device)?;
                    }
                    if matches!(choice,ConflictChoice::KeepLocal){
                        crate::versions::remember_once(&tx,id,&row.updated_at,&row.body,"云端")?;
                    }
                }
            }
            let pre_seq: i64 = tx
                .query_row("SELECT COALESCE(MAX(seq), 0) FROM _sync_changelog", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;

            // Step 1: apply remote deltas (skipping KeepLocal items); remove trigger noise they generate
            let mut downloaded_blobs = 0usize;
            // First create conflict copies BEFORE overwriting originals!
            let mut conflict_copies = 0usize;
            for cid in &keep_both_ids {
                if clone_local_item_as_conflict_copy(&tx, cid, &local_device)?.is_some() {
                    conflict_copies += 1;
                }
            }
            let after_copy_seq: i64 = tx
                .query_row("SELECT COALESCE(MAX(seq), 0) FROM _sync_changelog", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;

            for (enc, p) in &payloads {
                crate::versions::receive(&tx,&p.history)?;
                let (_, dl, _) = apply_change_list(
                    &tx,
                    None,
                    storage.as_ref(),
                    &blob_dir,
                    *enc,
                    enc_key.as_ref(),
                    &p.changes,
                    &skip_items,
                )?;
                downloaded_blobs += dl;
            }

            // Only discard local rows actually overwritten by remote writes. A task
            // edit must not erase a pending change to the parent note.
            tx.execute("DELETE FROM _sync_changelog WHERE seq <= ?1 AND (tbl,pk) IN
                        (SELECT tbl,pk FROM _sync_changelog WHERE seq > ?2)",
                params![pre_seq,after_copy_seq]).map_err(|e| e.to_string())?;
            tx.execute("DELETE FROM _sync_changelog WHERE seq > ?1", [after_copy_seq])
                .map_err(|e| format!("清理合并日志失败: {e}"))?;
            if !skip_items.is_empty() {
                // Re-enqueue kept local items, their current children, and any skipped remote
                // child keys so the next push converges via lightweight incremental delta
                // (push_delta emits delete for any skipped remote key absent locally).
                enqueue_kept_local_items(&tx, &skip_items, &payloads)?;
            }

            crate::versions::replayed(&tx)?;
            for (id,body,rev) in merged{review::write_text(&tx,id,&body,rev)?;}
            // Replay of the deletion erases every previously published parent.
            // Re-publish the complete surviving chain in dependency order.
            for id in purges.intersection(&skip_items){
                tx.execute("UPDATE text_version SET pending=1 WHERE item=?",[id]).map_err(|e|e.to_string())?;
            }
            crate::versions::flush(&tx)?;
            // Publish unsent local history even if the remote text won.
            tx.execute("INSERT OR IGNORE INTO _sync_changelog(tbl,pk,op)
                SELECT DISTINCT 'item',v.item,'upsert' FROM text_version v
                JOIN item i ON i.id=v.item WHERE v.pending=1",[]).map_err(|e|e.to_string())?;
            review::advance_delta(&tx,&remote_head,&latest_rows)?;
            // Update head to remote_head; if changelog is now empty, mark saved=rev, else keep dirty so push sends local/copy changes!
            let remaining_changes: i64 = tx
                .query_row("SELECT COUNT(*) FROM _sync_changelog", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            if remaining_changes == 0 && skip_items.is_empty() {
                tx.execute(
                    "UPDATE _backup_state SET saved = rev, head = ?1, remote_fp = ?2",
                    params![&remote_head, &fp],
                )
                .map_err(|e| format!("更新合并状态失败: {e}"))?;
            } else {
                tx.execute(
                    "UPDATE _backup_state SET rev = rev + 1, head = ?1, remote_fp = ?2",
                    params![&remote_head, &fp],
                )
                .map_err(|e| format!("更新合并状态失败: {e}"))?;
            }

            let item_count: i64 = tx
                .query_row("SELECT COUNT(*) FROM item WHERE deleted_at IS NULL", [], |r| r.get(0))
                .unwrap_or(0);
            tx.commit().map_err(|e| format!("提交增量合并事务失败: {e}"))?;
            (
                remote_head,
                true,
                added_items,
                updated_items,
                conflict_copies,
                downloaded_blobs,
                item_count,
            )
        } else {
            // Full Snapshot Fallback Merge with explicit conflict resolutions
            drop(payloads);
            drop(db);
            // Prepare conflict copies or skip sets before delegating / running custom snapshot merge
            let staged = stage_restore(settings, cfg, storage.as_ref(), &manifest, snapshot_id)?;
            let stats = merge_snapshot_into_local(&staged.file.0, &target_db_path, &staged.final_head_id,
                Some((&resolutions, &local_device, local_rev,expected.is_some(),snapshot_id.is_some())))?;
            let merged_head = if snapshot_id.is_some() { head } else { staged.final_head_id };
            (merged_head, false, stats.added_items, stats.updated_items,
                stats.conflict_copies, staged.restored_blobs, stats.item_count)
        };

    let mut push_error = None;
    let push_result = if auto_push && snapshot_id.is_none() {
        match run_backup_ex(settings, cfg, true, Some(&head_id), !incremental) {
            Ok(BackupOutcome::Saved(r)) => Some(r),
            Ok(BackupOutcome::Unchanged) => None,
            Err(err) => { push_error = Some(err); None }
            _ => { push_error = Some("云端版本已变化，请重新检查冲突".into()); None }
        }
    } else { None };
    let pending = local_change_summary(settings, cfg).map(|s| s.0).unwrap_or(true);
    let pushed = push_result.is_some();

    let final_head = push_result
        .as_ref()
        .map(|r| r.snapshot.id.clone())
        .unwrap_or(head_id);

    Ok(MergeApplyResult {
        head_id: final_head,
        library_id: settings.library_id.clone(),
        item_count,
        incremental,
        added_items,
        updated_items,
        conflict_copies,
        downloaded_blobs,
        safety_backup,
        pushed,
        push_error,
        pending,
        push_result,
        ms: started.elapsed().as_millis() as u64,
    })
}
