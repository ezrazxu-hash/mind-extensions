use crate::{db_error, get, immediate_tx, llm, now, organize, uuid, Result, INVALID};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const MAX_AI_ITEM_CHARS: usize = 1600;
const MAX_AI_TOTAL_CHARS: usize = 7000;

fn unique_ids(v: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    if let Some(arr) = v.as_array() {
        for x in arr {
            if let Some(s) = x.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if seen.insert(s.to_owned()) {
                    out.push(s.to_owned());
                }
            }
        }
    }
    out
}

fn display_title(item: &Value) -> String {
    let t = item["title"].as_str().unwrap_or("").trim();
    if !t.is_empty() {
        return t.chars().take(120).collect();
    }
    let first = item["content"]
        .as_str()
        .unwrap_or("")
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    if !first.is_empty() {
        return first.chars().take(120).collect();
    }
    "无标题".to_owned()
}

fn source_app_of(item: &Value) -> String {
    let app = item["source"]["app"].as_str().unwrap_or("").trim();
    if !app.is_empty() {
        return app.to_owned();
    }
    if item["created_by"].as_str() == Some("agent") {
        "Agent".to_owned()
    } else {
        "未记录".to_owned()
    }
}

pub fn merge_items(db: &Connection, v: &Value) -> Result<Value> {
    let ids = unique_ids(&v["item_ids"]);
    if ids.len() < 2 {
        return Err("MERGE_MIN_TWO");
    }
    let target_mode = v["target_mode"].as_str().unwrap_or("into_primary");
    if !matches!(target_mode, "into_primary" | "create_new") {
        return Err(INVALID);
    }
    let strategy = v["strategy"].as_str().unwrap_or("sections");
    if !matches!(strategy, "sections" | "concat" | "ai") {
        return Err(INVALID);
    }
    let disposition = v["disposition"].as_str().unwrap_or("archive");
    if !matches!(disposition, "archive" | "trash" | "keep") {
        return Err(INVALID);
    }
    let title = v["title"].as_str().unwrap_or("").trim().to_owned();
    let content = v["content"].as_str().ok_or(INVALID)?;
    if content.trim().is_empty() {
        return Err(INVALID);
    }
    let note = v["note"].as_str().unwrap_or("").trim().to_owned();
    let merge_tags = v["merge_tags"].as_bool().unwrap_or(true);
    let merge_tasks = v["merge_tasks"].as_bool().unwrap_or(true);
    let merge_assets = v["merge_assets"].as_bool().unwrap_or(true);
    let merge_star = v["merge_star"].as_bool().unwrap_or(true);

    let primary_id = if target_mode == "into_primary" {
        let pid = v["primary_id"]
            .as_str()
            .filter(|s| ids.iter().any(|id| id == s))
            .unwrap_or(&ids[0]);
        Some(pid.to_owned())
    } else {
        None
    };

    let tx = immediate_tx(db)?;

    // Load all active source items in order
    let mut sources = Vec::with_capacity(ids.len());
    for iid in &ids {
        sources.push(get(&tx, iid, false)?);
    }

    let ts = now();
    let final_title = if title.is_empty() {
        let base = primary_id
            .as_deref()
            .and_then(|pid| sources.iter().find(|x| x["id"].as_str() == Some(pid)))
            .unwrap_or(&sources[0]);
        display_title(base)
    } else {
        title
    };

    // Collect merged tags (case-insensitive deduplication)
    let mut tag_seen = HashSet::new();
    let mut merged_tags = Vec::new();
    for src in &sources {
        if let Some(arr) = src["tags"].as_array() {
            for t in arr {
                if let Some(name) = t.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                    let key = name.to_lowercase();
                    if tag_seen.insert(key) {
                        merged_tags.push(json!(name));
                    }
                }
            }
        }
    }

    let any_star = sources
        .iter()
        .any(|s| s["starred"].as_bool().unwrap_or(false));

    let sources_meta: Vec<Value> = sources
        .iter()
        .map(|s| {
            let sid = s["id"].as_str().unwrap_or("");
            let role = if primary_id.as_deref() == Some(sid) {
                "primary"
            } else {
                disposition
            };
            json!({
                "id": sid,
                "title": display_title(s),
                "source_app": source_app_of(s),
                "created_at": s["created_at"].as_str().unwrap_or(""),
                "role": role
            })
        })
        .collect();

    let mut moved_tasks: Vec<Value> = Vec::new();
    let mut copied_task_ids: Vec<String> = Vec::new();
    let mut moved_assets: Vec<Value> = Vec::new();
    let mut copied_asset_ids: Vec<String> = Vec::new();
    let mut archived_ids: Vec<String> = Vec::new();
    let mut trashed_ids: Vec<String> = Vec::new();

    let (target_id, primary_backup) = if let Some(pid) = primary_id.as_deref() {
        let (orig_body, orig_updated): (String, String) = tx
            .query_row(
                "SELECT body, updated_at FROM item WHERE id = ?1 AND deleted_at IS NULL",
                [pid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|_| "READ_FAILED")?
            .ok_or("NOT_FOUND")?;

        let orig_tags: Vec<String> = {
            let mut stmt = tx
                .prepare(
                    "SELECT t.name FROM item_tag it JOIN tag t ON t.id = it.tag_id WHERE it.item_id = ?1",
                )
                .map_err(|_| "READ_FAILED")?;
            let rows = stmt
                .query_map([pid], |r| r.get::<_, String>(0))
                .map_err(|_| "READ_FAILED")?;
            rows.collect::<rusqlite::Result<_>>()
                .map_err(|_| "READ_FAILED")?
        };

        let mut body_val: Value =
            serde_json::from_str(&orig_body).map_err(|_| "READ_FAILED")?;
        body_val["title"] = json!(final_title);
        body_val["content"] = json!(content);
        if !note.is_empty() {
            body_val["note"] = json!(note);
        }
        if body_val["format"].as_str() != Some("image") {
            body_val["format"] = json!("markdown");
        }
        if merge_star && any_star {
            body_val["starred"] = json!(true);
        }
        let mut merged_from_arr = body_val["merged_from"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let existing_from: HashSet<String> = merged_from_arr
            .iter()
            .filter_map(|x| x["id"].as_str().map(str::to_owned))
            .collect();
        for m in &sources_meta {
            let sid = m["id"].as_str().unwrap_or("");
            if sid != pid && !existing_from.contains(sid) {
                merged_from_arr.push(m.clone());
            }
        }
        body_val["merged_from"] = Value::Array(merged_from_arr);
        body_val["merged_at"] = json!(ts);
        body_val["merge_strategy"] = json!(strategy);
        body_val.sort_all_objects();

        tx.execute(
            "UPDATE item SET body = ?1, updated_at = ?2, revision = revision + 1 WHERE id = ?3 AND deleted_at IS NULL",
            params![body_val.to_string(), ts, pid],
        )
        .map_err(db_error)?;

        if merge_tags {
            organize::set_tags(&tx, pid, &Value::Array(merged_tags.clone()))?;
        }

        (
            pid.to_owned(),
            Some(json!({
                "id": pid,
                "body": orig_body,
                "updated_at": orig_updated,
                "tags": orig_tags,
            })),
        )
    } else {
        let nid = uuid();
        let request = uuid();
        let first_type = sources[0]["type"].as_str().unwrap_or("").trim();
        let mut body_val = json!({
            "channel": "manual",
            "created_by": "human",
            "format": "markdown",
            "title": final_title,
            "content": content,
            "note": note,
            "source": { "app": if strategy == "ai" { "AI 合并" } else { "合并整合" } },
            "context": {},
            "merged_from": sources_meta,
            "merged_at": ts,
            "merge_strategy": strategy,
        });
        if !first_type.is_empty() {
            body_val["type"] = json!(first_type);
        }
        if merge_star && any_star {
            body_val["starred"] = json!(true);
        }
        body_val.sort_all_objects();
        let body_str = body_val.to_string();
        let hash = Sha256::new()
            .chain_update(body_str.as_bytes())
            .chain_update(b"organized")
            .finalize()
            .to_vec();

        tx.execute(
            "INSERT INTO item(id, author, request, digest, body, created_at, updated_at, stage)
             VALUES(?1, 'human', ?2, ?3, ?4, ?5, ?5, 'organized')",
            params![nid, request, hash, body_str, ts],
        )
        .map_err(db_error)?;

        if merge_tags && !merged_tags.is_empty() {
            organize::set_tags(&tx, &nid, &Value::Array(merged_tags.clone()))?;
        }

        (nid, None)
    };

    // Migrate or copy tasks & assets from non-target source items
    let non_target_ids: Vec<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|sid| *sid != target_id.as_str())
        .collect();

    if merge_tasks {
        for sid in &non_target_ids {
            let task_rows: Vec<(String, String, String, String, Option<String>)> = {
                let mut stmt = tx
                    .prepare(
                        "SELECT id, description, state, created, completed FROM task WHERE item_id = ?1",
                    )
                    .map_err(|_| "READ_FAILED")?;
                let rows = stmt
                    .query_map([*sid], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                    })
                    .map_err(|_| "READ_FAILED")?;
                rows.collect::<rusqlite::Result<_>>()
                    .map_err(|_| "READ_FAILED")?
            };
            for (tid, desc, state, created, completed) in task_rows {
                if disposition == "keep" {
                    let new_tid = uuid();
                    tx.execute(
                        "INSERT INTO task(id, item_id, description, state, created, completed)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                        params![new_tid, target_id, desc, state, created, completed],
                    )
                    .map_err(db_error)?;
                    copied_task_ids.push(new_tid);
                } else {
                    tx.execute(
                        "UPDATE task SET item_id = ?1 WHERE id = ?2",
                        params![target_id, tid],
                    )
                    .map_err(db_error)?;
                    moved_tasks.push(json!({ "id": tid, "from_item_id": sid }));
                }
            }
        }
    }

    if merge_assets {
        for sid in &non_target_ids {
            let asset_rows: Vec<(String, Option<String>, Option<String>, Option<String>, Vec<u8>)> = {
                let mut stmt = tx
                    .prepare(
                        "SELECT id, name, kind, extracted, data FROM asset WHERE item_id = ?1",
                    )
                    .map_err(|_| "READ_FAILED")?;
                let rows = stmt
                    .query_map([*sid], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                    })
                    .map_err(|_| "READ_FAILED")?;
                rows.collect::<rusqlite::Result<_>>()
                    .map_err(|_| "READ_FAILED")?
            };
            for (aid, name, kind, extracted, blob) in asset_rows {
                if disposition == "keep" {
                    let new_aid = uuid();
                    tx.execute(
                        "INSERT INTO asset(id, item_id, name, kind, extracted, data)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                        params![new_aid, target_id, name, kind, extracted, blob],
                    )
                    .map_err(db_error)?;
                    copied_asset_ids.push(new_aid);
                } else {
                    tx.execute(
                        "UPDATE asset SET item_id = ?1 WHERE id = ?2",
                        params![target_id, aid],
                    )
                    .map_err(db_error)?;
                    moved_assets.push(json!({ "id": aid, "from_item_id": sid }));
                }
            }
        }
    }

    // Apply disposition to non-target sources
    for sid in &non_target_ids {
        if disposition == "archive" {
            let n = tx
                .execute(
                    "UPDATE item SET status = 'archived', updated_at = ?1, revision = revision + 1
                     WHERE id = ?2 AND deleted_at IS NULL AND status = 'inbox'",
                    params![ts, sid],
                )
                .map_err(db_error)?;
            if n > 0 {
                archived_ids.push((*sid).to_owned());
            }
        } else if disposition == "trash" {
            let n = tx
                .execute(
                    "UPDATE item SET deleted_at = ?1, updated_at = ?1, revision = revision + 1
                     WHERE id = ?2 AND deleted_at IS NULL",
                    params![ts, sid],
                )
                .map_err(db_error)?;
            if n > 0 {
                trashed_ids.push((*sid).to_owned());
            }
        }
    }

    tx.commit().map_err(db_error)?;

    let undo = json!({
        "target_mode": target_mode,
        "target_id": target_id,
        "primary_backup": primary_backup,
        "moved_tasks": moved_tasks,
        "copied_task_ids": copied_task_ids,
        "moved_assets": moved_assets,
        "copied_asset_ids": copied_asset_ids,
        "archived_ids": archived_ids,
        "trashed_ids": trashed_ids,
    });

    Ok(json!({
        "ok": true,
        "id": target_id,
        "count": ids.len(),
        "undo": undo,
    }))
}

