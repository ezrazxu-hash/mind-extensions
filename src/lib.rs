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
