use super::*;
use std::{
    sync::{Condvar, Mutex, OnceLock},
    time::Duration,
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
            loop {
                let c = app.state::<Shared>().lock().unwrap().config.clone();
                if !recovered {
                    if let Ok(db) = c.open() {
                        let _ = llm::reset_stale_running(&db);
                        recovered = true;
                    }
                }
                if !c.llm_enabled || !c.llm_auto_title {
                    wait_for_work();
                    continue;
                }
                let Ok(endpoint) = c.llm_endpoint() else {
                    wait_for_work();
                    continue;
                };
                let job = match c.open() {
                    Ok(mut db) => llm::claim_next_job(&mut db).ok().flatten(),
                    Err(_) => None,
                };
                let Some(job) = job else {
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
