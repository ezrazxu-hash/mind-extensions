use super::*;
use kuchikiki::traits::TendrilSink;
use std::{fs, path::Path};

pub fn asset(db: &Connection, id: &str) -> Result<Vec<u8>> {
    db.query_row("SELECT data FROM asset WHERE id=?", [id], |r| r.get(0))
        .map_err(|_| "READ_FAILED")
}

pub fn asset_source(db: &Connection, id: &str) -> Result<Option<std::path::PathBuf>> {
    if !db
        .table_exists(None, "asset_source_path")
        .map_err(db_error)?
    {
        return Ok(None);
    }
    let path: Option<String> = db
        .query_row(
            "SELECT path FROM asset_source_path WHERE asset_id=?",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_error)?;
    Ok(path
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file()))
}

pub fn asset_copy(db: &Connection, id: &str) -> Result<std::path::PathBuf> {
    let (name, kind, bytes): (String, String, Vec<u8>) = db
        .query_row("SELECT name,kind,data FROM asset WHERE id=?", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(|_| "READ_FAILED")?;
    // Imported names may contain paths or misleading extensions.
    let ext = match kind.as_str() {
        "markdown" => "md",
        "jpeg" => "jpg",
        "png" | "pdf" | "html" => &kind,
        _ => return Err("UNSUPPORTED"),
    };
    let stem: String = Path::new(&name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
        .take(48)
        .collect();
    let dir = std::env::temp_dir().join(format!("shinian-{}", uuid()));
    fs::create_dir(&dir).map_err(|_| "WRITE_FAILED")?;
    let path = dir.join(format!("附件-{stem}.{ext}"));
    fs::write(&path, bytes).map_err(|_| "WRITE_FAILED")?;
    Ok(path)
}

#[test]
fn reveal_source_and_recover_missing_attachment() {
    let db = crate::library::init_memory_db();
    assert!(asset_source(&db, "old").unwrap().is_none());
    let path = std::env::temp_dir().join(format!("测试 文件,{}.md", uuid()));
    fs::write(&path, "hello").unwrap();
    attach(&db, None, &path).unwrap();
    let id: String = db
        .query_row("SELECT id FROM asset", [], |r| r.get(0))
        .unwrap();
    assert_eq!(asset_source(&db, &id).unwrap().as_ref(), Some(&path));
    fs::remove_file(path).unwrap();
    assert!(asset_source(&db, &id).unwrap().is_none());
    db.execute("UPDATE asset SET name='../a.exe'", []).unwrap();
    let copy = asset_copy(&db, &id).unwrap();
    assert_eq!(copy.file_name().unwrap(), "附件-a.md");
    assert_eq!(fs::read(&copy).unwrap(), b"hello");
    fs::remove_file(&copy).unwrap();
    fs::remove_dir(copy.parent().unwrap()).unwrap();
}

fn extract(kind: &str, data: &[u8]) -> (String, String) {
    match kind {
        "html" => {
            let doc = kuchikiki::parse_html()
                .one(String::from_utf8_lossy(data).into_owned())
                .document_node;
            let title = doc
                .select_first("title")
                .map(|n| n.text_contents())
                .unwrap_or_default();
            for node in doc
                .select("head,script,style,iframe,object,embed,template,svg,noscript,[hidden]")
                .unwrap()
                .collect::<Vec<_>>()
            {
                node.as_node().detach()
            }
            let text = doc
                .descendants()
                .filter_map(|n| n.as_text().map(|t| t.borrow().trim().to_owned()))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            (title, text)
        }
        "pdf" => (
            String::new(),
            pdf_extract::extract_text_from_mem(data).unwrap_or_default(),
        ),
        "markdown" => {
            let text = std::str::from_utf8(data)
                .unwrap_or_default()
                .trim_start_matches('\u{feff}')
                .to_owned();
            let title = text
                .lines()
                .map(str::trim)
                .find_map(|line| {
                    let hashes = line.bytes().take_while(|&b| b == b'#').count();
                    if (1..=6).contains(&hashes) {
                        let rest = &line[hashes..];
                        if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                            let heading = rest.trim().trim_end_matches('#').trim();
                            if !heading.is_empty() {
                                return Some(heading.to_owned());
                            }
                        }
                    }
                    None
                })
                .unwrap_or_default();
            (title, text)
        }
        _ => Default::default(),
    }
}
fn kind(name: &str, data: &[u8]) -> Result<&'static str> {
    if data.starts_with(b"%PDF-") {
        return Ok("pdf");
    }
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok("png");
    }
    if data.starts_with(&[255, 216, 255]) {
        return Ok("jpeg");
    }
    if matches!(
        name.to_ascii_lowercase().rsplit('.').next(),
        Some("html" | "htm")
    ) {
        let start = String::from_utf8_lossy(&data[..data.len().min(4096)]).to_ascii_lowercase();
        if ["<!doctype html", "<html", "<head", "<body", "<title"]
            .iter()
            .any(|s| start.contains(s))
        {
            return Ok("html");
        }
    }
    if matches!(
        name.to_ascii_lowercase().rsplit('.').next(),
        Some("md" | "markdown")
    ) && !data.contains(&0)
        && std::str::from_utf8(data).is_ok()
    {
        return Ok("markdown");
    }
    Err("UNSUPPORTED")
}

