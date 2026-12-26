use super::*;
use chrono::{Datelike, Days, Duration, Local, Months, SecondsFormat, TimeZone};

fn next_occurrence(due: &str, repeat: &str) -> Result<String> {
    let origin = chrono::DateTime::parse_from_rfc3339(due)
        .map_err(|_| INVALID)?
        .with_timezone(&Local);
    let time = origin.time();
    let now_local = Local::now();
    let mut date = origin.date_naive();
    let mut step = 0u32;
    loop {
        step += 1;
        date = match repeat {
            "daily" => date.checked_add_days(Days::new(1)).ok_or(INVALID)?,
            "weekdays" => {
                let mut d = date.checked_add_days(Days::new(1)).ok_or(INVALID)?;
                while d.weekday().number_from_monday() > 5 {
                    d = d.checked_add_days(Days::new(1)).ok_or(INVALID)?;
                }
                d
            }
            "weekly" => date.checked_add_days(Days::new(7)).ok_or(INVALID)?,
            "monthly" => origin
                .date_naive()
                .checked_add_months(Months::new(step))
                .ok_or(INVALID)?,
            _ => return Err(INVALID),
        };
        let naive = date.and_time(time);
        let candidate = Local
            .from_local_datetime(&naive)
            .earliest()
            .or_else(|| Local.from_local_datetime(&(naive + Duration::hours(1))).earliest())
            .ok_or(INVALID)?;
        if candidate > now_local {
            return Ok(candidate.to_utc().to_rfc3339_opts(SecondsFormat::Millis, true));
        }
    }
}

pub fn tag_name(raw: &str) -> Result<&str> {
    let name = raw.trim().trim_start_matches(['#', '＃']).trim();
    if name.is_empty() || name.chars().count() > 32 || name.contains([',', '，']) {
        Err("INVALID_TAG")
    } else {
        Ok(name)
    }
}

pub(crate) fn set_tags(db: &Connection, id: &str, tags: &Value) -> Result<()> {
    // An unchanged tag list must not turn a text edit into a related-row conflict.
    let current = db.prepare(
        "SELECT name FROM tag JOIN item_tag ON tag.id=item_tag.tag_id WHERE item_id=?")
        .map_err(db_error)?.query_map([id], |r|r.get::<_,String>(0))
        .map_err(db_error)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db_error)?;
    let requested=tags.as_array().ok_or(INVALID)?;
    if current.len()==requested.len() && current.iter().all(|name|requested.iter().any(|v|v.as_str()==Some(name))) {
        return Ok(());
    }
    db.execute("DELETE FROM item_tag WHERE item_id=?", [id])
        .map_err(db_error)?;
    for raw in requested {
        let name = tag_name(raw.as_str().ok_or(INVALID)?)?;
        db.execute(
            "INSERT OR IGNORE INTO tag VALUES(?,?)",
            params![uuid(), name],
        )
        .map_err(db_error)?;
        db.execute(
            "INSERT OR IGNORE INTO item_tag SELECT ?,id FROM tag WHERE name=?",
            [id, name],
        )
        .map_err(db_error)?;
    }
    Ok(())
}

fn ids(db: &Connection, sql: &str) -> Result<Value> {
    query_rows(db, sql, |row| row.get::<_, String>(0).map(Value::String)).map(Value::Array)
}

fn tags(db: &Connection) -> Result<Value> {
    query_rows(db,
        "SELECT t.id,name,count(i.id),count(i.id) FILTER(WHERE deleted_at IS NULL AND status!='archived')
         FROM tag t LEFT JOIN item_tag ON t.id=tag_id LEFT JOIN item i ON i.id=item_id
         GROUP BY t.id ORDER BY name",
        |r| Ok(json!({
            "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?,
            "total": r.get::<_, i64>(2)?, "visible": r.get::<_, i64>(3)?
        })),
    ).map(Value::Array)
}

