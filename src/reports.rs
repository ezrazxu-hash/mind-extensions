use crate::{
    db_error,
    library::{ReportScheduleItem, ReportSchedules},
    llm::{chat_completion, ResolvedEndpoint},
    now, uuid, Result, INVALID,
};
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveTime, SecondsFormat, TimeZone, Timelike};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAX_PROMPT_CHARS: usize = 9500;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiReport {
    pub id: String,
    pub period: String,
    pub mode: String,
    pub title: String,
    pub date_from: String,
    pub date_to: String,
    pub types: Vec<String>,
    pub tag: String,
    pub include_done_tasks: bool,
    pub instruction: String,
    pub source_ids: Vec<String>,
    pub done_task_count: usize,
    pub content: String,
    pub created_at: String,
}

#[derive(Clone, Debug)]
pub struct SourceRecord {
    pub id: String,
    pub title: String,
    pub item_type: String,
    pub content: String,
    pub summary: String,
    pub note: String,
    pub created_at: String,
    pub open_tasks: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ReportContext {
    pub items: Vec<SourceRecord>,
    pub done_tasks: Vec<(String, String)>,
}

pub fn period_label(period: &str) -> &'static str {
    match period {
        "daily" => "日报",
        "weekly" => "周报",
        "monthly" => "月报",
        _ => "自定义报告",
    }
}

fn local_day_bounds_utc(date_from: &str, date_to: &str) -> Result<(String, String)> {
    let start_date = NaiveDate::parse_from_str(date_from.trim(), "%Y-%m-%d").map_err(|_| INVALID)?;
    let end_date = NaiveDate::parse_from_str(date_to.trim(), "%Y-%m-%d").map_err(|_| INVALID)?;
    if start_date > end_date {
        return Err(INVALID);
    }
    let start_naive = start_date.and_hms_opt(0, 0, 0).ok_or(INVALID)?;
    let end_naive = end_date.and_hms_milli_opt(23, 59, 59, 999).ok_or(INVALID)?;
    let start_local = Local
        .from_local_datetime(&start_naive)
        .earliest()
        .ok_or(INVALID)?;
    let end_local = Local
        .from_local_datetime(&end_naive)
        .latest()
        .ok_or(INVALID)?;
    Ok((
        start_local
            .to_utc()
            .to_rfc3339_opts(SecondsFormat::Millis, true),
        end_local
            .to_utc()
            .to_rfc3339_opts(SecondsFormat::Millis, true),
    ))
}

fn type_matches(item_type: &str, allowed: &[String]) -> bool {
    if allowed.is_empty() {
        return true;
    }
    let norm = item_type.trim();
    allowed.iter().any(|t| {
        let target = t.trim();
        if target.eq_ignore_ascii_case("prompt") {
            norm.eq_ignore_ascii_case("prompt")
        } else {
            norm == target
        }
    })
}