pub fn undo_merge(db: &Connection, v: &Value) -> Result<Value> {
    let target_mode = v["target_mode"].as_str().ok_or(INVALID)?;
    let target_id = v["target_id"].as_str().ok_or(INVALID)?;
    let ts = now();
    let tx = immediate_tx(db)?;

    // Restore moved tasks & assets first (before deleting any newly created target item)
    if let Some(arr) = v["moved_tasks"].as_array() {
        for entry in arr {
            if let (Some(tid), Some(orig)) = (entry["id"].as_str(), entry["from_item_id"].as_str())
            {
                let _ = tx.execute(
                    "UPDATE task SET item_id = ?1 WHERE id = ?2",
                    params![orig, tid],
                );
            }
        }
    }
    if let Some(arr) = v["moved_assets"].as_array() {
        for entry in arr {
            if let (Some(aid), Some(orig)) = (entry["id"].as_str(), entry["from_item_id"].as_str())
            {
                let _ = tx.execute(
                    "UPDATE asset SET item_id = ?1 WHERE id = ?2",
                    params![orig, aid],
                );
            }
        }
    }

    if target_mode == "create_new" {
        tx.execute("DELETE FROM item WHERE id = ?1", [target_id])
            .map_err(db_error)?;
    } else if target_mode == "into_primary" {
        if let Some(arr) = v["copied_task_ids"].as_array() {
            for tid in arr.iter().filter_map(Value::as_str) {
                let _ = tx.execute("DELETE FROM task WHERE id = ?1", [tid]);
            }
        }
        if let Some(arr) = v["copied_asset_ids"].as_array() {
            for aid in arr.iter().filter_map(Value::as_str) {
                let _ = tx.execute("DELETE FROM asset WHERE id = ?1", [aid]);
            }
        }
        let backup = v.get("primary_backup").ok_or(INVALID)?;
        let body = backup["body"].as_str().ok_or(INVALID)?;
        let updated_at = backup["updated_at"].as_str().unwrap_or(&ts);
        tx.execute(
            "UPDATE item SET body = ?1, updated_at = ?2, revision = revision + 1 WHERE id = ?3",
            params![body, updated_at, target_id],
        )
        .map_err(db_error)?;
        if let Some(tags) = backup.get("tags") {
            organize::set_tags(&tx, target_id, tags)?;
        }
    } else {
        return Err(INVALID);
    }

    if let Some(arr) = v["archived_ids"].as_array() {
        for sid in arr.iter().filter_map(Value::as_str) {
            let _ = tx.execute(
                "UPDATE item SET status = 'inbox', updated_at = ?1, revision = revision + 1
                 WHERE id = ?2 AND status = 'archived'",
                params![ts, sid],
            );
        }
    }
    if let Some(arr) = v["trashed_ids"].as_array() {
        for sid in arr.iter().filter_map(Value::as_str) {
            let _ = tx.execute(
                "UPDATE item SET deleted_at = NULL, updated_at = ?1, revision = revision + 1
                 WHERE id = ?2 AND deleted_at IS NOT NULL",
                params![ts, sid],
            );
            crate::journal::detach_if_duplicate(&tx,sid)?;
        }
    }

    tx.commit().map_err(db_error)?;
    Ok(json!({ "ok": true }))
}

