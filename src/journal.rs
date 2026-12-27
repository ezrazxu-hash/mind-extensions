use super::*;
use chrono::{DateTime, Local};

// Offline devices must address the same day by the same id. Never overwrite
// an earlier generation still present in the trash or reclassified by the user.
fn day_id(db: &Connection, day: &str) -> Result<String> {
    let library: String = db
        .query_row("SELECT id FROM library", [], |r| r.get(0))
        .map_err(db_error)?;
    for generation in 0u32.. {
        let digest = Sha256::digest(format!("shinian/journal/{library}/{day}/{generation}"));
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&digest[..16]);
        bytes[6] = (bytes[6] & 15) | 0x80;
        bytes[8] = (bytes[8] & 63) | 0x80;
        let id = Uuid::from_bytes(bytes).to_string();
        if !db
            .query_row("SELECT EXISTS(SELECT 1 FROM item WHERE id=?)", [&id], |r| {
                r.get::<_, bool>(0)
            })
            .map_err(db_error)?
        {
            return Ok(id);
        }
    }
    Err(INVALID)
}

#[derive(serde::Serialize)]
pub struct Entry<'a> {
    pub time: Option<&'a str>,
    pub text: &'a str,
}

fn stamp(part: &str) -> Option<&str> {
    let rest = part.strip_prefix('【')?;
    let time = rest.get(..5)?;
    rest[5..].strip_prefix("】\n")?;
    (time.len() == 5 && chrono::NaiveTime::parse_from_str(time, "%H:%M").is_ok()).then_some(time)
}

pub fn entries(content: &str) -> Vec<Entry<'_>> {
    let mut result = Vec::new();
    let mut start = 0;
    fn entry(part: &str) -> Entry<'_> {
        let time = stamp(part);
        Entry {
            time,
            text: if time.is_some() {
                &part["【00:00】\n".len()..]
            } else {
                part
            },
        }
    }
    for (pos, _) in content.match_indices("\n\n【") {
        if stamp(&content[pos + 2..]).is_some() {
            result.push(entry(&content[start..pos]));
            start = pos + 2;
        }
    }
    result.push(entry(&content[start..]));
    result
}

