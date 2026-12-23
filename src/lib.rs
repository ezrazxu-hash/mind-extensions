pub mod archive;
pub mod backup;
pub mod library;
pub mod llm;
pub mod merge;
pub mod organize;
pub mod projects;
pub mod reports;
mod search;
use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, &'static str>;
pub const INVALID: &str = "INVALID_INPUT";
pub fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
fn timestamp(raw: &str) -> Result<String> {
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|t| t.to_utc().to_rfc3339_opts(SecondsFormat::Millis, true))
        .map_err(|_| INVALID)
}
fn query_rows<T>(
    db: &Connection,
    sql: &str,
    read: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = db.prepare(sql).map_err(|_| "READ_FAILED")?;
    let rows = stmt.query_map([], read).map_err(|_| "READ_FAILED")?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|_| "READ_FAILED")
}
pub fn uuid() -> String {
    Uuid::new_v4().to_string()
}

/// Atomically replace `dest` with `tmp` on Windows without deleting `dest` first.
pub fn atomic_replace(tmp: &std::path::Path, dest: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let src: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
        let dst: Vec<u16> = dest.as_os_str().encode_wide().chain(Some(0)).collect();
        let ok = unsafe {
            MoveFileExW(
                src.as_ptr(),
                dst.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(tmp, dest)
    }
}
fn db_error(e: rusqlite::Error) -> &'static str {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => "BUSY",
        _ => "WRITE_FAILED",
    }
}
pub(crate) fn immediate_tx(db: &Connection) -> Result<rusqlite::Transaction<'_>> {
    rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)
        .map_err(db_error)
}
fn fields(v: &Value, allowed: &[&str]) -> Result<()> {
    if v.as_object()
        .ok_or(INVALID)?
        .keys()
        .all(|k| allowed.contains(&k.as_str()))
    {
        Ok(())
    } else {
        Err(INVALID)
    }
}
fn strings(v: &Value, allowed: &[&str]) -> Result<()> {
    fields(v, allowed)?;
    if v.as_object().unwrap().values().all(Value::is_string) {
        Ok(())
    } else {
        Err(INVALID)
    }
}
fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or(INVALID)
}

pub fn capture(db: &mut Connection, channel: &str, v: Value) -> Result<Value> {
    save(db, channel, v, None)
}

pub fn capture_with_image(
    db: &mut Connection,
    channel: &str,
    v: Value,
    png: Option<&[u8]>,
) -> Result<Value> {
    save(db, channel, v, png)
}

pub fn flash(db: &mut Connection, v: Value, png: Option<&[u8]>) -> Result<Value> {
    save(db, "flash", v, png)
}

pub fn image_bytes(db: &Connection, id: &str) -> Result<Vec<u8>> {
    db.query_row("SELECT png FROM image WHERE item_id=?", [id], |r| r.get(0))
        .map_err(|_| "READ_FAILED")
}

