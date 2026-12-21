use super::*;
use shinian::backup::{self, BackupConfig, BackupResult, SnapshotMeta};
use serde::Serialize;
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, Serialize)]
pub struct BackupStatus {
    pub running: bool,
    pub last_backup_at: Option<String>,
    pub last_snapshot_id: Option<String>,
    pub last_error: Option<String>,
    pub remote_newer: Option<SnapshotMeta>,
}

static STATUS: OnceLock<Mutex<BackupStatus>> = OnceLock::new();
static SIGNAL: WakeSignal = WakeSignal::new();

fn status_lock() -> &'static Mutex<BackupStatus> {
    STATUS.get_or_init(|| Mutex::new(BackupStatus::default()))
}

pub fn status() -> BackupStatus {
    status_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn wake() {
    SIGNAL.wake();
}

fn wait_interval(secs: u64) {
    SIGNAL.wait(secs);
}

fn update_status(app: &AppHandle, f: impl FnOnce(&mut BackupStatus)) {
    let st = {
        let mut guard = status_lock().lock().unwrap_or_else(|e| e.into_inner());
        f(&mut guard);
        guard.clone()
    };
    let _ = app.emit_to("main", "backup_status", st);
}

pub fn try_start(app: &AppHandle) -> bool {
    let st = {
        let mut guard = status_lock().lock().unwrap_or_else(|e| e.into_inner());
        if guard.running {
            return false;
        }
        guard.running = true;
        guard.last_error = None;
        guard.clone()
    };
    let _ = app.emit_to("main", "backup_status", st);
    true
}

pub fn mark_backed_up(app: &AppHandle, res: &BackupResult) {
    update_status(app, |st| {
        st.running = false;
        st.last_backup_at = Some(res.snapshot.created_at.clone());
        st.last_snapshot_id = Some(res.snapshot.id.clone());
        st.last_error = None;
        st.remote_newer = None;
    });
}

pub fn mark_error(app: &AppHandle, err: String) {
    update_status(app, |st| {
        st.running = false;
        st.last_error = Some(err);
    });
}

pub fn mark_restored(app: &AppHandle, snapshot_id: &str) {
    update_status(app, |st| {
        st.running = false;
        st.last_snapshot_id = Some(snapshot_id.to_owned());
        st.last_error = None;
        st.remote_newer = None;
    });
}

pub fn dismiss_remote_newer(app: &AppHandle) {
    update_status(app, |st| st.remote_newer = None);
}

pub fn mark_checked(app: &AppHandle, remote: Option<SnapshotMeta>) {
    update_status(app, |st| {
        st.running = false;
        st.remote_newer = remote;
    });
}

pub fn start(app: AppHandle) {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(move || {
            // Delay initial remote check slightly so startup remains instant
            std::thread::sleep(Duration::from_secs(5));
            let mut last_attempt: Option<Instant> = None;

            loop {
                let c = app
                    .state::<Shared>()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .config
                    .clone();
                let cfg = BackupConfig::from_settings(&c);

                if !cfg.enabled || !cfg.is_configured() || c.library_id.is_empty()
                    || (cfg.interval_min == 0 && last_attempt.is_some()) {
                    wait_interval(60);
                    continue;
                }

                let interval = Duration::from_secs((cfg.interval_min as u64).max(1) * 60);
                let due = match last_attempt {
                    None => true,
                    Some(t) => t.elapsed() >= interval,
                };
                if !due {
                    wait_interval(60);
                    continue;
                }

                // Atomically acquire the backup/restore running lock before executing
                if !try_start(&app) {
                    wait_interval(30);
                    continue;
                }
                last_attempt = Some(Instant::now());
                match backup::run_backup(&c, &cfg, false, None) {
                    Ok(backup::BackupOutcome::Saved(res)) => mark_backed_up(&app, &res),
                    Ok(backup::BackupOutcome::Conflict(remote)) => mark_checked(&app, Some(remote)),
                    Ok(backup::BackupOutcome::Unchanged) => mark_checked(&app, None),
                    Err(err) => mark_error(&app, err),
                }
                wait_interval(60);
            }
        });
    });
}