pub fn run(db: &Connection, op: &str, v: &Value) -> Result<Value> {
    let id = v["id"].as_str().unwrap_or("");
    let state = v["state"].as_str().unwrap_or("");
    let time = now();
    let changed =
        match op {
            "tags" => return tags(db),
            "overview" => {
                let (due, upcoming, review_due): (i64, i64, i64) = db.query_row(
                    "SELECT
                        (SELECT count(*) FROM reminder JOIN item ON item_id=item.id
                         WHERE state='due' AND deleted_at IS NULL) +
                        (SELECT count(*) FROM task JOIN item ON item_id=item.id
                         WHERE task.state!='done' AND alarm_state='due' AND deleted_at IS NULL),
                        (SELECT count(*) FROM reminder JOIN item ON item_id=item.id
                         WHERE state='scheduled' AND deleted_at IS NULL) +
                        (SELECT count(*) FROM task JOIN item ON item_id=item.id
                         WHERE task.state!='done' AND alarm_state='scheduled' AND deleted_at IS NULL),
                        (SELECT count(*) FROM item WHERE deleted_at IS NULL AND status!='archived'
                         AND body->>'$.next_review'<=date('now','localtime'))",
                    [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                ).map_err(|_| "READ_FAILED")?;
                return Ok(json!({"tags":tags(db)?, "due":due, "upcoming":upcoming, "reviewDue":review_due}));
            }
            "reminders_feed" => {
                let sql = format!(
                    "SELECT 'item' AS kind, i.id AS id, i.id AS item_id,
                            {ITEM_TITLE_SQL} AS title,
                            {ITEM_TITLE_SQL} AS source_title,
                            r.due, r.state, r.method, r.repeat
                     FROM reminder r JOIN item i ON r.item_id=i.id
                     WHERE i.deleted_at IS NULL AND r.due IS NOT NULL
                     UNION ALL
                     SELECT 'task' AS kind, t.id AS id, t.item_id AS item_id,
                            t.description AS title,
                            {ITEM_TITLE_SQL} AS source_title,
                            t.alarm_due AS due, t.alarm_state AS state, t.alarm_method AS method, t.alarm_repeat AS repeat
                     FROM task t JOIN item i ON t.item_id=i.id
                     WHERE i.deleted_at IS NULL AND t.state!='done' AND t.alarm_due IS NOT NULL AND t.alarm_state IS NOT NULL
                     ORDER BY due ASC"
                );
                let rows = query_rows(db, &sql, |r| {
                    let raw_title: String = r.get::<_, Option<String>>(3)?.unwrap_or_default();
                    let raw_src: String = r.get::<_, Option<String>>(4)?.unwrap_or_default();
                    Ok(json!({
                        "kind": r.get::<_, String>(0)?,
                        "id": r.get::<_, String>(1)?,
                        "item_id": r.get::<_, String>(2)?,
                        "title": first_line_trimmed(&raw_title, 120).unwrap_or_else(|| "无标题".to_owned()),
                        "source_title": first_line_trimmed(&raw_src, 120).unwrap_or_else(|| "无标题".to_owned()),
                        "due": r.get::<_, String>(5)?,
                        "state": r.get::<_, String>(6)?,
                        "method": r.get::<_, String>(7)?,
                        "repeat": r.get::<_, String>(8)?,
                    }))
                })?;
                return Ok(Value::Array(rows));
            }
            "tag_save" => {
                let name = tag_name(v["name"].as_str().ok_or(INVALID)?)?;
                let result = if id.is_empty() {
                    db.execute("INSERT INTO tag VALUES(?,?)", params![uuid(), name])
                } else {
                    db.execute("UPDATE tag SET name=? WHERE id=?", [name, id])
                };
                if let Err(e) = &result {
                    if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
                        return Err("DUPLICATE_TAG");
                    }
                }
                result
            }
            "tag_delete" => db.execute("DELETE FROM tag WHERE id=?", [id]),
            "task_create" => db.execute(
                "INSERT INTO task(id,item_id,description,created)
             SELECT ?,id,?,? FROM item WHERE id=? AND deleted_at IS NULL",
                params![uuid(), required(v, "description")?.trim(), time, id],
            ),
            "task_delete" => db.execute("DELETE FROM task WHERE id=?", [id]),
            "task_state" if matches!(state, "pending" | "doing" | "done") => db.execute(
                "UPDATE task SET state=?,completed=?,
                 alarm_state=CASE WHEN ?='done' AND alarm_state IN ('scheduled','due') THEN 'done' ELSE alarm_state END
                 WHERE id=?",
                params![state, (state == "done").then_some(time), state, id],
            ),
            "task_schedule" => {
                let (due, method, repeat) = parse_schedule(v, &time)?;
                db.execute(
                    "UPDATE task SET alarm_due=?,alarm_state='scheduled',alarm_method=?,alarm_repeat=?
                     WHERE id=? AND state!='done' AND item_id IN (SELECT id FROM item WHERE deleted_at IS NULL)",
                    [&due, method, repeat, id],
                )
            }
            "task_cancel_alarm" => db.execute(
                "UPDATE task SET alarm_due=NULL,alarm_state=NULL,alarm_repeat='none' WHERE id=?",
                [id],
            ),
            "task_done_alarm" => {
                if v["finish_task"].as_bool().unwrap_or(false) {
                    db.execute(
                        "UPDATE task SET state='done',completed=?,alarm_state='done' WHERE id=?",
                        params![time, id],
                    )
                } else {
                    advance_or_finish(
                        db,
                        id,
                        "SELECT alarm_due, alarm_repeat FROM task WHERE id=?",
                        "UPDATE task SET alarm_state='done' WHERE id=?",
                        "UPDATE task SET alarm_due=?, alarm_state='scheduled' WHERE id=?",
                    )?
                }
            }
            "schedule" => {
                let (due, method, repeat) = parse_schedule(v, &time)?;
                db.execute(
                    "INSERT INTO reminder(item_id,due,state,method,repeat) SELECT id,?,'scheduled',?,? FROM item
                 WHERE id=? AND deleted_at IS NULL
                 ON CONFLICT(item_id) DO UPDATE SET
                    due=excluded.due,state='scheduled',method=excluded.method,repeat=excluded.repeat",
                    [&due, method, repeat, id],
                )
            }
            "cancel" => db.execute("DELETE FROM reminder WHERE item_id=?", [id]),
            "done" => advance_or_finish(
                db,
                id,
                "SELECT due, repeat FROM reminder WHERE item_id=?",
                "UPDATE reminder SET state='done' WHERE item_id=?",
                "UPDATE reminder SET due=?, state='scheduled' WHERE item_id=?",
            )?,
            "review" => {
                return ids(
                    db,
                    "SELECT i.id FROM item i LEFT JOIN reminder ON item_id=i.id
             WHERE i.status!='archived' AND deleted_at IS NULL
               AND (body->>'$.next_review' <= date('now','localtime')
                 OR (json_type(body,'$.next_review') IS NULL AND
                     (state='due' OR body->>'$.starred'=1 OR stage IN ('inbox','incubating'))))
             ORDER BY CASE WHEN body->>'$.next_review' IS NOT NULL THEN 0
                           WHEN state='due' THEN 1 WHEN body->>'$.starred'=1 THEN 2 ELSE 3 END,
               body->>'$.next_review',reviewed,created_at,i.id LIMIT 10",
                )
            }
            "upcoming" => return ids(
                db,
                "SELECT id FROM item WHERE deleted_at IS NULL AND status!='archived'
              AND body->>'$.next_review' > date('now','localtime')
              ORDER BY body->>'$.next_review',id",
            ),
            _ => return Err(INVALID),
        }
        .map_err(db_error)?;
    if changed == 0 {
        return Err("NOT_FOUND");
    }
    Ok(Value::Null)
}