fn save(db: &mut Connection, channel: &str, mut v: Value, png: Option<&[u8]>) -> Result<Value> {
    let local = matches!(channel, "manual" | "quick");
    let obj = v.as_object_mut().ok_or(INVALID)?;
    let plan = if local { obj.remove("plan") } else { None };
    let tags = if local { obj.remove("tags") } else { None };
    let stage = if local {
        match obj.remove("stage") {
            None | Some(Value::Null) => "inbox".to_owned(),
            Some(Value::String(s)) if matches!(s.as_str(), "inbox" | "organized" | "incubating") => {
                s
            }
            _ => return Err(INVALID),
        }
    } else {
        "inbox".to_owned()
    };
    let agent = channel == "agent";
    if agent && (v.get("note").is_some() || v.get("title").is_some() || v.get("type").is_some()) {
        return Err(INVALID);
    }
    fields(
        &v,
        &[
            "request_id",
            "content",
            "format",
            "source",
            "context",
            "note",
            "title",
            "type",
        ],
    )?;
    required(&v, "content")?;
    let request = required(&v, "request_id")?.to_owned();
    for key in ["note", "title", "type"] {
        if !v[key].is_null() && !v[key].is_string() {
            return Err(INVALID);
        }
    }
    if let Some(t) = &tags {
        for raw in t.as_array().ok_or(INVALID)? {
            organize::tag_name(raw.as_str().ok_or(INVALID)?)?;
        }
    }
    v.as_object_mut().unwrap().remove("request_id");
    v["channel"] = json!(channel);
    let author = if agent { "agent" } else { "human" };
    v["created_by"] = json!(author);
    if v.get("format").is_none() {
        v["format"] = json!("text")
    }
    if !matches!(v["format"].as_str(), Some("text" | "markdown")) {
        return Err(INVALID);
    }
    for key in ["source", "context"] {
        if v.get(key).is_none() {
            v[key] = json!({})
        }
    }
    strings(&v["source"], &["app", "url"])?;
    strings(
        &v["context"],
        &["project", "session_ref", "location", "evidence"],
    )?;
    if png.is_some() {
        v["format"] = json!("image");
    }
    if plan.as_ref().is_some_and(|p| p["op"] == "star") {
        v["starred"] = json!(true);
    }
    v.sort_all_objects();
    let body = v.to_string();
    let hash = Sha256::new()
        .chain_update(body.as_bytes())
        .chain_update(stage.as_bytes())
        .chain_update(tags.as_ref().map(Value::to_string).unwrap_or_default())
        .chain_update(plan.as_ref().map(Value::to_string).unwrap_or_default())
        .chain_update(png.unwrap_or_default())
        .finalize()
        .to_vec();
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let existing = tx
        .query_row(
            "SELECT id,created_at,digest FROM item WHERE author=? AND request=?",
            [author, &request],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            },
        )
        .optional()
        .map_err(db_error)?;
    let (id, time) = if let Some((id, time, original)) = existing {
        if original != hash {
            return Err("REQUEST_CONFLICT");
        }
        (id, time)
    } else {
        let (id, time) = (uuid(), now());
        if stage == "inbox" {
            tx.execute(
                "INSERT INTO item(id,author,request,digest,body,created_at,updated_at) VALUES(?,?,?,?,?,?,?)",
                params![id, author, request, hash, body, time, time],
            )
            .map_err(db_error)?;
        } else {
            tx.execute(
                "INSERT INTO item(id,author,request,digest,body,created_at,updated_at,stage) VALUES(?,?,?,?,?,?,?,?)",
                params![id, author, request, hash, body, time, time, stage],
            )
            .map_err(db_error)?;
        }
        if let Some(bytes) = png {
            tx.execute("INSERT INTO image VALUES(?,?)", params![id, bytes])
                .map_err(db_error)?;
        }
        if let Some(tags) = tags {
            organize::set_tags(&tx, &id, &tags)?;
        }
        if let Some(mut plan) = plan {
            plan.as_object_mut()
                .ok_or(INVALID)?
                .insert("id".into(), json!(id));
            match required(&plan, "op")? {
                "star" => {}
                op @ ("schedule" | "task_create") => {
                    organize::run(&tx, op, &plan)?;
                }
                _ => return Err(INVALID),
            }
        }
        tx.commit().map_err(db_error)?;
        (id, time)
    };
    Ok(json!({"ok":true,"id":id,"created_at":time,"status":stage}))
}

fn read_row(row: &rusqlite::Row) -> rusqlite::Result<Value> {
    let body: String = row.get("body")?;
    let mut v: Value = serde_json::from_str(&body).map_err(|_| rusqlite::Error::InvalidQuery)?;
    for k in [
        "id",
        "status",
        "created_at",
        "updated_at",
        "deleted_at",
        "stage",
        "reviewed",
    ] {
        v[k] = json!(row.get::<_, Option<String>>(k)?)
    }
    for k in ["tags", "assets", "tasks", "reminder"] {
        if let Some(raw) = row.get::<_, Option<String>>(k)? {
            v[k] = serde_json::from_str(&raw).map_err(|_| rusqlite::Error::InvalidQuery)?;
        }
    }
    if let Some(arr) = v["tags"].as_array_mut() {
        arr.sort_by(|a, b| a.as_str().unwrap_or("").cmp(b.as_str().unwrap_or("")));
    }
    v["revision"] = json!(row.get::<_, i64>("revision")?);
    Ok(v)
}
pub fn get(db: &Connection, id: &str, trash: bool) -> Result<Value> {
    db.query_row(
        "SELECT * FROM records WHERE id=? AND (deleted_at IS NOT NULL)=?",
        params![id, trash],
        read_row,
    )
    .optional()
    .map_err(|_| "READ_FAILED")?
    .ok_or("NOT_FOUND")
}