pub struct AiMergePrepared {
    pub system_prompt: String,
    pub user_prompt: String,
    pub originals_appendix: String,
}

pub fn build_ai_merge_prompt(db: &Connection, v: &Value) -> Result<AiMergePrepared> {
    let ids = unique_ids(&v["item_ids"]);
    if ids.len() < 2 {
        return Err("MERGE_MIN_TWO");
    }
    let style = v["style"].as_str().unwrap_or("summary");
    let instruction = v["instruction"].as_str().unwrap_or("").trim();
    let keep_originals = v["keep_originals"].as_bool().unwrap_or(true);

    let mut items = Vec::with_capacity(ids.len());
    for iid in &ids {
        items.push(get(db, iid, false)?);
    }

    let style_guide = match style {
        "plan" => "将多条内容整理为结构化方案文档（包含背景与目标、核心要点、约束与风险、下一步行动建议）。",
        "narrative" => "消除重复表述，按逻辑主线将多条零散片段融合成一篇流畅、连贯的 Markdown 文章。",
        "detail" => "综合提炼整体脉络，同时完整保留所有原始代码片段、命令、配置与关键技术细节，不得删减代码。",
        _ => "提炼核心结论与关键要点，合并重复信息，形成清晰精炼的 Markdown 总结笔记。",
    };

    let system_prompt = format!(
        "你是个人知识管理助手。请将用户提供的多条零散记录智能合并为 1 条完整、清晰的 Markdown 记录。\n\
要求：\n\
1. {style_guide}\n\
2. 第一行必须以 `TITLE: ` 开头给出一个简洁准确的中文合并标题（不超过 28 字，不要加书名号或引号），空一行后直接输出合并后的 Markdown 正文。\n\
3. 严禁编造原文中不存在的事实、数据或代码。\n\
4. 不要输出思考过程或额外寒暄。"
    );

    let mut user_prompt = format!("共需合并 {} 条记录（按用户排序）：\n\n", items.len());
    let mut used_chars = 0usize;
    let mut appendix = String::new();

    for (idx, item) in items.iter().enumerate() {
        let t = display_title(item);
        let content = item["content"].as_str().unwrap_or("").trim();
        let note = item["note"].as_str().unwrap_or("").trim();
        let item_type = item["type"].as_str().unwrap_or("").trim();

        let remain = MAX_AI_TOTAL_CHARS.saturating_sub(used_chars);
        let body_take = remain.min(MAX_AI_ITEM_CHARS);
        let body_snip: String = content.chars().take(body_take).collect();
        used_chars += body_snip.chars().count();

        user_prompt.push_str(&format!("### 记录 {}：{}\n", idx + 1, t));
        if !item_type.is_empty() {
            user_prompt.push_str(&format!("- 类型：{item_type}\n"));
        }
        if !body_snip.is_empty() {
            user_prompt.push_str(&format!("正文：\n{body_snip}\n"));
        }
        if !note.is_empty() {
            let note_snip: String = note.chars().take(300).collect();
            user_prompt.push_str(&format!("备注：{note_snip}\n"));
        }
        user_prompt.push('\n');

        if keep_originals && style != "detail" {
            appendix.push_str(&format!("### {}. {}\n\n{}\n\n", idx + 1, t, content));
        }
    }

    if !instruction.is_empty() {
        user_prompt.push_str(&format!("用户附加合并要求：{instruction}\n"));
    }

    let originals_appendix = if keep_originals && style != "detail" && !appendix.trim().is_empty() {
        format!("\n\n---\n\n## 原始片段备查\n\n{}", appendix.trim())
    } else {
        String::new()
    };

    Ok(AiMergePrepared {
        system_prompt,
        user_prompt,
        originals_appendix,
    })
}