pub fn attach(db: &Connection, parent: Option<&str>, path: &Path) -> Result<Value> {
    let name = path.file_name().ok_or(INVALID)?.to_string_lossy();
    let data = read(path)?;
    let kind = kind(&name, &data)?;
    let (title, text) = std::panic::catch_unwind(|| extract(kind, &data)).unwrap_or_default();
    let tx = crate::immediate_tx(db)?;
    let id = parent.map(str::to_owned).unwrap_or_else(uuid);
    if parent.is_none() {
        let title = if title.trim().is_empty() {
            &*name
        } else {
            title.trim()
        };
        let body = json!({"title":title,"content":"","format":"text","source":{},"context":{},"channel":"import","created_by":"human"});
        tx.execute(
            "INSERT INTO item(id,author,request,digest,body,created_at,updated_at)
             VALUES(?1,'human',?2,X'',?3,?4,?4)",
            params![id, uuid(), body.to_string(), now()],
        )
        .map_err(db_error)?;
    }
    let asset_id = uuid();
    let n = tx
        .execute(
            "INSERT INTO asset SELECT ?,id,?,?,?,? FROM item WHERE id=? AND deleted_at IS NULL",
            params![asset_id, name, kind, text, data, id],
        )
        .map_err(db_error)?;
    if n == 0 {
        return Err("NOT_FOUND");
    }
    // Keep source paths separate from the portable attachment records.
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS asset_source_path(
        asset_id TEXT PRIMARY KEY REFERENCES asset(id) ON DELETE CASCADE, path TEXT NOT NULL)",
    )
    .map_err(db_error)?;
    tx.execute(
        "INSERT INTO asset_source_path VALUES(?,?)",
        params![asset_id, path.to_string_lossy()],
    )
    .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    Ok(json!(id))
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata().map_err(|_| "READ_FAILED")?;
    if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
        return Err("FILE_LIMIT");
    }
    fs::read(path).map_err(|_| "READ_FAILED")
}
fn hash(data: &[u8]) -> Value {
    json!({"size":data.len(),"sha256":format!("{:x}",Sha256::digest(data))})
}
fn check_id(s: &str) -> Result<&str> {
    if Uuid::parse_str(s).is_ok_and(|u| u.to_string() == s) {
        Ok(s)
    } else {
        Err(INVALID)
    }
}

