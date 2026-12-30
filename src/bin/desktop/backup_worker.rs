use super::*;
use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use shinian::backup::{self, BackupConfig, BackupResult, SnapshotMeta};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    time::{Duration, Instant, SystemTime},
};

const DEBOUNCE_SECS: u64 = 10;
const MAX_DIRTY_WAIT_SECS: u64 = 60;
const FOCUS_COOLDOWN_SECS: u64 = 45;
const ERROR_RETRY_BASE_SECS: u64 = 30;
const IDLE_CHECK_SECS: u64 = 60;
const BUSY_POLL_SECS: u64 = 5;

#[derive(Clone, Debug, Default, Serialize)]
pub struct BackupStatus {
    pub last_pull: Option<PullReport>,
    pub running: bool,
    pub history: Vec<(String, String)>,
    pub sync_state: String, // "idle" | "synced" | "dirty" | "remote_ahead" | "conflict" | "error"
    pub dirty_count: usize,
    pub pending_deltas: usize,
    pub pending_changes: usize,
    pub last_checked_at: Option<String>,
    pub last_backup_at: Option<String>,
    pub last_snapshot_id: Option<String>,
    pub last_error: Option<String>,
    pub remote_newer: Option<SnapshotMeta>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PullReport {
    at: String,
    automatic: bool,
    incremental: bool,
    summary: backup::PullSummary,
}

static STATUS: OnceLock<Mutex<BackupStatus>> = OnceLock::new();
static SIGNAL: WakeSignal = WakeSignal::new();
static LOCAL_WRITE_SEQ: AtomicU64 = AtomicU64::new(1);
static STATE_EPOCH: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Copy)]
enum Activity {
    Focus,
    Input,
}

static ACTIVITY: Mutex<Option<(Activity, Instant)>> = Mutex::new(None);

fn probe_due(activity: Option<Activity>, elapsed: Option<Duration>, interval: Duration) -> bool {
    let cooldown = match activity {
        None => return false,
        Some(Activity::Focus) => Duration::from_secs(FOCUS_COOLDOWN_SECS),
        Some(Activity::Input) => interval,
    };
    elapsed.is_none_or(|age| age >= cooldown)
}

pub enum QuickPull {
    Applied(backup::PullResult),
    LocalOnly,
    Conflict(SnapshotMeta, usize),
    Full(SnapshotMeta, usize),
}

// The main-window shortcut must never replace a library or push local changes.
pub fn quick_pull(c: &Settings, cfg: &BackupConfig) -> std::result::Result<QuickPull, String> {
    let (dirty, _, head, _, remote_outcome) = backup::probe_remote(c, cfg)?;
    if dirty || head.is_empty() {
        return match remote_outcome {
            backup::BackupOutcome::Conflict(remote, n) => Ok(QuickPull::Conflict(remote, n)),
            backup::BackupOutcome::RemoteAhead(remote, n) if dirty => {
                Ok(QuickPull::Conflict(remote, n))
            }
            backup::BackupOutcome::RemoteAhead(remote, n) => Ok(QuickPull::Full(remote, n)),
            _ if dirty => Ok(QuickPull::LocalOnly),
            _ => Err("云端暂无备份，请先上传".into()),
        };
    }
    match backup::pull_incremental(c, cfg) {
        Ok(result) => Ok(QuickPull::Applied(result)),
        Err(e) if e.starts_with("需要全量恢复") => match remote_outcome {
            backup::BackupOutcome::RemoteAhead(remote, n) => Ok(QuickPull::Full(remote, n)),
            _ => match backup::probe_remote(c, cfg)?.4 {
                backup::BackupOutcome::RemoteAhead(remote, n) => Ok(QuickPull::Full(remote, n)),
                _ => Err(e),
            },
        },
        Err(e) => Err(e),
    }
}

type FileMetaStamp = Option<(u64, Option<SystemTime>)>;
type DbStamp = (PathBuf, FileMetaStamp, FileMetaStamp);

fn file_stamp(p: &Path) -> FileMetaStamp {
    std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()))
}

fn db_file_stamp(library_dir: &Path) -> DbStamp {
    (
        library_dir.to_path_buf(),
        file_stamp(&library_dir.join("items.db")),
        file_stamp(&library_dir.join("items.db-wal")),
    )
}

