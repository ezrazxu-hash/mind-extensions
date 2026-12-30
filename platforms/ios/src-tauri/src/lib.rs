use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use serde_json::{json, Value};
use shinian::{
    all_sources, all_types, archive, backup, bulk_action, capture, change, clear_inbox,
    discovery_page, get, image_bytes, inbox_sources, journal,
    library::{CachedDb, Settings},
    list, llm, merge, organize, projects, quick_save, record_use, related_items, reports, sources,
    sync_search_bigrams, today, uuid, versions, Result, INVALID,
};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, OnceLock,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};

struct WakeSignal(OnceLock<(Mutex<bool>, Condvar)>);
impl WakeSignal {
    const fn new() -> Self {
        Self(OnceLock::new())
    }
    fn inner(&self) -> &(Mutex<bool>, Condvar) {
        self.0.get_or_init(|| (Mutex::new(false), Condvar::new()))
    }
    fn wake(&self) {
        let (lock, cvar) = self.inner();
        if let Ok(mut pending) = lock.lock() {
            *pending = true;
            cvar.notify_one();
        }
    }
    fn wait(&self, secs: u64) {
        let (lock, cvar) = self.inner();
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
}

static LLM_WAKE: WakeSignal = WakeSignal::new();
static BACKUP_RUNNING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Default, Serialize)]
struct MobileBackupStatus {
    running: bool,
    sync_state: String,
    dirty_count: usize,
    pending_deltas: usize,
    pending_changes: usize,
    last_checked_at: Option<String>,
    last_backup_at: Option<String>,
    last_snapshot_id: Option<String>,
    last_error: Option<String>,
}

#[derive(Default)]
struct MobileState {
    config: Settings,
    backup_status: MobileBackupStatus,
}

type SharedState = Mutex<MobileState>;
struct WritePool(Mutex<CachedDb>);
struct ReadPool(Mutex<CachedDb>);

fn invalidate_pools(app: &AppHandle) {
    app.state::<WritePool>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .invalidate();
    app.state::<ReadPool>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .invalidate();
}

fn with_db<T>(
    app: &AppHandle,
    c: &Settings,
    f: impl FnOnce(&mut rusqlite::Connection) -> Result<T>,
) -> Result<T> {
    let pool = app.state::<WritePool>();
    let mut guard = pool.0.lock().unwrap_or_else(|e| e.into_inner());
    let db = guard.open(c)?;
    let before = db.total_changes();
    let res = f(db);
    let wrote = res.is_ok() && db.total_changes() != before;
    if wrote {
        let _ = sync_search_bigrams(db);
    }
    if matches!(res, Err("READ_FAILED" | "WRITE_FAILED" | "LIBRARY_UNAVAILABLE")) {
        guard.invalidate();
    }
    res
}

fn with_db_read<T>(
    app: &AppHandle,
    c: &Settings,
    f: impl FnOnce(&rusqlite::Connection) -> Result<T>,
) -> Result<T> {
    let pool = app.state::<ReadPool>();
    let mut guard = pool.0.lock().unwrap_or_else(|e| e.into_inner());
    let db = guard.open_reader(c)?;
    let res = f(db);
    if matches!(res, Err("READ_FAILED" | "LIBRARY_UNAVAILABLE")) {
        guard.invalidate();
    }
    res
}

async fn run_blocking<T: Send + 'static>(
    err: &'static str,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| err)
}

fn get_item_with_image(db: &rusqlite::Connection, id: &str, trash: bool) -> Result<Value> {
    let mut item = get(db, id, trash)?;
    if item["type"] == "日记" && item["journal_day"].is_string() {
        item["journal_entries"] =
            json!(journal::entries(item["content"].as_str().unwrap_or_default()));
    }
    if item["format"] == "image" {
        if let Ok(bytes) = image_bytes(db, id) {
            item["png"] = json!(STANDARD.encode(bytes));
        }
    }
    Ok(item)
}

