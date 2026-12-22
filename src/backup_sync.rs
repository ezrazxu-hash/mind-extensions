use super::*;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictChoice {
    KeepBoth,
    KeepLocal,
    KeepRemote,
}

impl Default for ConflictChoice {
    fn default() -> Self {
        Self::KeepBoth
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItemConflict {
    pub id: String,
    pub title: String,
    pub local_updated_at: String,
    pub remote_updated_at: String,
    pub local_preview: String,
    pub remote_preview: String,
    pub local_deleted: bool,
    pub remote_deleted: bool,
    pub conflict_kind: String, // "both_modified" | "local_deleted_remote_modified" | "remote_deleted_local_modified"
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergePlan {
    pub target_id: String,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PullResult {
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
    pub push_result: Option<BackupResult>,
    pub ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
struct DeltaPayload {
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
    db.query_row(
        "SELECT id, author, request, digest, body, created_at, updated_at,
                revision, status, deleted_at, stage, reviewed
         FROM item WHERE id = ?1",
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

fn upload_blob_if_needed(
    db: &Connection,
    storage: &dyn BackupStorage,
    remote_fp: &str,
    blob_dir: &str,
    enc_key: Option<&[u8; 32]>,
    data: &[u8],
    blob_keys: &mut HashSet<String>,
) -> std::result::Result<(String, usize, usize), String> {
    let hash = sha256_hex(data);
    let blob_key = blob_object_key(blob_dir, &hash, enc_key.is_some());
    if !blob_keys.insert(blob_key.clone()) {
        return Ok((hash, 0, 0));
    }
    let known: bool = db
        .query_row(
            "SELECT COUNT(*) > 0 FROM _backup_known_blobs WHERE remote_fp = ?1 AND blob_key = ?2",
            params![remote_fp, &blob_key],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if known {
        return Ok((hash, 0, 1));
    }
    if storage.exists(&blob_key)? {
        let _ = db.execute(
            "INSERT OR IGNORE INTO _backup_known_blobs(remote_fp, blob_key) VALUES(?1, ?2)",
            params![remote_fp, &blob_key],
        );
        return Ok((hash, 0, 1));
    }
    let payload = match enc_key {
        Some(k) => encrypt_bytes(k, data)?,
        None => data.to_vec(),
    };
    storage.put(&blob_key, &payload)?;
    let _ = db.execute(
        "INSERT OR IGNORE INTO _backup_known_blobs(remote_fp, blob_key) VALUES(?1, ?2)",
        params![remote_fp, &blob_key],
    );
    Ok((hash, 1, 0))
}

pub(super) fn push_delta(
    src_db: &Connection,
    storage: &dyn BackupStorage,
    manifest: &mut Manifest,
    remote_fp: &str,
    parent_head: &str,
    enc_key: Option<&[u8; 32]>,
    started: Instant,
) -> std::result::Result<BackupOutcome, String> {
    let encrypted = enc_key.is_some();
    let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| encrypted));

    // Read snapshot watermark and collapse changelog by (tbl, pk) keeping latest op.
    let (snapshot_rev, max_seq, collapsed): (i64, i64, Vec<(String, String, String)>) = {
        let rev: i64 = src_db
            .query_row("SELECT rev FROM _backup_state", [], |r| r.get(0))
            .map_err(|e| format!("读取本地版本失败: {e}"))?;
        let mut stmt = src_db
            .prepare("SELECT seq, tbl, pk, op FROM _sync_changelog ORDER BY seq ASC")
            .map_err(|e| format!("读取变更日志失败: {e}"))?;
        let mut map: BTreeMap<(String, String), String> = BTreeMap::new();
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
            map.insert((tbl, pk), op);
        }
        let collapsed = map
            .into_iter()
            .map(|((tbl, pk), op)| (tbl, pk, op))
            .collect();
        (rev, max_seq, collapsed)
    };

    if collapsed.is_empty() {
        return Ok(BackupOutcome::Unchanged);
    }

    let mut changes: Vec<DeltaChange> = Vec::with_capacity(collapsed.len());
    let mut uploaded_blobs = 0usize;
    let mut skipped_blobs = 0usize;
    let mut blob_keys_set: HashSet<String> = HashSet::new();

    for (tbl, pk, op) in collapsed {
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
                            let (h, up, sk) = upload_blob_if_needed(
                                src_db,
                                storage,
                                remote_fp,
                                &blob_dir,
                                enc_key,
                                &data,
                                &mut blob_keys_set,
                            )?;
                            uploaded_blobs += up;
                            skipped_blobs += sk;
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
                            let (h, up, sk) = upload_blob_if_needed(
                                src_db,
                                storage,
                                remote_fp,
                                &blob_dir,
                                enc_key,
                                &data,
                                &mut blob_keys_set,
                            )?;
                            uploaded_blobs += up;
                            skipped_blobs += sk;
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
            _ => {}
        }
    }

    let change_count = changes.len();
    let ts = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let delta_id = format!("d-{ts}-{}", &uuid()[..8]);
    let created_at = now_rfc3339();
    let device = device_name();

    let payload = DeltaPayload {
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
    manifest.deltas.push(delta_meta);

    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| format!("序列化 manifest 失败: {e}"))?;
    storage.put(MANIFEST_KEY, &manifest_bytes)?;

    {
        let tx = src_db
            .unchecked_transaction()
            .map_err(|e| format!("更新本地增量状态事务失败: {e}"))?;
        tx.execute(
            "UPDATE _backup_state SET saved=?1, head=?2, remote_fp=?3",
            params![snapshot_rev, &delta_id, remote_fp],
        )
        .map_err(|e| format!("记录本地增量状态失败: {e}"))?;
        tx.execute("DELETE FROM _sync_changelog WHERE seq <= ?1", [max_seq])
            .map_err(|e| format!("清理已上传变更日志失败: {e}"))?;
        tx.commit().map_err(|e| format!("提交本地增量状态失败: {e}"))?;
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
    };

    Ok(BackupOutcome::Saved(BackupResult {
        snapshot: snap_view,
        snapshots: manifest.snapshots.clone(),
        uploaded_blobs,
        skipped_blobs,
        pruned: 0,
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
    let mut json_bytes = Vec::new();
    decoder
        .read_to_end(&mut json_bytes)
        .map_err(|e| format!("解压增量包失败: {e}"))?;
    serde_json::from_slice(&json_bytes).map_err(|e| format!("解析增量包失败: {e}"))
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
                            "UPDATE item SET digest=?2, body=?3, updated_at=?4, revision=?5,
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
                                "UPDATE item SET digest=?2, body=?3, updated_at=?4, revision=?5,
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
                    let existing: Option<String> = tx
                        .query_row("SELECT id FROM tag WHERE name = ?1 COLLATE NOCASE", [n], |r| {
                            r.get(0)
                        })
                        .optional()
                        .unwrap_or(None);
                    if existing.is_none() {
                        tx.execute(
                            "INSERT OR REPLACE INTO tag(id, name) VALUES(?1, ?2)",
                            params![id, n],
                        )
                        .map_err(|e| format!("应用标签失败: {e}"))?;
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
                        "INSERT OR REPLACE INTO ai_report(
                            id, period, mode, title, date_from, date_to, types_json, tag,
                            include_done_tasks, instruction, source_ids_json, done_task_count, content, created_at
                         ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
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
                        "INSERT OR REPLACE INTO task(id, item_id, description, state, created, completed, alarm_due, alarm_state, alarm_method, alarm_repeat)
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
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
                        "INSERT OR REPLACE INTO reminder(item_id, due, state, method, repeat)
                         VALUES(?1,?2,?3,?4,?5)",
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
                        "INSERT OR REPLACE INTO asset(id, item_id, name, kind, extracted, data)
                         VALUES(?1,?2,?3,?4,?5,?6)",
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
                        "INSERT OR REPLACE INTO image(item_id, png) VALUES(?1, ?2)",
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
                    let _ = tx.execute(
                        "INSERT OR REPLACE INTO project_item(project_id, item_id, position, added_at)
                         VALUES(?1,?2,?3,?4)",
                        params![&r.project_id, &r.item_id, r.position, &r.added_at],
                    );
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
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    let manifest = load_manifest(storage.as_ref())?
        .ok_or_else(|| "远端尚未找到任何备份记录".to_owned())?;
    let Some(remote_head) = manifest.current_head_id().map(str::to_owned) else {
        return Err("远端没有任何可拉取的版本".into());
    };

    let enc_key = if manifest.encrypted {
        Some(verify_restore_key(&cfg.password, &manifest)?)
    } else {
        None
    };

    let db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    let fp = remote_fingerprint(cfg);
    ensure_remote_state(&db, &fp).map_err(|e| format!("初始化备份目标状态失败: {e}"))?;

    let (head, clean): (String, bool) = db
        .query_row("SELECT head, rev=saved FROM _backup_state", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(|e| format!("读取备份状态失败: {e}"))?;
    let changelog_count: i64 = db
        .query_row("SELECT COUNT(*) FROM _sync_changelog", [], |r| r.get(0))
        .unwrap_or(0);

    if head == remote_head && clean && changelog_count == 0 {
        let item_count: i64 = db
            .query_row("SELECT COUNT(*) FROM item WHERE deleted_at IS NULL", [], |r| r.get(0))
            .unwrap_or(0);
        return Ok(PullResult {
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

    if !clean || changelog_count > 0 {
        return Err("本地存在未同步的修改，请使用冲突合并流程".into());
    }

    if let Some(deltas) = manifest.deltas_after(&head) {
        let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| manifest.encrypted));
        let mut payloads = Vec::with_capacity(deltas.len());
        for d in deltas {
            payloads.push((d.encrypted, download_delta(storage.as_ref(), d, enc_key.as_ref())?));
        }
        let tx = db
            .unchecked_transaction()
            .map_err(|e| format!("开启增量拉取事务失败: {e}"))?;
        let empty_skip = HashSet::new();
        let mut applied_changes = 0usize;
        let mut downloaded_blobs = 0usize;
        let mut skipped_blobs = 0usize;
        for (enc, p) in &payloads {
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
        // Clear trigger noise generated while replaying remote deltas, and mark synced at remote_head.
        tx.execute("DELETE FROM _sync_changelog", [])
            .map_err(|e| format!("清理拉取日志失败: {e}"))?;
        tx.execute(
            "UPDATE _backup_state SET saved = rev, head = ?1, remote_fp = ?2",
            params![&remote_head, &fp],
        )
        .map_err(|e| format!("更新拉取状态失败: {e}"))?;
        let item_count: i64 = tx
            .query_row("SELECT COUNT(*) FROM item WHERE deleted_at IS NULL", [], |r| r.get(0))
            .unwrap_or(0);
        tx.commit().map_err(|e| format!("提交增量拉取事务失败: {e}"))?;

        return Ok(PullResult {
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

    drop(db);
    // Fallback: head was compacted or empty -> full overwrite restore (still reuses local blobs!)
    let restored = restore_snapshot_with_mode(settings, cfg, None, RestoreMode::Overwrite)?;
    Ok(PullResult {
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

fn item_title_and_preview(body_str: &str) -> (String, String) {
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

fn items_meaningfully_equal(a: &ItemRow, b: &ItemRow) -> bool {
    a.body == b.body
        && a.status == b.status
        && a.deleted_at == b.deleted_at
        && a.stage == b.stage
        && a.reviewed == b.reviewed
}

fn collect_local_dirty_items(db: &Connection) -> HashSet<String> {
    let mut dirty = HashSet::new();
    let Ok(mut stmt) = db.prepare("SELECT DISTINCT tbl, pk FROM _sync_changelog") else {
        return dirty;
    };
    let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) else {
        return dirty;
    };
    for row in rows.flatten() {
        let (tbl, pk) = row;
        match tbl.as_str() {
            "item" | "reminder" | "image" => {
                dirty.insert(pk);
            }
            "item_tag" => {
                if let Some((item_id, _)) = split_composite_pk(&pk) {
                    dirty.insert(item_id.to_owned());
                }
            }
            "task" => {
                if let Ok(item_id) = db.query_row("SELECT item_id FROM task WHERE id=?1", [&pk], |r| {
                    r.get::<_, String>(0)
                }) {
                    dirty.insert(item_id);
                }
            }
            "asset" => {
                if let Ok(item_id) = db.query_row("SELECT item_id FROM asset WHERE id=?1", [&pk], |r| {
                    r.get::<_, String>(0)
                }) {
                    dirty.insert(item_id);
                }
            }
            _ => {}
        }
    }
    dirty
}

/// Dry-run 3-way conflict analysis before merging.
pub fn analyze_merge(
    settings: &Settings,
    cfg: &BackupConfig,
    snapshot_id: Option<&str>,
) -> std::result::Result<MergePlan, String> {
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    let manifest = load_manifest(storage.as_ref())?
        .ok_or_else(|| "远端尚未找到任何备份记录".to_owned())?;

    let enc_key = if manifest.encrypted {
        Some(verify_restore_key(&cfg.password, &manifest)?)
    } else {
        None
    };

    let db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    let fp = remote_fingerprint(cfg);
    ensure_remote_state(&db, &fp).map_err(|e| format!("初始化备份目标状态失败: {e}"))?;
    let head: String = db
        .query_row("SELECT head FROM _backup_state", [], |r| r.get(0))
        .unwrap_or_default();
    let local_dirty_items = collect_local_dirty_items(&db);

    // Fast Incremental Path: target is latest and local `head` is on the delta chain!
    if snapshot_id.is_none() {
        if let Some(deltas) = manifest.deltas_after(&head) {
            let latest = manifest
                .latest_head_meta()
                .ok_or_else(|| "远端版本信息缺失".to_owned())?;
            let mut remote_items: BTreeMap<String, Option<ItemRow>> = BTreeMap::new();
            for d in deltas {
                let payload = download_delta(storage.as_ref(), d, enc_key.as_ref())?;
                for ch in payload.changes {
                    if let DeltaChange::Item { op, id, row } = ch {
                        if op == "delete" {
                            remote_items.insert(id, None);
                        } else if let Some(r) = row {
                            remote_items.insert(id, Some(r));
                        }
                    }
                }
            }

            let mut remote_added = 0usize;
            let mut remote_updated = 0usize;
            let mut remote_deleted = 0usize;
            let mut conflicts = Vec::new();
            let mut remote_touched_ids = HashSet::new();

            for (id, r_opt) in remote_items {
                remote_touched_ids.insert(id.clone());
                let local_opt = read_item_row(&db, &id)?;
                match (local_opt, r_opt) {
                    (None, Some(_)) => remote_added += 1,
                    (None, None) => {}
                    (Some(local), None) => {
                        if local_dirty_items.contains(&id) {
                            let (title, local_preview) = item_title_and_preview(&local.body);
                            conflicts.push(ItemConflict {
                                id,
                                title,
                                local_updated_at: local.updated_at,
                                remote_updated_at: latest.created_at.clone(),
                                local_preview,
                                remote_preview: "（云端已彻底删除）".into(),
                                local_deleted: local.deleted_at.is_some(),
                                remote_deleted: true,
                                conflict_kind: "remote_deleted_local_modified".into(),
                            });
                        } else {
                            remote_deleted += 1;
                        }
                    }
                    (Some(local), Some(remote)) => {
                        if items_meaningfully_equal(&local, &remote) {
                            continue;
                        }
                        if !local_dirty_items.contains(&id) {
                            if remote.deleted_at.is_some() && local.deleted_at.is_none() {
                                remote_deleted += 1;
                            } else {
                                remote_updated += 1;
                            }
                        } else {
                            let (title, local_preview) = item_title_and_preview(&local.body);
                            let (_, remote_preview) = item_title_and_preview(&remote.body);
                            let conflict_kind = if local.deleted_at.is_some() && remote.deleted_at.is_none() {
                                "local_deleted_remote_modified"
                            } else if local.deleted_at.is_none() && remote.deleted_at.is_some() {
                                "remote_deleted_local_modified"
                            } else {
                                "both_modified"
                            };
                            conflicts.push(ItemConflict {
                                id,
                                title,
                                local_updated_at: local.updated_at,
                                remote_updated_at: remote.updated_at,
                                local_preview,
                                remote_preview,
                                local_deleted: local.deleted_at.is_some(),
                                remote_deleted: remote.deleted_at.is_some(),
                                conflict_kind: conflict_kind.into(),
                            });
                        }
                    }
                }
            }

            let local_kept = local_dirty_items
                .iter()
                .filter(|id| !remote_touched_ids.contains(*id))
                .count();

            return Ok(MergePlan {
                target_id: latest.id,
                target_device: latest.device,
                target_created_at: latest.created_at,
                incremental: true,
                delta_count: deltas.len(),
                remote_added,
                remote_updated,
                remote_deleted,
                local_kept,
                conflicts,
                ms: started.elapsed().as_millis() as u64,
            });
        }
    }

    // Full Snapshot Fallback Path (historical snapshot OR head not on delta chain)
    let (tmp_path, target_meta, applied_deltas) =
        materialize_remote_db(storage.as_ref(), &manifest, snapshot_id, enc_key.as_ref())?;
    let _cleanup = TempFileGuard(tmp_path.clone());
    let remote_db = Connection::open(&tmp_path).map_err(|e| format!("打开远端临时库失败: {e}"))?;

    let mut remote_added = 0usize;
    let mut remote_updated = 0usize;
    let mut remote_deleted = 0usize;
    let mut conflicts = Vec::new();
    let mut remote_ids = HashSet::new();

    let mut stmt = remote_db
        .prepare(
            "SELECT id, author, request, digest, body, created_at, updated_at,
                    revision, status, deleted_at, stage, reviewed
             FROM item",
        )
        .map_err(|e| format!("读取远端记录失败: {e}"))?;
    let rows = stmt
        .query_map([], |r| {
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
        })
        .map_err(|e| format!("遍历远端记录失败: {e}"))?;

    for r in rows {
        let remote = r.map_err(|e| format!("读取远端记录行失败: {e}"))?;
        remote_ids.insert(remote.id.clone());
        let local_opt = read_item_row(&db, &remote.id)?;
        match local_opt {
            None => remote_added += 1,
            Some(local) => {
                if items_meaningfully_equal(&local, &remote) {
                    continue;
                }
                // In fallback mode (no common delta chain), any differing item where either
                // head is empty (first merge of two existing libraries) or local_dirty_items contains it
                // is flagged as a conflict so we NEVER silently lose data!
                if head.is_empty() || local_dirty_items.contains(&remote.id) {
                    let (title, local_preview) = item_title_and_preview(&local.body);
                    let (_, remote_preview) = item_title_and_preview(&remote.body);
                    let conflict_kind = if local.deleted_at.is_some() && remote.deleted_at.is_none() {
                        "local_deleted_remote_modified"
                    } else if local.deleted_at.is_none() && remote.deleted_at.is_some() {
                        "remote_deleted_local_modified"
                    } else {
                        "both_modified"
                    };
                    conflicts.push(ItemConflict {
                        id: remote.id,
                        title,
                        local_updated_at: local.updated_at,
                        remote_updated_at: remote.updated_at,
                        local_preview,
                        remote_preview,
                        local_deleted: local.deleted_at.is_some(),
                        remote_deleted: remote.deleted_at.is_some(),
                        conflict_kind: conflict_kind.into(),
                    });
                } else if remote.deleted_at.is_some() && local.deleted_at.is_none() {
                    remote_deleted += 1;
                } else {
                    remote_updated += 1;
                }
            }
        }
    }

    let local_total: usize = db
        .query_row("SELECT COUNT(*) FROM item", [], |r| r.get::<_, i64>(0))
        .unwrap_or(0) as usize;
    let local_kept = local_total.saturating_sub(remote_ids.len());

    Ok(MergePlan {
        target_id: target_meta.id,
        target_device: target_meta.device,
        target_created_at: target_meta.created_at,
        incremental: false,
        delta_count: applied_deltas,
        remote_added,
        remote_updated,
        remote_deleted,
        local_kept,
        conflicts,
        ms: started.elapsed().as_millis() as u64,
    })
}

/// Materializes a remote snapshot (+ deltas if latest) into a temporary SQLite file
/// WITHOUT downloading blobs (used for fast analysis; blobs are fetched on demand during apply).
fn materialize_remote_db(
    storage: &dyn BackupStorage,
    manifest: &Manifest,
    snapshot_id: Option<&str>,
    enc_key: Option<&[u8; 32]>,
) -> std::result::Result<(PathBuf, SnapshotMeta, usize), String> {
    let target = match snapshot_id {
        Some(id) if !id.trim().is_empty() => manifest
            .snapshots
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| "未找到指定的快照版本".to_owned())?,
        _ => manifest
            .snapshots
            .first()
            .ok_or_else(|| "远端没有任何可恢复的快照".to_owned())?,
    };
    let raw_payload = storage
        .get(&target.key)?
        .ok_or_else(|| format!("快照文件缺失: {}", target.key))?;
    let gz_bytes = match enc_key {
        Some(k) if target.encrypted => decrypt_bytes(k, &raw_payload)?,
        _ => raw_payload,
    };
    if !target.sha256.is_empty() && sha256_hex(&gz_bytes) != target.sha256 {
        return Err("快照文件 SHA-256 校验失败，文件可能已损坏".into());
    }
    let mut decoder = GzDecoder::new(&gz_bytes[..]);
    let mut db_bytes = Vec::new();
    decoder
        .read_to_end(&mut db_bytes)
        .map_err(|e| format!("解压快照失败: {e}"))?;
    let tmp_path = std::env::temp_dir().join(format!("shinian-analyze-{}.db", uuid()));
    fs::write(&tmp_path, &db_bytes).map_err(|e| format!("写入临时分析库失败: {e}"))?;

    let mut applied_deltas = 0usize;
    let mut final_meta = target.clone();
    if snapshot_id.is_none()
        && !manifest.deltas.is_empty()
        && manifest.effective_base_id() == Some(target.id.as_str())
    {
        let tmp_db = Connection::open(&tmp_path).map_err(|e| format!("打开临时分析库失败: {e}"))?;
        crate::library::migrate_connection(&tmp_db)
            .map_err(|e| format!("升级临时分析库结构失败: {e}"))?;
        let empty_skip = HashSet::new();
        for d in &manifest.deltas {
            let payload = download_delta(storage, d, enc_key)?;
            // Only apply item/metadata rows for analysis (skip asset/image blob downloads).
            let meta_only: Vec<DeltaChange> = payload
                .changes
                .into_iter()
                .filter(|c| !matches!(c, DeltaChange::Asset { .. } | DeltaChange::Image { .. }))
                .collect();
            let _ = apply_change_list(
                &tmp_db,
                None,
                storage,
                "blobs",
                d.encrypted,
                enc_key,
                &meta_only,
                &empty_skip,
            )?;
            applied_deltas += 1;
        }
        if let Some(m) = manifest.latest_head_meta() {
            final_meta = m;
        }
    }
    Ok((tmp_path, final_meta, applied_deltas))
}

/// Clone a local item (including tags, tasks, assets, image, reminder) as a conflict copy
/// before overwriting the original item with the remote version.
fn clone_local_item_as_conflict_copy(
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
        let _ = tx.execute(
            "INSERT OR IGNORE INTO item_tag(item_id, tag_id) VALUES(?1, ?2)",
            params![&copy_id, &tid],
        );
    }
    let conflict_tag_id: String = match tx
        .query_row("SELECT id FROM tag WHERE name = '冲突副本' COLLATE NOCASE", [], |r| r.get(0))
        .optional()
        .unwrap_or(None)
    {
        Some(id) => id,
        None => {
            let tid = uuid();
            let _ = tx.execute("INSERT INTO tag(id, name) VALUES(?1, '冲突副本')", [&tid]);
            tid
        }
    };
    let _ = tx.execute(
        "INSERT OR IGNORE INTO item_tag(item_id, tag_id) VALUES(?1, ?2)",
        params![&copy_id, &conflict_tag_id],
    );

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
        let _ = tx.execute(
            "INSERT INTO task(id, item_id, description, state, created, completed, alarm_due, alarm_state, alarm_method, alarm_repeat)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![uuid(), &copy_id, desc, state, created, completed, ad, ast, am, ar],
        );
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
        let _ = tx.execute(
            "INSERT INTO asset(id, item_id, name, kind, extracted, data) VALUES(?1,?2,?3,?4,?5,?6)",
            params![uuid(), &copy_id, name, kind, extracted, data],
        );
    }
    if let Ok(png) = tx.query_row("SELECT png FROM image WHERE item_id = ?1", [original_id], |r| {
        r.get::<_, Vec<u8>>(0)
    }) {
        let _ = tx.execute("INSERT INTO image(item_id, png) VALUES(?1, ?2)", params![&copy_id, png]);
    }

    Ok(Some(copy_id))
}

/// Apply merge using user-selected per-item conflict resolutions (defaulting to KeepBoth).
pub fn apply_merge_with_resolutions(
    settings: &Settings,
    cfg: &BackupConfig,
    snapshot_id: Option<&str>,
    resolutions: HashMap<String, ConflictChoice>,
    auto_push: bool,
) -> std::result::Result<MergeApplyResult, String> {
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    let manifest = load_manifest(storage.as_ref())?
        .ok_or_else(|| "远端尚未找到任何备份记录".to_owned())?;
    let enc_key = if manifest.encrypted {
        Some(verify_restore_key(&cfg.password, &manifest)?)
    } else {
        None
    };

    // Always create a safety backup before merging
    let target_db_path = settings.path.join("items.db");
    let mut safety_backup = None;
    if target_db_path.is_file() {
        let backup_name = format!(
            "items.before-restore-{}-{}.db",
            Utc::now().format("%Y%m%d-%H%M%S"),
            uuid()
        );
        let safety_path = settings.path.join(&backup_name);
        let cur_db =
            Connection::open_with_flags(&target_db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| format!("无法读取原数据库，已中止合并: {e}"))?;
        sqlite_backup_to_path(&cur_db, &safety_path)
            .map_err(|e| format!("安全副本创建失败，已中止合并: {e}"))?;
        safety_backup = Some(safety_path.to_string_lossy().into_owned());
    }

    let db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    let fp = remote_fingerprint(cfg);
    ensure_remote_state(&db, &fp).map_err(|e| format!("初始化备份目标状态失败: {e}"))?;
    let head: String = db
        .query_row("SELECT head FROM _backup_state", [], |r| r.get(0))
        .unwrap_or_default();
    let local_dirty_items = collect_local_dirty_items(&db);
    let local_device = device_name();

    let (head_id, incremental, added_items, updated_items, conflict_copies, downloaded_blobs, item_count) =
        if snapshot_id.is_none() && manifest.deltas_after(&head).is_some() {
            let deltas = manifest.deltas_after(&head).unwrap();
            let remote_head = manifest
                .current_head_id()
                .ok_or_else(|| "远端版本信息缺失".to_owned())?
                .to_owned();
            let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| manifest.encrypted));

            let mut payloads = Vec::with_capacity(deltas.len());
            for d in deltas {
                payloads.push((d.encrypted, download_delta(storage.as_ref(), d, enc_key.as_ref())?));
            }

            // Identify items touched by remote deltas
            let mut remote_item_ids = HashSet::new();
            let mut added_items = 0usize;
            let mut updated_items = 0usize;
            for (_, p) in &payloads {
                for ch in &p.changes {
                    if let DeltaChange::Item { id, op, .. } = ch {
                        if remote_item_ids.insert(id.clone()) {
                            let exists: bool = db
                                .query_row("SELECT COUNT(*) > 0 FROM item WHERE id=?1", [id], |r| r.get(0))
                                .unwrap_or(false);
                            if !exists && op != "delete" {
                                added_items += 1;
                            } else if exists {
                                updated_items += 1;
                            }
                        }
                    }
                }
            }

            let mut skip_items = HashSet::new();
            let mut keep_both_ids = Vec::new();
            for id in &remote_item_ids {
                if local_dirty_items.contains(id) {
                    let choice = resolutions.get(id).copied().unwrap_or(ConflictChoice::KeepBoth);
                    match choice {
                        ConflictChoice::KeepLocal => {
                            skip_items.insert(id.clone());
                            updated_items = updated_items.saturating_sub(1);
                        }
                        ConflictChoice::KeepBoth => {
                            keep_both_ids.push(id.clone());
                        }
                        ConflictChoice::KeepRemote => {}
                    }
                }
            }

            // Preserve pre-merge local changelog watermark so we don't re-push remote changes,
            // while keeping local-only changes + newly created conflict copies in _sync_changelog!
            let tx = db
                .unchecked_transaction()
                .map_err(|e| format!("开启增量合并事务失败: {e}"))?;

            let pre_seq: i64 = tx
                .query_row("SELECT COALESCE(MAX(seq), 0) FROM _sync_changelog", [], |r| r.get(0))
                .unwrap_or(0);

            // Step 1: apply remote deltas (skipping KeepLocal items); remove trigger noise they generate
            let mut downloaded_blobs = 0usize;
            // First create conflict copies BEFORE overwriting originals!
            let mut conflict_copies = 0usize;
            let mut copy_ids = Vec::new();
            for cid in &keep_both_ids {
                if let Some(new_id) = clone_local_item_as_conflict_copy(&tx, cid, &local_device)? {
                    conflict_copies += 1;
                    copy_ids.push(new_id);
                }
            }
            let after_copy_seq: i64 = tx
                .query_row("SELECT COALESCE(MAX(seq), 0) FROM _sync_changelog", [], |r| r.get(0))
                .unwrap_or(pre_seq);

            for (enc, p) in &payloads {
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

            // Remove changelog rows generated by applying remote deltas (seq > after_copy_seq),
            // and remove pre-merge changelog entries for items where remote won (KeepRemote / KeepBoth).
            tx.execute("DELETE FROM _sync_changelog WHERE seq > ?1", [after_copy_seq])
                .map_err(|e| format!("清理合并日志失败: {e}"))?;
            for id in &remote_item_ids {
                if !skip_items.contains(id) {
                    let _ = tx.execute(
                        "DELETE FROM _sync_changelog WHERE seq <= ?1 AND tbl='item' AND pk=?2",
                        params![pre_seq, id],
                    );
                }
            }

            // Update head to remote_head; if changelog is now empty, mark saved=rev, else keep dirty so push sends local/copy changes!
            let remaining_changes: i64 = tx
                .query_row("SELECT COUNT(*) FROM _sync_changelog", [], |r| r.get(0))
                .unwrap_or(0);
            if remaining_changes == 0 {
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
            drop(db);
            // Prepare conflict copies or skip sets before delegating / running custom snapshot merge
            let res = apply_full_snapshot_merge_with_resolutions(
                settings,
                cfg,
                storage.as_ref(),
                &manifest,
                snapshot_id,
                enc_key.as_ref(),
                &resolutions,
                &local_device,
            )?;
            res
        };

    let (pushed, push_result) = if auto_push && snapshot_id.is_none() {
        match run_backup_ex(settings, cfg, true, Some(&head_id), false) {
            Ok(BackupOutcome::Saved(r)) => (true, Some(r)),
            Ok(BackupOutcome::Unchanged) => (false, None),
            _ => (false, None),
        }
    } else {
        (false, None)
    };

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
        push_result,
        ms: started.elapsed().as_millis() as u64,
    })
}

fn apply_full_snapshot_merge_with_resolutions(
    settings: &Settings,
    cfg: &BackupConfig,
    storage: &dyn BackupStorage,
    manifest: &Manifest,
    snapshot_id: Option<&str>,
    enc_key: Option<&[u8; 32]>,
    resolutions: &HashMap<String, ConflictChoice>,
    local_device: &str,
) -> std::result::Result<(String, bool, usize, usize, usize, usize, i64), String> {
    // First materialize full snapshot with local-blob-reuse into a temp DB
    let target = match snapshot_id {
        Some(id) if !id.trim().is_empty() => manifest
            .snapshots
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| "未找到指定的快照版本".to_owned())?,
        _ => manifest
            .snapshots
            .first()
            .ok_or_else(|| "远端没有任何可恢复的快照".to_owned())?,
    };
    let raw_payload = storage
        .get(&target.key)?
        .ok_or_else(|| format!("快照文件缺失: {}", target.key))?;
    let gz_bytes = match enc_key {
        Some(k) if target.encrypted => decrypt_bytes(k, &raw_payload)?,
        _ => raw_payload,
    };
    if !target.sha256.is_empty() && sha256_hex(&gz_bytes) != target.sha256 {
        return Err("快照文件 SHA-256 校验失败，文件可能已损坏".into());
    }
    let mut decoder = GzDecoder::new(&gz_bytes[..]);
    let mut db_bytes = Vec::new();
    decoder
        .read_to_end(&mut db_bytes)
        .map_err(|e| format!("解压快照失败: {e}"))?;
    let tmp_path = std::env::temp_dir().join(format!("shinian-merge-full-{}.db", uuid()));
    let _cleanup = TempFileGuard(tmp_path.clone());
    fs::write(&tmp_path, &db_bytes).map_err(|e| format!("写入临时合并库失败: {e}"))?;

    let target_db_path = settings.path.join("items.db");
    let local_ro =
        Connection::open_with_flags(&target_db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok();
    let mut downloaded_blobs = 0usize;
    let mut final_head_id = target.id.clone();

    {
        let tmp_db = Connection::open(&tmp_path).map_err(|e| format!("打开临时合并库失败: {e}"))?;
        let has_blob_table: bool = tmp_db
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='_backup_blobs'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false);
        if has_blob_table {
            let entries: Vec<(String, String, String)> = {
                let mut stmt = tmp_db
                    .prepare("SELECT kind, ref_id, sha256 FROM _backup_blobs")
                    .map_err(|e| format!("读取附件索引失败: {e}"))?;
                let rows = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(|e| format!("遍历附件索引失败: {e}"))?;
                rows.collect::<rusqlite::Result<_>>()
                    .map_err(|e| format!("收集附件索引失败: {e}"))?
            };
            let scoped = target.encrypted
                && target
                    .blob_keys
                    .first()
                    .is_some_and(|key| key.starts_with("blobs/v2/"));
            let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| scoped));
            for (kind, ref_id, hash) in entries {
                let local_hit = local_ro
                    .as_ref()
                    .and_then(|ldb| find_local_blob_bytes(ldb, &kind, &ref_id, &hash));
                let plain = if let Some(bytes) = local_hit {
                    bytes
                } else {
                    let blob_key = blob_object_key(&blob_dir, &hash, target.encrypted);
                    let payload = storage
                        .get(&blob_key)?
                        .ok_or_else(|| format!("缺少附件数据块: {blob_key}"))?;
                    let plain = match enc_key {
                        Some(k) => decrypt_bytes(k, &payload)?,
                        None => payload,
                    };
                    if sha256_hex(&plain) != hash {
                        return Err(format!("附件数据块校验失败: {hash}"));
                    }
                    downloaded_blobs += 1;
                    plain
                };
                match kind.as_str() {
                    "asset" => {
                        let _ = tmp_db.execute(
                            "UPDATE asset SET data = ?1 WHERE id = ?2",
                            params![plain, ref_id],
                        );
                    }
                    "image" => {
                        let _ = tmp_db.execute(
                            "UPDATE image SET png = ?1 WHERE item_id = ?2",
                            params![plain, ref_id],
                        );
                    }
                    _ => {}
                }
            }
            let _ = tmp_db.execute_batch("DROP TABLE _backup_blobs;");
        }
        crate::library::migrate_connection(&tmp_db)
            .map_err(|e| format!("升级临时合并库失败: {e}"))?;
        if snapshot_id.is_none()
            && !manifest.deltas.is_empty()
            && manifest.effective_base_id() == Some(target.id.as_str())
        {
            let (_, dl) = replay_deltas_onto_db(
                &tmp_db,
                local_ro.as_ref(),
                storage,
                manifest,
                &manifest.deltas,
                enc_key,
            )?;
            downloaded_blobs += dl;
            if let Some(last) = manifest.deltas.last() {
                final_head_id = last.id.clone();
            }
        }
    }
    drop(local_ro);

    // Apply per-item KeepBoth / KeepLocal / KeepRemote before running base merge
    let mut conflict_copies = 0usize;
    {
        let db = settings.open().map_err(|e| format!("打开本地库失败: {e}"))?;
        track_changes(&db).map_err(|e| format!("初始化变更记录失败: {e}"))?;
        let remote_db = Connection::open(&tmp_path).map_err(|e| format!("打开临时合并库失败: {e}"))?;
        let tx = db
            .unchecked_transaction()
            .map_err(|e| format!("开启冲突预处理事务失败: {e}"))?;
        for (id, choice) in resolutions {
            match choice {
                ConflictChoice::KeepBoth => {
                    if clone_local_item_as_conflict_copy(&tx, id, local_device)?.is_some() {
                        conflict_copies += 1;
                    }
                    // Force remote version to win in merge_snapshot_into_local by bumping remote updated_at
                    let _ = remote_db.execute(
                        "UPDATE item SET updated_at = '9999-12-31T23:59:59.999Z' WHERE id = ?1",
                        [id],
                    );
                }
                ConflictChoice::KeepRemote => {
                    let _ = remote_db.execute(
                        "UPDATE item SET updated_at = '9999-12-31T23:59:59.999Z' WHERE id = ?1",
                        [id],
                    );
                }
                ConflictChoice::KeepLocal => {
                    let _ = remote_db.execute("DELETE FROM item WHERE id = ?1", [id]);
                }
            }
        }
        tx.commit().map_err(|e| format!("提交冲突预处理失败: {e}"))?;
    }

    let stats = merge_snapshot_into_local(&tmp_path, &target_db_path, &final_head_id)?;
    let fp = remote_fingerprint(cfg);
    if let Ok(db) = settings.open() {
        let _ = db.execute("UPDATE _backup_state SET remote_fp = ?1", [&fp]);
    }

    Ok((
        final_head_id,
        false,
        stats.added_items,
        stats.updated_items,
        conflict_copies,
        downloaded_blobs,
        stats.item_count,
    ))
}
