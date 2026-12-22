use super::*;
use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use shinian::backup::{self, BackupConfig, BackupResult, SnapshotMeta};
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const DEBOUNCE_SECS: u64 = 60;
const POLL_SECS: u64 = 15;

#[derive(Clone, Debug, Default, Serialize)]
pub struct BackupStatus {
    pub running: bool,
    pub sync_state: String, // "idle" | "synced" | "dirty" | "remote_ahead" | "conflict" | "error"
    pub dirty_count: usize,
    pub pending_deltas: usize,
    pub last_checked_at: Option<String>,
    pub last_backup_at: Option<String>,
    pub last_snapshot_id: Option<String>,
    pub last_error: Option<String>,
    pub remote_newer: Option<SnapshotMeta>,
}

static STATUS: OnceLock<Mutex<BackupStatus>> = OnceLock::new();
static SIGNAL: WakeSignal = WakeSignal::new();

fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn status_lock() -> &'static Mutex<BackupStatus> {
    STATUS.get_or_init(|| {
        Mutex::new(BackupStatus {
            sync_state: "idle".into(),
            ..Default::default()
        })
    })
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
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "synced".into();
        st.dirty_count = 0;
        st.pending_deltas = 0;
        st.last_checked_at = Some(ts);
        st.last_backup_at = Some(res.snapshot.created_at.clone());
        st.last_snapshot_id = Some(res.snapshot.id.clone());
        st.last_error = None;
        st.remote_newer = None;
    });
}

pub fn mark_unchanged(app: &AppHandle) {
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "synced".into();
        st.dirty_count = 0;
        st.pending_deltas = 0;
        st.last_checked_at = Some(ts);
        st.last_error = None;
        st.remote_newer = None;
    });
}

pub fn mark_remote_ahead(app: &AppHandle, remote: SnapshotMeta, pending_deltas: usize) {
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "remote_ahead".into();
        st.pending_deltas = pending_deltas;
        st.last_checked_at = Some(ts);
        st.remote_newer = Some(remote);
    });
}

pub fn mark_conflict(app: &AppHandle, remote: SnapshotMeta, pending_deltas: usize) {
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "conflict".into();
        st.pending_deltas = pending_deltas;
        st.last_checked_at = Some(ts);
        st.remote_newer = Some(remote);
    });
}

pub fn mark_error(app: &AppHandle, err: String) {
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "error".into();
        st.last_error = Some(err);
    });
}

pub fn mark_restored(app: &AppHandle, snapshot_id: &str) {
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "synced".into();
        st.dirty_count = 0;
        st.pending_deltas = 0;
        st.last_checked_at = Some(ts);
        st.last_snapshot_id = Some(snapshot_id.to_owned());
        st.last_error = None;
        st.remote_newer = None;
    });
}

pub fn dismiss_remote_newer(app: &AppHandle) {
    update_status(app, |st| st.remote_newer = None);
}

fn update_dirty_hint(app: &AppHandle, dirty: bool, dirty_count: usize) {
    let mut changed = false;
    let st = {
        let mut guard = status_lock().lock().unwrap_or_else(|e| e.into_inner());
        if guard.dirty_count != dirty_count {
            guard.dirty_count = dirty_count;
            changed = true;
        }
        if dirty && matches!(guard.sync_state.as_str(), "idle" | "synced") {
            guard.sync_state = "dirty".into();
            changed = true;
        } else if !dirty && guard.sync_state == "dirty" {
            guard.sync_state = "synced".into();
            changed = true;
        }
        guard.clone()
    };
    if changed {
        let _ = app.emit_to("main", "backup_status", st);
    }
}

pub fn start(app: AppHandle) {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(move || {
            // Delay initial remote check slightly so startup remains instant
            std::thread::sleep(Duration::from_secs(5));
            let mut last_attempt: Option<Instant> = None;
            let mut last_dirty_count: usize = 0;
            let mut dirty_stable_since: Option<Instant> = None;

            loop {
                let c = app
                    .state::<Shared>()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .config
                    .clone();
                let cfg = BackupConfig::from_settings(&c);

                if !cfg.enabled || !cfg.is_configured() || c.library_id.is_empty() {
                    dirty_stable_since = None;
                    last_dirty_count = 0;
                    wait_interval(60);
                    continue;
                }

                // Lightweight local dirty check for debounced incremental push
                let (local_dirty, dirty_count) = match backup::local_change_summary(&c, &cfg) {
                    Ok((dirty, count, _)) => (dirty, count),
                    Err(_) => (false, 0),
                };
                update_dirty_hint(&app, local_dirty, dirty_count);

                if local_dirty {
                    if dirty_count != last_dirty_count || dirty_stable_since.is_none() {
                        last_dirty_count = dirty_count;
                        dirty_stable_since = Some(Instant::now());
                    }
                } else {
                    last_dirty_count = 0;
                    dirty_stable_since = None;
                }

                if cfg.interval_min == 0 && last_attempt.is_some() {
                    wait_interval(60);
                    continue;
                }

                let interval = Duration::from_secs((cfg.interval_min as u64).max(1) * 60);
                let scheduled_due = match last_attempt {
                    None => true,
                    Some(t) => t.elapsed() >= interval,
                };
                let cur_state = status().sync_state;
                let debounce_due = cfg.interval_min > 0
                    && local_dirty
                    && !matches!(cur_state.as_str(), "conflict" | "remote_ahead")
                    && dirty_stable_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(DEBOUNCE_SECS));

                if !scheduled_due && !debounce_due {
                    wait_interval(POLL_SECS);
                    continue;
                }

                // Atomically acquire the backup/restore running lock before executing
                if !try_start(&app) {
                    wait_interval(POLL_SECS);
                    continue;
                }
                last_attempt = Some(Instant::now());
                dirty_stable_since = None;
                match backup::run_backup(&c, &cfg, false, None) {
                    Ok(backup::BackupOutcome::Saved(res)) => mark_backed_up(&app, &res),
                    Ok(backup::BackupOutcome::RemoteAhead(remote, pending)) => {
                        mark_remote_ahead(&app, remote, pending)
                    }
                    Ok(backup::BackupOutcome::Conflict(remote, pending)) => {
                        mark_conflict(&app, remote, pending)
                    }
                    Ok(backup::BackupOutcome::Unchanged) => mark_unchanged(&app),
                    Err(err) => mark_error(&app, err),
                }
                wait_interval(POLL_SECS);
            }
        });
    });
}
