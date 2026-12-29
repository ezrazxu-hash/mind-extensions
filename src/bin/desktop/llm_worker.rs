use super::*;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

static SIGNAL: WakeSignal = WakeSignal::new();

pub fn wake() {
    SIGNAL.wake();
}

fn with_worker_db<T>(
    pool: &mut shinian::library::CachedDb,
    c: &Settings,
    f: impl FnOnce(&mut rusqlite::Connection) -> Result<T>,
) -> Result<T> {
    let db = pool.open(c)?;
    let res = f(db);
    if matches!(res, Err("READ_FAILED" | "WRITE_FAILED" | "LIBRARY_UNAVAILABLE")) {
        pool.invalidate();
    }
    res
}

fn finish_job(
    pool: &mut shinian::library::CachedDb,
    c: &Settings,
    job: &llm::LlmJob,
    err: Option<&str>,
) {
    if let Some(msg) = err {
        shinian::log::warn(
            "llm_worker",
            &format!("job {} ({}) failed: {}", job.id, job.kind, msg),
        );
    }
    let _ = with_worker_db(pool, c, |db| match err {
        None => llm::complete_job(db, &job.id),
        Some(msg) => llm::fail_job(db, &job.id, job.attempts, msg),
    });
}

pub fn enqueue_if_active(c: &Settings, item_id: &str) {
    if !c.llm_organize_active() {
        return;
    }
    if let Ok(db) = c.open() {
        queue_saved(&db, c, item_id);
    }
}

pub fn queue_saved(db: &rusqlite::Connection, c: &Settings, item_id: &str) {
    if c.llm_organize_active() && llm::auto::enqueue(db, item_id).is_ok() {
        wake();
    }
}

pub fn start(app: AppHandle) {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(move || {
            let mut recovered = false;
            let mut report_cooldown: HashMap<&'static str, Instant> = HashMap::new();
            let mut worker_db = shinian::library::CachedDb::default();
            loop {
                let c = app
                    .state::<Shared>()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .config
                    .clone();
                if !recovered {
                    if with_worker_db(&mut worker_db, &c, |db| llm::reset_stale_running(db)).is_ok() {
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
                let job = with_worker_db(&mut worker_db, &c, |db| {
                    llm::claim_configured_job(
                        db,
                        c.llm_organize_active(),
                        c.llm_journal_summary,
                        c.llm_auto_classify,
                    )
                })
                .ok()
                .flatten();
                let Some(job) = job else {
                    if run_due_report(&app, &mut worker_db, &c, &endpoint, &mut report_cooldown) {
                        continue;
                    }
                    SIGNAL.wait(5);
                    continue;
                };

                if job.kind == "journal_summary" {
                    let result = (|| -> std::result::Result<bool, String> {
                        let id = job.item_id.as_deref().ok_or(INVALID)?;
                        let item = match with_worker_db(&mut worker_db, &c, |db| get(db, id, false)) {
                            Ok(item) => item,
                            Err("NOT_FOUND") => return Ok(false),
                            Err(err) => return Err(err.into()),
                        };
                        if item["type"] != "日记" || item["journal_day"].is_null() || !item["summary"].is_null() {
                            return Ok(false);
                        }
                        let content = item["content"].as_str().ok_or(INVALID)?;
                        let summary = llm::generate_journal_summary(&endpoint, content)?;
                        Ok(with_worker_db(&mut worker_db, &c, |db| {
                            journal::apply_summary(db, id, content, &summary)
                        })?)
                    })();
                    finish_job(&mut worker_db, &c, &job, result.as_ref().err().map(String::as_str));
                    if matches!(result, Ok(true)) {
                        backup_worker::notify_local_write();
                        let _ = app.emit_to("main", "refresh", ());
                    }
                } else if job.kind == "auto_title" {
                    let result = llm::auto::run(&c, &endpoint, &job);
                    finish_job(&mut worker_db, &c, &job, result.as_ref().err().map(String::as_str));
                    let _ = app.emit_to("main", "llm_progress", ());
                    if matches!(result, Ok(true)) || (result.is_err() && job.attempts >= llm::MAX_ATTEMPTS) {
                        backup_worker::notify_local_write();
                        let _ = app.emit_to("main", "refresh", ());
                    }
                } else {
                    finish_job(&mut worker_db, &c, &job, None);
                }
            }
        });
    });
}

fn run_due_report(
    app: &AppHandle,
    worker_db: &mut shinian::library::CachedDb,
    c: &Settings,
    endpoint: &llm::ResolvedEndpoint,
    cooldown: &mut HashMap<&'static str, Instant>,
) -> bool {
    let due = with_worker_db(worker_db, c, |db| {
        reports::due_schedule(&c.report_schedules, db, chrono::Local::now())
    })
    .ok()
    .flatten();
    let Some(due) = due else {
        return false;
    };
    if let Some(last_fail) = cooldown.get(due.period) {
        if last_fail.elapsed() < Duration::from_secs(600) {
            return false;
        }
    }
    let ctx = match with_worker_db(worker_db, c, |db| {
        reports::collect_sources(
            db,
            &due.date_from,
            &due.date_to,
            &due.config.types,
            "",
            due.config.include_done_tasks,
        )
    }) {
        Ok(v) => v,
        Err(err) => {
            shinian::log::warn("llm_worker", &format!("collect report sources failed: {err}"));
            cooldown.insert(due.period, Instant::now());
            return false;
        }
    };
    if ctx.items.is_empty() && ctx.done_tasks.is_empty() {
        if with_worker_db(worker_db, c, |db| {
            reports::mark_schedule_run(db, due.period, &due.slot)
        })
        .is_ok()
        {
            backup_worker::notify_local_write();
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
            if with_worker_db(worker_db, c, |db| {
                reports::save_report(db, &rep)?;
                let _ = reports::mark_schedule_run(db, due.period, &due.slot);
                if due.config.auto_save_note {
                    let _ = reports::save_report_as_note(db, &rep);
                }
                Ok(())
            })
            .is_ok()
            {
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
            true
        }
        Err(err) => {
            shinian::log::warn(
                "llm_worker",
                &format!("auto report {} generation failed: {err}", due.period),
            );
            cooldown.insert(due.period, Instant::now());
            false
        }
    }
}
