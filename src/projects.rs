use crate::{db_error, get, immediate_tx, llm, now, query_rows, uuid, Result, INVALID};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

const DEFAULT_COLOR: &str = "#6366f1";

fn clean_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 48 {
        Err("INVALID_PROJECT")
    } else {
        Ok(name.to_owned())
    }
}

fn clean_color(raw: Option<&str>) -> String {
    let c = raw.unwrap_or("").trim();
    if c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit()) {
        c.to_owned()
    } else {
        DEFAULT_COLOR.to_owned()
    }
}

fn str_ids(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn project_item_ids(db: &Connection, project_id: &str) -> Result<Vec<String>> {
    let mut stmt = db
        .prepare(
            "SELECT pi.item_id
             FROM project_item pi
             JOIN item i ON i.id = pi.item_id
             WHERE pi.project_id = ?1 AND i.deleted_at IS NULL
             ORDER BY pi.position ASC, pi.added_at ASC, pi.item_id ASC",
        )
        .map_err(|_| "READ_FAILED")?;
    let rows = stmt
        .query_map([project_id], |r| r.get::<_, String>(0))
        .map_err(|_| "READ_FAILED")?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|_| "READ_FAILED")
}

pub fn list_projects(db: &Connection) -> Result<Value> {
    let base = query_rows(
        db,
        "SELECT id, name, description, color, summary, created_at, updated_at
         FROM project
         ORDER BY updated_at DESC, created_at DESC",
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        },
    )?;
    let mut out = Vec::with_capacity(base.len());
    for (id, name, description, color, summary, created_at, updated_at) in base {
        let item_ids = project_item_ids(db, &id)?;
        out.push(json!({
            "id": id,
            "name": name,
            "description": description,
            "color": color,
            "summary": summary,
            "item_count": item_ids.len(),
            "item_ids": item_ids,
            "created_at": created_at,
            "updated_at": updated_at,
        }));
    }
    Ok(Value::Array(out))
}

