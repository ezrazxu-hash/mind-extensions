use super::*;
use std::{
    collections::HashMap,
    sync::{Condvar, Mutex, OnceLock},
    time::{Duration, Instant},
};

static SIGNAL: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();

fn signal() -> &'static (Mutex<bool>, Condvar) {
    SIGNAL.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

pub fn wake() {
    let (lock, cvar) = signal();
    if let Ok(mut pending) = lock.lock() {
        *pending = true;
        cvar.notify_one();
    }
}

fn wait_for_work() {
    let (lock, cvar) = signal();
    if let Ok(mut pending) = lock.lock() {
        if !*pending {
            let (guard, _) = cvar
                .wait_timeout(pending, Duration::from_secs(5))
                .unwrap_or_else(|e| e.into_inner());
            pending = guard;
        }
        *pending = false;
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
                let c = app.state::<Shared>().lock().unwrap().config.clone();
                if !recovered {
                    if let Ok(db) = c.open() {
                        let _ = llm::reset_stale_running(&db);
                        recovered = true;
                    }
                }
                if !c.llm_enabled {
                    wait_for_work();
                    continue;
                }
                let Ok(endpoint) = c.llm_endpoint() else {
                    wait_for_work();
                    continue;
                };
                let job = if c.llm_auto_title {
                    match c.open() {
                        Ok(mut db) => llm::claim_next_job(&mut db).ok().flatten(),
                        Err(_) => None,
                    }
                } else {
                    None
                };
                let Some(job) = job else {
                    if run_due_report(&app, &c, &endpoint, &mut report_cooldown) {
                        continue;
                    }
                    wait_for_work();
                    continue;
                };

                if job.kind == "auto_title" {
                    let Some(item_id) = job.item_id.as_deref() else {
                        if let Ok(db) = c.open() {
                            let _ = llm::complete_job(&db, &job.id);
                        }
                        continue;
                    };
                    let base_rev = job.base_revision.unwrap_or(1);
                    let fetched = match c.open() {
                        Ok(db) => llm::read_item_for_title(&db, item_id),
                        Err(e) => Err(e),
                    };
                    match fetched {
                        Ok(Some((content, source_app, current_rev, has_title))) => {
                            if has_title || current_rev != base_rev || content.trim().is_empty() {
                                if let Ok(db) = c.open() {
                                    let _ = llm::complete_job(&db, &job.id);
                                }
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
                                            let _ = app.emit_to("main", "refresh", ());
                                        }
                                    }
                                }
                                Err(err) => {
                                    if let Ok(db) = c.open() {
                                        let _ = llm::fail_job(&db, &job.id, job.attempts, &err);
                                    }
                                }
                            }
                        }
                        Ok(None) => {
                            if let Ok(db) = c.open() {
                                let _ = llm::complete_job(&db, &job.id);
                            }
                        }
                        Err(err) => {
                            if let Ok(db) = c.open() {
                                let _ = llm::fail_job(&db, &job.id, job.attempts, err);
                            }
                        }
                    }
                } else if let Ok(db) = c.open() {
                    let _ = llm::complete_job(&db, &job.id);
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
            let _ = reports::mark_schedule_run(&db, due.period, &due.slot);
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
                created_at: chrono::Utc::now()
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            };
            if let Ok(mut db) = c.open() {
                if reports::save_report(&db, &rep).is_ok() {
                    let _ = reports::mark_schedule_run(&db, due.period, &due.slot);
                    if due.config.auto_save_note {
                        let _ = reports::save_report_as_note(&mut db, &rep);
                    }
                    if due.config.push_bark && c.bark_enabled && !c.bark_url.trim().is_empty() {
                        let url = c.bark_url.clone();
                        let group = c.bark_group.clone();
                        let title = rep.title.clone();
                        let preview: String = rep
                            .content
                            .replace('#', "")
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .collect::<Vec<_>>()
                            .join("\n")
                            .chars()
                            .take(260)
                            .collect();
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