fn secs_until(since: Instant, target: Duration) -> u64 {
    match target.checked_sub(since.elapsed()) {
        Some(rem) if !rem.is_zero() => rem
            .as_secs()
            .saturating_add(u64::from(rem.subsec_nanos() > 0))
            .max(1),
        _ => 0,
    }
}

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
    STATE_EPOCH.fetch_add(1, Ordering::Relaxed);
    SIGNAL.wake();
}

pub fn notify_local_write() {
    LOCAL_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    SIGNAL.wake();
}

pub fn notify_focus() {
    *ACTIVITY.lock().unwrap_or_else(|e| e.into_inner()) = Some((Activity::Focus, Instant::now()));
    SIGNAL.wake();
}

pub fn notify_input() {
    let mut pending = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner());
    if !matches!(*pending, Some((Activity::Focus, at)) if at.elapsed().as_secs() < 10) {
        *pending = Some((Activity::Input, Instant::now()));
    }
    SIGNAL.wake();
}

fn wait_interval(secs: u64) {
    SIGNAL.wait(secs);
}

fn record(st: &mut BackupStatus, text: String) {
    st.history.insert(0,(now_iso(),text));
    st.history.truncate(20);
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
    STATE_EPOCH.fetch_add(1, Ordering::Relaxed);
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "synced".into();
        st.dirty_count = 0;
        st.pending_deltas = 0;
        st.pending_changes = 0;
        st.last_checked_at = Some(ts);
        st.last_backup_at = Some(res.snapshot.created_at.clone());
        let mode = if res.incremental { "增量备份" } else { "全量备份" };
        let warning = if res.cleanup_failed > 0 { format!(" · {} 个过期文件清理失败", res.cleanup_failed) } else { String::new() };
        record(st, format!("{mode}成功 · 上传 {} 个附件块 · {} ms{warning}", res.uploaded_blobs, res.ms));
        st.last_snapshot_id = Some(res.snapshot.id.clone());
        st.last_error = None;
        st.remote_newer = None;
    });
}

fn finish_clean_remote(app: &AppHandle, dirty_count: usize) {
    STATE_EPOCH.fetch_add(1, Ordering::Relaxed);
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = if dirty_count > 0 { "dirty" } else { "synced" }.into();
        st.dirty_count = dirty_count;
        st.pending_deltas = 0;
        st.pending_changes = 0;
        st.last_checked_at = Some(ts);
        st.last_error = None;
        st.remote_newer = None;
    });
}

pub fn mark_unchanged(app: &AppHandle) {
    finish_clean_remote(app, 0);
}

pub fn mark_remote_ahead(app: &AppHandle, remote: SnapshotMeta, pending_deltas: usize) {
    STATE_EPOCH.fetch_add(1, Ordering::Relaxed);
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "remote_ahead".into();
        st.dirty_count = 0;
        st.pending_deltas = pending_deltas;
        st.pending_changes = remote.pending_changes.max(pending_deltas);
        st.last_checked_at = Some(ts);
        st.remote_newer = Some(remote);
    });
}

pub fn mark_conflict(app: &AppHandle, remote: SnapshotMeta, pending_deltas: usize) {
    STATE_EPOCH.fetch_add(1, Ordering::Relaxed);
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "conflict".into();
        st.dirty_count = st.dirty_count.max(1);
        st.pending_deltas = pending_deltas;
        st.pending_changes = remote.pending_changes.max(pending_deltas);
        st.last_checked_at = Some(ts);
        st.remote_newer = Some(remote);
    });
}

pub fn mark_error(app: &AppHandle, err: String) {
    STATE_EPOCH.fetch_add(1, Ordering::Relaxed);
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "error".into();
        record(st, format!("操作失败 · {err}"));
        st.last_error = Some(err);
    });
}

pub fn mark_dirty(app: &AppHandle, dirty_count: usize) {
    finish_clean_remote(app, dirty_count.max(1));
}