pub fn get_project(db: &Connection, project_id: &str) -> Result<Value> {
    let row: Option<(String, String, String, String, String, String, String)> = db
        .query_row(
            "SELECT id, name, description, color, summary, created_at, updated_at
             FROM project WHERE id = ?1",
            [project_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()
        .map_err(|_| "READ_FAILED")?;
    let (id, name, description, color, summary, created_at, updated_at) =
        row.ok_or("NOT_FOUND")?;
    let item_ids = project_item_ids(db, &id)?;
    let mut items = Vec::with_capacity(item_ids.len());
    for iid in &item_ids {
        if let Ok(detail) = get(db, iid, false) {
            items.push(detail);
        }
    }
    Ok(json!({
        "project": {
            "id": id,
            "name": name,
            "description": description,
            "color": color,
            "summary": summary,
            "item_count": items.len(),
            "item_ids": item_ids,
            "created_at": created_at,
            "updated_at": updated_at,
        },
        "items": items
    }))
}

fn auto_organize_items(
    tx: &rusqlite::Transaction<'_>,
    ids: &[String],
    ts: &str,
) -> Result<Vec<String>> {
    let mut moved = Vec::new();
    for iid in ids {
        let n = tx
            .execute(
                "UPDATE item SET revision = revision + 1, updated_at = ?2, stage = 'organized'
                 WHERE id = ?1 AND deleted_at IS NULL AND status = 'inbox' AND stage = 'inbox'",
                params![iid, ts],
            )
            .map_err(db_error)?;
        if n > 0 {
            moved.push(iid.clone());
        }
    }
    Ok(moved)
}

pub fn create_project(db: &Connection, v: &Value, auto_organize: bool) -> Result<Value> {
    let name = clean_name(v["name"].as_str().unwrap_or(""))?;
    let desc = v["description"].as_str().unwrap_or("").trim().to_owned();
    let color = clean_color(v["color"].as_str());
    let item_ids = str_ids(&v["item_ids"]);
    let id = uuid();
    let ts = now();
    let tx = immediate_tx(db)?;
    tx.execute(
        "INSERT INTO project(id, name, description, color, summary, created_at, updated_at)
         VALUES(?1, ?2, ?3, ?4, '', ?5, ?5)",
        params![id, name, desc, color, ts],
    )
    .map_err(db_error)?;
    let mut added_ids = Vec::new();
    for (idx, iid) in item_ids.iter().enumerate() {
        let n = tx
            .execute(
                "INSERT OR IGNORE INTO project_item(project_id, item_id, position, added_at)
                 SELECT ?1, id, ?3, ?4 FROM item WHERE id = ?2 AND deleted_at IS NULL",
                params![id, iid, idx as i64, ts],
            )
            .map_err(db_error)?;
        if n > 0 {
            added_ids.push(iid.clone());
        }
    }
    let auto_organized_ids = if auto_organize {
        auto_organize_items(&tx, &added_ids, &ts)?
    } else {
        Vec::new()
    };
    tx.commit().map_err(db_error)?;
    Ok(json!({ "id": id, "auto_organized_ids": auto_organized_ids }))
}

pub fn update_project(db: &Connection, v: &Value, auto_organize: bool) -> Result<Value> {
    let id = v["id"].as_str().ok_or(INVALID)?;
    let name = clean_name(v["name"].as_str().unwrap_or(""))?;
    let desc = v["description"].as_str().unwrap_or("").trim().to_owned();
    let color = clean_color(v["color"].as_str());
    let ts = now();
    let tx = immediate_tx(db)?;
    let n = tx
        .execute(
            "UPDATE project SET name = ?1, description = ?2, color = ?3, updated_at = ?4 WHERE id = ?5",
            params![name, desc, color, ts, id],
        )
        .map_err(db_error)?;
    if n == 0 {
        return Err("NOT_FOUND");
    }
    let mut newly_added = Vec::new();
    if v.get("item_ids").and_then(|x| x.as_array()).is_some() {
        let existing = project_item_ids(&tx, id)?;
        let wanted = str_ids(&v["item_ids"]);
        // Preserve relative order of existing items, append new ones at the end.
        let mut ordered: Vec<String> = existing
            .iter()
            .filter(|eid| wanted.contains(eid))
            .cloned()
            .collect();
        for wid in wanted {
            if !ordered.contains(&wid) {
                ordered.push(wid);
            }
        }
        tx.execute("DELETE FROM project_item WHERE project_id = ?1", [id])
            .map_err(db_error)?;
        for (idx, iid) in ordered.iter().enumerate() {
            let n = tx
                .execute(
                    "INSERT OR IGNORE INTO project_item(project_id, item_id, position, added_at)
                     SELECT ?1, id, ?3, ?4 FROM item WHERE id = ?2 AND deleted_at IS NULL",
                    params![id, iid, idx as i64, ts],
                )
                .map_err(db_error)?;
            if n > 0 && !existing.contains(iid) {
                newly_added.push(iid.clone());
            }
        }
    }
    let auto_organized_ids = if auto_organize && !newly_added.is_empty() {
        auto_organize_items(&tx, &newly_added, &ts)?
    } else {
        Vec::new()
    };
    tx.commit().map_err(db_error)?;
    Ok(json!({ "id": id, "auto_organized_ids": auto_organized_ids }))
}

pub fn delete_project(db: &Connection, id: &str) -> Result<Value> {
    let tx = immediate_tx(db)?;
    let n = tx
        .execute("DELETE FROM project WHERE id = ?1", [id])
        .map_err(db_error)?;
    if n == 0 {
        return Err("NOT_FOUND");
    }
    tx.commit().map_err(db_error)?;
    Ok(Value::Null)
}

pub fn add_items(db: &Connection, v: &Value, auto_organize: bool) -> Result<Value> {
    let project_id = v["project_id"].as_str().ok_or(INVALID)?;
    let item_ids = str_ids(&v["item_ids"]);
    if item_ids.is_empty() {
        return Ok(json!({ "added": 0, "auto_organized_ids": [] }));
    }
    let ts = now();
    let tx = immediate_tx(db)?;
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM project WHERE id = ?1)",
            [project_id],
            |r| r.get(0),
        )
        .map_err(|_| "READ_FAILED")?;
    if !exists {
        return Err("NOT_FOUND");
    }
    let mut pos: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM project_item WHERE project_id = ?1",
            [project_id],
            |r| r.get(0),
        )
        .map_err(|_| "READ_FAILED")?;
    let mut added_ids = Vec::new();
    for iid in &item_ids {
        let n = tx
            .execute(
                "INSERT OR IGNORE INTO project_item(project_id, item_id, position, added_at)
                 SELECT ?1, id, ?3, ?4 FROM item WHERE id = ?2 AND deleted_at IS NULL",
                params![project_id, iid, pos, ts],
            )
            .map_err(db_error)?;
        if n > 0 {
            pos += 1;
            added_ids.push(iid.clone());
        }
    }
    tx.execute(
        "UPDATE project SET updated_at = ?1 WHERE id = ?2",
        params![ts, project_id],
    )
    .map_err(db_error)?;
    let auto_organized_ids = if auto_organize && !added_ids.is_empty() {
        auto_organize_items(&tx, &added_ids, &ts)?
    } else {
        Vec::new()
    };
    tx.commit().map_err(db_error)?;
    Ok(json!({ "added": added_ids.len(), "auto_organized_ids": auto_organized_ids }))
}