pub fn collect_sources(
    db: &Connection,
    date_from: &str,
    date_to: &str,
    types: &[String],
    tag: &str,
    include_done_tasks: bool,
) -> Result<ReportContext> {
    let (start_utc, end_utc) = local_day_bounds_utc(date_from, date_to)?;
    let tag_filter = tag.trim();

    let mut stmt = db
        .prepare(
            "SELECT id, body, created_at, tasks, tags
             FROM records
             WHERE deleted_at IS NULL AND created_at >= ?1 AND created_at <= ?2
             ORDER BY created_at DESC",
        )
        .map_err(|_| "READ_FAILED")?;
    let rows = stmt
        .query_map(params![start_utc, end_utc], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(|_| "READ_FAILED")?;

    let mut items = Vec::new();
    let mut done_tasks = Vec::new();
    let mut seen_task_ids = std::collections::HashSet::new();

    for row in rows {
        let (id, body_raw, created_at, tasks_raw, tags_raw) = row.map_err(|_| "READ_FAILED")?;
        let body: Value = serde_json::from_str(&body_raw).unwrap_or_else(|_| json!({}));
        let item_type = body["type"].as_str().unwrap_or("").trim().to_owned();
        if !type_matches(&item_type, types) {
            continue;
        }
        if !tag_filter.is_empty() {
            let item_tags: Vec<String> = tags_raw
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            if !item_tags.iter().any(|t| t == tag_filter) {
                continue;
            }
        }
        let title_str = body["title"].as_str().unwrap_or("").trim().to_owned();
        let content_str = body["content"].as_str().unwrap_or("").trim().to_owned();
        let display_title = if !title_str.is_empty() {
            title_str
        } else {
            content_str
                .lines()
                .next()
                .unwrap_or("无标题")
                .chars()
                .take(40)
                .collect()
        };
        let mut open_tasks = Vec::new();
        if let Some(raw) = tasks_raw.as_deref() {
            if let Ok(arr) = serde_json::from_str::<Vec<Value>>(raw) {
                for t in arr {
                    let tid = t["id"].as_str().unwrap_or("").to_owned();
                    let desc = t["description"].as_str().unwrap_or("").trim().to_owned();
                    if desc.is_empty() {
                        continue;
                    }
                    if t["state"].as_str() == Some("done") {
                        if include_done_tasks && seen_task_ids.insert(tid) {
                            done_tasks.push((desc, display_title.clone()));
                        }
                    } else {
                        open_tasks.push(desc);
                    }
                }
            }
        }
        items.push(SourceRecord {
            id,
            title: display_title,
            item_type,
            content: content_str,
            summary: body["summary"].as_str().unwrap_or("").trim().to_owned(),
            note: body["note"].as_str().unwrap_or("").trim().to_owned(),
            created_at,
            open_tasks,
        });
    }

    // Also pick up tasks completed within [start_utc, end_utc] even if the parent item was created earlier.
    if include_done_tasks {
        let mut tstmt = db
            .prepare(
                "SELECT t.id, t.description, i.body,
                        (SELECT json_group_array(tag.name) FROM item_tag JOIN tag ON tag_id=tag.id WHERE item_id=i.id)
                 FROM task t
                 JOIN item i ON i.id = t.item_id
                 WHERE i.deleted_at IS NULL AND t.state='done' AND t.completed IS NOT NULL
                   AND t.completed >= ?1 AND t.completed <= ?2
                 ORDER BY t.completed DESC",
            )
            .map_err(|_| "READ_FAILED")?;
        let trows = tstmt
            .query_map(params![start_utc, end_utc], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })
            .map_err(|_| "READ_FAILED")?;
        for tr in trows {
            let (tid, desc, body_raw, tags_raw) = tr.map_err(|_| "READ_FAILED")?;
            if !seen_task_ids.insert(tid) {
                continue;
            }
            let body: Value = serde_json::from_str(&body_raw).unwrap_or_else(|_| json!({}));
            let item_type = body["type"].as_str().unwrap_or("").trim();
            if !type_matches(item_type, types) {
                continue;
            }
            if !tag_filter.is_empty() {
                let item_tags: Vec<String> = tags_raw
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_default();
                if !item_tags.iter().any(|t| t == tag_filter) {
                    continue;
                }
            }
            let title_str = body["title"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_owned())
                .unwrap_or_else(|| {
                    body["content"]
                        .as_str()
                        .unwrap_or("无标题")
                        .trim()
                        .lines()
                        .next()
                        .unwrap_or("无标题")
                        .chars()
                        .take(40)
                        .collect()
                });
            done_tasks.push((desc.trim().to_owned(), title_str));
        }
    }

    Ok(ReportContext { items, done_tasks })
}

pub fn build_report_title(period: &str, date_from: &str, date_to: &str, types: &[String]) -> String {
    let p_label = period_label(period);
    let scope = if types.is_empty() {
        "全部分类".to_owned()
    } else if types.len() <= 2 {
        types.join("+")
    } else {
        format!("{}+{}等", types[0], types[1])
    };
    let range = if date_from == date_to {
        date_from.to_owned()
    } else {
        format!("{date_from} ~ {date_to}")
    };
    format!("{scope}{p_label} · {range}")
}

fn strip_think(raw: &str) -> String {
    let mut text = raw.trim().to_owned();
    while let (Some(start), Some(end)) = (text.find("<think>"), text.find("</think>")) {
        if end > start {
            text.replace_range(start..end + "</think>".len(), "");
        } else {
            break;
        }
    }
    text.trim().to_owned()
}