#[derive(Debug, Default, PartialEq)]
pub struct Delivery {
    pub total: usize,
    pub system: usize,
    pub popup: usize,
    pub review: bool,
}
pub fn scan(db: &Connection, c: &library::Settings) -> Result<Delivery> {
    let mut delivery = Delivery::default();
    let now_ts = now();
    let mut record_method = |method: &str| {
        delivery.total += 1;
        match method {
            "popup" => delivery.popup += 1,
            "system" => delivery.system += 1,
            "default" => match c.default_reminder_method() {
                "popup" => delivery.popup += 1,
                "system" => delivery.system += 1,
                _ => {}
            },
            _ => {}
        }
    };
    const DUE_QUERIES: [&str; 2] = [
        "UPDATE reminder SET state='due' WHERE state='scheduled' AND due<=?
         AND item_id IN (SELECT id FROM item WHERE deleted_at IS NULL) RETURNING method",
        "UPDATE task SET alarm_state='due' WHERE alarm_state='scheduled' AND alarm_due<=?
         AND state!='done' AND item_id IN (SELECT id FROM item WHERE deleted_at IS NULL) RETURNING alarm_method",
    ];
    for sql in DUE_QUERIES {
        let mut stmt = db.prepare(sql).map_err(db_error)?;
        for method in stmt
            .query_map([&now_ts], |r| r.get::<_, String>(0))
            .map_err(db_error)?
        {
            record_method(&method.map_err(db_error)?);
        }
    }
    let today = Local::now().date_naive();
    delivery.review = (c.review == "daily"
        || c.review == "weekly" && today.weekday().number_from_monday() == c.weekday)
        && db
            .execute(
                "INSERT OR IGNORE INTO review_prompt VALUES(?)",
                [today.to_string()],
            )
            .map_err(db_error)?
            != 0;
    Ok(delivery)
}