pub fn remove_item(db: &Connection, v: &Value) -> Result<Value> {
    let project_id = v["project_id"].as_str().ok_or(INVALID)?;
    let item_id = v["item_id"].as_str().ok_or(INVALID)?;
    let ts = now();
    let tx = immediate_tx(db)?;
    tx.execute(
        "DELETE FROM project_item WHERE project_id = ?1 AND item_id = ?2",
        params![project_id, item_id],
    )
    .map_err(db_error)?;
    tx.execute(
        "UPDATE project SET updated_at = ?1 WHERE id = ?2",
        params![ts, project_id],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(Value::Null)
}

pub fn set_item_projects(db: &Connection, v: &Value, auto_organize: bool) -> Result<Value> {
    let item_id = v["item_id"].as_str().ok_or(INVALID)?;
    let project_ids = str_ids(&v["project_ids"]);
    let ts = now();
    let tx = immediate_tx(db)?;
    let item_exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM item WHERE id = ?1 AND deleted_at IS NULL)",
            [item_id],
            |r| r.get(0),
        )
        .map_err(|_| "READ_FAILED")?;
    if !item_exists {
        return Err("NOT_FOUND");
    }
    let current: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT project_id FROM project_item WHERE item_id = ?1")
            .map_err(|_| "READ_FAILED")?;
        let rows = stmt
            .query_map([item_id], |r| r.get::<_, String>(0))
            .map_err(|_| "READ_FAILED")?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|_| "READ_FAILED")?
    };
    for pid in &current {
        if !project_ids.contains(pid) {
            tx.execute(
                "DELETE FROM project_item WHERE project_id = ?1 AND item_id = ?2",
                params![pid, item_id],
            )
            .map_err(db_error)?;
            tx.execute(
                "UPDATE project SET updated_at = ?1 WHERE id = ?2",
                params![ts, pid],
            )
            .map_err(db_error)?;
        }
    }
    let mut added_any = false;
    for pid in &project_ids {
        if !current.contains(pid) {
            let next_pos: i64 = tx
                .query_row(
                    "SELECT COALESCE(MAX(position), -1) + 1 FROM project_item WHERE project_id = ?1",
                    [pid],
                    |r| r.get(0),
                )
                .map_err(|_| "READ_FAILED")?;
            let n = tx
                .execute(
                    "INSERT OR IGNORE INTO project_item(project_id, item_id, position, added_at)
                     SELECT id, ?2, ?3, ?4 FROM project WHERE id = ?1",
                    params![pid, item_id, next_pos, ts],
                )
                .map_err(db_error)?;
            if n > 0 {
                added_any = true;
                tx.execute(
                    "UPDATE project SET updated_at = ?1 WHERE id = ?2",
                    params![ts, pid],
                )
                .map_err(db_error)?;
            }
        }
    }
    let auto_organized_ids = if auto_organize && added_any {
        auto_organize_items(&tx, &[item_id.to_owned()], &ts)?
    } else {
        Vec::new()
    };
    tx.commit().map_err(db_error)?;
    Ok(json!({ "auto_organized_ids": auto_organized_ids }))
}

