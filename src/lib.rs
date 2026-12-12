pub mod library;
mod search;
use chrono::{SecondsFormat, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub type Result<T> = std::result::Result<T, &'static str>;
pub const INVALID: &str = "INVALID_INPUT";
fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
pub fn uuid() -> String {
    Uuid::new_v4().to_string()
}
fn db_error(e: rusqlite::Error) -> &'static str {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => "BUSY",
        _ => "WRITE_FAILED",
    }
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
    let agent = channel == "agent";
    if agent && (v.get("note").is_some() || v.get("title").is_some()) {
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
        ],
    )?;
    required(&v, "content")?;
    let request = required(&v, "request_id")?.to_owned();
    for key in ["note", "title"] {
        if !v[key].is_null() && !v[key].is_string() {
            return Err(INVALID);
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
    v.sort_all_objects();
    let body = v.to_string();
    let hash = Sha256::new()
        .chain_update(body.as_bytes())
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
        tx.execute(
            "INSERT INTO item(id,author,request,digest,body,created_at,updated_at) VALUES(?,?,?,?,?,?,?)",
            params![id,author,request,hash,body,time,time],
        ).map_err(db_error)?;
        if let Some(bytes) = png {
            // Existing text libraries need no conversion. Keep scans independent of image size.
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS image(
                item_id TEXT PRIMARY KEY REFERENCES item(id) ON DELETE CASCADE,
                png BLOB NOT NULL
            )",
            )
            .map_err(db_error)?;
            tx.execute("INSERT INTO image VALUES(?,?)", params![id, bytes])
                .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
        (id, time)
    };
    Ok(json!({"ok":true,"id":id,"created_at":time,"status":"inbox"}))
}

fn read_row(row: &rusqlite::Row) -> rusqlite::Result<Value> {
    let body: String = row.get("body")?;
    let mut v: Value = serde_json::from_str(&body).map_err(|_| rusqlite::Error::InvalidQuery)?;
    for k in ["id", "status", "created_at", "updated_at", "deleted_at"] {
        v[k] = json!(row.get::<_, Option<String>>(k)?)
    }
    v["revision"] = json!(row.get::<_, i64>("revision")?);
    Ok(v)
}
pub fn get(db: &Connection, id: &str, trash: bool) -> Result<Value> {
    db.query_row(
        "SELECT * FROM item WHERE id=? AND (deleted_at IS NOT NULL)=?",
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
            required(v, "content")?;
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
        format!("UPDATE item SET revision=revision+1, updated_at=?3,{set}")
    };
    let mut stmt = db
        .prepare(&format!(
            "{sql} WHERE id=?1 AND revision=?2 AND {condition}"
        ))
        .map_err(db_error)?;
    let time = now();
    let args = params![
        id,
        rev,
        time,
        v["title"].as_str(),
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
    Ok(())
}
pub use search::{inbox_sources, list, sources};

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