pub fn apply_compare_result(
    app: &AppHandle,
    dirty: bool,
    dirty_count: usize,
    remote_changes: usize,
    remote_deltas: usize,
) {
    let ts = now_iso();
    let st = {
        let mut guard = status_lock().lock().unwrap_or_else(|e| e.into_inner());
        if guard.running {
            return;
        }
        STATE_EPOCH.fetch_add(1, Ordering::Relaxed);
        guard.dirty_count = if dirty { dirty_count.max(1) } else { 0 };
        guard.pending_deltas = remote_deltas;
        guard.pending_changes = remote_changes;
        guard.last_checked_at = Some(ts);
        guard.last_error = None;
        if remote_changes > 0 || remote_deltas > 0 {
            guard.sync_state = if dirty { "conflict" } else { "remote_ahead" }.into();
        } else if dirty {
            guard.sync_state = "dirty".into();
            guard.remote_newer = None;
        } else {
            guard.sync_state = "synced".into();
            guard.remote_newer = None;
        }
        guard.clone()
    };
    let _ = app.emit_to("main", "backup_status", st);
}

pub fn mark_pending(app: &AppHandle) {
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "dirty".into();
        st.dirty_count = st.dirty_count.max(1);
        st.remote_newer = None;
        st.pending_deltas = 0;
        st.pending_changes = 0;
        st.last_error = None;
    });
    wake();
}

pub fn mark_restored(app: &AppHandle, snapshot_id: &str) {
    finish_restore(app, snapshot_id, None);
}

pub fn mark_pulled(app: &AppHandle, result: &backup::PullResult, automatic: bool) {
    finish_restore(app, &result.head_id, Some(PullReport {
        at: now_iso(), automatic, incremental: result.incremental, summary: result.summary.clone(),
    }));
}