pub fn reorder_item(db: &Connection, v: &Value) -> Result<Value> {
    let project_id = v["project_id"].as_str().ok_or(INVALID)?;
    let item_id = v["item_id"].as_str().ok_or(INVALID)?;
    let dir = v["dir"].as_i64().ok_or(INVALID)?;
    if dir != -1 && dir != 1 {
        return Err(INVALID);
    }
    let tx = immediate_tx(db)?;
    let mut ordered = project_item_ids(&tx, project_id)?;
    let Some(idx) = ordered.iter().position(|id| id == item_id) else {
        return Err("NOT_FOUND");
    };
    let target = idx as isize + dir as isize;
    if target < 0 || target as usize >= ordered.len() {
        return Ok(Value::Null);
    }
    ordered.swap(idx, target as usize);
    for (pos, iid) in ordered.iter().enumerate() {
        tx.execute(
            "UPDATE project_item SET position = ?1 WHERE project_id = ?2 AND item_id = ?3",
            params![pos as i64, project_id, iid],
        )
        .map_err(db_error)?;
    }
    tx.execute(
        "UPDATE project SET updated_at = ?1 WHERE id = ?2",
        params![now(), project_id],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(Value::Null)
}

pub fn save_summary(db: &Connection, project_id: &str, summary: &str) -> Result<Value> {
    let tx = immediate_tx(db)?;
    let n = tx
        .execute(
            "UPDATE project SET summary = ?1, updated_at = ?2 WHERE id = ?3",
            params![summary.trim(), now(), project_id],
        )
        .map_err(db_error)?;
    if n == 0 {
        return Err("NOT_FOUND");
    }
    tx.commit().map_err(db_error)?;
    Ok(json!({ "summary": summary.trim() }))
}

pub fn build_summary_prompt(db: &Connection, project_id: &str) -> Result<String> {
    let detail = get_project(db, project_id)?;
    let proj = &detail["project"];
    let items = detail["items"].as_array().ok_or(INVALID)?;
    if items.is_empty() {
        return Err("LLM_EMPTY_CONTENT");
    }
    let mut prompt = format!(
        "项目名称：{}\n项目简介：{}\n\n以下是该项目聚合的 {} 条记录（按逻辑顺序排列）：\n",
        proj["name"].as_str().unwrap_or(""),
        proj["description"].as_str().unwrap_or("无"),
        items.len()
    );
    for (i, item) in items.iter().take(20).enumerate() {
        let title = item["title"].as_str().unwrap_or("无标题");
        let kind = item["type"].as_str().unwrap_or("未分类");
        let content: String = item["content"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(360)
            .collect();
        let note: String = item["note"].as_str().unwrap_or("").chars().take(120).collect();
        prompt.push_str(&format!("\n{}. [{}] {}\n", i + 1, kind, title));
        if !content.trim().is_empty() {
            prompt.push_str(&format!("正文：{}\n", content.trim()));
        }
        if !note.trim().is_empty() {
            prompt.push_str(&format!("思考：{}\n", note.trim()));
        }
        if let Some(tasks) = item["tasks"].as_array() {
            let open: Vec<&str> = tasks
                .iter()
                .filter(|t| t["state"].as_str() != Some("done"))
                .filter_map(|t| t["description"].as_str())
                .collect();
            if !open.is_empty() {
                prompt.push_str(&format!("待办：{}\n", open.join("；")));
            }
        }
    }
    prompt.push_str(
        "\n请基于以上记录输出一段简洁、结构化的项目综述（120~260字，中文纯文本，不要使用 Markdown 标题符号），概括核心主题、已沉淀结论与下一步待推进事项。",
    );
    Ok(prompt)
}

pub fn generate_ai_summary(
    endpoint: &llm::ResolvedEndpoint,
    prompt: &str,
) -> std::result::Result<String, String> {
    let (reply, _) = llm::chat_completion(
        endpoint,
        "你是拾念知识库的整理助手，擅长把同一项目下的零散想法、资料与待办提炼为清晰扼要的中文项目综述。",
        prompt,
        512,
    )?;
    Ok(reply.trim().to_owned())
}