pub fn change(db: &Connection, v: &Value) -> Result<()> {
    let id = required(v, "id")?;
    let rev = v["revision"].as_i64().ok_or(INVALID)?;
    let action = required(v, "action")?;
    let (set, condition) = match action {
        "edit" => {
            if v["content"].as_str().ok_or(INVALID)?.trim().is_empty()
                && !db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM asset WHERE item_id=?)",
                        [id],
                        |r| r.get::<_, bool>(0),
                    )
                    .map_err(db_error)?
            {
                return Err(INVALID);
            }
            for k in ["title", "note"] {
                if !v[k].is_null() && !v[k].is_string() {
                    return Err(INVALID);
                }
            }
            (
                "body=json_set(body,'$.title',?4,'$.content',?5,'$.note',?6)",
                "deleted_at IS NULL",
            )
        }
        "star" => (
            "body=json_set(body,'$.starred',
                json(CASE WHEN body->>'$.starred' THEN 'false' ELSE 'true' END))",
            "deleted_at IS NULL",
        ),
        "tags" => ("", "deleted_at IS NULL"),
        "review" | "reschedule" => {
            // A missing key means automatic selection. Explicit null ends this item's reviews.
            if let Some(value) = v.get("value").filter(|x| !x.is_null()) {
                let raw = value.as_str().ok_or(INVALID)?;
                let date = raw.parse::<chrono::NaiveDate>().map_err(|_| INVALID)?;
                if date.to_string() != raw || date <= chrono::Local::now().date_naive() {
                    return Err("REVIEW_DATE");
                }
            }
            let set = if action == "review" {
                "reviewed=?3,body=json_set(body,'$.next_review',?4)"
            } else {
                "body=json_set(body,'$.next_review',?4)"
            };
            (set, "deleted_at IS NULL AND status!='archived'")
        }
        "type" => ("body=json_set(body,'$.type',?4)", "deleted_at IS NULL"),
        "stage"
            if matches!(
                v["value"].as_str(),
                Some("organized" | "incubating" | "inbox")
            ) =>
        {
            ("stage=?4", "deleted_at IS NULL AND status='inbox'")
        }
        "archive" => ("status='archived'", "deleted_at IS NULL AND status='inbox'"),
        "unarchive" => ("status='inbox'", "deleted_at IS NULL AND status='archived'"),
        "trash" => ("deleted_at=?3", "deleted_at IS NULL"),
        "restore" => ("deleted_at=NULL", "deleted_at IS NOT NULL"),
        "purge" => ("", "deleted_at IS NOT NULL"),
        _ => return Err(INVALID),
    };
    let sql = if action == "purge" {
        "DELETE FROM item".to_owned()
    } else {
        let comma = if set.is_empty() { "" } else { "," };
        format!("UPDATE item SET revision=revision+1, updated_at=?3{comma}{set}")
    };
    let tx = immediate_tx(db)?;
    let mut stmt = tx
        .prepare(&format!(
            "{sql} WHERE id=?1 AND revision=?2 AND {condition}"
        ))
        .map_err(db_error)?;
    let time = now();
    let args = params![
        id,
        rev,
        time,
        if action == "edit" {
            v["title"].as_str()
        } else {
            v["value"].as_str()
        },
        v["content"].as_str(),
        v["note"].as_str()
    ];
    if stmt
        .execute(&args[..stmt.parameter_count()])
        .map_err(db_error)?
        == 0
    {
        return Err("REVISION_CONFLICT");
    }
    drop(stmt);
    if action == "restore" {
        tx.execute(
            "UPDATE reminder SET state='inactive' WHERE item_id=? AND state!='done' AND due<=?",
            [id, &time],
        )
        .map_err(db_error)?;
    }
    if matches!(action, "edit" | "tags") && v.get("tags").is_some() {
        organize::set_tags(&tx, id, &v["tags"])?;
    }
    tx.commit().map_err(db_error)
}
pub use search::{all_sources, inbox_sources, list, sources};

