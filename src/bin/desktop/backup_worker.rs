use super::*;
use shinian::backup::{self, BackupConfig, BackupResult, SnapshotMeta};
use serde::Serialize;
use std::{
    sync::{Condvar, Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Default, Serialize)]
pub struct BackupStatus {
    pub running: bool,
    pub last_backup_at: Option<String>,
    pub last_snapshot_id: Option<String>,
    pub last_error: Option<String>,
    pub remote_newer: Option<SnapshotMeta>,
    #[serde(skip)]
    pub last_fingerprint: Option<String>,
}

static STATUS: OnceLock<Mutex<BackupStatus>> = OnceLock::new();
static SIGNAL: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();

fn status_lock() -> &'static Mutex<BackupStatus> {
    STATUS.get_or_init(|| Mutex::new(BackupStatus::default()))
}

fn signal() -> &'static (Mutex<bool>, Condvar) {
    SIGNAL.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

pub fn status() -> BackupStatus {
    status_lock().lock().unwrap().clone()
}

pub fn wake() {
    let (lock, cvar) = signal();
    if let Ok(mut pending) = lock.lock() {
        *pending = true;
        cvar.notify_one();
    }
}

fn wait_interval(secs: u64) {
    let (lock, cvar) = signal();
    if let Ok(mut pending) = lock.lock() {
        if !*pending {
            let (guard, _) = cvar
                .wait_timeout(pending, Duration::from_secs(secs))
                .unwrap_or_else(|e| e.into_inner());
            pending = guard;
        }
        *pending = false;
    }
}

fn emit_status(app: &AppHandle) {
    let st = status();
    let _ = app.emit_to("main", "backup_status", st);
}

pub fn set_running(app: &AppHandle, running: bool) {
    {
        let mut st = status_lock().lock().unwrap();
        st.running = running;
        if running {
            st.last_error = None;
        }
    }
    emit_status(app);
}

pub fn mark_backed_up(app: &AppHandle, res: &BackupResult) {
    {
        let mut st = status_lock().lock().unwrap();
        st.running = false;
        st.last_backup_at = Some(res.snapshot.created_at.clone());
        st.last_snapshot_id = Some(res.snapshot.id.clone());
        st.last_fingerprint = Some(res.fingerprint.clone());
        st.last_error = None;
        st.remote_newer = None;
    }
    emit_status(app);
}

pub fn mark_error(app: &AppHandle, err: String) {
    {
        let mut st = status_lock().lock().unwrap();
        st.running = false;
        st.last_error = Some(err);
    }
    emit_status(app);
}

pub fn mark_restored(app: &AppHandle, snapshot_id: &str, fingerprint: Option<String>) {
    {
        let mut st = status_lock().lock().unwrap();
        st.running = false;
        st.last_snapshot_id = Some(snapshot_id.to_owned());
        if let Some(fp) = fingerprint {
            st.last_fingerprint = Some(fp);
        }
        st.last_error = None;
        st.remote_newer = None;
    }
    emit_status(app);
}

pub fn dismiss_remote_newer(app: &AppHandle) {
    {
        let mut st = status_lock().lock().unwrap();
        st.remote_newer = None;
    }
    emit_status(app);
}

fn check_remote_newer(app: &AppHandle, c: &Settings, cfg: &BackupConfig) {
    let Ok(manifest) = backup::list_snapshots(cfg) else {
        return;
    };
    let Some(latest) = manifest.snapshots.first() else {
        return;
    };
    let local_latest_updated: String = c
        .open()
        .ok()
        .and_then(|db| {
            db.query_row(
                "SELECT COALESCE(MAX(updated_at), '') FROM item",
                [],
                |r| r.get::<_, String>(0),
            )
            .ok()
        })
        .unwrap_or_default();
    let local_device = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Windows".into());
    let from_other_device = !latest.device.is_empty() && latest.device != local_device;
    let newer_than_local =
        local_latest_updated.is_empty() || latest.created_at > local_latest_updated;
    if from_other_device && newer_than_local {
        {
            let mut st = status_lock().lock().unwrap();
            st.remote_newer = Some(latest.clone());
        }
        emit_status(app);
    }
}

pub fn start(app: AppHandle) {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(move || {
            // Delay initial remote check slightly so startup remains instant
            std::thread::sleep(Duration::from_secs(5));
            let mut checked_remote = false;
            let mut last_attempt: Option<Instant> = None;

            loop {
                let c = app.state::<Shared>().lock().unwrap().config.clone();
                let cfg = BackupConfig::from_settings(&c);

                if !checked_remote && cfg.enabled && cfg.is_configured() {
                    checked_remote = true;
                    check_remote_newer(&app, &c, &cfg);
                }

                if !cfg.enabled || cfg.interval_min == 0 || !cfg.is_configured() || c.library_id.is_empty() {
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

                // Skip if a manual backup/restore is already running
                if status().running {
                    wait_interval(30);
                    continue;
                }

                // Check if local DB changed since last successful backup
                let current_fp = c
                    .open()
                    .ok()
                    .and_then(|db| backup::db_fingerprint(&db).ok());
                if let (Some(cur), Some(prev)) = (&current_fp, status().last_fingerprint.as_ref()) {
                    if cur == prev {
                        last_attempt = Some(Instant::now());
                        wait_interval(60);
                        continue;
                    }
                }

                // If remote has a newer snapshot from another device, do not overwrite automatically
                if status().remote_newer.is_some() {
                    last_attempt = Some(Instant::now());
                    wait_interval(60);
                    continue;
                }

                last_attempt = Some(Instant::now());
                set_running(&app, true);
                match backup::run_backup(&c, &cfg) {
                    Ok(res) => mark_backed_up(&app, &res),
                    Err(err) => mark_error(&app, err),
                }
                wait_interval(60);
            }
        });
    });
}