pub fn generate_ai_merge(
    endpoint: &llm::ResolvedEndpoint,
    prepared: &AiMergePrepared,
) -> std::result::Result<(Option<String>, String), String> {
    let (raw, _) = llm::chat_completion(
        endpoint,
        &prepared.system_prompt,
        &prepared.user_prompt,
        2400,
    )?;
    let cleaned = llm::strip_think(&raw);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return Err("AI 未返回有效内容".to_owned());
    }
    let (suggested_title, mut body) = if let Some(rest) = trimmed.strip_prefix("TITLE:") {
        let mut lines = rest.lines();
        let t = lines
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches(|c| matches!(c, '"' | '\'' | '「' | '」' | '《' | '》'))
            .chars()
            .take(48)
            .collect::<String>();
        let body_rest = lines.collect::<Vec<_>>().join("\n").trim().to_owned();
        (if t.is_empty() { None } else { Some(t) }, body_rest)
    } else {
        (None, trimmed.to_owned())
    };

    if body.is_empty() {
        body = trimmed.to_owned();
    }
    if !prepared.originals_appendix.is_empty() {
        body.push_str(&prepared.originals_appendix);
    }
    Ok((suggested_title, body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{capture, library, organize};
    use serde_json::json;

    fn test_db() -> Connection {
        let dir = std::env::temp_dir().join(format!("shinian-merge-test-{}", uuid()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = library::Settings {
            path: dir.clone(),
            ..Default::default()
        };
        let cfg = cfg.select(dir, "create").unwrap();
        cfg.open().unwrap()
    }

    #[test]
    fn merge_into_primary_and_undo_restores_all() {
        let mut db = test_db();
        let r1 = capture(
            &mut db,
            "manual",
            json!({
                "request_id": "req-1",
                "title": "记录一",
                "content": "第一段正文",
                "note": "思考一",
                "tags": ["架构"],
                "plan": { "op": "task_create", "description": "待办一" }
            }),
        )
        .unwrap();
        let r2 = capture(
            &mut db,
            "manual",
            json!({
                "request_id": "req-2",
                "title": "记录二",
                "content": "第二段正文",
                "note": "思考二",
                "tags": ["开发", "架构"],
                "plan": { "op": "task_create", "description": "待办二" }
            }),
        )
        .unwrap();
        let id1 = r1["id"].as_str().unwrap().to_owned();
        let id2 = r2["id"].as_str().unwrap().to_owned();

        let res = merge_items(
            &db,
            &json!({
                "item_ids": [id1, id2],
                "target_mode": "into_primary",
                "primary_id": id1,
                "strategy": "sections",
                "title": "合并后标题",
                "content": "## 记录一\n\n第一段正文\n\n---\n\n## 记录二\n\n第二段正文",
                "note": "合并思考",
                "merge_tags": true,
                "merge_tasks": true,
                "merge_assets": true,
                "merge_star": true,
                "disposition": "archive"
            }),
        )
        .unwrap();

        assert_eq!(res["id"].as_str().unwrap(), id1);
        let merged = get(&db, &id1, false).unwrap();
        assert_eq!(merged["title"], "合并后标题");
        assert_eq!(merged["format"], "markdown");
        assert_eq!(merged["tasks"].as_array().unwrap().len(), 2);
        assert_eq!(merged["tags"].as_array().unwrap().len(), 2);
        assert_eq!(merged["merged_from"].as_array().unwrap().len(), 1);

        let src2 = get(&db, &id2, false).unwrap();
        assert_eq!(src2["status"], "archived");
        assert_eq!(src2["tasks"].as_array().unwrap().len(), 0);

        // Undo merge
        undo_merge(&db, &res["undo"]).unwrap();
        let restored1 = get(&db, &id1, false).unwrap();
        assert_eq!(restored1["title"], "记录一");
        assert_eq!(restored1["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(restored1["tags"].as_array().unwrap().len(), 1);
        assert!(restored1.get("merged_from").is_none());

        let restored2 = get(&db, &id2, false).unwrap();
        assert_eq!(restored2["status"], "inbox");
        assert_eq!(restored2["tasks"].as_array().unwrap().len(), 1);
        let _ = organize::run(&db, "overview", &Value::Null).unwrap();
    }

    #[test]
    fn merge_create_new_and_undo() {
        let mut db = test_db();
        let id1 = capture(
            &mut db,
            "manual",
            json!({ "request_id": "n-1", "title": "A", "content": "内容A" }),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let id2 = capture(
            &mut db,
            "manual",
            json!({ "request_id": "n-2", "title": "B", "content": "内容B" }),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();

        let res = merge_items(
            &db,
            &json!({
                "item_ids": [id1, id2],
                "target_mode": "create_new",
                "strategy": "ai",
                "title": "AI 合并笔记",
                "content": "## 核心结论\n\n内容AB",
                "note": "",
                "disposition": "trash"
            }),
        )
        .unwrap();
        let new_id = res["id"].as_str().unwrap().to_owned();
        assert_ne!(new_id, id1);
        assert_ne!(new_id, id2);
        let created = get(&db, &new_id, false).unwrap();
        assert_eq!(created["merged_from"].as_array().unwrap().len(), 2);
        assert!(get(&db, &id1, true).is_ok());
        assert!(get(&db, &id2, true).is_ok());

        undo_merge(&db, &res["undo"]).unwrap();
        assert!(get(&db, &new_id, false).is_err());
        assert!(get(&db, &id1, false).is_ok());
        assert!(get(&db, &id2, false).is_ok());
    }
}