pub fn related_items(db: &Connection, id: &str, limit: usize) -> Result<Value> {
    let cur = get(db, id, false)?;
    let cur_tags: std::collections::HashSet<String> = cur["tags"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default();
    let cur_type = cur["type"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let cur_projects: std::collections::HashSet<String> = {
        let mut ps = db
            .prepare("SELECT project_id FROM project_item WHERE item_id=?1")
            .map_err(|_| "READ_FAILED")?;
        let rows = ps
            .query_map([id], |r| r.get::<_, String>(0))
            .map_err(|_| "READ_FAILED")?;
        rows.filter_map(std::result::Result::ok).collect()
    };
    let seed_text = format!(
        "{} {}",
        cur["title"].as_str().unwrap_or(""),
        cur["content"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(200)
            .collect::<String>()
    )
    .to_ascii_lowercase();
    let cur_words: Vec<String> = seed_text
        .split(|c: char| !c.is_alphanumeric() && !('\u{4e00}'..='\u{9fff}').contains(&c))
        .filter(|w| w.chars().count() >= 2)
        .take(16)
        .map(str::to_owned)
        .collect();

    let mut stmt = db
        .prepare(
            "SELECT r.id, r.body, r.created_at, r.tags,
                    coalesce((SELECT json_group_array(project_id) FROM project_item pi WHERE pi.item_id=r.id),'[]')
             FROM records r
             WHERE r.deleted_at IS NULL AND r.id != ?1
             ORDER BY r.created_at DESC
             LIMIT 250",
        )
        .map_err(|_| "READ_FAILED")?;
    let rows = stmt
        .query_map([id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|_| "READ_FAILED")?;

    let mut scored: Vec<(i32, String, Value)> = Vec::new();
    for row in rows {
        let (rid, body_raw, created_at, tags_raw, proj_raw) = row.map_err(|_| "READ_FAILED")?;
        let body: Value = serde_json::from_str(&body_raw).unwrap_or_else(|_| json!({}));
        let rtags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
        let rprojs: Vec<String> = serde_json::from_str(&proj_raw).unwrap_or_default();
        let mut score = 0i32;
        for t in &rtags {
            if cur_tags.contains(&t.to_ascii_lowercase()) {
                score += 40;
            }
        }
        for p in &rprojs {
            if cur_projects.contains(p) {
                score += 30;
            }
        }
        let rtype = body["type"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if !cur_type.is_empty() && cur_type == rtype {
            score += 10;
        }
        let title_str = body["title"].as_str().unwrap_or("");
        let content_str = body["content"].as_str().unwrap_or("");
        let hay = format!(
            "{} {}",
            title_str,
            content_str.chars().take(240).collect::<String>()
        )
        .to_ascii_lowercase();
        let mut word_hits = 0;
        for w in &cur_words {
            if hay.contains(w) {
                word_hits += 1;
                if word_hits >= 3 {
                    break;
                }
            }
        }
        score += word_hits * 15;
        if score >= 30 {
            let preview: String = body["summary"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(content_str)
                .trim()
                .chars()
                .take(100)
                .collect();
            let title_display = if !title_str.trim().is_empty() {
                title_str.trim().to_owned()
            } else {
                content_str
                    .trim()
                    .lines()
                    .next()
                    .unwrap_or("无标题")
                    .chars()
                    .take(80)
                    .collect()
            };
            scored.push((
                score,
                created_at.clone(),
                json!({
                    "id": rid,
                    "title": title_display,
                    "preview": preview,
                    "type": body["type"].as_str().unwrap_or(""),
                    "source": body["source"]["app"].as_str().unwrap_or(""),
                    "created_at": created_at,
                }),
            ));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    let items: Vec<Value> = scored.into_iter().take(limit).map(|(_, _, v)| v).collect();
    Ok(json!(items))
}

pub fn bulk_action(db: &mut Connection, data: &Value) -> Result<Value> {
    let action = required(data, "action")?;
    let ids: Vec<String> = data["ids"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if ids.is_empty() {
        return Err(INVALID);
    }
    let tx = immediate_tx(db)?;
    let time = now();
    let mut affected = 0usize;
    match action {
        "archive" => {
            for id in &ids {
                affected += tx
                    .execute(
                        "UPDATE item SET revision=revision+1, updated_at=?2, status='archived' WHERE id=?1 AND deleted_at IS NULL AND status='inbox'",
                        params![id, time],
                    )
                    .map_err(db_error)?;
            }
        }
        "unarchive" => {
            for id in &ids {
                affected += tx
                    .execute(
                        "UPDATE item SET revision=revision+1, updated_at=?2, status='inbox' WHERE id=?1 AND deleted_at IS NULL AND status='archived'",
                        params![id, time],
                    )
                    .map_err(db_error)?;
            }
        }
        "trash" => {
            for id in &ids {
                affected += tx
                    .execute(
                        "UPDATE item SET revision=revision+1, updated_at=?2, deleted_at=?2 WHERE id=?1 AND deleted_at IS NULL",
                        params![id, time],
                    )
                    .map_err(db_error)?;
            }
        }
        "restore" => {
            for id in &ids {
                affected += tx
                    .execute(
                        "UPDATE item SET revision=revision+1, updated_at=?2, deleted_at=NULL WHERE id=?1 AND deleted_at IS NOT NULL",
                        params![id, time],
                    )
                    .map_err(db_error)?;
                tx.execute(
                    "UPDATE reminder SET state='inactive' WHERE item_id=?1 AND state!='done' AND due<=?2",
                    params![id, time],
                )
                .map_err(db_error)?;
            }
        }
        "type" => {
            let val = data["value"].as_str().unwrap_or("");
            for id in &ids {
                affected += tx
                    .execute(
                        "UPDATE item SET revision=revision+1, updated_at=?2, body=json_set(body,'$.type',?3) WHERE id=?1 AND deleted_at IS NULL",
                        params![id, time, val],
                    )
                    .map_err(db_error)?;
            }
        }
        "add_tags" => {
            let add_list: Vec<String> = data["tags"]
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .filter_map(Value::as_str)
                .map(|s| organize::tag_name(s).map(str::to_owned))
                .collect::<Result<_>>()?;
            if add_list.is_empty() {
                return Err(INVALID);
            }
            for id in &ids {
                let updated = tx
                    .execute(
                        "UPDATE item SET revision=revision+1, updated_at=?2 WHERE id=?1 AND deleted_at IS NULL",
                        params![id, time],
                    )
                    .map_err(db_error)?;
                if updated == 0 {
                    continue;
                }
                let existing: Vec<String> = {
                    let mut st = tx
                        .prepare("SELECT t.name FROM item_tag it JOIN tag t ON t.id=it.tag_id WHERE it.item_id=?1")
                        .map_err(db_error)?;
                    let mapped = st
                        .query_map([id], |r| r.get::<_, String>(0))
                        .map_err(db_error)?;
                    mapped.collect::<rusqlite::Result<_>>().map_err(db_error)?
                };
                let mut merged = existing;
                for t in &add_list {
                    if !merged.iter().any(|e| e.eq_ignore_ascii_case(t)) {
                        merged.push(t.clone());
                    }
                }
                organize::set_tags(&tx, id, &json!(merged))?;
                affected += 1;
            }
        }
        _ => return Err(INVALID),
    }
    tx.commit().map_err(db_error)?;
    Ok(json!({ "ok": true, "affected": affected }))
}

pub fn agent(settings: &library::Settings, cmd: &str, input: Value) -> Result<Value> {
    let permitted = match cmd {
        "capture" => settings.write,
        "get_item" | "search" | "list_inbox" => settings.read,
        _ => return Err(INVALID),
    };
    if !permitted {
        return Err("FORBIDDEN");
    }
    let mut db = settings.open()?;
    match cmd {
        "capture" => capture(&mut db, "agent", input),
        "get_item" => {
            fields(&input, &["id"])?;
            Ok(json!({"ok":true,"item":get(&db,required(&input,"id")?,false)?}))
        }
        "list_inbox" => {
            fields(&input, &["limit", "cursor"])?;
            list(&db, "inbox", &input)
        }
        _ => {
            if !input["query"].is_string() {
                return Err(INVALID);
            }
            list(&db, "all", &input)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_db() -> (Connection, PathBuf) {
        let dir = std::env::temp_dir().join(format!("shinian-lib-test-{}", uuid()));
        let cfg = library::Settings::default()
            .select(dir.clone(), "create")
            .unwrap();
        let db = cfg.open().unwrap();
        (db, dir)
    }

    #[test]
    fn bulk_action_updates_only_live_items_and_supports_undo() {
        let (mut db, dir) = temp_db();
        let a = capture(
            &mut db,
            "manual",
            json!({"request_id":"r1","content":"第一条想法","type":"想法"}),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let b = capture(
            &mut db,
            "manual",
            json!({"request_id":"r2","content":"第二条资料","type":"资料"}),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();

        // Bulk add_tags ignores nonexistent ids
        let res = bulk_action(
            &mut db,
            &json!({"action":"add_tags","ids":[a, "missing-id"],"tags":["架构"]}),
        )
        .unwrap();
        assert_eq!(res["affected"], 1);
        assert_eq!(get(&db, &a, false).unwrap()["tags"], json!(["架构"]));

        // Bulk type change
        bulk_action(
            &mut db,
            &json!({"action":"type","ids":[a, b],"value":"Prompt"}),
        )
        .unwrap();
        assert_eq!(get(&db, &a, false).unwrap()["type"], "Prompt");
        assert_eq!(get(&db, &b, false).unwrap()["type"], "Prompt");

        // Bulk archive & unarchive
        bulk_action(&mut db, &json!({"action":"archive","ids":[a, b]})).unwrap();
        assert_eq!(get(&db, &a, false).unwrap()["status"], "archived");
        bulk_action(&mut db, &json!({"action":"unarchive","ids":[a]})).unwrap();
        assert_eq!(get(&db, &a, false).unwrap()["status"], "inbox");

        // Bulk trash & restore, and verify add_tags skips trashed items
        bulk_action(&mut db, &json!({"action":"trash","ids":[b]})).unwrap();
        let skipped = bulk_action(
            &mut db,
            &json!({"action":"add_tags","ids":[b],"tags":["不应写入"]}),
        )
        .unwrap();
        assert_eq!(skipped["affected"], 0);
        bulk_action(&mut db, &json!({"action":"restore","ids":[b]})).unwrap();
        assert_eq!(get(&db, &b, false).unwrap()["tags"], json!([]));

        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn related_items_ranks_by_shared_tags_and_projects() {
        let (mut db, dir) = temp_db();
        let a = capture(
            &mut db,
            "manual",
            json!({"request_id":"rel1","content":"登录架构与会话共享","tags":["架构"],"type":"想法"}),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let b = capture(
            &mut db,
            "manual",
            json!({"request_id":"rel2","content":"会话缓存失效边界","tags":["架构"],"type":"想法"}),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let _c = capture(
            &mut db,
            "manual",
            json!({"request_id":"rel3","content":"周末买菜清单","type":"资料"}),
        )
        .unwrap();

        let rel = related_items(&db, &a, 3).unwrap();
        let arr = rel.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["id"], b);

        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }
}
