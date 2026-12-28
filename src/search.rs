use super::*;

const SOURCE:&str="coalesce(nullif(body->>'$.source.app',''),case author when 'agent' then 'Agent' else '未记录' end)";
fn source_counts(db: &Connection, extra_where: &str) -> Result<Vec<(String, u64)>> {
    query_rows(
        db,
        &format!(
            "SELECT {SOURCE}, count(*) FROM item
             WHERE deleted_at IS NULL {extra_where} GROUP BY 1 ORDER BY 1"
        ),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}
pub fn inbox_sources(db: &Connection) -> Result<Vec<(String, u64)>> {
    source_counts(db, "AND status='inbox' AND stage='inbox'")
}
pub fn all_sources(db: &Connection) -> Result<Vec<(String, u64)>> {
    source_counts(db, "")
}
pub fn all_types(db: &Connection) -> Result<Vec<(String, u64)>> {
    query_rows(
        db,
        "SELECT CASE
            WHEN lower(trim(coalesce(body->>'$.type',''))) = 'prompt' THEN 'Prompt'
            ELSE trim(coalesce(body->>'$.type',''))
         END AS t, count(*)
         FROM item
         WHERE deleted_at IS NULL
         GROUP BY 1
         ORDER BY 1",
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}
pub fn sources(db: &Connection) -> Result<Vec<String>> {
    query_rows(
        db,
        &format!("SELECT DISTINCT {SOURCE} FROM item WHERE deleted_at IS NULL ORDER BY 1"),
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
    let thoughts = json!(v["thoughts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x["text"].as_str())
        .collect::<Vec<_>>()
        .join(" "));
    let fields = [
        ("thoughts", &thoughts),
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
// Only the desktop library lifecycle may repair the derived index. Search is read-only.
pub(crate) fn indexed(db: &Connection) -> bool {
    db.query_row(
        "SELECT count(*)=6 FROM sqlite_schema WHERE
        (type='table' AND name IN ('search_text','search_key')) OR
        (type='trigger' AND name IN ('search_insert','search_update','search_delete')) OR
        (type='index' AND name='search_format_v1')",
        [],
        |row| row.get(0),
    )
    .unwrap_or(false)
}

pub(crate) fn ensure_search_index(db: &Connection) {
    if indexed(db) {
        return;
    }
    if let Err(err) = rebuild_search_index(db) {
        eprintln!("Search index unavailable, using substring search: {err}");
    }
}

fn rebuild_search_index(db: &Connection) -> Result<()> {
    let tx = immediate_tx(db)?;
    tx.execute_batch(include_str!("search_index.sql"))
        .map_err(db_error)?;
    tx.commit().map_err(db_error)
}

pub fn record_use(db: &Connection, id: &str) -> Result<()> {
    db.execute(
        "INSERT INTO call_history VALUES(?1,1,?2) ON CONFLICT(item_id)
        DO UPDATE SET uses=uses+1,last_used=excluded.last_used",
        params![id, Utc::now().timestamp_millis()],
    )
    .map_err(db_error)?;
    Ok(())
}

pub fn list(db: &Connection, view: &str, v: &Value) -> Result<Value> {
    fields(v, &["query", "filters", "limit", "cursor"])?;
    let empty = json!({});
    let f = v.get("filters").unwrap_or(&empty);
    strings(
        f,
        &[
            "status", "source", "from", "to", "tag", "round", "type", "starred", "project",
            "scope", "usage",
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
        "inbox" => ("deleted_at IS NULL AND status='inbox' AND stage='inbox'", "created_at"),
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
            "deleted_at IS NULL AND status!='archived' AND lower(trim(coalesce(body->>'$.type',''))) IN ('prompt','代码','模板')",
            "created_at",
        ),
        "trash" => ("deleted_at IS NOT NULL", "deleted_at"),
        _ => return Err(INVALID),
    };
    let rank = match f["usage"].as_str() {
        Some("recent") => {
            "coalesce((SELECT last_used FROM call_history WHERE item_id=records.id),0)"
        }
        Some("frequent") => "coalesce((SELECT uses FROM call_history WHERE item_id=records.id),0)",
        Some("default") | None if view == "reuse" => "coalesce(body->>'$.starred',0)",
        Some("default") | None => "",
        _ => return Err(INVALID),
    };
    let usage = if f.get("usage").is_some() {
        "(SELECT uses FROM call_history WHERE item_id=records.id),(SELECT last_used FROM call_history WHERE item_id=records.id)"
    } else {
        "NULL,NULL"
    };
    let ranked = !rank.is_empty();
    let binding = format!("{:x}", Sha256::digest(json!([view, f, query]).to_string()));
    let mut time = None;
    let mut id = None;
    let mut cursor_star: Option<i64> = None;
    if let Some(c) = v.get("cursor") {
        let raw = c.as_str().ok_or(INVALID)?;
        let (hash, s, t, i) = if ranked {
            let (h, s, t, i): (String, i64, String, String) =
                serde_json::from_str(raw).map_err(|_| INVALID)?;
            (h, Some(s), t, i)
        } else {
            let (h, t, i): (String, String, String) =
                serde_json::from_str(raw).map_err(|_| INVALID)?;
            (h, None, t, i)
        };
        if hash != binding {
            return Err(INVALID);
        }
        cursor_star = s;
        time = Some(t);
        id = Some(i);
    }
    let (item_type, untyped_cond) = match f["type"].as_str().map(str::trim) {
        None | Some("") => (None, ""),
        Some("__none__") => (None, " AND trim(coalesce(body->>'$.type',''))=''"),
        Some(s) => (Some(s.to_ascii_lowercase()), ""),
    };
    let only_starred = match f["starred"].as_str() {
        None | Some("") | Some("0") | Some("false") => None,
        Some("1") | Some("true") => Some(1i64),
        _ => return Err(INVALID),
    };
    // Only text searches need the potentially large extracted attachment contents.
    let assets = if words.is_empty() { "NULL" } else { "assets" };
    let (cursor_cond, order_by) = if ranked {
        (
            format!("(?5 IS NULL OR ({rank},{key},id)<(?12,?5,?6))"),
            format!("{rank} DESC,{key} DESC,id DESC"),
        )
    } else {
        (
            format!("(?5 IS NULL OR ({key},id)<(?5,?6))"),
            format!("{key} DESC,id DESC"),
        )
    };
    let project_id = f["project"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let scope_cond = match f["scope"].as_str() {
        None | Some("") | Some("all") => "",
        Some("starred") => " AND status!='archived' AND coalesce(body->>'$.starred',0)=1",
        Some("reuse") => " AND status!='archived' AND lower(trim(coalesce(body->>'$.type',''))) IN ('prompt','代码','模板')",
        Some("archived") => " AND status='archived'",
        _ => return Err(INVALID),
    };
    let mut sql_args: Vec<rusqlite::types::Value> = vec![
        status.map(str::to_owned).into(),
        f["source"].as_str().map(str::to_owned).into(),
        from.into(),
        to.into(),
        time.into(),
        id.into(),
        f["tag"].as_str().map(str::to_owned).into(),
        f["round"].as_str().map(str::to_owned).into(),
        item_type.into(),
        only_starred.into(),
        project_id.into(),
    ];
    if ranked {
        sql_args.push(cursor_star.into());
    }
    let mut word_clauses = String::new();
    let use_index = words.iter().any(|w| w.chars().count() >= 3) && indexed(db);
    for word in &words {
        // Skip JSON-escaped characters so raw `body` pre-filtering never misses a valid match.
        if word.contains('"') || word.contains('\\') {
            continue;
        }
        sql_args.push(word.clone().into());
        let idx = sql_args.len();
        let body_match = if use_index && word.chars().count() >= 3 && !word.contains('\0') {
            sql_args.push(format!("\"{word}\"").into());
            format!("SELECT item_id FROM search_key JOIN search_text ON k=search_text.rowid WHERE search_text MATCH ?{}",sql_args.len())
        } else {
            format!("SELECT id FROM item WHERE instr(lower(body),?{idx})>0")
        };
        word_clauses.push_str(&format!(
            " AND records.id IN ({body_match}
             UNION ALL SELECT it.item_id FROM item_tag it JOIN tag t ON t.id=it.tag_id WHERE instr(lower(t.name),?{idx})>0
             UNION ALL SELECT item_id FROM asset WHERE instr(lower(name),?{idx})>0 OR instr(lower(extracted),?{idx})>0)"
        ));
    }
    let limit_clause = if words.is_empty() {
        format!(" LIMIT {}", limit + 1)
    } else {
        String::new()
    };
    let sql = format!(
        "SELECT id,body,status,created_at,updated_at,deleted_at,stage,reviewed,revision,
                tags,tasks,reminder,{assets} AS assets,{usage} FROM records WHERE {condition}
 AND (?1 IS NULL OR status=?1) AND (?2 IS NULL OR {SOURCE}=?2)
 AND (?3 IS NULL OR created_at>=?3) AND (?4 IS NULL OR created_at<?4)
 AND (?7 IS NULL OR id IN (SELECT item_id FROM item_tag WHERE tag_id=?7))
 AND (?8 IS NULL OR id IN (SELECT value FROM json_each(?8)))
 AND (?9 IS NULL OR lower(trim(coalesce(body->>'$.type','')))=?9)
 AND (?10 IS NULL OR coalesce(body->>'$.starred',0)=1)
 AND (?11 IS NULL OR id IN (SELECT item_id FROM project_item WHERE project_id=?11)){scope_cond}{untyped_cond}
 AND {cursor_cond}{word_clauses} ORDER BY {order_by}{limit_clause}"
    );
    let mut stmt = db.prepare(&sql).map_err(|_| "READ_FAILED")?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(sql_args.iter()), |row| {
            Ok((
                read_row(row)?,
                row.get::<_, Option<i64>>(13)?,
                row.get::<_, Option<i64>>(14)?,
            ))
        })
        .map_err(|_| "READ_FAILED")?;
    let mut items: Vec<Value> = vec![];
    let mut cursor = None;
    for row in rows {
        let (mut item, uses, last_used) = row.map_err(|_| "READ_FAILED")?;
        let hit = if words.is_empty() {
            Value::Null
        } else if let Some(s) = snippet(&item, &words) {
            s
        } else {
            continue;
        };
        if items.len() == limit {
            let last = &items[limit - 1];
            cursor = Some(if ranked {
                let s = match f["usage"].as_str() {
                    Some("recent") => last["last_used"].as_i64().unwrap_or(0),
                    Some("frequent") => last["uses"].as_i64().unwrap_or(0),
                    _ => i64::from(last["starred"] == true),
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
        if item["type"]=="日记" && item["journal_day"].is_string() {
            summary["journal_day"] = item["journal_day"].clone();
            let entries = crate::journal::entries(content);
            let count = entries.len();
            let brief = item["summary"].as_str().unwrap_or_else(|| entries.last().map_or(content, |e| e.text));
            summary["preview"] = json!(format!("日记 · {count} 条 · {}", brief.chars().take(100).collect::<String>()));
        }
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
            "merged_from",
            "merged_at",
            "merge_strategy",
        ] {
            summary[k] = item[k].take()
        }
        if f.get("usage").is_some() {
            summary["uses"] = json!(uses.unwrap_or(0));
            summary["last_used"] = json!(last_used);
        }
        items.push(summary);
    }
    Ok(json!({"ok":true,"items":items,"next_cursor":cursor}))
}
