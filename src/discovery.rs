use super::*;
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

    let original = cur["content"].as_str().unwrap_or("").trim();
    let grams = |text: &str| {
        let chars: Vec<_> = text
            .chars()
            .take(320)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        chars
            .windows(2)
            .filter(|w| w.iter().all(|c| c.is_alphanumeric()))
            .map(|w| [w[0], w[1]])
            .collect::<std::collections::HashSet<_>>()
    };
    let seed = grams(original);
    // Bound each candidate source independently so a popular tag cannot crowd out text hits.
    let mut terms = Vec::new();
    for part in seed_text.split(|c: char| !c.is_alphanumeric()) {
        let chars: Vec<_> = part.chars().collect();
        if chars.len() < 3 {
            continue;
        }
        for w in chars.windows(3).step_by(3).take(4) {
            terms.push(format!("\"{}\"", w.iter().collect::<String>()));
        }
        if terms.len() >= 16 {
            break;
        }
    }
    let fts = if !terms.is_empty() && search::indexed(db) {
        "UNION SELECT * FROM (SELECT item_id FROM search_text JOIN search_key ON k=search_text.rowid WHERE search_text MATCH ?3 LIMIT 96)"
    } else {
        ""
    };
    let sql=format!("WITH candidates AS (
        SELECT * FROM (SELECT id FROM item WHERE deleted_at IS NULL
          AND substr(trim(body->>'$.content'),1,96)=substr(trim(?2),1,96) LIMIT 32)
        UNION SELECT * FROM (SELECT item_id FROM item_tag WHERE tag_id IN
          (SELECT tag_id FROM item_tag WHERE item_id=?1) LIMIT 48)
        UNION SELECT * FROM (SELECT item_id FROM project_item WHERE project_id IN
          (SELECT project_id FROM project_item WHERE item_id=?1) LIMIT 48)
        UNION SELECT * FROM (SELECT id FROM item WHERE deleted_at IS NULL ORDER BY created_at DESC,id DESC LIMIT 48)
        {fts})
        SELECT r.id,r.body,r.created_at,r.tags,
        (SELECT json_group_array(project_id) FROM project_item pi WHERE pi.item_id=r.id)
        FROM records r WHERE r.id IN candidates AND r.deleted_at IS NULL AND r.id!=?1");
    let mut stmt = db.prepare(&sql).map_err(|_| "READ_FAILED")?;
    let query = terms.join(" OR ");
    let args = params![id, original, query];
    let count = stmt.parameter_count();
    let rows = stmt
        .query_map(&args[..count], |row| {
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
        let mut reasons = Vec::new();
        let mut score = 0i32;
        for t in &rtags {
            if cur_tags.contains(&t.to_ascii_lowercase()) {
                reasons.push(format!("#{}", t));
                score += 40;
            }
        }
        for p in &rprojs {
            if cur_projects.contains(p) {
                reasons.push("同一项目".to_string());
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
        if cur["format"] != "image"
            && body["format"] != "image"
            && !original.is_empty()
            && original == content_str.trim()
        {
            reasons.insert(0, "正文重复".into());
            score += 10000;
        } else {
            let other = grams(content_str);
            let common = seed.intersection(&other).count();
            let similarity = 200 * common / (seed.len() + other.len()).max(1);
            if common >= 3 && similarity >= 28 {
                score += similarity as i32 + 10;
                reasons.insert(
                    0,
                    if similarity >= 78 {
                        "高度相似"
                    } else {
                        "内容相关"
                    }
                    .into(),
                );
            } else if word_hits >= 2 {
                reasons.push("关键词重合".into());
                score += word_hits * 15;
            }
        }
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
                    "id": rid, "reason":reasons.join(" · "),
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

const FIELDS: &str = "i.id,i.revision,i.created_at,
    substr(coalesce(nullif(trim(i.body->>'$.title'),''),i.body->>'$.content'),1,80),
    substr(coalesce(nullif(trim(i.body->>'$.summary'),''),i.body->>'$.content'),1,240),
    i.body->>'$.type',i.status,i.stage,
    coalesce(i.body->>'$.starred',0)=1,
    i.body->>'$.source.app',
    CASE WHEN json_type(i.body,'$.thoughts')='array' THEN json_array_length(i.body,'$.thoughts') ELSE 0 END,
    (SELECT json_group_array(t.name) FROM item_tag it JOIN tag t ON it.tag_id=t.id WHERE it.item_id=i.id)";

fn entry(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    let tags_raw: String = r.get(11)?;
    let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
    Ok(json!({
        "id": r.get::<_, String>(0)?,
        "revision": r.get::<_, i64>(1)?,
        "created_at": r.get::<_, String>(2)?,
        "title": r.get::<_, String>(3)?,
        "preview": r.get::<_, String>(4)?,
        "type": r.get::<_, Option<String>>(5)?,
        "archived": r.get::<_, String>(6)? == "archived",
        "stage": r.get::<_, String>(7)?,
        "starred": r.get::<_, bool>(8)?,
        "source": r.get::<_, Option<String>>(9)?,
        "thoughts": r.get::<_, i64>(10)?,
        "tags": tags,
    }))
}

pub fn today(db: &Connection) -> Result<Value> {
    let recent = query_rows(
        db,
        &format!(
            "SELECT {FIELDS} FROM item i
        WHERE i.deleted_at IS NULL AND i.status!='archived' ORDER BY i.created_at DESC,i.id DESC LIMIT 6"
        ),
        entry,
    )?;
    let questions = db
        .query_row(
            "SELECT count(*) FROM item WHERE deleted_at IS NULL AND body->>'$.question'='open'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map_err(db_error)?;
    let day = chrono::Local::now().date_naive().to_string();
    let pivot = format!("{:x}", Sha256::digest(day.as_bytes()));
    let mut picks = vec![];
    let mut seen = std::collections::HashSet::new();
    // Two bounded index walks wrap around a daily starting point in UUID order.
    for (condition,why) in [
        ("i.body->>'$.next_review' IS NOT NULL AND i.body->>'$.next_review'<=date('now','localtime')","回顾到期"),
        ("i.body->>'$.question'='open'","待解答"),
        ("i.body->>'$.starred'=1","重点关注"),
        ("1","重温记录")
    ] {
        for cmp in [">=","<"] {
            if picks.len()==30 {break}
            let sql=format!("SELECT {FIELDS} FROM item i WHERE i.deleted_at IS NULL AND i.status!='archived'
                AND {condition} AND i.id {cmp} ?1 ORDER BY i.id LIMIT 30");
            let mut stmt=db.prepare(&sql).map_err(db_error)?;
            let rows=stmt.query_map([&pivot],entry).map_err(db_error)?;
            for r in rows {
                let row=r.map_err(db_error)?;
                if seen.insert(row["id"].as_str().ok_or(INVALID)?.to_owned()) {
                    picks.push(json!({"item":row,"why":why}));
                    if picks.len()==30 {break}
                }
            }
        }
    }
    Ok(json!({"picks":picks,"questionCount":questions,"recent":recent}))
}

pub fn discovery_page(db: &Connection, kind: &str, offset: u32) -> Result<Value> {
    let sql=match kind {
        "questions"=>format!("SELECT {FIELDS} FROM item i WHERE i.deleted_at IS NULL AND i.body->>'$.question'='open'
            ORDER BY i.created_at DESC,i.id DESC LIMIT 11 OFFSET ?1"),
        "suggestions"=>format!("WITH candidates AS (
            SELECT {FIELDS},
              CASE WHEN i.body->>'$.format'!='image' AND length(trim(i.body->>'$.content'))>0 THEN
                (SELECT p.id FROM item p WHERE p.deleted_at IS NULL AND p.status!='archived'
                 AND substr(trim(p.body->>'$.content'),1,96)=substr(trim(i.body->>'$.content'),1,96)
                 AND (p.created_at,p.id)<(i.created_at,i.id) AND p.body->>'$.format'!='image'
                 AND trim(p.body->>'$.content')=trim(i.body->>'$.content')
                 ORDER BY p.created_at,p.id LIMIT 1) END AS duplicate,
              i.body->>'$.question' IS NULL AS untracked,
              i.stage='inbox' AND coalesce(i.body->>'$.type','')='' AS untyped,
              substr(i.body->>'$.content',1,240) AS sample
            FROM item i WHERE i.deleted_at IS NULL AND i.status!='archived'),
          suggestions AS (
            SELECT *, untracked AND (instr(sample,'？') OR instr(sample,'?') OR sample LIKE '如何%') AS ask,
              CASE WHEN untyped THEN CASE
                WHEN instr(sample,'{{{{') AND instr(sample,'}}}}') THEN '模板'
                WHEN instr(sample,'```') OR instr(sample,'function ') OR instr(sample,'fn ') THEN '代码'
                WHEN instr(sample,'你是') OR instr(sample,'请你扮演') THEN 'Prompt'
              END END AS suggested_type
            FROM candidates)
          SELECT * FROM suggestions WHERE duplicate IS NOT NULL OR ask OR suggested_type IS NOT NULL
          ORDER BY created_at DESC,id DESC LIMIT 11 OFFSET ?1"),
        _=>return Err(INVALID)
    };
    let mut stmt = db.prepare(&sql).map_err(db_error)?;
    let mut rows = stmt.query([offset]).map_err(db_error)?;
    let mut items = vec![];
    let mut count = 0;
    let mut more = false;
    while let Some(r) = rows.next().map_err(db_error)? {
        if count == 10 {
            more = true;
            break;
        }
        count += 1;
        let mut row = entry(r).map_err(db_error)?;
        if kind == "questions" {
            items.push(row);
            continue;
        }
        row["duplicate"] = json!(r.get::<_, Option<String>>("duplicate").map_err(db_error)?);
        let mut suggest =
            |kind: &str, reason: &str| items.push(json!({"item":row,"kind":kind,"reason":reason}));
        if row["duplicate"].is_string() {
            suggest("合并", "另一条记录的正文相同，合并前请核对备注与附件");
        }
        if r.get::<_, bool>("ask").map_err(db_error)? {
            suggest("追踪", "内容中有疑问句");
        }
        match r
            .get::<_, Option<String>>("suggested_type")
            .map_err(db_error)?
            .as_deref()
        {
            Some("模板") => suggest("模板", "含有双花括号变量"),
            Some("代码") => suggest("代码", "含有代码块或函数声明"),
            Some("Prompt") => suggest("Prompt", "含有角色指令"),
            _ => {}
        }
    }
    Ok(json!({"items":items,"more":more}))
}