pub fn generate_report_markdown(
    endpoint: &ResolvedEndpoint,
    period: &str,
    date_from: &str,
    date_to: &str,
    types: &[String],
    tag: &str,
    ctx: &ReportContext,
    instruction: &str,
) -> std::result::Result<String, String> {
    if ctx.items.is_empty() && ctx.done_tasks.is_empty() {
        let scope = if types.is_empty() {
            "全部分类".to_owned()
        } else {
            types.join("、")
        };
        return Ok(format!(
            "## 范围汇总\n- 当前筛选范围（{date_from} ~ {date_to} · {scope}{}）暂无匹配记录或已完成待办。",
            if tag.trim().is_empty() {
                String::new()
            } else {
                format!(" · #{}", tag.trim())
            }
        ));
    }

    let system_prompt = match period {
        "daily" => "你是个人工作与知识助手，请根据用户今天的记录与已完成待办，生成一份简洁清晰的中文 Markdown **日报**。\n结构要求：\n1. 使用 `## 今日完成`、`## 进行中与关注点`（如有）、`## 明日计划建议` 等二级标题。\n2. 用简洁要点列出，去重合并碎片，突出实际进展与结论，适合直接复制到工作群或个人复盘。\n3. 直接输出 Markdown 正文，不要寒暄或额外解释。",
        "weekly" => "你是个人工作与知识助手，请根据用户本周的记录与已完成待办，生成一份结构化的中文 Markdown **周报**。\n结构要求：\n1. 使用 `## 本周核心产出`（按主题/分类归类）、`## 问题与待推进`（如有）、`## 下周重点建议` 等二级标题。\n2. 合并同类碎片信息，提炼关键产出与阶段性结论，避免逐条流水账。\n3. 直接输出 Markdown 正文，不要寒暄或额外解释。",
        "monthly" => "你是个人工作与知识助手，请根据用户本月的记录与已完成待办，生成一份高层次的中文 Markdown **月报**。\n结构要求：\n1. 使用 `## 本月阶段性成果`、`## 核心知识点与方法沉淀`、`## 复盘与下月方向` 等二级标题。\n2. 聚焦里程碑、高频主题、核心知识点沉淀与趋势复盘，避免流水账。\n3. 直接输出 Markdown 正文，不要寒暄或额外解释。",
        _ => "你是个人工作与知识助手，请根据用户指定时间范围与分类的记录，生成一份结构清晰的中文 Markdown **阶段性汇总报告**。\n要求：按主题归类提炼核心内容、完成事项与后续建议，直接输出 Markdown 正文，不要寒暄。",
    };

    let mut prompt = format!(
        "报告周期：{}\n时间范围：{} 至 {}\n分类筛选：{}\n",
        period_label(period),
        date_from,
        date_to,
        if types.is_empty() {
            "全部分类".to_owned()
        } else {
            types.join("、")
        }
    );
    if !tag.trim().is_empty() {
        prompt.push_str(&format!("标签筛选：#{}\n", tag.trim()));
    }
    if !instruction.trim().is_empty() {
        prompt.push_str(&format!("用户附加要求：{}\n", instruction.trim()));
    }
    prompt.push_str("\n### 记录素材\n");

    let per_item_limit = if ctx.items.len() > 25 { 180 } else { 420 };
    for (i, item) in ctx.items.iter().enumerate() {
        if prompt.chars().count() >= MAX_PROMPT_CHARS {
            prompt.push_str(&format!(
                "\n（其余 {} 条记录已省略以控制长度）\n",
                ctx.items.len() - i
            ));
            break;
        }
        let cat = if item.item_type.is_empty() {
            "未分类"
        } else {
            &item.item_type
        };
        let snippet: String = if !item.summary.is_empty() {
            item.summary.chars().take(per_item_limit).collect()
        } else {
            item.content
                .replace('\r', "")
                .chars()
                .take(per_item_limit)
                .collect()
        };
        prompt.push_str(&format!("{}. [{}] {}\n", i + 1, cat, item.title));
        if !snippet.is_empty() {
            prompt.push_str(&format!("   内容：{}\n", snippet.replace('\n', " ")));
        }
        if !item.note.is_empty() {
            let n: String = item.note.chars().take(120).collect();
            prompt.push_str(&format!("   备注：{}\n", n.replace('\n', " ")));
        }
        if !item.open_tasks.is_empty() {
            prompt.push_str(&format!("   未完成待办：{}\n", item.open_tasks.join("；")));
        }
    }

    if !ctx.done_tasks.is_empty() {
        prompt.push_str("\n### 同期已完成待办\n");
        for (desc, from) in ctx.done_tasks.iter().take(30) {
            prompt.push_str(&format!("- {desc}（来源：{from}）\n"));
        }
    }

    let (reply, _) = chat_completion(endpoint, system_prompt, &prompt, 1200)?;
    let cleaned = strip_think(&reply);
    if cleaned.is_empty() {
        return Err("模型未返回有效报告内容".to_owned());
    }
    Ok(cleaned)
}