fn str_array(v: &Value, skip_blank: bool) -> Vec<String> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str())
                .filter(|s| !skip_blank || !s.trim().is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn backup_cfg_from_data(data: &Value, c: &Settings) -> backup::BackupConfig {
    let mut cfg = backup::BackupConfig::from_settings(c);
    if let Some(obj) = data.as_object() {
        macro_rules! set_str {
            ($($k:literal => $f:ident),* $(,)?) => {
                $(if let Some(v) = obj.get($k).and_then(Value::as_str) { cfg.$f = v.to_owned(); })*
            };
        }
        set_str!(
            "sync_title" => sync_title,
            "backup_backend" => backend,
            "backup_local_dir" => local_dir,
            "backup_s3_endpoint" => s3_endpoint,
            "backup_s3_region" => s3_region,
            "backup_s3_bucket" => s3_bucket,
            "backup_s3_prefix" => s3_prefix,
            "backup_s3_access_key" => s3_access_key,
            "backup_s3_secret_key" => s3_secret_key,
            "backup_password" => password,
        );
        if let Some(v) = obj.get("backup_auto_pull").and_then(Value::as_bool) {
            cfg.auto_pull = v;
        }
        if let Some(v) = obj.get("backup_on_exit").and_then(Value::as_bool) {
            cfg.on_exit = v;
        }
        if let Some(v) = obj.get("backup_enabled").and_then(Value::as_bool) {
            cfg.enabled = v;
        }
        if let Some(v) = obj.get("backup_s3_path_style").and_then(Value::as_bool) {
            cfg.s3_path_style = v;
        }
        if let Some(v) = obj.get("backup_interval_min").and_then(Value::as_u64) {
            cfg.interval_min = v as u32;
        }
        if let Some(v) = obj.get("backup_keep").and_then(Value::as_u64) {
            cfg.keep = (v as u32).max(1);
        }
    }
    cfg
}

fn push_bark(raw_url: &str, group: &str, title: &str, body: &str) -> Result<()> {
    let trimmed = raw_url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or("BARK_INVALID_URL")?;
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("BARK_INVALID_URL");
    }
    let scheme_len = trimmed.len() - rest.len();
    let (base, query) = match trimmed.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (trimmed, None),
    };
    let mut base = base.trim_end_matches('/').to_owned();
    if let Some(stripped) = base.strip_suffix("/title/body") {
        base = stripped.to_owned();
    }
    let after_scheme = &base[scheme_len..];
    let Some((host, path)) = after_scheme.split_once('/') else {
        return Err("BARK_INVALID_URL");
    };
    if host.is_empty() || path.trim_matches('/').is_empty() {
        return Err("BARK_INVALID_URL");
    }
    let endpoint = match query {
        Some(q) if !q.is_empty() => format!("{base}?{q}"),
        _ => base,
    };
    let tls = native_tls::TlsConnector::new().map_err(|_| "BARK_FAILED")?;
    let agent = ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(10))
        .timeout_write(Duration::from_secs(10))
        .build();
    let mut payload = json!({ "title": title, "body": body });
    if !group.trim().is_empty() {
        payload["group"] = json!(group.trim());
    }
    match agent
        .post(&endpoint)
        .set("Content-Type", "application/json; charset=utf-8")
        .send_string(&payload.to_string())
    {
        Ok(resp) if (200..300).contains(&resp.status()) => Ok(()),
        _ => Err("BARK_FAILED"),
    }
}

fn start_llm_worker(app: AppHandle) {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(move || {
            let mut recovered = false;
            let mut worker_db = CachedDb::default();
            loop {
                let c = app
                    .state::<SharedState>()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .config
                    .clone();
                if !recovered {
                    if let Ok(db) = worker_db.open(&c) {
                        if llm::reset_stale_running(db).is_ok() {
                            recovered = true;
                        }
                    }
                }
                if !c.llm_enabled {
                    LLM_WAKE.wait(5);
                    continue;
                }
                let Ok(endpoint) = c.llm_endpoint() else {
                    LLM_WAKE.wait(5);
                    continue;
                };
                let job = worker_db
                    .open(&c)
                    .and_then(|db| {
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
                    LLM_WAKE.wait(5);
                    continue;
                };
                if job.kind == "journal_summary" {
                    let res = (|| -> std::result::Result<bool, String> {
                        let id = job.item_id.as_deref().ok_or(INVALID)?;
                        let item = worker_db
                            .open(&c)
                            .and_then(|db| get(db, id, false))
                            .map_err(String::from)?;
                        if item["type"] != "日记"
                            || item["journal_day"].is_null()
                            || !item["summary"].is_null()
                        {
                            return Ok(false);
                        }
                        let content = item["content"].as_str().ok_or(INVALID)?;
                        let summary = llm::generate_journal_summary(&endpoint, content)?;
                        worker_db
                            .open(&c)
                            .and_then(|db| journal::apply_summary(db, id, content, &summary))
                            .map_err(String::from)
                    })();
                    if let Ok(db) = worker_db.open(&c) {
                        let _ = match &res {
                            Ok(_) => llm::complete_job(db, &job.id),
                            Err(msg) => llm::fail_job(db, &job.id, job.attempts, msg),
                        };
                    }
                    if matches!(res, Ok(true)) {
                        let _ = app.emit("refresh", ());
                    }
                } else if job.kind == "auto_title" {
                    let res = llm::auto::run(&c, &endpoint, &job);
                    if let Ok(db) = worker_db.open(&c) {
                        let _ = match &res {
                            Ok(_) => llm::complete_job(db, &job.id),
                            Err(msg) => llm::fail_job(db, &job.id, job.attempts, msg),
                        };
                    }
                    let _ = app.emit("refresh", ());
                } else if let Ok(db) = worker_db.open(&c) {
                    let _ = llm::complete_job(db, &job.id);
                }
            }
        });
    });
}

fn ensure_mobile_library(mut config: Settings) -> Settings {
    let default_lib = shinian::library::home_dir().join("Library");
    if config.path.as_os_str().is_empty() {
        config.path = default_lib.clone();
    }
    let db_file = config.path.join("items.db");
    if config.library_id.is_empty() || !db_file.exists() {
        let target_dir = if db_file.exists() {
            config.path.clone()
        } else {
            default_lib
        };
        let mode = if target_dir.join("items.db").exists() {
            "open"
        } else {
            let _ = fs::create_dir_all(&target_dir);
            "create"
        };
        if let Ok(initialized) = config.select(target_dir, mode) {
            let _ = initialized.save();
            config = initialized;
        }
    }
    config
}

fn info_json(cfg: &Settings, ready: bool) -> Value {
    let db_path = cfg.path.join("items.db");
    let db_bytes = fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
    json!({
        "config": cfg,
        "ready": ready,
        "cli": Value::Null,
        "warning": "",
        "failed": [],
        "draft": false,
        "db_bytes": db_bytes
    })
}