fn find(db: &Connection, day: &str) -> Result<Option<(String, String, String)>> {
    db.query_row(
        "SELECT id,created_at,body FROM item WHERE deleted_at IS NULL
         AND body->>'$.journal_day'=? AND body->>'$.type'='日记'
         ORDER BY created_at,id LIMIT 1",
        [day],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()
    .map_err(db_error)
}

// Restoring a previous generation preserves it as a separate, editable note.
pub(crate) fn detach_if_duplicate(db: &Connection, id: &str) -> Result<()> {
    db.execute("UPDATE item SET body=json_remove(body,'$.journal_day')
        WHERE id=? AND deleted_at IS NULL AND body->>'$.type'='日记'
        AND body->>'$.journal_day' IS NOT NULL AND EXISTS(
            SELECT 1 FROM item other WHERE other.id<>item.id AND other.deleted_at IS NULL
            AND other.body->>'$.type'='日记' AND other.body->>'$.journal_day'=item.body->>'$.journal_day'
        )", [id]).map_err(db_error)?;
    Ok(())
}

pub fn today_info(db: &Connection) -> Result<Value> {
    let day = Local::now().format("%F").to_string();
    let found = find(db, &day)?;
    Ok(json!({"day":day,"exists":found.is_some()}))
}

pub(super) fn append(
    db: &Connection,
    input: Value,
    request: &str,
    hash: &[u8],
    tags: Option<Value>,
    png: Option<&[u8]>,
    summarize: bool,
    at: DateTime<Local>,
) -> Result<Value> {
    let day = at.format("%F").to_string();
    let time = at.to_utc().to_rfc3339_opts(SecondsFormat::Millis, true);
    let stamp = at.format("【%H:%M】").to_string();
    if let Some((id, digest)) = db
        .query_row(
            "SELECT item_id,digest FROM journal_receipt WHERE request=?",
            [request],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)),
        )
        .optional()
        .map_err(db_error)?
    {
        if digest != hash {
            return Err("REQUEST_CONFLICT");
        }
        return Ok(json!({"ok":true,"id":id}));
    }
    let existing = find(db, &day)?;
    let appended = existing.is_some();
    let (id, created, mut body) = if let Some((id, created, raw)) = existing {
        (
            id,
            created,
            serde_json::from_str::<Value>(&raw).map_err(|_| INVALID)?,
        )
    } else {
        let mut first = input.clone();
        first["content"] = json!("");
        first["note"] = json!("");
        (day_id(db, &day)?, time.clone(), first)
    };
    for field in ["content", "note"] {
        let text = input[field].as_str().unwrap_or("");
        if text.trim().is_empty() {
            continue;
        }
        let old = body[field].as_str().unwrap_or("");
        let sep = if old.is_empty() { "" } else { "\n\n" };
        body[field] = json!(format!("{old}{sep}{stamp}\n{text}"));
    }
    if input["starred"] == true {
        body["starred"] = json!(true)
    }
    body["title"] = json!(day);
    body["journal_day"] = json!(day);
    body["format"] = json!("text");
    body.as_object_mut().ok_or(INVALID)?.remove("summary");
    if appended {
        db.execute(
            "UPDATE item SET body=?,updated_at=?,revision=revision+1 WHERE id=?",
            params![body.to_string(), time, id],
        )
        .map_err(db_error)?;
    } else {
        // The shared item has a stable identity across devices. Capture request
        // hashes belong to the local receipts, including the first entry.
        let key = format!("journal/{id}");
        let digest = Sha256::digest(key.as_bytes()).to_vec();
        db.execute("INSERT INTO item(id,author,request,digest,body,created_at,updated_at) VALUES(?,'human',?,?,?,?,?)",
            params![id,key,digest,body.to_string(),time,time]).map_err(db_error)?;
    }
    db.execute(
        "INSERT INTO journal_receipt(request,digest,item_id) VALUES(?,?,?)",
        params![request, hash, id],
    )
    .map_err(db_error)?;
    if let Some(tags) = tags {
        let mut merged = get(db, &id, false)?["tags"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for raw in tags.as_array().ok_or(INVALID)? {
            let tag = organize::tag_name(raw.as_str().ok_or(INVALID)?)?;
            if !merged.iter().any(|value| value == tag) {
                merged.push(json!(tag));
            }
        }
        organize::set_tags(db, &id, &json!(merged))?;
    }
    if let Some(bytes) = png {
        db.execute(
            "INSERT INTO asset VALUES(?,?,?,'png','',?)",
            params![uuid(), id, at.format("日记-%H%M%S.png").to_string(), bytes],
        )
        .map_err(db_error)?;
    }
    db.execute("DELETE FROM llm_job WHERE item_id=? AND kind='journal_summary' AND status IN ('pending','failed')",[&id]).map_err(db_error)?;
    if summarize {
        llm::enqueue_journal_summary(db, &id)?;
    }
    Ok(json!({"ok":true,"id":id,"created_at":created,"appended":appended}))
}

pub fn apply_summary(db: &Connection, id: &str, content: &str, summary: &str) -> Result<bool> {
    db.execute("UPDATE item SET body=json_set(body,'$.summary',?),updated_at=?,revision=revision+1
        WHERE id=? AND deleted_at IS NULL AND body->>'$.type'='日记' AND body->>'$.journal_day' IS NOT NULL
        AND body->>'$.content'=? AND body->>'$.summary' IS NULL",params![summary,now(),id,content]).map(|n|n==1).map_err(db_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_clock_headers_start_entries() {
        let rows =
            entries("【09:01】\n晨跑\n\n【注意事项】\n拉伸\n\n【26:00】\n无效\n\n【19:22】\n休息");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].time, Some("09:01"));
        assert!(rows[0].text.contains("注意事项"));
        assert_eq!(rows[1].text, "休息");
    }

    #[test]
    fn restore_preserves_previous_generation_without_redirecting_appends() {
        let mut db = library::init_memory_db();
        db.execute("INSERT INTO library VALUES('test')", [])
            .unwrap();
        let save = |db: &mut Connection, text: &str| {
            quick_save(
                db,
                json!({"type":"日记","content":text,"request_id":text,"tags":["工作","#工作"]}),
                None,
                false,
            )
            .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let old = save(&mut db, "第一篇");
        change(&db, &json!({"id":old,"revision":1,"action":"trash"})).unwrap();
        let new = save(&mut db, "第二篇");
        assert_ne!(old, new);
        change(&db, &json!({"id":old,"revision":2,"action":"restore"})).unwrap();
        assert!(get(&db, &old, false).unwrap()["journal_day"].is_null());
        assert_eq!(save(&mut db, "追加"), new);
        assert_eq!(get(&db, &new, false).unwrap()["tags"], json!(["工作"]));
    }
}