fn finish_restore(app: &AppHandle, snapshot_id: &str, report: Option<PullReport>) {
    STATE_EPOCH.fetch_add(1, Ordering::Relaxed);
    let ts = now_iso();
    update_status(app, |st| {
        st.running = false;
        st.sync_state = "synced".into();
        st.dirty_count = 0;
        st.pending_deltas = 0;
        st.pending_changes = 0;
        st.last_checked_at = Some(ts);
        if let Some(report) = report {
            let s = &report.summary;
            let mode = if report.automatic { "自动拉取" } else { "手动拉取" };
            record(st, format!("{mode} · 新增 {} · 更新 {} · 删除 {}", s.added, s.updated, s.deleted));
            st.last_pull = Some(report);
        } else {
            record(st, "已应用云端版本".into());
            st.last_pull = None;
        }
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
        } else if dirty && guard.sync_state == "remote_ahead" {
            guard.sync_state = "conflict".into();
            changed = true;
        } else if !dirty && guard.sync_state == "dirty" {
            guard.sync_state = "synced".into();
            changed = true;
        } else if !dirty && guard.sync_state == "conflict" && guard.pending_deltas > 0 {
            guard.sync_state = "remote_ahead".into();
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
            std::thread::sleep(Duration::from_secs(2));
            let mut last_remote_probe: Option<Instant> = None;
            let mut last_schedule = None;
            let mut last_revision = None;
            let mut dirty_first_since: Option<Instant> = None;
            let mut dirty_last_edit: Option<Instant> = None;
            let mut consecutive_errors: u32 = 0;
            let mut last_error_at: Option<Instant> = None;

            let mut observed_write_seq: u64 = 0;
            let mut observed_state_epoch: u64 = 0;
            let mut observed_db_stamp: Option<DbStamp> = None;
            let mut cached_dirty = (false, 0usize, 0i64);

            loop {
                let c = app
                    .state::<Shared>()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .config
                    .clone();
                let cfg = BackupConfig::from_settings(&c);
                let fp = backup::remote_fingerprint(&cfg);

                let schedule = (c.path.clone(), cfg.enabled, cfg.interval_min, cfg.auto_pull, fp.clone());
                if last_schedule.as_ref() != Some(&schedule) {
                    last_remote_probe = None;
                    consecutive_errors = 0;
                    last_error_at = None;
                    observed_db_stamp = None;
                    last_schedule = Some(schedule);
                }
                if !cfg.is_configured() || c.library_id.is_empty() {
                    dirty_first_since = None;
                    dirty_last_edit = None;
                    last_revision = None;
                    ACTIVITY.lock().unwrap_or_else(|e| e.into_inner()).take();
                    wait_interval(IDLE_CHECK_SECS);
                    continue;
                }

                if status().running {
                    wait_interval(BUSY_POLL_SECS);
                    continue;
                }

                // Zero-IO idle guard: only open SQLite when in-process writes, state changes,
                // or external CLI/MCP WAL file metadata changes actually occurred.
                let cur_write_seq = LOCAL_WRITE_SEQ.load(Ordering::Relaxed);
                let cur_state_epoch = STATE_EPOCH.load(Ordering::Relaxed);
                let cur_db_stamp = db_file_stamp(&c.path);
                let need_db_summary = cur_write_seq != observed_write_seq
                    || cur_state_epoch != observed_state_epoch
                    || observed_db_stamp.as_ref() != Some(&cur_db_stamp);

                if need_db_summary {
                    match backup::local_change_summary(&c, &cfg) {
                        Ok((dirty, count, _, rev)) => {
                            cached_dirty = (dirty, count, rev);
                            observed_write_seq = cur_write_seq;
                            observed_state_epoch = cur_state_epoch;
                            observed_db_stamp = Some(db_file_stamp(&c.path));
                        }
                        Err(err) => {
                            if try_start(&app) {
                                mark_error(&app, err);
                            }
                            wait_interval(BUSY_POLL_SECS);
                            continue;
                        }
                    }
                }
                let (local_dirty, dirty_count, rev) = cached_dirty;
                update_dirty_hint(&app, local_dirty, dirty_count);

                if local_dirty {
                    let now = Instant::now();
                    if dirty_first_since.is_none() {
                        dirty_first_since = Some(now);
                    }
                    if last_revision != Some(rev) || dirty_last_edit.is_none() {
                        last_revision = Some(rev);
                        dirty_last_edit = Some(now);
                    }
                } else {
                    last_revision = None;
                    dirty_first_since = None;
                    dirty_last_edit = None;
                }

                let activity = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner()).take()
                    .filter(|(_, at)| at.elapsed() < Duration::from_secs(10))
                    .map(|(kind, _)| kind);

                let auto_sync = cfg.enabled && cfg.interval_min > 0;
                let cur_state = status().sync_state;
                let probe_interval = Duration::from_secs(
                    u64::from(if cfg.interval_min > 0 { cfg.interval_min } else { 5 }) * 60,
                );
                let backoff_target = Duration::from_secs(
                    (ERROR_RETRY_BASE_SECS << consecutive_errors.min(5))
                        .min(probe_interval.as_secs()),
                );
                let backoff_rem = last_error_at
                    .map(|t| secs_until(t, backoff_target))
                    .unwrap_or(0);
                let debounce_eligible = auto_sync && local_dirty && cur_state != "conflict";

                let quiet_rem = dirty_last_edit
                    .map(|t| secs_until(t, Duration::from_secs(DEBOUNCE_SECS)))
                    .unwrap_or(DEBOUNCE_SECS);
                let max_wait_rem = dirty_first_since
                    .map(|t| secs_until(t, Duration::from_secs(MAX_DIRTY_WAIT_SECS)))
                    .unwrap_or(MAX_DIRTY_WAIT_SECS);
                let debounce_due =
                    debounce_eligible && backoff_rem == 0 && (quiet_rem == 0 || max_wait_rem == 0);
                let initial_probe = last_remote_probe.is_none();
                let probe = !debounce_due
                    && backoff_rem == 0
                    && (initial_probe
                        || probe_due(
                            activity,
                            last_remote_probe.map(|t| t.elapsed()),
                            probe_interval,
                        ));

                if !debounce_due && !probe {
                    // A timer can discover external writes, but never initiates a clean remote check.
                    let mut next_wait = IDLE_CHECK_SECS;
                    if debounce_eligible {
                        let edit_wait = quiet_rem.min(max_wait_rem).max(backoff_rem).max(1);
                        next_wait = next_wait.min(edit_wait);
                    }
                    wait_interval(next_wait);
                    continue;
                }

                // Atomically acquire the backup/restore running lock before executing
                if !try_start(&app) {
                    wait_interval(BUSY_POLL_SECS);
                    continue;
                }
                last_remote_probe = Some(Instant::now());
                dirty_first_since = None;
                dirty_last_edit = None;
                observed_db_stamp = None;

                let outcome = if debounce_due {
                    backup::run_backup(&c, &cfg, false, None)
                } else {
                    backup::probe_remote(&c, &cfg).map(|(dirty, count, _, rev, out)| {
                        cached_dirty = (dirty, count, rev);
                        update_dirty_hint(&app, dirty, count);
                        out
                    })
                };
                match outcome {
                    Ok(backup::BackupOutcome::Saved(res)) => {
                        consecutive_errors = 0;
                        last_error_at = None;
                        mark_backed_up(&app, &res);
                    }
                    Ok(backup::BackupOutcome::RemoteAhead(remote, pending)) => {
                        consecutive_errors = 0;
                        last_error_at = None;
                        let can_pull = probe && c.backup_auto_pull && {
                            let shared = app.state::<Shared>();
                            let state = shared.lock().unwrap_or_else(|e| e.into_inner());
                            !state.draft && state.failed.is_empty() && state.config.path == c.path
                                && state.config.backup_enabled && state.config.backup_auto_pull
                                && state.config.backup_interval_min > 0
                                && backup::remote_fingerprint(&BackupConfig::from_settings(&state.config))
                                    == fp
                        };
                        if can_pull {
                            match backup::pull_incremental(&c, &cfg) {
                                Ok(r) => {
                                    super::invalidate_db(&app);
                                    mark_pulled(&app, &r, true);
                                    let _ = app.emit_to("main", "refresh", ());
                                }
                                Err(e) if e.starts_with("需要全量恢复") => {
                                    mark_remote_ahead(&app, remote, pending)
                                }
                                Err(e) => {
                                    consecutive_errors = consecutive_errors.saturating_add(1);
                                    last_error_at = Some(Instant::now());
                                    mark_error(&app, e);
                                }
                            }
                        } else {
                            mark_remote_ahead(&app, remote, pending);
                        }
                    }
                    Ok(backup::BackupOutcome::Conflict(remote, pending)) => {
                        consecutive_errors = 0;
                        last_error_at = None;
                        mark_conflict(&app, remote, pending);
                    }
                    Ok(backup::BackupOutcome::Unchanged) => {
                        consecutive_errors = 0;
                        last_error_at = None;
                        if !debounce_due && cached_dirty.0 {
                            mark_dirty(&app, cached_dirty.1);
                        } else {
                            mark_unchanged(&app);
                        }
                    }
                    Err(err) => {
                        consecutive_errors = consecutive_errors.saturating_add(1);
                        last_error_at = Some(Instant::now());
                        mark_error(&app, err);
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_never_pushes_or_overwrites_and_detects_conflict() {
        let root = std::env::temp_dir().join(format!("shinian-shortcut-{}", uuid::Uuid::new_v4()));
        let a = Settings::default().select(root.join("a"), "create").unwrap();
        let mut b = Settings::default().select(root.join("b"), "create").unwrap();
        let cfg = BackupConfig {
            backend: "local".into(),
            local_dir: root.join("remote").to_string_lossy().into_owned(),
            ..Default::default()
        };
        let edit = |c: &Settings, id: &str| {
            c.open().unwrap().execute("INSERT INTO tag(id,name) VALUES(?1,?1)", [id]).unwrap();
        };
        edit(&a, "first");
        assert!(matches!(quick_pull(&a, &cfg).unwrap(), QuickPull::LocalOnly));
        assert!(!root.join("remote/manifest.json").exists());
        backup::run_backup(&a, &cfg, true, None).unwrap();
        assert!(matches!(quick_pull(&b, &cfg).unwrap(), QuickPull::Full(..)));
        assert_eq!(b.open().unwrap().query_row("SELECT COUNT(*) FROM tag", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        b.library_id = backup::restore_snapshot(&b, &cfg, None).unwrap().library_id;
        edit(&a, "second");
        backup::run_backup(&a, &cfg, true, None).unwrap();
        assert!(matches!(quick_pull(&b, &cfg).unwrap(), QuickPull::Applied(r) if r.applied_deltas == 1));
        edit(&b, "local");
        edit(&a, "third");
        backup::run_backup(&a, &cfg, true, None).unwrap();
        assert!(matches!(quick_pull(&b, &cfg).unwrap(), QuickPull::Conflict(..)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn idle_never_probes_and_interaction_respects_cooldowns() {
        let interval = Duration::from_secs(300);
        assert!(!probe_due(None, None, interval));
        assert!(!probe_due(None, Some(interval * 3), interval));
        assert!(probe_due(Some(Activity::Input), None, interval));
        assert!(!probe_due(Some(Activity::Input), Some(interval / 2), interval));
        assert!(probe_due(Some(Activity::Input), Some(interval), interval));
        assert!(!probe_due(Some(Activity::Focus), Some(Duration::from_secs(44)), interval));
        assert!(probe_due(Some(Activity::Focus), Some(Duration::from_secs(45)), interval));
    }
}