pub fn save_report(db: &Connection, report: &AiReport) -> Result<()> {
    let types_json = serde_json::to_string(&report.types).map_err(|_| INVALID)?;
    let source_ids_json = serde_json::to_string(&report.source_ids).map_err(|_| INVALID)?;
    db.execute(
        "INSERT OR REPLACE INTO ai_report
         (id,period,mode,title,date_from,date_to,types_json,tag,include_done_tasks,instruction,source_ids_json,done_task_count,content,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
        params![
            report.id,
            report.period,
            report.mode,
            report.title,
            report.date_from,
            report.date_to,
            types_json,
            report.tag,
            if report.include_done_tasks { 1 } else { 0 },
            report.instruction,
            source_ids_json,
            report.done_task_count as i64,
            report.content,
            report.created_at,
        ],
    )
    .map_err(db_error)?;
    Ok(())
}

fn read_report_row(r: &rusqlite::Row) -> rusqlite::Result<AiReport> {
    let types_raw: String = r.get(6)?;
    let sources_raw: String = r.get(10)?;
    Ok(AiReport {
        id: r.get(0)?,
        period: r.get(1)?,
        mode: r.get(2)?,
        title: r.get(3)?,
        date_from: r.get(4)?,
        date_to: r.get(5)?,
        types: serde_json::from_str(&types_raw).unwrap_or_default(),
        tag: r.get(7)?,
        include_done_tasks: r.get::<_, i64>(8)? != 0,
        instruction: r.get(9)?,
        source_ids: serde_json::from_str(&sources_raw).unwrap_or_default(),
        done_task_count: r.get::<_, i64>(11)?.max(0) as usize,
        content: r.get(12)?,
        created_at: r.get(13)?,
    })
}

pub fn list_reports(db: &Connection, period_filter: Option<&str>) -> Result<Vec<AiReport>> {
    let sql = match period_filter {
        Some("daily" | "weekly" | "monthly" | "custom") => {
            "SELECT id,period,mode,title,date_from,date_to,types_json,tag,include_done_tasks,instruction,source_ids_json,done_task_count,content,created_at
             FROM ai_report WHERE period=?1 ORDER BY created_at DESC, id DESC LIMIT 100"
        }
        _ => {
            "SELECT id,period,mode,title,date_from,date_to,types_json,tag,include_done_tasks,instruction,source_ids_json,done_task_count,content,created_at
             FROM ai_report ORDER BY created_at DESC, id DESC LIMIT 100"
        }
    };
    let mut stmt = db.prepare(sql).map_err(|_| "READ_FAILED")?;
    let rows = match period_filter {
        Some(p @ ("daily" | "weekly" | "monthly" | "custom")) => stmt
            .query_map([p], read_report_row)
            .map_err(|_| "READ_FAILED")?
            .collect::<rusqlite::Result<Vec<_>>>(),
        _ => stmt
            .query_map([], read_report_row)
            .map_err(|_| "READ_FAILED")?
            .collect::<rusqlite::Result<Vec<_>>>(),
    };
    rows.map_err(|_| "READ_FAILED")
}

pub fn get_report(db: &Connection, id: &str) -> Result<AiReport> {
    db.query_row(
        "SELECT id,period,mode,title,date_from,date_to,types_json,tag,include_done_tasks,instruction,source_ids_json,done_task_count,content,created_at
         FROM ai_report WHERE id=?1",
        [id],
        read_report_row,
    )
    .optional()
    .map_err(|_| "READ_FAILED")?
    .ok_or("NOT_FOUND")
}

pub fn delete_report(db: &Connection, id: &str) -> Result<()> {
    db.execute("DELETE FROM ai_report WHERE id=?1", [id])
        .map_err(db_error)?;
    Ok(())
}

pub fn source_summaries(db: &Connection, ids: &[String]) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    let mut stmt = db
        .prepare("SELECT id, body, created_at FROM item WHERE id=?1 AND deleted_at IS NULL")
        .map_err(|_| "READ_FAILED")?;
    for id in ids {
        if let Some((iid, body_raw, created_at)) = stmt
            .query_row([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .optional()
            .map_err(|_| "READ_FAILED")?
        {
            let body: Value = serde_json::from_str(&body_raw).unwrap_or_else(|_| json!({}));
            let title = body["title"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().to_owned())
                .unwrap_or_else(|| {
                    body["content"]
                        .as_str()
                        .unwrap_or("无标题")
                        .trim()
                        .lines()
                        .next()
                        .unwrap_or("无标题")
                        .chars()
                        .take(60)
                        .collect()
                });
            out.push(json!({
                "id": iid,
                "title": title,
                "type": body["type"].as_str().unwrap_or(""),
                "created_at": created_at
            }));
        }
    }
    Ok(out)
}

pub fn save_report_as_note(db: &mut Connection, report: &AiReport) -> Result<Value> {
    let mut tags = vec![period_label(&report.period).to_owned()];
    for t in report.types.iter().take(2) {
        if !t.trim().is_empty() && !tags.iter().any(|x| x == t) {
            tags.push(t.trim().to_owned());
        }
    }
    crate::capture(
        db,
        "manual",
        json!({
            "request_id": uuid(),
            "title": report.title,
            "content": report.content,
            "format": "markdown",
            "type": "资料",
            "note": format!("由 AI 报告生成（{} ~ {}）", report.date_from, report.date_to),
            "stage": "organized",
            "tags": tags
        }),
    )
}

#[derive(Clone, Debug)]
pub struct DueSchedule {
    pub period: &'static str,
    pub slot: String,
    pub date_from: String,
    pub date_to: String,
    pub config: ReportScheduleItem,
}

fn parse_hm(raw: &str, fallback_h: u32, fallback_m: u32) -> NaiveTime {
    NaiveTime::parse_from_str(raw.trim(), "%H:%M")
        .unwrap_or_else(|_| NaiveTime::from_hms_opt(fallback_h, fallback_m, 0).unwrap())
}

fn last_day_of_month(year: i32, month: u32) -> NaiveDate {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .unwrap()
        .pred_opt()
        .unwrap()
}

fn prev_month_range(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let (py, pm) = if today.month() == 1 {
        (today.year() - 1, 12)
    } else {
        (today.year(), today.month() - 1)
    };
    (
        NaiveDate::from_ymd_opt(py, pm, 1).unwrap(),
        last_day_of_month(py, pm),
    )
}

fn last_run_slot(db: &Connection, period: &str) -> Result<Option<String>> {
    db.query_row(
        "SELECT last_slot FROM ai_report_run WHERE period=?1",
        [period],
        |r| r.get(0),
    )
    .optional()
    .map_err(|_| "READ_FAILED")
}

pub fn mark_schedule_run(db: &Connection, period: &str, slot: &str) -> Result<()> {
    let ts = now();
    db.execute(
        "INSERT OR REPLACE INTO ai_report_run(period, last_slot, updated_at) VALUES(?1,?2,?3)",
        params![period, slot, ts],
    )
    .map_err(db_error)?;
    Ok(())
}

pub fn due_schedule(
    schedules: &ReportSchedules,
    db: &Connection,
    now_local: DateTime<Local>,
) -> Result<Option<DueSchedule>> {
    let today = now_local.date_naive();
    let cur_time = NaiveTime::from_hms_opt(now_local.hour(), now_local.minute(), 0).unwrap();

    if schedules.daily.enabled {
        let target = parse_hm(&schedules.daily.time, 18, 30);
        let slot = today.format("%Y-%m-%d").to_string();
        if cur_time >= target && last_run_slot(db, "daily")?.as_deref() != Some(slot.as_str()) {
            return Ok(Some(DueSchedule {
                period: "daily",
                slot: slot.clone(),
                date_from: slot.clone(),
                date_to: slot,
                config: schedules.daily.clone(),
            }));
        }
    }

    if schedules.weekly.enabled {
        let target_wd = schedules.weekly.weekday.clamp(1, 7);
        let cur_wd = today.weekday().number_from_monday();
        let target_time = parse_hm(&schedules.weekly.time, 17, 30);
        let iso = today.iso_week();
        let slot = format!("{}-W{:02}", iso.year(), iso.week());
        let reached = cur_wd > target_wd || (cur_wd == target_wd && cur_time >= target_time);
        if reached && last_run_slot(db, "weekly")?.as_deref() != Some(slot.as_str()) {
            let monday = today - chrono::Duration::days((cur_wd - 1) as i64);
            return Ok(Some(DueSchedule {
                period: "weekly",
                slot,
                date_from: monday.format("%Y-%m-%d").to_string(),
                date_to: today.format("%Y-%m-%d").to_string(),
                config: schedules.weekly.clone(),
            }));
        }
    }

    if schedules.monthly.enabled {
        let target_time = parse_hm(&schedules.monthly.time, 18, 0);
        let slot = today.format("%Y-%m").to_string();
        if last_run_slot(db, "monthly")?.as_deref() != Some(slot.as_str()) {
            if schedules.monthly.month_day == "first" {
                let reached = today.day() > 1 || cur_time >= target_time;
                if reached {
                    let (start, end) = prev_month_range(today);
                    return Ok(Some(DueSchedule {
                        period: "monthly",
                        slot,
                        date_from: start.format("%Y-%m-%d").to_string(),
                        date_to: end.format("%Y-%m-%d").to_string(),
                        config: schedules.monthly.clone(),
                    }));
                }
            } else {
                let last_day = last_day_of_month(today.year(), today.month());
                if today == last_day && cur_time >= target_time {
                    let first_day = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
                    return Ok(Some(DueSchedule {
                        period: "monthly",
                        slot,
                        date_from: first_day.format("%Y-%m-%d").to_string(),
                        date_to: today.format("%Y-%m-%d").to_string(),
                        config: schedules.monthly.clone(),
                    }));
                }
            }
        }
    }

    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("schema.sql")).unwrap();
        db.execute_batch(include_str!("organize.sql")).unwrap();
        db.execute_batch(include_str!("reminders.sql")).unwrap();
        db.execute_batch(include_str!("recurrence.sql")).unwrap();
        db.execute_batch(include_str!("llm.sql")).unwrap();
        db.execute_batch(include_str!("reports.sql")).unwrap();
        db
    }

    #[test]
    fn collect_sources_filters_by_category_and_saves_report() {
        let mut db = test_db();
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        crate::capture(
            &mut db,
            "manual",
            json!({
                "request_id": "req-daily-1",
                "title": "完成接口联调",
                "content": "完成核心接口联调与测试",
                "type": "日常任务"
            }),
        )
        .unwrap();
        crate::capture(
            &mut db,
            "manual",
            json!({
                "request_id": "req-idea-1",
                "title": "一个随手想法",
                "content": "以后可以做快捷键搜索",
                "type": "想法"
            }),
        )
        .unwrap();

        let ctx = collect_sources(&db, &today, &today, &["日常任务".into()], "", true).unwrap();
        assert_eq!(ctx.items.len(), 1);
        assert_eq!(ctx.items[0].title, "完成接口联调");

        let all = collect_sources(&db, &today, &today, &[], "", true).unwrap();
        assert_eq!(all.items.len(), 2);

        let rep = AiReport {
            id: uuid(),
            period: "daily".into(),
            mode: "manual".into(),
            title: build_report_title("daily", &today, &today, &["日常任务".into()]),
            date_from: today.clone(),
            date_to: today.clone(),
            types: vec!["日常任务".into()],
            tag: String::new(),
            include_done_tasks: true,
            instruction: String::new(),
            source_ids: vec![ctx.items[0].id.clone()],
            done_task_count: 0,
            content: "## 今日完成\n- 完成接口联调".into(),
            created_at: now(),
        };
        save_report(&db, &rep).unwrap();
        let list = list_reports(&db, Some("daily")).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, rep.id);
        delete_report(&db, &rep.id).unwrap();
        assert!(list_reports(&db, None).unwrap().is_empty());
    }

    #[test]
    fn due_schedule_triggers_once_per_slot() {
        let db = test_db();
        let mut schedules = ReportSchedules::default();
        schedules.daily.enabled = true;
        schedules.daily.time = "00:00".into();

        let now_local = Local::now();
        let due = due_schedule(&schedules, &db, now_local).unwrap().unwrap();
        assert_eq!(due.period, "daily");
        mark_schedule_run(&db, due.period, &due.slot).unwrap();
        assert!(due_schedule(&schedules, &db, now_local).unwrap().is_none());
    }
}