fn files(db: &Connection, id: &str) -> Result<Vec<(String, Vec<u8>)>> {
    let mut meta = get(db, id, false)?;
    let content = meta
        .as_object_mut()
        .ok_or(INVALID)?
        .remove("content")
        .ok_or(INVALID)?
        .as_str()
        .ok_or(INVALID)?
        .as_bytes()
        .to_vec();
    let mut parts = vec![("content.md".to_owned(), content)];
    if meta["format"] == "image" {
        parts.push(("attachments/flash.png".into(), image_bytes(db, id)?))
    }
    let mut snapshot = false;
    for a in meta["assets"].as_array_mut().ok_or(INVALID)? {
        let aid = check_id(required(a, "id")?)?;
        let path = if !snapshot && a["kind"] == "html" {
            snapshot = true;
            "snapshot.html".to_owned()
        } else {
            format!("attachments/{aid}")
        };
        parts.push((path.clone(), asset(db, aid)?));
        a["file"] = json!(path);
    }
    parts.push(("metadata.json".into(), meta.to_string().into_bytes()));
    Ok(parts)
}
pub fn export(db: &Connection, dir: &Path, only: Option<&str>) -> Result<Value> {
    let root = dir.join(format!("拾念-{}", uuid()));
    let mut manifest = json!({"schema_version":1,"items":{}});
    let mut stmt = db
        .prepare("SELECT id FROM item WHERE deleted_at IS NULL AND (?1 IS NULL OR id=?1)")
        .map_err(db_error)?;
    let ids = stmt
        .query_map([only], |r| r.get::<_, String>(0))
        .map_err(db_error)?;
    for row in ids {
        let id = row.map_err(db_error)?;
        let folder = root.join(check_id(&id)?);
        fs::create_dir_all(folder.join("attachments")).map_err(|_| "WRITE_FAILED")?;
        for (name, data) in files(db, &id)? {
            fs::write(folder.join(&name), &data).map_err(|_| "WRITE_FAILED")?;
            manifest["items"][&id][&name] = hash(&data);
        }
    }
    if manifest["items"] == json!({}) {
        return Err("EMPTY");
    }
    fs::write(root.join("manifest.json"), manifest.to_string()).map_err(|_| "WRITE_FAILED")?;
    Ok(json!(root))
}

fn directory(path: &Path) -> Result<()> {
    if path
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && !m.is_symlink())
    {
        Ok(())
    } else {
        Err(INVALID)
    }
}

fn restore(db: &Connection, root: &Path, old: &str, checks: &Value, copy: bool) -> Result<()> {
    let folder = root.join(check_id(old)?);
    directory(&folder)?;
    let load = |name: &str| -> Result<Vec<u8>> {
        if name.starts_with("attachments/") {
            directory(&folder.join("attachments"))?;
        }
        let data = read(&folder.join(name))?;
        if hash(&data) != checks[name] {
            return Err("DAMAGED");
        }
        Ok(data)
    };
    let v: Value = serde_json::from_slice(&load("metadata.json")?).map_err(|_| INVALID)?;
    if v["id"] != old || !matches!(v["format"].as_str(), Some("text" | "markdown" | "image")) {
        return Err(INVALID);
    }
    let content = String::from_utf8(load("content.md")?).map_err(|_| INVALID)?;
    let id = if copy { uuid() } else { old.to_owned() };
    let stage = required(&v, "stage")?;
    let author = required(&v, "created_by")?;
    if !matches!(stage, "inbox" | "organized" | "incubating")
        || !matches!(author, "human" | "agent")
    {
        return Err(INVALID);
    }
    strings(&v["source"], &["app", "url"])?;
    strings(
        &v["context"],
        &["project", "session_ref", "location", "evidence"],
    )?;
    if let Some(question) = v.get("question") {
        if !matches!(question.as_str(), Some("open" | "resolved" | "none")) {
            return Err(INVALID);
        }
    }
    if let Some(nodes) = v.get("thoughts") {
        for node in nodes.as_array().ok_or(INVALID)? {
            timestamp(required(node, "at")?)?;
            required(node, "text")?;
            required(node, "kind")?;
        }
    }
    let mut body = json!({"content":content});
    for key in [
        "format",
        "title",
        "channel",
        "created_by",
        "note",
        "source",
        "context",
        "type",
        "starred",
        "next_review",
        "question",
        "thoughts",
    ] {
        if let Some(val) = v.get(key) {
            body[key] = val.clone()
        }
    }
    let status = if v["status"] == "archived" {
        "archived"
    } else {
        "inbox"
    };
    db.execute(
        "INSERT INTO item(id,author,request,digest,body,created_at,updated_at,revision,status,stage,reviewed)
         VALUES(?,?,?,X'',?,?,?,?,?,?,?)",
        params![id,author,uuid(),body.to_string(),required(&v,"created_at")?,required(&v,"updated_at")?,
            v["revision"].as_i64().ok_or(INVALID)?,status,stage,v["reviewed"].as_str()]
    ).map_err(db_error)?;
    organize::set_tags(db, &id, &v["tags"])?;
    for t in v["tasks"].as_array().ok_or(INVALID)? {
        let task = if copy {
            uuid()
        } else {
            check_id(required(t, "id")?)?.into()
        };
        let state = required(t, "state")?;
        if !matches!(state, "pending" | "doing" | "done") {
            return Err(INVALID);
        }
        let task_rem = t.get("reminder").filter(|r| !r.is_null());
        let (alarm_due, alarm_state, alarm_repeat) = if let Some(r) = task_rem {
            let (due, repeat) = parse_reminder(r)?;
            (Some(due), Some("inactive"), repeat)
        } else {
            (None, None, "none")
        };
        db.execute(
            "INSERT INTO task(id,item_id,description,state,created,completed,alarm_due,alarm_state,alarm_method,alarm_repeat) VALUES(?,?,?,?,?,?,?,?,'default',?)",
            params![
                task,
                id,
                required(t, "description")?,
                state,
                required(t, "created")?,
                t["completed"].as_str(),
                alarm_due,
                alarm_state,
                alarm_repeat
            ],
        )
        .map_err(db_error)?;
    }
    if let Some(r) = v.get("reminder") {
        let (due, repeat) = parse_reminder(r)?;
        db.execute(
            "INSERT INTO reminder(item_id,due,state,method,repeat) VALUES(?,?,?,?,?)",
            params![
                id,
                due,
                if r["state"] == "done" {
                    "done"
                } else {
                    "inactive"
                },
                r["method"].as_str().unwrap_or("default"),
                repeat
            ],
        )
        .map_err(db_error)?;
    }
    if v["format"] == "image" {
        let png = load("attachments/flash.png")?;
        if kind("flash.png", &png)? != "png" {
            return Err(INVALID);
        }
        db.execute("INSERT INTO image VALUES(?,?)", params![id, png])
            .map_err(db_error)?;
    }
    for a in v["assets"].as_array().ok_or(INVALID)? {
        let aid = check_id(required(a, "id")?)?;
        let file = required(a, "file")?;
        if file != "snapshot.html" && file != format!("attachments/{aid}") {
            return Err(INVALID);
        }
        let bytes = load(file)?;
        let name = required(a, "name")?;
        let k = kind(name, &bytes)?;
        if a["kind"] != k {
            return Err(INVALID);
        }
        db.execute(
            "INSERT INTO asset VALUES(?,?,?,?,?,?)",
            params![
                if copy { uuid() } else { aid.into() },
                id,
                name,
                k,
                a["text"].as_str().unwrap_or(""),
                bytes
            ],
        )
        .map_err(db_error)?;
    }
    Ok(())
}

