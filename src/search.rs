use super::*;

const SOURCE:&str="coalesce(nullif(body->>'$.source.app',''),case author when 'agent' then 'Agent' else '未记录' end)";
pub fn inbox_sources(db: &Connection) -> Result<Vec<(String, u64)>> {
    query_rows(
        db,
        &format!(
            "SELECT {SOURCE}, count(*) FROM records
             WHERE deleted_at IS NULL AND status='inbox' GROUP BY 1 ORDER BY 1"
        ),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}
pub fn all_sources(db: &Connection) -> Result<Vec<(String, u64)>> {
    query_rows(
        db,
        &format!(
            "SELECT {SOURCE}, count(*) FROM records
             WHERE deleted_at IS NULL GROUP BY 1 ORDER BY 1"
        ),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}
pub fn sources(db: &Connection) -> Result<Vec<String>> {
    query_rows(
        db,
        &format!("SELECT DISTINCT {SOURCE} FROM records WHERE deleted_at IS NULL ORDER BY 1"),
        |row| row.get(0),
    )
}
fn date(v: &Value, k: &str) -> Result<Option<String>> {
    v.get(k)
        .map(|s| timestamp(s.as_str().ok_or(INVALID)?))
        .transpose()
}
fn snippet(v: &Value, words: &[String]) -> Option<Value> {
    let tags = json!(v["tags"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(" "));
    let assets = json!(v["assets"]
        .as_array()?
        .iter()
        .map(|a| format!(
            "{} {}",
            a["name"].as_str().unwrap_or(""),
            a["text"].as_str().unwrap_or("")
        ))
        .collect::<Vec<_>>()
        .join(" "));
    let fields = [
        ("tags", &tags),
        ("assets", &assets),
        ("title", &v["title"]),
        ("content", &v["content"]),
        ("note", &v["note"]),
        ("type", &v["type"]),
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
    strings(
        f,
        &[
            "status", "source", "from", "to", "tag", "round", "type", "starred",
        ],
    )?;
    let (from, to) = (date(f, "from")?, date(f, "to")?);
    if from.is_some() && to.is_some() && from >= to {
        return Err(INVALID);
    }
    let status = f["status"].as_str();
    if !matches!(
        status,
        None | Some("inbox" | "archived" | "organized" | "incubating")
    ) {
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
        "unstarred" => (
            "deleted_at IS NULL AND status!='archived' AND NOT coalesce(body->>'$.starred',0)",
            "created_at",
        ),
        "starred" => (
            "deleted_at IS NULL AND status!='archived' AND body->>'$.starred'=1",
            "created_at",
        ),
        "tag" | "round" => ("deleted_at IS NULL AND status!='archived'", "created_at"),
        "tasks" => (
            "deleted_at IS NULL AND id IN (SELECT item_id FROM task)",
            "created_at",
        ),
        "reminders" => (
            "deleted_at IS NULL AND id IN (SELECT item_id FROM reminder)",
            "created_at",
        ),
        "all" => ("deleted_at IS NULL", "created_at"),
        "reuse" => (
            "deleted_at IS NULL AND status!='archived' AND lower(trim(coalesce(body->>'$.type',''))) IN ('prompt','代码','模板','知识')",
            "created_at",
        ),
        "trash" => ("deleted_at IS NOT NULL", "deleted_at"),
        _ => return Err(INVALID),
    };
    let binding = format!("{:x}", Sha256::digest(json!([view, f, query]).to_string()));
    let mut time = None;
    let mut id = None;
    let mut cursor_star: Option<i64> = None;
    if let Some(c) = v.get("cursor") {
        if view == "reuse" {
            let (hash, s, t, i): (String, i64, String, String) =
                serde_json::from_str(c.as_str().ok_or(INVALID)?).map_err(|_| INVALID)?;
            if hash != binding {
                return Err(INVALID);
            }
            cursor_star = Some(s);
            time = Some(t);
            id = Some(i);
        } else {
            let (hash, t, i): (String, String, String) =
                serde_json::from_str(c.as_str().ok_or(INVALID)?).map_err(|_| INVALID)?;
            if hash != binding {
                return Err(INVALID);
            }
            time = Some(t);
            id = Some(i);
        }
    }
    let item_type = f["type"]
        .as_str()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let only_starred = match f["starred"].as_str() {
        None | Some("") | Some("0") | Some("false") => None,
        Some("1") | Some("true") => Some(1i64),
        _ => return Err(INVALID),
    };
    // Only text searches need the potentially large extracted attachment contents.
    let assets = if words.is_empty() { "NULL" } else { "assets" };
    let (cursor_cond, order_by) = if view == "reuse" {
        (
            "(?5 IS NULL OR (coalesce(body->>'$.starred',0),created_at,id)<(?11,?5,?6))",
            "coalesce(body->>'$.starred',0) DESC,created_at DESC,id DESC".to_owned(),
        )
    } else {
        (
            "(?5 IS NULL OR ({key},id)<(?5,?6))",
            format!("{key} DESC,id DESC"),
        )
    };
    let cursor_cond = cursor_cond.replace("{key}", key);
    let sql = format!(
        "SELECT id,body,status,created_at,updated_at,deleted_at,stage,reviewed,revision,
                tags,tasks,reminder,{assets} AS assets FROM records WHERE {condition}
 AND (?1 IS NULL OR status=?1) AND (?2 IS NULL OR {SOURCE}=?2)
 AND (?3 IS NULL OR created_at>=?3) AND (?4 IS NULL OR created_at<?4)
 AND (?7 IS NULL OR id IN (SELECT item_id FROM item_tag WHERE tag_id=?7))
 AND (?8 IS NULL OR id IN (SELECT value FROM json_each(?8)))
 AND (?9 IS NULL OR lower(trim(coalesce(body->>'$.type','')))=?9)
 AND (?10 IS NULL OR coalesce(body->>'$.starred',0)=1)
 AND {cursor_cond} ORDER BY {order_by}"
    );
    let mut stmt = db.prepare(&sql).map_err(|_| "READ_FAILED")?;
    let args = params![
        status,
        f["source"].as_str(),
        from,
        to,
        time,
        id,
        f["tag"].as_str(),
        f["round"].as_str(),
        item_type,
        only_starred,
        cursor_star
    ];
    let rows = stmt
        .query_map(&args[..stmt.parameter_count()], read_row)
        .map_err(|_| "READ_FAILED")?;
    let mut items: Vec<Value> = vec![];
    let mut cursor = None;
    for row in rows {
        let mut item = row.map_err(|_| "READ_FAILED")?;
        let hit = if words.is_empty() {
            Value::Null
        } else if let Some(s) = snippet(&item, &words) {
            s
        } else {
            continue;
        };
        if items.len() == limit {
            let last = &items[limit - 1];
            cursor = Some(if view == "reuse" {
                let s = if last["starred"].as_bool().unwrap_or(false) {
                    1i64
                } else {
                    0i64
                };
                json!([binding, s, last[key], last["id"]]).to_string()
            } else {
                json!([binding, last[key], last["id"]]).to_string()
            });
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
            "type",
            "starred",
            "reviewed",
            "next_review",
            "tags",
            "tasks",
            "reminder",
            "format",
            "status",
            "source",
            "created_by",
            "created_at",
            "deleted_at",
        ] {
            summary[k] = item[k].take()
        }
        items.push(summary);
    }
    Ok(json!({"ok":true,"items":items,"next_cursor":cursor}))
}