const ITEM_TITLE_SQL: &str =
    "coalesce(nullif(trim(i.body->>'$.title'),''), trim(i.body->>'$.content'))";

fn first_line_trimmed(s: &str, max_chars: usize) -> Option<String> {
    let line = s.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        None
    } else {
        Some(line.chars().take(max_chars).collect())
    }
}

fn parse_schedule<'a>(v: &'a Value, time: &str) -> Result<(String, &'a str, &'a str)> {
    let due = timestamp(required(v, "due")?)?;
    if due.as_str() <= time {
        return Err("PAST_DUE");
    }
    let method = v["method"].as_str().unwrap_or("default");
    if !matches!(method, "default" | "app" | "popup" | "system") {
        return Err(INVALID);
    }
    let repeat = v["repeat"].as_str().unwrap_or("none");
    if !matches!(repeat, "none" | "daily" | "weekdays" | "weekly" | "monthly") {
        return Err(INVALID);
    }
    Ok((due, method, repeat))
}

fn advance_or_finish(
    db: &Connection,
    id: &str,
    select_sql: &str,
    done_sql: &str,
    next_sql: &str,
) -> Result<rusqlite::Result<usize>> {
    let current: Option<(Option<String>, String)> = db
        .query_row(select_sql, [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(db_error)?;
    match current {
        None | Some((None, _)) => Ok(Ok(0)),
        Some((Some(_), repeat)) if repeat == "none" => Ok(db.execute(done_sql, [id])),
        Some((Some(due), repeat)) => {
            let next_due = next_occurrence(&due, &repeat)?;
            Ok(db.execute(next_sql, [&next_due, id]))
        }
    }
}

pub fn due_titles(db: &Connection, limit: usize) -> Vec<String> {
    let sql = format!(
        "SELECT title FROM (
             SELECT {ITEM_TITLE_SQL} AS title, r.due AS due
             FROM reminder r JOIN item i ON r.item_id=i.id
             WHERE r.state='due' AND i.deleted_at IS NULL
             UNION ALL
             SELECT t.description AS title, t.alarm_due AS due
             FROM task t JOIN item i ON t.item_id=i.id
             WHERE t.state!='done' AND t.alarm_state='due' AND i.deleted_at IS NULL
         ) ORDER BY due DESC LIMIT ?"
    );
    let Ok(mut stmt) = db.prepare(&sql) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([limit as i64], |r| r.get::<_, Option<String>>(0)) else {
        return Vec::new();
    };
    rows.flatten()
        .flatten()
        .filter_map(|s| first_line_trimmed(&s, 60))
        .collect()
}