pub fn import(db: &Connection, root: &Path, choices: Option<&Value>) -> Result<Value> {
    directory(root)?;
    let manifest: Value =
        serde_json::from_slice(&read(&root.join("manifest.json"))?).map_err(|_| INVALID)?;
    if manifest["schema_version"] != 1 {
        return Err(INVALID);
    }
    let mut report = vec![];
    for (id, checks) in manifest["items"].as_object().ok_or(INVALID)? {
        let exists = db
            .query_row("SELECT count(*) FROM item WHERE id=?", [id], |r| {
                r.get::<_, bool>(0)
            })
            .map_err(db_error)?;
        let same = exists
            && files(db, id).is_ok_and(|parts| {
                parts.len() == checks.as_object().map_or(0, |o| o.len())
                    && parts.iter().all(|(n, d)| checks[n] == hash(d))
            });
        let tx = crate::immediate_tx(db)?;
        let state = if restore(&tx, root, id, checks, exists).is_err() {
            "damaged"
        } else if same {
            "same"
        } else if let Some(picks) = choices {
            if !exists || picks[id] == true {
                tx.commit().map_err(db_error)?;
                "imported"
            } else {
                "skipped"
            }
        } else if exists {
            "conflict"
        } else {
            "new"
        };
        report.push(json!({"id":id,"state":state}))
    }
    Ok(json!(report))
}

fn parse_reminder(r: &Value) -> Result<(&str, &str)> {
    let due = required(r, "due")?;
    chrono::DateTime::parse_from_rfc3339(due).map_err(|_| INVALID)?;
    let repeat = match r["repeat"].as_str() {
        Some(v @ ("none" | "daily" | "weekdays" | "weekly" | "monthly")) => v,
        _ => "none",
    };
    Ok((due, repeat))
}
