use super::*;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

static SIGNAL: WakeSignal = WakeSignal::new();

pub fn wake() {
    SIGNAL.wake();
}

fn finish_job(c: &Settings, job: &llm::LlmJob, err: Option<&str>) {
    if let Ok(db) = c.open() {
        match err {
            None => {
                let _ = llm::complete_job(&db, &job.id);
            }
            Some(msg) => {
                let _ = llm::fail_job(&db, &job.id, job.attempts, msg);
            }
        }
    }
}

pub fn enqueue_if_active(c: &Settings, item_id: &str) {
    if !c.llm_auto_title_active() {
        return;
    }
    if let Ok(db) = c.open() {
        if llm::enqueue_auto_title(&db, item_id, 1).is_ok() {
            wake();
        }
    }
}

pub fn start(app: AppHandle) {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(move || {
            let mut recovered = false;
            let mut report_cooldown: HashMap<&'static str, Instant> = HashMap::new();
            loop {
                let c = app
                    .state::<Shared>()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .config
                    .clone();
                if !recovered {
                    if let Ok(db) = c.open() {
                        let _ = llm::reset_stale_running(&db);
                        recovered = true;
                    }
                }
                if !c.llm_enabled {
                    SIGNAL.wait(5);
                    continue;
                }
                let Ok(endpoint) = c.llm_endpoint() else {
                    SIGNAL.wait(5);
                    continue;
                };
                let job = c.open().ok().and_then(|mut db| {
                    llm::claim_enabled_job(&mut db, c.llm_auto_title, c.llm_journal_summary).ok().flatten()
                });
                let Some(job) = job else {
                    if run_due_report(&app, &c, &endpoint, &mut report_cooldown) {
                        continue;
                    }
                    SIGNAL.wait(5);
                    continue;
                };

                if job.kind == "journal_summary" {
                    let result = (|| -> std::result::Result<bool, String> {
                        let id = job.item_id.as_deref().ok_or(INVALID)?;
                        let item = match get(&c.open()?, id, false) {
                            Ok(item) => item,
                            Err("NOT_FOUND") => return Ok(false),
                            Err(err) => return Err(err.into()),
                        };
                        if item["type"] != "日记" || item["journal_day"].is_null() || !item["summary"].is_null() {
                            return Ok(false);
                        }
                        let content = item["content"].as_str().ok_or(INVALID)?;
                        let summary = llm::generate_journal_summary(&endpoint, content)?;
                        Ok(journal::apply_summary(&c.open()?, id, content, &summary)?)
                    })();
                    finish_job(&c, &job, result.as_ref().err().map(String::as_str));
                    if matches!(result, Ok(true)) {
                        backup_worker::notify_local_write();
                        let _ = app.emit_to("main", "refresh", ());
                    }
                } else if job.kind == "auto_title" {
                    let Some(item_id) = job.item_id.as_deref() else {
                        finish_job(&c, &job, None);
                        continue;
                    };
                    let base_rev = job.base_revision.unwrap_or(1);
                    let fetched = c
                        .open()
                        .and_then(|db| llm::read_item_for_title(&db, item_id));
                    match fetched {
                        Ok(Some((content, source_app, current_rev, has_title))) => {
                            if has_title || current_rev != base_rev || content.trim().is_empty() {
                                finish_job(&c, &job, None);
                                continue;
                            }
                            match llm::generate_title(&endpoint, &content, source_app.as_deref()) {
                                Ok(title) => {
                                    if let Ok(db) = c.open() {
                                        let updated =
                                            llm::apply_auto_title(&db, item_id, base_rev, &title)
                                                .unwrap_or(false);
                                        let _ = llm::complete_job(&db, &job.id);
                                        if updated {
                                            backup_worker::notify_local_write();
                                            let _ = app.emit_to("main", "refresh", ());
                                        }
                                    }
                                }
                                Err(err) => finish_job(&c, &job, Some(&err)),
                            }
                        }
                        Ok(None) => finish_job(&c, &job, None),
                        Err(err) => finish_job(&c, &job, Some(err)),
                    }
                } else {
                    finish_job(&c, &job, None);
                }
            }
        });
    });
}

fn run_due_report(
    app: &AppHandle,
    c: &Settings,
    endpoint: &llm::ResolvedEndpoint,
    cooldown: &mut HashMap<&'static str, Instant>,
) -> bool {
    let due = match c.open() {
        Ok(db) => reports::due_schedule(&c.report_schedules, &db, chrono::Local::now())
            .ok()
            .flatten(),
        Err(_) => None,
    };
    let Some(due) = due else {
        return false;
    };
    if let Some(last_fail) = cooldown.get(due.period) {
        if last_fail.elapsed() < Duration::from_secs(600) {
            return false;
        }
    }
    let ctx = match c.open() {
        Ok(db) => match reports::collect_sources(
            &db,
            &due.date_from,
            &due.date_to,
            &due.config.types,
            "",
            due.config.include_done_tasks,
        ) {
            Ok(v) => v,
            Err(_) => {
                cooldown.insert(due.period, Instant::now());
                return false;
            }
        },
        Err(_) => return false,
    };
    if ctx.items.is_empty() && ctx.done_tasks.is_empty() {
        if let Ok(db) = c.open() {
            if reports::mark_schedule_run(&db, due.period, &due.slot).is_ok() {
                backup_worker::notify_local_write();
            }
        }
        return true;
    }
    let source_ids: Vec<String> = ctx.items.iter().map(|i| i.id.clone()).collect();
    let done_task_count = ctx.done_tasks.len();
    match reports::generate_report_markdown(
        endpoint,
        due.period,
        &due.date_from,
        &due.date_to,
        &due.config.types,
        "",
        &ctx,
        "",
    ) {
        Ok(content) => {
            cooldown.remove(due.period);
            let rep = reports::AiReport {
                id: uuid(),
                period: due.period.to_owned(),
                mode: "auto".to_owned(),
                title: reports::build_report_title(
                    due.period,
                    &due.date_from,
                    &due.date_to,
                    &due.config.types,
                ),
                date_from: due.date_from,
                date_to: due.date_to,
                types: due.config.types.clone(),
                tag: String::new(),
                include_done_tasks: due.config.include_done_tasks,
                instruction: String::new(),
                source_ids,
                done_task_count,
                content,
                created_at: shinian::now(),
            };
            if let Ok(mut db) = c.open() {
                if reports::save_report(&db, &rep).is_ok() {
                    let _ = reports::mark_schedule_run(&db, due.period, &due.slot);
                    if due.config.auto_save_note {
                        let _ = reports::save_report_as_note(&mut db, &rep);
                    }
                    backup_worker::notify_local_write();
                    if due.config.push_bark && c.bark_enabled && !c.bark_url.trim().is_empty() {
                        let url = c.bark_url.clone();
                        let group = c.bark_group.clone();
                        let title = rep.title.clone();
                        let preview = reports::bark_preview(&rep.content);
                        std::thread::spawn(move || {
                            let _ = reminders::bark(&url, &group, &title, &preview);
                        });
                    }
                    let _ = app.emit_to("main", "refresh", ());
                    let _ = app.emit_to("main", "reports_updated", ());
                    toast(app, &format!("已自动生成{}", reports::period_label(due.period)));
                }
            }
            true
        }
        Err(_) => {
            cooldown.insert(due.period, Instant::now());
            false
        }
    }
}
