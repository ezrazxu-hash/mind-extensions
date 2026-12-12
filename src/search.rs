use super::*;
use chrono::DateTime;

const SOURCE:&str="coalesce(nullif(body->>'$.source.app',''),case author when 'agent' then 'Agent' else '未记录' end)";
pub fn inbox_sources(db: &Connection) -> Result<Vec<(String, u64)>> {
    let mut stmt = db
        .prepare(&format!(
            "SELECT {SOURCE}, count(*) FROM item
             WHERE deleted_at IS NULL AND status='inbox' GROUP BY 1 ORDER BY 1"
        ))
        .map_err(|_| "READ_FAILED")?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|_| "READ_FAILED")?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|_| "READ_FAILED")
}
pub fn sources(db: &Connection) -> Result<Vec<String>> {
    let mut s = db
        .prepare(&format!(
            "SELECT DISTINCT {SOURCE} FROM item WHERE deleted_at IS NULL ORDER BY 1"
        ))
        .map_err(|_| "READ_FAILED")?;
    let rows = s.query_map([], |r| r.get(0)).map_err(|_| "READ_FAILED")?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|_| "READ_FAILED")
}
fn date(v: &Value, k: &str) -> Result<Option<String>> {
    v.get(k)
        .map(|s| {
            DateTime::parse_from_rfc3339(s.as_str().ok_or(INVALID)?)
                .map(|t| t.to_utc().to_rfc3339_opts(SecondsFormat::Millis, true))
                .map_err(|_| INVALID)
        })
        .transpose()
}
fn snippet(v: &Value, words: &[String]) -> Option<Value> {
    let fields = [
        ("title", &v["title"]),
        ("content", &v["content"]),
        ("note", &v["note"]),
        ("app", &v["source"]["app"]),
        ("project", &v["context"]["project"]),
        ("url", &v["source"]["url"]),
    ];
    let texts = fields.map(|(_, s)| s.as_str().unwrap_or("").to_ascii_lowercase());
    let mut hit = Value::Null;
    for word in words {
        let (i, pos) = texts
            .iter()
            .enumerate()
            .find_map(|(i, s)| s.find(word).map(|p| (i, p)))?;
        if hit.is_null() {
            let (field, text) = fields[i];
            let s = text.as_str()?;
            let start = s[..pos].char_indices().rev().nth(23).map_or(0, |(n, _)| n);
            hit = json!({"field":field,"text":s[start..].chars().take(120).collect::<String>()});
        }
    }
    Some(hit)
}
pub fn list(db: &Connection, view: &str, v: &Value) -> Result<Value> {
    fields(v, &["query", "filters", "limit", "cursor"])?;
    let empty = json!({});
    let f = v.get("filters").unwrap_or(&empty);
    strings(f, &["status", "source", "from", "to"])?;
    let (from, to) = (date(f, "from")?, date(f, "to")?);
    if from.is_some() && to.is_some() && from >= to {
        return Err(INVALID);
    }
    let status = f["status"].as_str();
    if !matches!(status, None | Some("inbox" | "archived")) {
        return Err(INVALID);
    }
    let limit = match v.get("limit") {
        None => 50,
        Some(n) => n
            .as_u64()
            .filter(|n| (1..=100).contains(n))
            .ok_or(INVALID)? as usize,
    };
    let query = v["query"].as_str().unwrap_or("");
    let words: Vec<_> = query
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    let (condition, key) = match view {
        "inbox" => ("deleted_at IS NULL AND status='inbox'", "created_at"),
        "archived" => ("deleted_at IS NULL AND status='archived'", "created_at"),
        "all" => ("deleted_at IS NULL", "created_at"),
        "trash" => ("deleted_at IS NOT NULL", "deleted_at"),
        _ => return Err(INVALID),
    };
    let binding = format!("{:x}", Sha256::digest(json!([view, f, query]).to_string()));
    let mut time = None;
    let mut id = None;
    if let Some(c) = v.get("cursor") {
        let (hash, t, i): (String, String, String) =
            serde_json::from_str(c.as_str().ok_or(INVALID)?).map_err(|_| INVALID)?;
        if hash != binding {
            return Err(INVALID);
        }
        time = Some(t);
        id = Some(i);
    }
    let sql = format!(
        "SELECT * FROM item WHERE {condition}
 AND (?1 IS NULL OR status=?1) AND (?2 IS NULL OR {SOURCE}=?2)
 AND (?3 IS NULL OR created_at>=?3) AND (?4 IS NULL OR created_at<?4)
 AND (?5 IS NULL OR ({key},id)<(?5,?6)) ORDER BY {key} DESC,id DESC"
    );
    let mut stmt = db.prepare(&sql).map_err(|_| "READ_FAILED")?;
    let rows = stmt
        .query_map(
            params![status, f["source"].as_str(), from, to, time, id],
            read_row,
        )
        .map_err(|_| "READ_FAILED")?;
    let mut items: Vec<Value> = vec![];
    let mut cursor = None;
    for row in rows {
        let item = row.map_err(|_| "READ_FAILED")?;
        let hit = if words.is_empty() {
            Value::Null
        } else if let Some(s) = snippet(&item, &words) {
            s
        } else {
            continue;
        };
        if items.len() == limit {
            let last = &items[limit - 1];
            cursor = Some(json!([binding, last[key], last["id"]]).to_string());
            break;
        }
        let content = item["content"].as_str().unwrap_or("");
        let title = item["title"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| content.lines().find(|s| !s.trim().is_empty()))
            .unwrap_or("");
        let mut summary = json!({"title":title.chars().take(120).collect::<String>(),"preview":content.chars().take(120).collect::<String>(),"snippet":hit});
        for k in [
            "id",
            "revision",
            "format",
            "status",
            "source",
            "created_by",
            "created_at",
            "deleted_at",
        ] {
            summary[k] = item[k].clone()
        }
        items.push(summary);
    }
    Ok(json!({"ok":true,"items":items,"next_cursor":cursor}))
}