#[tauri::command]
async fn call(app: AppHandle, op: String, mut data: Value) -> Result<Value> {
    let state = app.state::<SharedState>();

    if matches!(op.as_str(), "today" | "discovery_page" | "related") {
        let cfg = state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config
            .clone();
        return run_blocking("READ_FAILED", move || {
            let db = cfg.open_reader()?;
            match op.as_str() {
                "today" => today(&db),
                "discovery_page" => discovery_page(
                    &db,
                    data["kind"].as_str().ok_or(INVALID)?,
                    data["offset"]
                        .as_u64()
                        .unwrap_or(0)
                        .try_into()
                        .map_err(|_| INVALID)?,
                ),
                _ => related_items(
                    &db,
                    data["id"].as_str().ok_or(INVALID)?,
                    data["limit"].as_u64().unwrap_or(3).min(10) as usize,
                ),
            }
        })
        .await?;
    }

    if matches!(
        op.as_str(),
        "backup_test"
            | "backup_verify"
            | "backup_list"
            | "backup_now"
            | "backup_pull_latest"
            | "backup_compare"
            | "backup_analyze_merge"
            | "backup_resolve_merge"
            | "backup_restore"
    ) {
        let (settings_copy, cfg) = {
            let s = state.lock().unwrap_or_else(|e| e.into_inner());
            (s.config.clone(), backup_cfg_from_data(&data, &s.config))
        };
        match op.as_str() {
            "backup_test" => {
                let res =
                    run_blocking("BACKUP_FAILED", move || backup::test_connection(&cfg)).await?;
                return Ok(serde_json::to_value(res).unwrap_or(Value::Null));
            }
            "backup_verify" => {
                let res = run_blocking("BACKUP_FAILED", move || {
                    backup::verify_latest(&settings_copy, &cfg)
                })
                .await?;
                return match res {
                    Ok(result) => Ok(json!({ "ok": true, "result": result })),
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "backup_list" => {
                let res = run_blocking("BACKUP_FAILED", move || {
                    backup::list_snapshots(&cfg).map(|manifest| {
                        let recent = manifest.sync_log(&cfg.password);
                        json!({ "ok": true, "manifest": manifest, "recent": recent })
                    })
                })
                .await?;
                return match res {
                    Ok(result) => Ok(result),
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "backup_now" => {
                if BACKUP_RUNNING.swap(true, Ordering::SeqCst) {
                    return Ok(json!({ "ok": false, "error": "已有同步任务正在进行" }));
                }
                invalidate_pools(&app);
                let cfg_to_save = cfg.clone();
                let confirmed = data["confirmed_head"].as_str().map(str::to_owned);
                let force = data["force"].as_bool().unwrap_or(false);
                let res = run_blocking("BACKUP_FAILED", move || {
                    backup::run_backup_ex(&settings_copy, &cfg, true, confirmed.as_deref(), force)
                })
                .await;
                BACKUP_RUNNING.store(false, Ordering::SeqCst);
                let res = res?;
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                return match res {
                    Ok(backup::BackupOutcome::RemoteAhead(_, pending)) => {
                        s.backup_status.sync_state = "remote_ahead".into();
                        s.backup_status.pending_deltas = pending;
                        Ok(json!({
                            "ok": false,
                            "remote_ahead": true,
                            "pending_deltas": pending,
                            "error": "云端有新版本，请拉取更新"
                        }))
                    }
                    Ok(backup::BackupOutcome::Conflict(_, pending)) => {
                        s.backup_status.sync_state = "conflict".into();
                        s.backup_status.pending_deltas = pending;
                        Ok(json!({
                            "ok": false,
                            "conflict": true,
                            "pending_deltas": pending,
                            "error": "本地与云端均有修改，请进行分歧合并"
                        }))
                    }
                    Ok(backup::BackupOutcome::Unchanged) => {
                        s.backup_status.sync_state = "synced".into();
                        s.backup_status.last_checked_at = Some(shinian::now());
                        Ok(json!({ "ok": true, "unchanged": true }))
                    }
                    Ok(backup::BackupOutcome::Saved(r)) => {
                        let mut next = s.config.clone();
                        cfg_to_save.apply_to_settings(&mut next);
                        if next.save().is_ok() {
                            s.config = next;
                        }
                        s.backup_status.sync_state = "synced".into();
                        s.backup_status.last_backup_at = Some(shinian::now());
                        s.backup_status.last_snapshot_id = Some(r.snapshot.id.clone());
                        s.backup_status.last_error = None;
                        Ok(json!({ "ok": true, "result": r }))
                    }
                    Err(err) => {
                        s.backup_status.sync_state = "error".into();
                        s.backup_status.last_error = Some(err.clone());
                        Ok(json!({ "ok": false, "error": err }))
                    }
                };
            }
            "backup_pull_latest" => {
                if BACKUP_RUNNING.swap(true, Ordering::SeqCst) {
                    return Ok(json!({ "ok": false, "error": "已有同步任务正在进行" }));
                }
                invalidate_pools(&app);
                let cfg_to_save = cfg.clone();
                let res = run_blocking("BACKUP_FAILED", move || {
                    backup::pull_latest(&settings_copy, &cfg)
                })
                .await;
                BACKUP_RUNNING.store(false, Ordering::SeqCst);
                let res = res?;
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                return match res {
                    Ok(r) => {
                        let mut next = s.config.clone();
                        cfg_to_save.apply_to_settings(&mut next);
                        if !r.library_id.is_empty() {
                            next.library_id = r.library_id.clone();
                        }
                        if next.save().is_ok() {
                            s.config = next;
                        }
                        s.backup_status.sync_state = "synced".into();
                        s.backup_status.last_checked_at = Some(shinian::now());
                        s.backup_status.last_error = None;
                        let _ = app.emit("refresh", ());
                        Ok(json!({ "ok": true, "result": r }))
                    }
                    Err(err) => {
                        s.backup_status.last_error = Some(err.clone());
                        Ok(json!({ "ok": false, "error": err }))
                    }
                };
            }
            "backup_compare" => {
                let result = run_blocking("BACKUP_FAILED", move || {
                    backup::compare_latest(&settings_copy, &cfg)
                })
                .await?;
                return Ok(result.unwrap_or_else(|err| json!({ "ok": false, "error": err })));
            }
            "backup_analyze_merge" => {
                let snap_id = data["snapshot_id"].as_str().map(str::to_owned);
                let res = run_blocking("BACKUP_FAILED", move || {
                    let plan = backup::analyze_merge(&settings_copy, &cfg, snap_id.as_deref())?;
                    plan.draft_key(&cfg).map(|key| (plan, key))
                })
                .await?;
                return match res {
                    Ok((plan, key)) => Ok(json!({ "ok": true, "plan": plan, "draft_key": key })),
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "backup_resolve_merge" => {
                let snap_id = data["snapshot_id"].as_str().map(str::to_owned);
                let expected = data["target_id"].as_str().ok_or("BAD_REQUEST")?.to_owned();
                let rev = data["local_rev"].as_i64().ok_or("BAD_REQUEST")?;
                let auto_push = data["auto_push"].as_bool().unwrap_or(true);
                let mut resolutions: HashMap<String, backup::ConflictChoice> = HashMap::new();
                if let Some(obj) = data["resolutions"].as_object() {
                    for (k, v) in obj {
                        let choice = if v.is_object() {
                            serde_json::from_value::<backup::ConflictChoice>(v.clone())
                                .map_err(|_| INVALID)?
                        } else {
                            match v.as_str() {
                                Some("keep_local") => backup::ConflictChoice::KeepLocal,
                                Some("keep_remote") => backup::ConflictChoice::KeepRemote,
                                Some("keep_both") => backup::ConflictChoice::KeepBoth,
                                _ => return Err(INVALID),
                            }
                        };
                        resolutions.insert(k.clone(), choice);
                    }
                }
                if BACKUP_RUNNING.swap(true, Ordering::SeqCst) {
                    return Ok(json!({ "ok": false, "error": "已有同步任务正在进行" }));
                }
                invalidate_pools(&app);
                let cfg_to_save = cfg.clone();
                let res = run_blocking("BACKUP_FAILED", move || {
                    backup::apply_reviewed_merge(
                        &settings_copy,
                        &cfg,
                        snap_id.as_deref(),
                        resolutions,
                        auto_push,
                        Some((&expected, rev)),
                    )
                })
                .await;
                BACKUP_RUNNING.store(false, Ordering::SeqCst);
                let res = res?;
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                return match res {
                    Ok(r) => {
                        let mut next = s.config.clone();
                        cfg_to_save.apply_to_settings(&mut next);
                        if !r.library_id.is_empty() {
                            next.library_id = r.library_id.clone();
                        }
                        if next.save().is_ok() {
                            s.config = next;
                        }
                        s.backup_status.sync_state = "synced".into();
                        let _ = app.emit("refresh", ());
                        Ok(json!({ "ok": true, "result": r }))
                    }
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "backup_restore" => {
                let snap_id = data["snapshot_id"].as_str().map(str::to_owned);
                let mode = backup::RestoreMode::from_str(data["mode"].as_str());
                if BACKUP_RUNNING.swap(true, Ordering::SeqCst) {
                    return Ok(json!({ "ok": false, "error": "已有同步任务正在进行" }));
                }
                invalidate_pools(&app);
                let cfg_to_save = cfg.clone();
                let res = run_blocking("BACKUP_FAILED", move || {
                    backup::restore_snapshot_with_mode(
                        &settings_copy,
                        &cfg,
                        snap_id.as_deref(),
                        mode,
                    )
                })
                .await;
                BACKUP_RUNNING.store(false, Ordering::SeqCst);
                let res = res?;
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                return match res {
                    Ok(r) => {
                        let mut next = s.config.clone();
                        cfg_to_save.apply_to_settings(&mut next);
                        next.library_id = r.library_id.clone();
                        if next.save().is_ok() {
                            s.config = next;
                        }
                        s.backup_status.sync_state = "synced".into();
                        let _ = app.emit("refresh", ());
                        Ok(json!({ "ok": true, "result": r }))
                    }
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            _ => unreachable!(),
        }
    }

    if matches!(
        op.as_str(),
        "test_llm"
            | "llm_regenerate_title"
            | "llm_generate_summary"
            | "test_notification"
            | "report_generate"
            | "report_push_bark"
    ) {
        match op.as_str() {
            "test_llm" => {
                let (provider, base_url, model, api_key) = {
                    let s = state.lock().unwrap_or_else(|e| e.into_inner());
                    let c = &s.config;
                    (
                        data["provider"]
                            .as_str()
                            .unwrap_or(&c.llm_provider)
                            .to_owned(),
                        data["base_url"]
                            .as_str()
                            .unwrap_or(&c.llm_base_url)
                            .to_owned(),
                        data["model"].as_str().unwrap_or(&c.llm_model).to_owned(),
                        data["api_key"]
                            .as_str()
                            .unwrap_or(&c.llm_api_key)
                            .to_owned(),
                    )
                };
                let endpoint = llm::resolve_endpoint(&provider, &base_url, &model, &api_key)?;
                let res = run_blocking("LLM_FAILED", move || {
                    llm::chat_completion(
                        &endpoint,
                        "You are a helpful assistant.",
                        "请只回复两个字母：OK",
                        16,
                    )
                    .map(|(reply, ms)| (reply, ms, endpoint.model))
                })
                .await?;
                return match res {
                    Ok((reply, ms, model)) => Ok(json!({
                        "ok": true,
                        "reply": reply.trim(),
                        "model": model,
                        "ms": ms
                    })),
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "llm_regenerate_title" | "llm_generate_summary" => {
                let id = data["id"].as_str().ok_or(INVALID)?.to_owned();
                let (cfg, endpoint) = {
                    let s = state.lock().unwrap_or_else(|e| e.into_inner());
                    let c = &s.config;
                    (c.clone(), c.llm_endpoint()?)
                };
                let (content, source_app, diary) = with_db(&app, &cfg, |db| {
                    let item = get(db, &id, false)?;
                    if item["format"] == "image" {
                        return Err("LLM_IMAGE_UNSUPPORTED");
                    }
                    let content = item["content"].as_str().unwrap_or("").trim().to_owned();
                    if content.is_empty() {
                        return Err("LLM_EMPTY_CONTENT");
                    }
                    let source_app = item["source"]["app"].as_str().map(str::to_owned);
                    Ok((
                        content,
                        source_app,
                        item["type"] == "日记" && item["journal_day"].is_string(),
                    ))
                })?;
                let is_title = op == "llm_regenerate_title";
                if diary && is_title {
                    return Err(INVALID);
                }
                let result = run_blocking("LLM_FAILED", move || {
                    if is_title {
                        llm::generate_title(&endpoint, &content, source_app.as_deref())
                    } else if diary {
                        llm::generate_journal_summary(&endpoint, &content)
                    } else {
                        llm::generate_summary(&endpoint, &content, source_app.as_deref())
                    }
                })
                .await?;
                return match result {
                    Ok(text) => {
                        let updated = with_db(&app, &cfg, |db| {
                            if is_title {
                                llm::save_ai_title(db, &id, &text)
                            } else {
                                llm::save_ai_summary(db, &id, &text)
                            }
                        })?;
                        if !updated {
                            return Err("NOT_FOUND");
                        }
                        if is_title {
                            Ok(json!({ "ok": true, "title": text }))
                        } else {
                            Ok(json!({ "ok": true, "summary": text }))
                        }
                    }
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "test_notification" => {
                let (url, group) = {
                    let s = state.lock().unwrap_or_else(|e| e.into_inner());
                    let c = &s.config;
                    (
                        data["url"]
                            .as_str()
                            .filter(|v| !v.trim().is_empty())
                            .unwrap_or(&c.bark_url)
                            .to_owned(),
                        data["group"]
                            .as_str()
                            .unwrap_or(&c.bark_group)
                            .to_owned(),
                    )
                };
                run_blocking("BARK_FAILED", move || {
                    push_bark(
                        &url,
                        &group,
                        "拾念 iPhone · 测试推送",
                        "Bark 已连通，提醒到期时将直接推送到你的锁屏",
                    )
                })
                .await??;
                return Ok(Value::Null);
            }
            "report_push_bark" => {
                let id = data["id"].as_str().ok_or(INVALID)?.to_owned();
                let cfg = state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .config
                    .clone();
                if !cfg.bark_enabled || cfg.bark_url.trim().is_empty() {
                    return Err("BARK_INVALID_URL");
                }
                let rep = with_db(&app, &cfg, |db| reports::get_report(db, &id))?;
                let url = cfg.bark_url;
                let group = cfg.bark_group;
                let title = rep.title;
                let body = reports::bark_preview(&rep.content);
                run_blocking("BARK_FAILED", move || push_bark(&url, &group, &title, &body))
                    .await??;
                return Ok(json!({ "ok": true }));
            }
            "report_generate" => {
                let period = data["period"].as_str().unwrap_or("daily").to_owned();
                let date_from = data["date_from"].as_str().ok_or(INVALID)?.to_owned();
                let date_to = data["date_to"].as_str().ok_or(INVALID)?.to_owned();
                let types = str_array(&data["types"], true);
                let tag = data["tag"].as_str().unwrap_or("").trim().to_owned();
                let include_done_tasks = data["include_done_tasks"].as_bool().unwrap_or(true);
                let instruction = data["instruction"].as_str().unwrap_or("").trim().to_owned();
                let auto_save_note = data["auto_save_note"].as_bool().unwrap_or(false);
                let push_to_bark = data["push_bark"].as_bool().unwrap_or(false);
                let (cfg, endpoint) = {
                    let s = state.lock().unwrap_or_else(|e| e.into_inner());
                    let c = &s.config;
                    (c.clone(), c.llm_endpoint()?)
                };
                let ctx = with_db(&app, &cfg, |db| {
                    reports::collect_sources(
                        db,
                        &date_from,
                        &date_to,
                        &types,
                        &tag,
                        include_done_tasks,
                    )
                })?;
                let gen_period = period.clone();
                let gen_from = date_from.clone();
                let gen_to = date_to.clone();
                let gen_types = types.clone();
                let gen_tag = tag.clone();
                let gen_inst = instruction.clone();
                let source_ids: Vec<String> = ctx.items.iter().map(|i| i.id.clone()).collect();
                let done_task_count = ctx.done_tasks.len();
                let result = run_blocking("LLM_FAILED", move || {
                    reports::generate_report_markdown(
                        &endpoint,
                        &gen_period,
                        &gen_from,
                        &gen_to,
                        &gen_types,
                        &gen_tag,
                        &ctx,
                        &gen_inst,
                    )
                })
                .await?;
                return match result {
                    Ok(content) => {
                        let rep = reports::AiReport {
                            id: uuid(),
                            period: period.clone(),
                            mode: "manual".into(),
                            title: reports::build_report_title(
                                &period,
                                &date_from,
                                &date_to,
                                &types,
                            ),
                            date_from,
                            date_to,
                            types,
                            tag,
                            include_done_tasks,
                            instruction,
                            source_ids,
                            done_task_count,
                            content,
                            created_at: shinian::now(),
                        };
                        let saved_note_id = with_db(&app, &cfg, |db| {
                            reports::save_report(db, &rep)?;
                            if auto_save_note {
                                Ok(reports::save_report_as_note(db, &rep)
                                    .ok()
                                    .and_then(|v| v["id"].as_str().map(str::to_owned)))
                            } else {
                                Ok(None)
                            }
                        })?;
                        if push_to_bark && cfg.bark_enabled && !cfg.bark_url.trim().is_empty() {
                            let url = cfg.bark_url.clone();
                            let group = cfg.bark_group.clone();
                            let title = rep.title.clone();
                            let preview = reports::bark_preview(&rep.content);
                            let _ = run_blocking("BARK_FAILED", move || {
                                let _ = push_bark(&url, &group, &title, &preview);
                            })
                            .await;
                        }
                        Ok(json!({ "ok": true, "report": rep, "saved_note_id": saved_note_id }))
                    }
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            _ => unreachable!(),
        }
    }

    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = s.config.clone();

    match op.as_str() {
        "bootstrap" => {
            drop(s);
            start_llm_worker(app.clone());
            let ready = with_db(&app, &cfg, |_| Ok(())).is_ok();
            let info = info_json(&cfg, ready);
            if ready {
                let (overview, page, projects_list) = with_db(&app, &cfg, |db| {
                    let overview = organize::run(db, "overview", &Value::Null)?;
                    let page = list(db, "all", &json!({}))?;
                    let projects_list = projects::list_projects(db)?;
                    Ok((overview, page, projects_list))
                })?;
                return Ok(json!({
                    "info": info,
                    "overview": overview,
                    "page": page,
                    "projects": projects_list
                }));
            }
            Ok(json!({ "info": info }))
        }
        "info" => {
            drop(s);
            let ready = with_db(&app, &cfg, |_| Ok(())).is_ok();
            Ok(info_json(&cfg, ready))
        }
        "settings" => {
            let mut next: Settings = serde_json::from_value(data).map_err(|_| INVALID)?;
            next.path = cfg.path.clone();
            next.library_id = cfg.library_id.clone();
            next.save()?;
            let wake_llm = next.llm_enabled;
            s.config = next;
            drop(s);
            if wake_llm {
                LLM_WAKE.wake();
            }
            Ok(Value::Null)
        }
        "report_schedules_save" => {
            let schedules: shinian::library::ReportSchedules =
                serde_json::from_value(data).map_err(|_| INVALID)?;
            let mut next = cfg;
            next.report_schedules = schedules;
            next.save()?;
            s.config = next;
            Ok(json!({ "ok": true }))
        }
        "backup_status" => {
            let mut st = serde_json::to_value(&s.backup_status).unwrap_or(Value::Null);
            st["running"] = json!(BACKUP_RUNNING.load(Ordering::SeqCst));
            st["progress"] = json!(backup::current_progress());
            Ok(st)
        }
        "draft_read" => s.config.read_draft(),
        "draft_write" => {
            s.config.write_draft(&data["value"])?;
            Ok(Value::Null)
        }
        "merge_draft_read" => {
            let key = data["key"].as_str().ok_or(INVALID)?;
            s.config.read_merge_draft(key)
        }
        "merge_draft_save" => {
            let key = data["key"].as_str().ok_or(INVALID)?;
            let val = data.get("value").ok_or(INVALID)?;
            s.config.write_merge_draft(key, val)?;
            Ok(Value::Null)
        }
        "journal_info" => {
            drop(s);
            with_db(&app, &cfg, |db| {
                let mut info = journal::today_info(db)?;
                info["ai"] = json!(cfg.journal_summary_active());
                Ok(info)
            })
        }
        "save" => {
            drop(s);
            let obj = data.as_object_mut().ok_or(INVALID)?;
            obj.remove("keep");
            if !obj.contains_key("request_id") {
                obj.insert("request_id".into(), json!(uuid()));
            }
            let project_id = obj
                .remove("project_id")
                .and_then(|v| v.as_str().map(str::to_owned))
                .filter(|p| !p.trim().is_empty());
            let png_bytes = match obj.remove("png").and_then(|v| v.as_str().map(str::to_owned)) {
                Some(b64) if !b64.trim().is_empty() => {
                    Some(STANDARD.decode(b64.trim()).map_err(|_| INVALID)?)
                }
                _ => None,
            };
            if png_bytes.is_some()
                && obj
                    .get("content")
                    .and_then(Value::as_str)
                    .map_or(true, |txt| txt.trim().is_empty())
            {
                obj.insert("content".into(), json!("图片"));
            }
            let diary = data["type"] == "日记";
            let summarize = diary && cfg.journal_summary_active();
            let saved = with_db(&app, &cfg, |db| {
                let res = quick_save(db, data, png_bytes.as_deref(), summarize)?;
                if let (Some(pid), Some(iid)) = (project_id.as_deref(), res["id"].as_str()) {
                    let _ = projects::add_items(
                        db,
                        &json!({ "project_id": pid, "item_ids": [iid] }),
                        cfg.auto_organize_on_project,
                    );
                }
                if !diary && png_bytes.is_none() && cfg.llm_organize_active() {
                    if let Some(id) = res["id"].as_str() {
                        let _ = llm::auto::enqueue(db, id);
                    }
                }
                Ok(res)
            })?;
            let _ = cfg.write_draft(&Value::Null);
            if summarize || cfg.llm_organize_active() {
                LLM_WAKE.wake();
            }
            Ok(saved)
        }
        "attach_bytes" => {
            drop(s);
            let name = data["name"]
                .as_str()
                .filter(|n| !n.trim().is_empty())
                .ok_or(INVALID)?;
            let safe_name = std::path::Path::new(name)
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(INVALID)?;
            let b64 = data["bytes"].as_str().ok_or(INVALID)?;
            let raw = STANDARD.decode(b64.trim()).map_err(|_| INVALID)?;
            let parent_id = data["id"].as_str().map(str::to_owned);
            let tmp_dir = shinian::library::home_dir().join("tmp").join(uuid());
            fs::create_dir_all(&tmp_dir).map_err(|_| "WRITE_FAILED")?;
            let file_path = tmp_dir.join(safe_name);
            fs::write(&file_path, &raw).map_err(|_| "WRITE_FAILED")?;
            let res = with_db(&app, &cfg, |db| {
                archive::attach(db, parent_id.as_deref(), &file_path)
            });
            let _ = fs::remove_dir_all(&tmp_dir);
            res
        }
        "asset" => {
            drop(s);
            let id = data["id"].as_str().ok_or(INVALID)?;
            let bytes = with_db_read(&app, &cfg, |db| archive::asset(db, id))?;
            Ok(json!(STANDARD.encode(bytes)))
        }
        "export_mobile" => {
            drop(s);
            let only = data["id"].as_str();
            let export_dir = shinian::library::home_dir()
                .parent()
                .and_then(|p| p.parent())
                .map(|root| root.join("Documents").join("ShinianExport"))
                .unwrap_or_else(|| shinian::library::home_dir().join("Export"))
                .join(format!("export-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
            fs::create_dir_all(&export_dir).map_err(|_| "WRITE_FAILED")?;
            let mut res = with_db(&app, &cfg, |db| archive::export(db, &export_dir, only))?;
            if let Some(obj) = res.as_object_mut() {
                obj.insert("path".into(), json!(export_dir.to_string_lossy()));
            }
            Ok(res)
        }
        "list" => {
            drop(s);
            with_db_read(&app, &cfg, |db| {
                let view = data["view"].as_str().unwrap_or("all");
                let params = &data["params"];
                let mut page = list(db, view, params)?;
                if params["cursor"].is_null() && params["query"].as_str().unwrap_or("").is_empty() {
                    if view == "inbox" {
                        page["programs"] = json!(inbox_sources(db)?);
                    } else if view == "all" {
                        page["programs"] = json!(all_sources(db)?);
                        page["types"] = json!(all_types(db)?);
                    }
                }
                Ok(page)
            })
        }
        "get" => {
            drop(s);
            let id = data["id"].as_str().ok_or(INVALID)?;
            with_db_read(&app, &cfg, |db| {
                get_item_with_image(db, id, data["trash"] == true)
            })
        }
        "types" => {
            drop(s);
            with_db_read(&app, &cfg, |db| Ok(json!(all_types(db)?)))
        }
        "sources" => {
            drop(s);
            with_db_read(&app, &cfg, |db| Ok(json!(sources(db)?)))
        }
        "text_history" => {
            drop(s);
            with_db_read(&app, &cfg, |db| versions::history_page(db, &data))
        }
        "projects" | "project_list" => {
            drop(s);
            with_db_read(&app, &cfg, |db| projects::list_projects(db))
        }
        "project_detail" => {
            drop(s);
            let id = data["id"].as_str().ok_or(INVALID)?;
            with_db_read(&app, &cfg, |db| projects::get_project(db, id))
        }
        "project_create" => {
            drop(s);
            with_db(&app, &cfg, |db| {
                projects::create_project(db, &data, cfg.auto_organize_on_project)
            })
        }
        "project_update" => {
            drop(s);
            with_db(&app, &cfg, |db| {
                projects::update_project(db, &data, cfg.auto_organize_on_project)
            })
        }
        "project_delete" => {
            drop(s);
            let id = data["id"].as_str().ok_or(INVALID)?;
            with_db(&app, &cfg, |db| projects::delete_project(db, id))
        }
        "project_add_items" => {
            drop(s);
            with_db(&app, &cfg, |db| {
                projects::add_items(db, &data, cfg.auto_organize_on_project)
            })
        }
        "project_remove_item" => {
            drop(s);
            with_db(&app, &cfg, |db| projects::remove_item(db, &data))
        }
        "project_set_item" => {
            drop(s);
            with_db(&app, &cfg, |db| {
                projects::set_item_projects(db, &data, cfg.auto_organize_on_project)
            })
        }
        "project_reorder" => {
            drop(s);
            with_db(&app, &cfg, |db| projects::reorder_item(db, &data))
        }
        "merge_items" => {
            drop(s);
            with_db(&app, &cfg, |db| merge::merge_items(db, &data))
        }
        "merge_undo" => {
            drop(s);
            with_db(&app, &cfg, |db| merge::undo_merge(db, &data))
        }
        "llm_status" => {
            drop(s);
            with_db_read(&app, &cfg, |db| llm::queue_stats(db))
        }
        "llm_clear_summary" => {
            drop(s);
            let id = data["id"].as_str().ok_or(INVALID)?;
            with_db(&app, &cfg, |db| llm::clear_ai_summary(db, id))?;
            Ok(Value::Null)
        }
        "llm_backfill" => {
            if !cfg.llm_enabled || !cfg.llm_auto_classify {
                return Err("LLM_DISABLED");
            }
            cfg.llm_endpoint()?;
            drop(s);
            let count = with_db(&app, &cfg, llm::auto::backfill)?;
            LLM_WAKE.wake();
            Ok(json!(count))
        }
        "llm_retry" => {
            drop(s);
            let count = with_db(&app, &cfg, |db| llm::retry_failed(db))?;
            LLM_WAKE.wake();
            Ok(json!({ "count": count }))
        }
        "report_list" => {
            drop(s);
            let period = data["period"].as_str();
            let list = with_db_read(&app, &cfg, |db| reports::list_reports(db, period))?;
            Ok(json!({
                "reports": list,
                "schedules": cfg.report_schedules
            }))
        }
        "report_delete" => {
            drop(s);
            let id = data["id"].as_str().ok_or(INVALID)?;
            with_db(&app, &cfg, |db| reports::delete_report(db, id))?;
            Ok(Value::Null)
        }
        "report_save_note" => {
            drop(s);
            let id = data["id"].as_str().ok_or(INVALID)?;
            with_db(&app, &cfg, |db| {
                let rep = reports::get_report(db, id)?;
                reports::save_report_as_note(db, &rep)
            })
        }
        "record_use" | "copy_item" => {
            drop(s);
            let id = data["id"].as_str().ok_or(INVALID)?;
            with_db(&app, &cfg, |db| record_use(db, id))?;
            Ok(Value::Null)
        }
        "create" => {
            drop(s);
            let saved = with_db(&app, &cfg, |db| {
                let res = capture(db, "manual", data)?;
                if cfg.llm_organize_active() {
                    if let Some(id) = res["id"].as_str() {
                        let _ = llm::auto::enqueue(db, id);
                    }
                }
                Ok(res)
            })?;
            if cfg.llm_organize_active() {
                LLM_WAKE.wake();
            }
            Ok(saved)
        }
        "change" => {
            drop(s);
            with_db(&app, &cfg, |db| {
                let edited = data["action"] == "edit"
                    && cfg.llm_organize_active()
                    && get(db, data["id"].as_str().ok_or(INVALID)?, false)?["content"]
                        != data["content"];
                change(db, &data)?;
                if edited {
                    let _ = llm::auto::enqueue(db, data["id"].as_str().ok_or(INVALID)?);
                    LLM_WAKE.wake();
                }
                Ok(Value::Null)
            })
        }
        "bulk_action" => {
            drop(s);
            with_db(&app, &cfg, |db| bulk_action(db, &data))
        }
        "clear_inbox" => {
            drop(s);
            with_db(&app, &cfg, |db| clear_inbox(db))
        }
        _ => {
            drop(s);
            with_db(&app, &cfg, |db| organize::run(db, &op, &data))
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            if let Ok(app_data) = app.path().app_data_dir() {
                let _ = fs::create_dir_all(&app_data);
                shinian::library::set_home_dir(app_data);
            } else {
                let fallback: PathBuf = shinian::library::home_dir();
                let _ = fs::create_dir_all(&fallback);
            }
            shinian::log::info("ios", "shinian iOS starting");
            let loaded = Settings::load().unwrap_or_default();
            let config = ensure_mobile_library(loaded);
            app.manage(Mutex::new(MobileState {
                config,
                backup_status: MobileBackupStatus {
                    sync_state: "idle".into(),
                    ..Default::default()
                },
            }));
            app.manage(WritePool(Mutex::new(CachedDb::default())));
            app.manage(ReadPool(Mutex::new(CachedDb::default())));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![call])
        .run(tauri::generate_context!())
        .expect("error while running Shinian iOS application");
}
