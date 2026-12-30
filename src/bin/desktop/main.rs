#![windows_subsystem = "windows"]
mod backup_worker;
mod clipboard;
mod selection;
mod llm_worker;
mod native;
mod reminders;
use arboard::Clipboard;
use base64::{engine::general_purpose::STANDARD, Engine};
use clipboard::Snapshot;
use native::Target;
use serde_json::{json, Value};
use shinian::{library::Settings, *};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Condvar, Mutex, Once, OnceLock,
};

pub(crate) struct WakeSignal(OnceLock<(Mutex<bool>, Condvar)>);
impl WakeSignal {
    pub(crate) const fn new() -> Self {
        Self(OnceLock::new())
    }
    fn inner(&self) -> &(Mutex<bool>, Condvar) {
        self.0.get_or_init(|| (Mutex::new(false), Condvar::new()))
    }
    pub(crate) fn wake(&self) {
        let (lock, cvar) = self.inner();
        if let Ok(mut pending) = lock.lock() {
            *pending = true;
            cvar.notify_one();
        }
    }
    pub(crate) fn wait(&self, secs: u64) {
        let (lock, cvar) = self.inner();
        if let Ok(mut pending) = lock.lock() {
            if !*pending {
                let (guard, _) = cvar
                    .wait_timeout(pending, std::time::Duration::from_secs(secs))
                    .unwrap_or_else(|e| e.into_inner());
                pending = guard;
            }
            *pending = false;
        }
    }
}
use tauri::{
    menu::MenuBuilder,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[derive(Default)]
struct State {
    config: Settings,
    package: Option<std::path::PathBuf>,
    target: Target,
    source: Option<String>,
    draft: bool,
    pending_exit: Option<String>,
    failed: Vec<Snapshot>,
    warning: String,
}
type Shared = Mutex<State>;
type DbPool = Mutex<shinian::library::CachedDb>;
struct ReadDbPool(Mutex<shinian::library::CachedDb>);
static MAIN_SHOWN: AtomicBool = AtomicBool::new(false);

pub(crate) fn with_db<T>(
    app: &AppHandle,
    c: &Settings,
    f: impl FnOnce(&mut rusqlite::Connection) -> Result<T>,
) -> Result<T> {
    let pool = app.state::<DbPool>();
    let mut guard = pool.lock().unwrap_or_else(|e| e.into_inner());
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
    drop(guard);
    if wrote {
        backup_worker::notify_local_write();
    }
    res
}

pub(crate) fn with_db_read<T>(
    app: &AppHandle,
    c: &Settings,
    f: impl FnOnce(&rusqlite::Connection) -> Result<T>,
) -> Result<T> {
    let pool = app.state::<ReadDbPool>();
    let mut guard = pool.0.lock().unwrap_or_else(|e| e.into_inner());
    let db = guard.open_reader(c)?;
    let res = f(db);
    if matches!(res, Err("READ_FAILED" | "WRITE_FAILED" | "LIBRARY_UNAVAILABLE")) {
        guard.invalidate();
    }
    res
}

pub(crate) fn invalidate_db(app: &AppHandle) {
    app.state::<DbPool>()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .invalidate();
    app.state::<ReadDbPool>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .invalidate();
}

fn window(app: &AppHandle, name: &str) -> WebviewWindow {
    if let Some(w) = app.get_webview_window(name) {
        return w;
    }
    let url = WebviewUrl::App("index.html".into());
    let created = match name {
        "quick" => WebviewWindowBuilder::new(app, "quick", url)
            .title("快速输入")
            .visible(false)
            .inner_size(580.0, 420.0)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .center()
            .build(),
        "retrieve" => WebviewWindowBuilder::new(app, "retrieve", url)
            .title("快速调用")
            .visible(false)
            .inner_size(840.0, 560.0)
            .min_inner_size(560.0, 400.0)
            .always_on_top(true)
            .skip_taskbar(true)
            .center()
            .build(),
        "toast" => WebviewWindowBuilder::new(app, "toast", url)
            .visible(false)
            .inner_size(310.0, 50.0)
            .decorations(false)
            .focused(false)
            .focusable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .build(),
        "flash_badge" => WebviewWindowBuilder::new(app, "flash_badge", url)
            .visible(false)
            .inner_size(48.0, 48.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .focused(false)
            .focusable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .build()
            .map(|w| {
                let _ = w.set_ignore_cursor_events(true);
                w
            }),
        _ => panic!("unknown window: {name}"),
    };
    created.unwrap_or_else(|_| app.get_webview_window(name).unwrap())
}
fn prewarm_windows(app: AppHandle) {
    static WARMED: Once = Once::new();
    WARMED.call_once(|| {
        std::thread::spawn(move || {
            for (delay_ms, name) in [
                (350, "toast"),
                (350, "flash_badge"),
                (350, "quick"),
                (350, "retrieve"),
            ] {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                let _ = window(&app, name);
            }
        });
    });
}
fn show_main_once(app: &AppHandle) {
    if !MAIN_SHOWN.swap(true, Ordering::SeqCst) {
        show(&window(app, "main"));
    }
}
fn show(w: &WebviewWindow) {
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
}
fn should_minimize_main(visible: bool, minimized: bool, focused: bool) -> bool {
    visible && !minimized && focused
}
fn toggle_main(w: &WebviewWindow) {
    if should_minimize_main(
        w.is_visible().unwrap_or(false),
        w.is_minimized().unwrap_or(false),
        w.is_focused().unwrap_or(false),
    ) {
        let _ = w.minimize();
    } else {
        show(w);
    }
}
fn schedule_hide(w: WebviewWindow, version: &'static AtomicUsize, n: usize, ms: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        if version.load(Ordering::Relaxed) == n {
            let _ = w.hide();
        }
    });
}
fn hide_and_restore(w: &WebviewWindow, target: Target) {
    let focused = w.is_focused().unwrap_or(false);
    let _ = w.hide();
    if focused {
        target.restore();
    }
}
fn toast(app: &AppHandle, msg: &str) {
    static VERSION: AtomicUsize = AtomicUsize::new(0);
    let n = VERSION.fetch_add(1, Ordering::Relaxed) + 1;
    let w = window(app, "toast");
    let _ = native::position(&w, true);
    let _ = w.emit_to("toast", "toast", msg);
    let _ = w.show();
    let duration = if msg.contains("提醒") {
        5500
    } else if msg.contains("未保存") {
        3500
    } else {
        1600
    };
    schedule_hide(w, &VERSION, n, duration);
}
fn flash_badge(app: &AppHandle, anchor: Option<(i32, i32)>) {
    static VERSION: AtomicUsize = AtomicUsize::new(0);
    let n = VERSION.fetch_add(1, Ordering::Relaxed) + 1;
    let w = window(app, "flash_badge");
    let _ = native::position_near_point(&w, anchor);
    let _ = w.emit_to("flash_badge", "flash_ok", n);
    let _ = w.show();
    schedule_hide(w, &VERSION, n, 1180);
}
fn trigger(app: &AppHandle, action: &str) {
    let app = app.clone();
    let action = action.to_owned();
    let mut target = Target::current();
    std::thread::spawn(move || {
        let state = app.state::<Shared>();
        let mut s = state.lock().unwrap();
        if matches!(action.as_str(), "quick" | "journal" | "flash" | "selection" | "retrieve") {
            if s.config.library_id.is_empty() {
                return toast(&app, "请先在设置中初始化本地库");
            }
            if action == "retrieve" {
                let w = window(&app, "retrieve");
                if !w.is_focused().unwrap_or(false) {
                    target.detect_caret();
                    s.target = target;
                }
                let _ = native::position(&w, false);
                show(&w);
                let _ = w.emit_to("retrieve", "opened", json!({"canPaste": s.target.can_paste()}));
                return;
            }
            let source = if s.config.source { target.name() } else { None };
            if action == "quick" || action == "journal" {
                let w = window(&app, "quick");
                if !w.is_focused().unwrap_or(false) {
                    s.target = target;
                }
                if !s.draft {
                    s.source = source;
                    s.draft = true;
                }
                let _ = native::position(&w, false);
                show(&w);
                let _ = w.emit_to("quick", "opened", json!({"source":s.source,"journal":action=="journal"}));
                return;
            }
            let selected = action == "selection";
            let cfg = s.config.clone();
            drop(s);
            let anchor = native::flash_anchor(selected);
            if selected {
                if let Err(msg) = target.copy_selection() {
                    return toast(&app, msg);
                }
            }
            let mut snapshot = match Snapshot::read(source, selected) {
                Ok(value) => value,
                Err(msg) => return toast(&app, &format!("未保存：{msg}")),
            };
            match snapshot.save(&cfg) {
                Ok(saved) => {
                    if snapshot.is_text() {
                        if let Some(id) = saved["id"].as_str() {
                            llm_worker::enqueue_if_active(&cfg, id);
                        }
                    }
                    let _ = app.emit_to("main", "refresh", ());
                    flash_badge(&app, anchor);
                }
                Err(code) => {
                    snapshot.code = code;
                    state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .failed
                        .push(snapshot);
                    toast(&app, "未保存，请从托盘打开待重试");
                }
            }
        } else {
            show(&window(&app, "main"));
            let _ = app.emit_to("main", "navigate", action);
        }
    });
}
fn is_copy_key(key: Shortcut) -> bool {
    key.mods == Modifiers::CONTROL && matches!(key.key, Code::KeyC | Code::Insert)
}
fn validate_shortcuts(
    entries: &[(&str, &str, &str)],
    mut os_available: impl FnMut(Shortcut) -> bool,
) -> Value {
    let parsed: Vec<(&str, &str, std::result::Result<Shortcut, ()>)> = entries
        .iter()
        .copied()
        .map(|(k, label, raw)| (k, label, raw.parse::<Shortcut>().map_err(|_| ())))
        .collect();
    let mut out = serde_json::Map::new();
    for (i, (key, _, sc)) in parsed.iter().enumerate() {
        let msg = match *sc {
            Err(_) => "快捷键格式无效".to_owned(),
            Ok(s) if is_copy_key(s) => "Ctrl+C 和 Ctrl+Insert 用于复制，请选择其他组合".to_owned(),
            Ok(s) => {
                let dup: Vec<&str> = parsed
                    .iter()
                    .enumerate()
                    .filter_map(|(j, (_, other_label, other_sc))| {
                        (j != i && *other_sc == Ok(s)).then_some(*other_label)
                    })
                    .collect();
                if !dup.is_empty() {
                    format!("与「{}」快捷键冲突", dup.join("」「"))
                } else if !os_available(s) {
                    "已被系统或其他应用占用".to_owned()
                } else {
                    String::new()
                }
            }
        };
        out.insert((*key).to_owned(), Value::String(msg));
    }
    Value::Object(out)
}
fn check_shortcuts(app: &AppHandle, data: &Value) -> Result<Value> {
    let flash = data["flash"].as_str().ok_or(INVALID)?;
    let clip = data["clip"].as_str().unwrap_or("");
    let quick = data["quick"].as_str().ok_or(INVALID)?;
    let main = data["main"].as_str().ok_or(INVALID)?;
    let retrieve = data["retrieve"].as_str().unwrap_or("Ctrl+Alt+K");
    let keys = app.global_shortcut();
    let mut entries: Vec<(&str, &str, &str)> = vec![
        ("flash", "选区闪存", flash),
        ("quick", "快速浮窗", quick),
        ("main", "打开主页面", main),
        ("retrieve", "快速调用", retrieve),
    ];
    if !clip.trim().is_empty() {
        entries.push(("clip", "保存剪贴板", clip));
    }
    let mut res = validate_shortcuts(&entries, |sc| {
        if keys.is_registered(sc) {
            return true;
        }
        if keys.register(sc).is_ok() {
            let _ = keys.unregister(sc);
            true
        } else {
            false
        }
    });
    if clip.trim().is_empty() {
        if let Some(obj) = res.as_object_mut() {
            obj.insert("clip".into(), Value::String(String::new()));
        }
    }
    Ok(res)
}
fn shortcuts(app: &AppHandle, c: &Settings) -> Result<()> {
    let flash = c.flash.parse::<Shortcut>().map_err(|_| "FLASH_KEY")?;
    let quick = c.quick.parse::<Shortcut>().map_err(|_| "QUICK_KEY")?;
    let main = c.main.parse::<Shortcut>().map_err(|_| "MAIN_KEY")?;
    let retrieve = c.retrieve.parse::<Shortcut>().map_err(|_| "RETRIEVE_KEY")?;
    let clip = if c.clip.trim().is_empty() {
        None
    } else {
        Some(c.clip.parse::<Shortcut>().map_err(|_| "CLIP_KEY")?)
    };
    let mut all = vec![flash, quick, main, retrieve];
    if let Some(sc) = clip {
        all.push(sc);
    }
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            if all[i] == all[j] {
                return Err("SAME_KEY");
            }
        }
    }
    // Our simulated copy must never trigger a second global shortcut.
    for key in &all {
        if is_copy_key(*key) {
            return Err("COPY_KEY");
        }
    }
    let keys = app.global_shortcut();
    keys.unregister_all().map_err(|_| "SHORTCUT")?;
    let mut bindings: Vec<(Shortcut, &'static str, &'static str)> = vec![
        (flash, "selection", "FLASH_KEY"),
        (quick, "quick", "QUICK_KEY"),
        (main, "main", "MAIN_KEY"),
        (retrieve, "retrieve", "RETRIEVE_KEY"),
    ];
    if let Some(sc) = clip {
        bindings.push((sc, "clipboard", "CLIP_KEY"));
    }
    for (shortcut, action, err) in bindings {
        keys.on_shortcut(shortcut, move |a, _, e| {
            if e.state == ShortcutState::Pressed {
                if action == "main" {
                    toggle_main(&window(a, "main"));
                } else {
                    trigger(a, action);
                }
            }
        })
        .map_err(|_| err)?;
    }
    Ok(())
}
fn copy_reusable_item(db: &rusqlite::Connection, data: &Value) -> Result<()> {
    let id = data["id"].as_str().ok_or(INVALID)?;
    let item = get(db, id, false)?;
    copy(
        data["rendered"]
            .as_str()
            .or(item["content"].as_str())
            .ok_or(INVALID)?,
    )?;
    if let Err(err) = record_use(db, id) {
        eprintln!("Call history update failed: {err}");
    }
    Ok(())
}

fn copy(text: &str) -> Result<()> {
    Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|_| "CLIPBOARD")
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

fn info_json(s: &State, ready: bool) -> Value {
    let cli = std::env::current_exe()
        .unwrap()
        .with_file_name("shinian.exe");
    json!({
        "config": &s.config,
        "ready": ready,
        "cli": cli.is_file().then_some(cli),
        "warning": &s.warning,
        "failed": &s.failed,
        "draft": s.draft
    })
}

fn get_item_with_image(db: &rusqlite::Connection, id: &str, trash: bool) -> Result<Value> {
    let mut item = get(db, id, trash)?;
    if item["type"] == "日记" && item["journal_day"].is_string() {
        item["journal_entries"] = json!(journal::entries(item["content"].as_str().unwrap_or_default()));
    }
    if item["format"] == "image" {
        item["png"] = json!(STANDARD.encode(image_bytes(db, id)?));
    }
    Ok(item)
}

async fn run_blocking<T: Send + 'static>(
    err: &'static str,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| err)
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

#[tauri::command]
async fn call(window: WebviewWindow, op: String, mut data: Value) -> Result<Value> {
    let app = window.app_handle();
    if op == "backup_activity" && matches!(window.label(), "main" | "quick" | "retrieve") {
        backup_worker::notify_input();
        return Ok(Value::Null);
    }
    if window.label() == "main" && op == "check_shortcuts" {
        return check_shortcuts(app, &data);
    }
    let state = app.state::<Shared>();
    if window.label() == "main" && matches!(op.as_str(), "related" | "today" | "discovery_page") {
        let cfg = state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config
            .clone();
        // Scoring and paged discovery run on a separate connection, outside the shared write lock.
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
    if window.label() == "main"
        && matches!(op.as_str(), "llm_regenerate_title" | "llm_generate_summary")
    {
        let id = data["id"].as_str().ok_or(INVALID)?.to_owned();
        let (cfg, endpoint) = {
            let s = state.lock().unwrap_or_else(|e| e.into_inner());
            let c = &s.config;
            (c.clone(), c.llm_endpoint()?)
        };
        let (content, source_app, diary) = with_db(app, &cfg, |db| {
            let item = get(db, &id, false)?;
            if item["format"] == "image" {
                return Err("LLM_IMAGE_UNSUPPORTED");
            }
            let content = item["content"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_owned();
            if content.is_empty() {
                return Err("LLM_EMPTY_CONTENT");
            }
            let source_app = item["source"]["app"].as_str().map(str::to_owned);
            Ok((content, source_app, item["type"]=="日记" && item["journal_day"].is_string()))
        })?;
        let is_title = op == "llm_regenerate_title";
        if diary && is_title { return Err(INVALID); }
        let original = diary.then(||content.clone());
        let result = tauri::async_runtime::spawn_blocking(move || {
            if is_title {
                llm::generate_title(&endpoint, &content, source_app.as_deref())
            } else if diary {
                llm::generate_journal_summary(&endpoint, &content)
            } else {
                llm::generate_summary(&endpoint, &content, source_app.as_deref())
            }
        })
        .await
        .map_err(|_| "LLM_FAILED")?;
        return match result {
            Ok(text) => {
                let updated = with_db(app, &cfg, |db| {
                    if let Some(expected) = original.as_deref() {
                        let tx = db.transaction().map_err(|_| "WRITE_FAILED")?;
                        if get(&tx, &id, false)?["content"].as_str().map(str::trim) != Some(expected) {
                            return Err("REVISION_CONFLICT");
                        }
                        let updated = llm::save_ai_summary(&tx, &id, &text)?;
                        tx.commit().map_err(|_| "WRITE_FAILED")?;
                        return Ok(updated);
                    }
                    if is_title {
                        llm::save_ai_title(db, &id, &text)
                    } else {
                        llm::save_ai_summary(db, &id, &text)
                    }
                })?;
                if !updated {
                    return Err("NOT_FOUND");
                }
                let _ = app.emit_to("main", "refresh", ());
                if is_title {
                    Ok(json!({ "ok": true, "title": text }))
                } else {
                    Ok(json!({ "ok": true, "summary": text }))
                }
            }
            Err(err) => Ok(json!({ "ok": false, "error": err })),
        };
    }
    if window.label()=="main" && matches!(op.as_str(),"merge_draft_read"|"merge_draft_save"){
        let s=state.lock().unwrap_or_else(|e|e.into_inner());
        let key=data["key"].as_str().ok_or(INVALID)?;
        if op=="merge_draft_read"{return s.config.read_merge_draft(key)}
        let value=data.get("value").ok_or(INVALID)?;
        s.config.write_merge_draft(key,value)?;
        return Ok(Value::Null);
    }
    if window.label() == "main"
        && matches!(
            op.as_str(),
            "backup_test"
                | "backup_exit_check"
                | "backup_verify"
                | "backup_list"
                | "backup_now"
                | "backup_restore"
                | "backup_pull_latest"
                | "backup_compare"
                | "backup_analyze_merge"
                | "backup_resolve_merge"
        )
    {
        let (settings_copy, cfg, has_unsaved) = {
            let s = state.lock().unwrap();
            (
                s.config.clone(),
                backup_cfg_from_data(&data, &s.config),
                s.draft || !s.failed.is_empty(),
            )
        };
        match op.as_str() {
            "backup_test" => {
                let res = run_blocking("BACKUP_FAILED", move || backup::test_connection(&cfg)).await?;
                return Ok(serde_json::to_value(res).unwrap_or(Value::Null));
            }
            "backup_exit_check" => {
                if !cfg.enabled || !cfg.on_exit || !cfg.is_configured() {
                    return Ok(json!(false));
                }
                let result = run_blocking("BACKUP_FAILED", move || {
                    backup::local_change_summary(&settings_copy, &cfg)
                })
                .await?;
                return result.map(|s| json!(s.0)).map_err(|_| "BACKUP_FAILED");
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
                        json!({"ok":true, "manifest":manifest, "recent":recent})
                    })
                }).await?;
                return match res {
                    Ok(result) => Ok(result),
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "backup_now" => {
                if !backup_worker::try_start(app) {
                    return Ok(json!({ "ok": false, "error": "已有备份或恢复任务正在进行，请稍后再试" }));
                }
                invalidate_db(app);
                let cfg_to_save = cfg.clone();
                let confirmed = data["confirmed_head"].as_str().map(str::to_owned);
                let force = data["force"].as_bool().unwrap_or(false);
                let res = match run_blocking("BACKUP_FAILED", move || {
                    backup::run_backup_ex(&settings_copy, &cfg, true, confirmed.as_deref(), force)
                })
                .await
                {
                    Ok(r) => r,
                    Err(_) => {
                        backup_worker::mark_error(app, "备份任务意外中断".into());
                        return Err("BACKUP_FAILED");
                    }
                };
                return match res {
                    Ok(backup::BackupOutcome::RemoteAhead(remote, pending)) => {
                        backup_worker::mark_remote_ahead(app, remote, pending);
                        Ok(json!({
                            "ok": false,
                            "remote_ahead": true,
                            "pending_deltas": pending,
                            "error": "云端有新版本（本地无未同步修改），请点击「一键拉取更新」增量同步。"
                        }))
                    }
                    Ok(backup::BackupOutcome::Conflict(remote, pending)) => {
                        backup_worker::mark_conflict(app, remote, pending);
                        Ok(json!({
                            "ok": false,
                            "conflict": true,
                            "pending_deltas": pending,
                            "error": "本地与云端均有新修改，请点击「冲突合并」对比并解决。"
                        }))
                    }
                    Ok(backup::BackupOutcome::Unchanged) => {
                        backup_worker::mark_unchanged(app);
                        Ok(json!({ "ok": true, "unchanged": true }))
                    }
                    Ok(backup::BackupOutcome::Saved(r)) => {
                        let mut next = state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .config
                            .clone();
                        cfg_to_save.apply_to_settings(&mut next);
                        if next.save().is_ok() {
                            state.lock().unwrap_or_else(|e| e.into_inner()).config = next;
                        }
                        backup_worker::mark_backed_up(app, &r);
                        Ok(json!({ "ok": true, "result": r }))
                    }
                    Err(err) => {
                        backup_worker::mark_error(app, err.clone());
                        Ok(json!({ "ok": false, "error": err }))
                    }
                };
            }
            "backup_pull_latest" => {
                if has_unsaved {
                    return Err("UNSAVED");
                }
                if !backup_worker::try_start(app) {
                    return Ok(json!({ "ok": false, "error": "已有备份或恢复任务正在进行，请稍后再试" }));
                }
                invalidate_db(app);
                let cfg_to_save = cfg.clone();
                let quick = data["incremental_only"].as_bool().unwrap_or(false);
                let res = match run_blocking("BACKUP_FAILED", move || {
                    if quick {
                        return backup_worker::quick_pull(&settings_copy, &cfg);
                    }
                    backup::pull_latest(&settings_copy, &cfg).map(backup_worker::QuickPull::Applied)
                })
                .await
                {
                    Ok(r) => r,
                    Err(_) => {
                        backup_worker::mark_error(app, "拉取任务意外中断".into());
                        return Err("BACKUP_FAILED");
                    }
                };
                use backup_worker::QuickPull;
                return match res {
                    Ok(QuickPull::Conflict(remote, pending)) => {
                        backup_worker::mark_conflict(app, remote, pending);
                        Ok(json!({ "ok": false, "conflict": true }))
                    }
                    Ok(QuickPull::Full(remote, pending)) => {
                        backup_worker::mark_remote_ahead(app, remote, pending);
                        Ok(json!({ "ok": false, "needs_full": true }))
                    }
                    Ok(QuickPull::LocalOnly) => {
                        backup_worker::mark_pending(app);
                        Ok(json!({ "ok": false, "local_only": true }))
                    }
                    Ok(QuickPull::Applied(r)) if quick && r.applied_deltas == 0 => {
                        backup_worker::mark_unchanged(app);
                        Ok(json!({ "ok": true, "result": r }))
                    }
                    Ok(QuickPull::Applied(r)) => {
                        let mut next = state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .config
                            .clone();
                        cfg_to_save.apply_to_settings(&mut next);
                        if !r.library_id.is_empty() {
                            next.library_id = r.library_id.clone();
                        }
                        if next.save().is_ok() {
                            state.lock().unwrap_or_else(|e| e.into_inner()).config = next;
                        }
                        backup_worker::mark_pulled(app, &r, false);
                        let _ = app.emit_to("main", "refresh", ());
                        Ok(json!({ "ok": true, "result": r }))
                    }
                    Err(err) => {
                        backup_worker::mark_error(app, err.clone());
                        Ok(json!({ "ok": false, "error": err }))
                    }
                };
            }
            "backup_compare" => {
                let result = run_blocking("BACKUP_FAILED", move || backup::compare_latest(&settings_copy, &cfg)).await?;
                if let Ok(ref val) = result {
                    let dirty = val["dirty"].as_bool().unwrap_or(false);
                    let local_count = val["count"].as_u64().unwrap_or(0) as usize;
                    let (remote_changes, remote_deltas) = if let Some(plan) = val.get("plan").filter(|v| v.is_object()) {
                        let deltas = plan["delta_count"].as_u64().unwrap_or(0) as usize;
                        let added = plan["remote_added"].as_u64().unwrap_or(0) as usize;
                        let updated = plan["remote_updated"].as_u64().unwrap_or(0) as usize;
                        let deleted = plan["remote_deleted"].as_u64().unwrap_or(0) as usize;
                        let conflicts = plan["conflicts"].as_array().map(|a| a.len()).unwrap_or(0);
                        let total = (added + updated + deleted + conflicts).max(deltas);
                        (total, deltas.max(usize::from(total > 0)))
                    } else {
                        (0, 0)
                    };
                    backup_worker::apply_compare_result(app, dirty, local_count, remote_changes, remote_deltas);
                }
                return Ok(result.unwrap_or_else(|err| json!({"ok":false,"error":err})));
            }
            "backup_analyze_merge" => {
                let snap_id = data["snapshot_id"].as_str().map(str::to_owned);
                let res = run_blocking("BACKUP_FAILED", move || {
                    let plan=backup::analyze_merge(&settings_copy, &cfg, snap_id.as_deref())?;
                    plan.draft_key(&cfg).map(|key|(plan,key))
                })
                .await?;
                return match res {
                    Ok((plan,key)) => Ok(json!({ "ok": true, "plan": plan, "draft_key":key })),
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "backup_resolve_merge" => {
                if has_unsaved {
                    return Err("UNSAVED");
                }
                let snap_id = data["snapshot_id"].as_str().map(str::to_owned);
                let expected = data["target_id"].as_str().ok_or("BAD_REQUEST")?.to_owned();
                let rev = data["local_rev"].as_i64().ok_or("BAD_REQUEST")?;
                let auto_push = data["auto_push"].as_bool().unwrap_or(true);
                let mut resolutions: std::collections::HashMap<String, backup::ConflictChoice> =
                    std::collections::HashMap::new();
                if let Some(obj) = data["resolutions"].as_object() {
                    for (k, v) in obj {
                        let choice = if v.is_object(){
                            serde_json::from_value::<backup::ConflictChoice>(v.clone()).map_err(|_|INVALID)?
                        }else{match v.as_str() {
                            Some("keep_local") => backup::ConflictChoice::KeepLocal,
                            Some("keep_remote") => backup::ConflictChoice::KeepRemote,
                            Some("keep_both") => backup::ConflictChoice::KeepBoth,
                            _ => return Err(INVALID),
                        }};
                        resolutions.insert(k.clone(), choice);
                    }
                }
                if !backup_worker::try_start(app) {
                    return Ok(json!({ "ok": false, "error": "已有备份或恢复任务正在进行，请稍后再试" }));
                }
                invalidate_db(app);
                let cfg_to_save = cfg.clone();
                let res = match run_blocking("BACKUP_FAILED", move || {
                    backup::apply_reviewed_merge(
                        &settings_copy,
                        &cfg,
                        snap_id.as_deref(),
                        resolutions,
                        auto_push,
                        Some((&expected, rev)),
                    )
                })
                .await
                {
                    Ok(r) => r,
                    Err(_) => {
                        backup_worker::mark_error(app, "合并任务意外中断".into());
                        return Err("BACKUP_FAILED");
                    }
                };
                return match res {
                    Ok(r) => {
                        let mut next = state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .config
                            .clone();
                        cfg_to_save.apply_to_settings(&mut next);
                        if !r.library_id.is_empty() {
                            next.library_id = r.library_id.clone();
                        }
                        if next.save().is_ok() {
                            state.lock().unwrap_or_else(|e| e.into_inner()).config = next;
                        }
                        if let Some(ref err) = r.push_error {
                            backup_worker::mark_error(app, format!("合并已完成，推送失败：{err}"));
                        } else if r.pending {
                            backup_worker::mark_pending(app);
                        } else if let Some(ref pr) = r.push_result {
                            backup_worker::mark_backed_up(app, pr);
                        } else {
                            backup_worker::mark_restored(app, &r.head_id);
                        }
                        let _ = app.emit_to("main", "refresh", ());
                        Ok(json!({ "ok": true, "result": r }))
                    }
                    Err(err) => {
                        backup_worker::mark_error(app, err.clone());
                        Ok(json!({ "ok": false, "error": err }))
                    }
                };
            }
            "backup_restore" => {
                if has_unsaved {
                    return Err("UNSAVED");
                }
                let snap_id = data["snapshot_id"].as_str().map(str::to_owned);
                let mode = backup::RestoreMode::from_str(data["mode"].as_str());
                if !backup_worker::try_start(app) {
                    return Ok(json!({ "ok": false, "error": "已有备份或恢复任务正在进行，请稍后再试" }));
                }
                invalidate_db(app);
                let cfg_to_save = cfg.clone();
                let res = match run_blocking("BACKUP_FAILED", move || {
                    backup::restore_snapshot_with_mode(&settings_copy, &cfg, snap_id.as_deref(), mode)
                })
                .await
                {
                    Ok(r) => r,
                    Err(_) => {
                        backup_worker::mark_error(app, "恢复任务意外中断".into());
                        return Err("BACKUP_FAILED");
                    }
                };
                return match res {
                    Ok(r) => {
                        let mut next = state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .config
                            .clone();
                        cfg_to_save.apply_to_settings(&mut next);
                        next.library_id = r.library_id.clone();
                        if next.save().is_err() {
                            let msg = "快照已恢复，但保存本地配置失败，请重试或重新选择库目录".to_owned();
                            backup_worker::mark_error(app, msg.clone());
                            return Ok(json!({ "ok": false, "error": msg }));
                        }
                        state.lock().unwrap_or_else(|e| e.into_inner()).config = next;
                        if r.mode == "merge" {
                            backup_worker::mark_pending(app);
                        } else {
                            backup_worker::mark_restored(app, &r.snapshot_id);
                        }
                        let _ = app.emit_to("main", "refresh", ());
                        Ok(json!({ "ok": true, "result": r }))
                    }
                    Err(err) => {
                        backup_worker::mark_error(app, err.clone());
                        Ok(json!({ "ok": false, "error": err }))
                    }
                };
            }
            _ => unreachable!(),
        }
    }
    if window.label() == "main" && matches!(op.as_str(), "report_generate" | "report_push_bark") {
        if op == "report_push_bark" {
            let id = data["id"].as_str().ok_or(INVALID)?.to_owned();
            let cfg = {
                let s = state.lock().unwrap_or_else(|e| e.into_inner());
                let c = &s.config;
                if !c.bark_enabled || c.bark_url.trim().is_empty() {
                    return Err("BARK_INVALID_URL");
                }
                c.clone()
            };
            let rep = with_db(app, &cfg, |db| reports::get_report(db, &id))?;
            let bark_url = cfg.bark_url;
            let bark_group = cfg.bark_group;
            let title = rep.title;
            let body = reports::bark_preview(&rep.content);
            run_blocking("BARK_FAILED", move || {
                reminders::bark(&bark_url, &bark_group, &title, &body)
            })
            .await??;
            return Ok(json!({ "ok": true }));
        }

        let period = data["period"].as_str().unwrap_or("weekly").to_owned();
        if !matches!(period.as_str(), "daily" | "weekly" | "monthly" | "custom") {
            return Err(INVALID);
        }
        let mode = if data["mode"].as_str() == Some("auto") {
            "auto".to_owned()
        } else {
            "manual".to_owned()
        };
        let date_from = data["date_from"].as_str().ok_or(INVALID)?.to_owned();
        let date_to = data["date_to"].as_str().ok_or(INVALID)?.to_owned();
        let types = str_array(&data["types"], true);
        let tag = data["tag"].as_str().unwrap_or("").trim().to_owned();
        let include_done_tasks = data["include_done_tasks"].as_bool().unwrap_or(true);
        let instruction = data["instruction"].as_str().unwrap_or("").trim().to_owned();
        let auto_save_note = data["auto_save_note"].as_bool().unwrap_or(false);
        let push_bark = data["push_bark"].as_bool().unwrap_or(false);
        let replace_id = data["replace_id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);

        let (cfg, endpoint) = {
            let s = state.lock().unwrap_or_else(|e| e.into_inner());
            let c = &s.config;
            (c.clone(), c.llm_endpoint()?)
        };
        let ctx = with_db(app, &cfg, |db| {
            reports::collect_sources(db, &date_from, &date_to, &types, &tag, include_done_tasks)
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
                &endpoint, &gen_period, &gen_from, &gen_to, &gen_types, &gen_tag, &ctx, &gen_inst,
            )
        })
        .await?;

        return match result {
            Ok(content) => {
                let rep = reports::AiReport {
                    id: replace_id.unwrap_or_else(uuid),
                    period: period.clone(),
                    mode,
                    title: reports::build_report_title(&period, &date_from, &date_to, &types),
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
                let saved_note_id = with_db(app, &cfg, |db| {
                    reports::save_report(db, &rep)?;
                    if auto_save_note {
                        Ok(reports::save_report_as_note(db, &rep)
                            .ok()
                            .and_then(|v| v["id"].as_str().map(str::to_owned)))
                    } else {
                        Ok(None)
                    }
                })?;
                let mut pushed_bark = false;
                if push_bark && cfg.bark_enabled && !cfg.bark_url.trim().is_empty() {
                    let url = cfg.bark_url.clone();
                    let group = cfg.bark_group.clone();
                    let title = rep.title.clone();
                    let preview = reports::bark_preview(&rep.content);
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        let _ = reminders::bark(&url, &group, &title, &preview);
                    })
                    .await;
                    pushed_bark = true;
                }
                let _ = app.emit_to("main", "refresh", ());
                let _ = app.emit_to("main", "reports_updated", ());
                Ok(json!({
                    "ok": true,
                    "report": rep,
                    "saved_note_id": saved_note_id,
                    "pushed_bark": pushed_bark
                }))
            }
            Err(err) => Ok(json!({ "ok": false, "error": err })),
        };
    }
    if window.label() == "main"
        && matches!(
            op.as_str(),
            "test_notification"
                | "test_llm"
                | "project_ai_summary"
                | "merge_ai_preview"
                | "backup_pick_dir"
                | "select"
                | "attach"
                | "asset"
                | "reveal_asset"
                | "export"
                | "preview_import"
                | "import"
                | "copy_image"
        )
    {
        match op.as_str() {
            "test_notification" => {
                match data["method"].as_str() {
                    Some("system") => {
                        reminders::system(app.clone(), "测试提醒 · 已开启 Windows 通知")
                            .map_err(|_| "NOTIFICATIONS_OFF")?;
                    }
                    Some("popup") => toast(app, "测试提醒 · 拾念桌面浮窗"),
                    Some("bark") => {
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
                            reminders::bark(
                                &url,
                                &group,
                                "拾念 · 测试推送",
                                "Bark 已连通，提醒到期时将推送到你的 iPhone",
                            )
                        })
                        .await??;
                    }
                    _ => return Err(INVALID),
                }
                return Ok(Value::Null);
            }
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
                    Err(err) => Ok(json!({
                        "ok": false,
                        "error": err
                    })),
                };
            }
            "project_ai_summary" => {
                let id = data["id"].as_str().ok_or(INVALID)?.to_owned();
                let cfg = state.lock().unwrap_or_else(|e| e.into_inner()).config.clone();
                if !cfg.llm_enabled {
                    return Err("LLM_DISABLED");
                }
                let endpoint = llm::resolve_endpoint(
                    &cfg.llm_provider,
                    &cfg.llm_base_url,
                    &cfg.llm_model,
                    &cfg.llm_api_key,
                )?;
                let prompt = with_db(app, &cfg, |db| projects::build_summary_prompt(db, &id))?;
                let res = run_blocking("LLM_FAILED", move || {
                    projects::generate_ai_summary(&endpoint, &prompt)
                })
                .await?;
                return match res {
                    Ok(summary) => {
                        with_db(app, &cfg, |db| projects::save_summary(db, &id, &summary))?;
                        let _ = app.emit_to("main", "refresh", ());
                        Ok(json!({ "ok": true, "summary": summary }))
                    }
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "merge_ai_preview" => {
                let cfg = state.lock().unwrap_or_else(|e| e.into_inner()).config.clone();
                if !cfg.llm_enabled {
                    return Err("LLM_DISABLED");
                }
                let endpoint = llm::resolve_endpoint(
                    &cfg.llm_provider,
                    &cfg.llm_base_url,
                    &cfg.llm_model,
                    &cfg.llm_api_key,
                )?;
                let prepared = with_db(app, &cfg, |db| merge::build_ai_merge_prompt(db, &data))?;
                let res = run_blocking("LLM_FAILED", move || {
                    merge::generate_ai_merge(&endpoint, &prepared)
                })
                .await?;
                return match res {
                    Ok((suggested_title, content)) => Ok(json!({
                        "ok": true,
                        "title": suggested_title,
                        "content": content
                    })),
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "backup_pick_dir" => {
                let dir = run_blocking("CANCEL", || rfd::FileDialog::new().pick_folder())
                    .await?
                    .ok_or("CANCEL")?;
                return Ok(json!({ "path": dir.to_string_lossy() }));
            }
            "select" => {
                let (mode, old) = {
                    let s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if s.draft || !s.failed.is_empty() {
                        return Err("UNSAVED");
                    }
                    (data["mode"].as_str().ok_or(INVALID)?.to_owned(), s.config.clone())
                };
                let path = if mode == "default" {
                    old.path.clone()
                } else {
                    run_blocking("CANCEL", || rfd::FileDialog::new().pick_folder())
                        .await?
                        .ok_or("CANCEL")?
                };
                invalidate_db(app);
                let next = run_blocking("LIBRARY_UNAVAILABLE", move || {
                    old.select(path, if mode == "default" { "create" } else { &mode })
                })
                .await??;
                next.save()?;
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                s.config = next;
                s.package = None;
                return Ok(Value::Null);
            }
            "attach" => {
                let cfg = state.lock().unwrap_or_else(|e| e.into_inner()).config.clone();
                let parent = data["id"].as_str().map(str::to_owned);
                let app_h = app.clone();
                return run_blocking("WRITE_FAILED", move || {
                    let path = rfd::FileDialog::new()
                        .add_filter(
                            "原件",
                            &["png", "jpg", "jpeg", "html", "htm", "pdf", "md", "markdown"],
                        )
                        .pick_file()
                        .ok_or("CANCEL")?;
                    with_db(&app_h, &cfg, |db| {
                        archive::attach(db, parent.as_deref(), &path)
                    })
                })
                .await?;
            }
            "reveal_asset" => {
                let cfg = state.lock().unwrap_or_else(|e| e.into_inner()).config.clone();
                let id = data["id"].as_str().ok_or(INVALID)?.to_owned();
                let copy = data["copy"] == true;
                let app_h = app.clone();
                return run_blocking("READ_FAILED", move || {
                    let path = with_db(&app_h, &cfg, |db| {
                        if copy {
                            archive::asset_copy(db, &id).map(Some)
                        } else {
                            archive::asset_source(db, &id)
                        }
                    })?;
                    let Some(path) = path else {
                        return Ok(json!(false));
                    };
                    std::process::Command::new("explorer.exe")
                        .arg("/select,")
                        .arg(path)
                        .spawn()
                        .map_err(|_| "EXPLORER_FAILED")?;
                    Ok(json!(true))
                })
                .await?;
            }
            "asset" => {
                let cfg = state.lock().unwrap_or_else(|e| e.into_inner()).config.clone();
                let id = data["id"].as_str().ok_or(INVALID)?.to_owned();
                let app_h = app.clone();
                return run_blocking("READ_FAILED", move || {
                    let bytes = with_db(&app_h, &cfg, |db| archive::asset(db, &id))?;
                    Ok(json!(STANDARD.encode(bytes)))
                })
                .await?;
            }
            "export" => {
                let cfg = state.lock().unwrap_or_else(|e| e.into_inner()).config.clone();
                let only = data["id"].as_str().map(str::to_owned);
                let app_h = app.clone();
                return run_blocking("WRITE_FAILED", move || {
                    let dir = rfd::FileDialog::new().pick_folder().ok_or("CANCEL")?;
                    with_db(&app_h, &cfg, |db| {
                        archive::export(db, &dir, only.as_deref())
                    })
                })
                .await?;
            }
            "preview_import" => {
                let cfg = state.lock().unwrap_or_else(|e| e.into_inner()).config.clone();
                let app_h = app.clone();
                let (path, report) = run_blocking("READ_FAILED", move || {
                    let path = rfd::FileDialog::new().pick_folder().ok_or("CANCEL")?;
                    let report = with_db(&app_h, &cfg, |db| archive::import(db, &path, None))?;
                    Ok::<_, &'static str>((path, report))
                })
                .await??;
                state.lock().unwrap_or_else(|e| e.into_inner()).package = Some(path);
                return Ok(report);
            }
            "import" => {
                let (cfg, path) = {
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    (s.config.clone(), s.package.take().ok_or(INVALID)?)
                };
                let app_h = app.clone();
                return run_blocking("WRITE_FAILED", move || {
                    with_db(&app_h, &cfg, |db| archive::import(db, &path, Some(&data)))
                })
                .await?;
            }
            "copy_image" => {
                let cfg = state.lock().unwrap_or_else(|e| e.into_inner()).config.clone();
                let id = data["id"].as_str().ok_or(INVALID)?.to_owned();
                let app_h = app.clone();
                run_blocking("CLIPBOARD_FAILED", move || {
                    let bytes = with_db(&app_h, &cfg, |db| image_bytes(db, &id))?;
                    clipboard::copy_image(&bytes)
                })
                .await??;
                return Ok(Value::Null);
            }
            _ => unreachable!(),
        }
    }
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    if window.label() == "quick" {
        let target = s.target;
        match op.as_str() {
            "exit_ready" => {
                if s.pending_exit.as_deref() != Some(data["token"].as_str().ok_or(INVALID)?) {
                    return Err(INVALID);
                }
                s.pending_exit = None;
                drop(s);
                if data["ok"] == true {
                    app.exit(0);
                } else {
                    let _ = app.emit_to("main", "exit_blocked", ());
                }
                return Ok(Value::Null);
            }
            "journal_info" => {
                let cfg = s.config.clone();
                drop(s);
                return with_db(app, &cfg, |db| {
                    let mut info = journal::today_info(db)?;
                    info["ai"] = json!(cfg.journal_summary_active());
                    Ok(info)
                });
            }
            "draft_read" => {
                let mut draft = s.config.read_draft()?;
                if draft.is_object() {
                    s.source = if s.config.source {
                        draft["app"].as_str().map(str::to_owned)
                    } else {
                        None
                    };
                    draft["app"] = json!(s.source);
                }
                return Ok(draft);
            }
            "draft_write" => {
                if !s.config.source && data["value"].is_object() {
                    data["value"]["app"] = Value::Null;
                }
                s.config.write_draft(&data["value"])?;
                return Ok(Value::Null);
            }
            "projects" => {
                let cfg = s.config.clone();
                drop(s);
                return with_db(app, &cfg, |db| projects::list_projects(db));
            }
            "save" => {
                if s.config.source && data["keep"] == true {
                    if let Some(name) = &s.source {
                        data["source"] = json!({"app":name})
                    }
                }
                let obj = data.as_object_mut().ok_or(INVALID)?;
                obj.remove("keep");
                let project_id = obj
                    .remove("project_id")
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .filter(|s| !s.trim().is_empty());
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
                        .map_or(true, |s| s.trim().is_empty())
                {
                    obj.insert("content".into(), json!("图片"));
                }
                let cfg = s.config.clone();
                drop(s);
                let diary = data["type"] == "日记";
                let summarize = diary && cfg.journal_summary_active();
                let saved = with_db(app, &cfg, |db| {
                    let res = quick_save(db, data, png_bytes.as_deref(), summarize)?;
                    if let (Some(pid), Some(iid)) = (project_id.as_deref(), res["id"].as_str()) {
                        let _ = projects::add_items(
                            db,
                            &json!({ "project_id": pid, "item_ids": [iid] }),
                            cfg.auto_organize_on_project,
                        );
                    }
                    Ok(res)
                })?;
                if summarize {
                    llm_worker::wake();
                } else if !diary && png_bytes.is_none() {
                    if let Some(id) = saved["id"].as_str() {
                        llm_worker::enqueue_if_active(&cfg, id);
                    }
                }
                let cleared = cfg.write_draft(&Value::Null).is_ok();
                state.lock().unwrap_or_else(|e| e.into_inner()).draft = false;
                let _ = app.emit_to("main", "refresh", ());
                toast(
                    app,
                    if cleared && diary {
                        if saved["appended"] == true { "已追加到今日日记" } else { "已保存今日日记" }
                    } else if cleared {
                        "已保存到收件箱"
                    } else {
                        "已保存，但旧草稿清理失败"
                    },
                );
            }
            "hide" => {
                s.draft = data["draft"] == true;
                drop(s);
            }
            _ => return Err("FORBIDDEN"),
        }
        hide_and_restore(&window, target);
        return Ok(Value::Null);
    }
    if window.label() == "retrieve" {
        if op == "hide" {
            let target = s.target;
            drop(s);
            hide_and_restore(&window, target);
            return Ok(Value::Null);
        }
        let cfg = s.config.clone();
        let target = s.target;
        drop(s);
        match op.as_str() {
            "paste" | "copy_only" => {
                with_db(app, &cfg, |db| copy_reusable_item(db, &data))?;
                let do_paste = op == "paste" && target.can_paste();
                let app = app.clone();
                let _ = window.hide();
                std::thread::spawn(move || {
                    target.restore();
                    if do_paste && target.paste() {
                        toast(&app, "已粘贴到光标处");
                    } else {
                        toast(&app, "已复制到剪贴板");
                    }
                });
                return Ok(Value::Null);
            }
            "list" => {
                let view = match data["view"].as_str() {
                    Some("all") => "all",
                    _ => "reuse",
                };
                return with_db_read(app, &cfg, |db| list(db, view, &data["params"]));
            }
            "get" => {
                let id = data["id"].as_str().ok_or(INVALID)?;
                return with_db_read(app, &cfg, |db| get(db, id, false));
            }
            "change" => {
                if data["action"].as_str() != Some("star") {
                    return Err("FORBIDDEN");
                }
                with_db(app, &cfg, |db| change(db, &data))?;
                let _ = app.emit_to("main", "refresh", ());
                return Ok(Value::Null);
            }
            "create" => {
                let created = with_db(app, &cfg, |db| capture(db, "manual", data))?;
                let _ = app.emit_to("main", "refresh", ());
                return Ok(created);
            }
            _ => return Err("FORBIDDEN"),
        }
    }
    if window.label() != "main" {
        return Err("FORBIDDEN");
    }
    let c = &s.config;
    match op.as_str() {
        "llm_status" => {
            let cfg = c.clone();
            drop(s);
            return with_db_read(app, &cfg, |db| llm::queue_stats(db));
        }
        "llm_backfill" => {
            if !c.llm_enabled || !c.llm_auto_classify { return Err("LLM_DISABLED"); }
            c.llm_endpoint()?;
            let cfg = c.clone();
            drop(s);
            let count = with_db(app, &cfg, llm::auto::backfill)?;
            let _ = app.emit_to("main", "llm_progress", ());
            llm_worker::wake();
            return Ok(json!(count));
        }
        "llm_retry" => {
            let cfg = c.clone();
            drop(s);
            let count = with_db(app, &cfg, |db| llm::retry_failed(db))?;
            llm_worker::wake();
            return Ok(json!({ "count": count }));
        }
        "llm_clear_summary" => {
            let id = data["id"].as_str().ok_or(INVALID)?;
            let cfg = c.clone();
            drop(s);
            with_db(app, &cfg, |db| llm::clear_ai_summary(db, id))?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(Value::Null);
        }
        "report_list" => {
            let cfg = c.clone();
            drop(s);
            let period = data["period"].as_str();
            let list = with_db_read(app, &cfg, |db| reports::list_reports(db, period))?;
            return Ok(json!({
                "reports": list,
                "schedules": cfg.report_schedules
            }));
        }
        "report_sources" => {
            let cfg = c.clone();
            drop(s);
            let ids = str_array(&data["ids"], false);
            return Ok(json!(with_db_read(app, &cfg, |db| reports::source_summaries(
                db, &ids
            ))?));
        }
        "report_preview" => {
            let cfg = c.clone();
            drop(s);
            let date_from = data["date_from"].as_str().ok_or(INVALID)?;
            let date_to = data["date_to"].as_str().ok_or(INVALID)?;
            let types = str_array(&data["types"], false);
            let tag = data["tag"].as_str().unwrap_or("");
            let include_done_tasks = data["include_done_tasks"].as_bool().unwrap_or(true);
            let ctx = with_db_read(app, &cfg, |db| {
                reports::collect_sources(db, date_from, date_to, &types, tag, include_done_tasks)
            })?;
            return Ok(json!({
                "item_count": ctx.items.len(),
                "done_task_count": ctx.done_tasks.len()
            }));
        }
        "report_delete" => {
            let id = data["id"].as_str().ok_or(INVALID)?;
            let cfg = c.clone();
            drop(s);
            with_db(app, &cfg, |db| reports::delete_report(db, id))?;
            let _ = app.emit_to("main", "reports_updated", ());
            return Ok(Value::Null);
        }
        "report_save_note" => {
            let id = data["id"].as_str().ok_or(INVALID)?;
            let cfg = c.clone();
            drop(s);
            let created = with_db(app, &cfg, |db| {
                let rep = reports::get_report(db, id)?;
                reports::save_report_as_note(db, &rep)
            })?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(created);
        }
        "report_schedules_save" => {
            let schedules: shinian::library::ReportSchedules =
                serde_json::from_value(data).map_err(|_| INVALID)?;
            let mut next = c.clone();
            next.report_schedules = schedules;
            next.save()?;
            s.config = next;
            llm_worker::wake();
            return Ok(json!({ "ok": true }));
        }
        "project_list" => {
            let cfg = c.clone();
            drop(s);
            return with_db_read(app, &cfg, |db| projects::list_projects(db));
        }
        "project_detail" => {
            let id = data["id"].as_str().ok_or(INVALID)?;
            let cfg = c.clone();
            drop(s);
            return with_db_read(app, &cfg, |db| projects::get_project(db, id));
        }
        "project_create" => {
            let cfg = c.clone();
            drop(s);
            let res = with_db(app, &cfg, |db| {
                projects::create_project(db, &data, cfg.auto_organize_on_project)
            })?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(res);
        }
        "project_update" => {
            let cfg = c.clone();
            drop(s);
            let res = with_db(app, &cfg, |db| {
                projects::update_project(db, &data, cfg.auto_organize_on_project)
            })?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(res);
        }
        "project_delete" => {
            let id = data["id"].as_str().ok_or(INVALID)?;
            let cfg = c.clone();
            drop(s);
            let res = with_db(app, &cfg, |db| projects::delete_project(db, id))?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(res);
        }
        "project_add_items" => {
            let cfg = c.clone();
            drop(s);
            let res = with_db(app, &cfg, |db| {
                projects::add_items(db, &data, cfg.auto_organize_on_project)
            })?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(res);
        }
        "project_remove_item" => {
            let cfg = c.clone();
            drop(s);
            let res = with_db(app, &cfg, |db| projects::remove_item(db, &data))?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(res);
        }
        "project_set_item" => {
            let cfg = c.clone();
            drop(s);
            let res = with_db(app, &cfg, |db| {
                projects::set_item_projects(db, &data, cfg.auto_organize_on_project)
            })?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(res);
        }
        "project_reorder" => {
            let cfg = c.clone();
            drop(s);
            let res = with_db(app, &cfg, |db| projects::reorder_item(db, &data))?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(res);
        }
        "merge_items" => {
            let cfg = c.clone();
            drop(s);
            let res = with_db(app, &cfg, |db| merge::merge_items(db, &data))?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(res);
        }
        "merge_undo" => {
            let cfg = c.clone();
            drop(s);
            let res = with_db(app, &cfg, |db| merge::undo_merge(db, &data))?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(res);
        }
        "backup_status" => {
            drop(s);
            let mut result = serde_json::to_value(backup_worker::status()).unwrap_or(Value::Null);
            result["progress"] = json!(backup::current_progress());
            return Ok(result);
        }
        "backup_dismiss_newer" => {
            drop(s);
            backup_worker::dismiss_remote_newer(app);
            return Ok(Value::Null);
        }
        "watch" => {
            reminders::start(app.clone());
            llm_worker::start(app.clone());
            backup_worker::start(app.clone());
        }
        "bootstrap" => {
            let cfg = c.clone();
            let mut info = info_json(&s, false);
            drop(s);
            let ready = with_db(app, &cfg, |_| Ok(())).is_ok();
            info["ready"] = json!(ready);
            if ready {
                let (overview, page, detail, latest) = with_db(app, &cfg, |db| {
                    let overview = organize::run(db, "overview", &Value::Null)?;
                    let page = if data["startPage"] == "today" {
                        json!({"items":[],"next_cursor":null})
                    } else {
                        let mut page = list(db, "inbox", &json!({}))?;
                        page["programs"] = json!(inbox_sources(db)?);
                        page
                    };
                    let detail = if let Some(first_id) = page["items"]
                        .as_array()
                        .and_then(|arr| arr.first())
                        .and_then(|item| item["id"].as_str())
                    {
                        Some(get_item_with_image(db, first_id, false)?)
                    } else {
                        None
                    };
                    let latest: Option<i64> = db
                        .query_row("SELECT max(rowid) FROM item", [], |r| r.get(0))
                        .unwrap_or(None);
                    Ok((overview, page, detail, latest))
                })?;
                return Ok(json!({
                    "info": info,
                    "overview": overview,
                    "page": page,
                    "detail": detail,
                    "latest": latest
                }));
            }
            return Ok(json!({ "info": info }));
        }
        "info" => {
            let cfg = c.clone();
            let mut info = info_json(&s, false);
            drop(s);
            info["ready"] = json!(with_db(app, &cfg, |_| Ok(())).is_ok());
            return Ok(info);
        }
        "folder" => {
            std::process::Command::new("explorer.exe")
                .arg(&c.path)
                .spawn()
                .map_err(|_| "LIBRARY_UNAVAILABLE")?;
        }
        "settings" => {
            let mut next: Settings = serde_json::from_value(data).map_err(|_| INVALID)?;
            let old = c.clone();
            let had_warning = !s.warning.is_empty();
            drop(s);
            next.path = old.path.clone();
            next.library_id = old.library_id.clone();
            if matches!(next.reminder_method.as_str(), "app" | "popup" | "system") {
                next.notifications = next.reminder_method == "system";
            } else {
                next.reminder_method = if next.notifications { "system" } else { "app" }.into();
            }
            let changed = (
                next.flash.as_str(),
                next.clip.as_str(),
                next.quick.as_str(),
                next.main.as_str(),
                next.retrieve.as_str(),
            ) != (
                &old.flash,
                &old.clip,
                &old.quick,
                &old.main,
                &old.retrieve,
            );
            if let Err(e) = (if changed {
                shortcuts(app, &next)
            } else {
                Ok(())
            })
            .and_then(|_| next.save())
            {
                if changed {
                    let _ = shortcuts(app, &old);
                }
                return Err(e);
            }
            let clear_warning = changed || (had_warning && shortcuts(app, &next).is_ok());
            let mut s = state.lock().unwrap();
            if clear_warning {
                s.warning.clear()
            }
            if !next.source {
                s.source = None;
                let _ = app.emit_to("quick", "privacy", ());
            }
            let wake_llm = next.llm_enabled;
            let wake_backup = next.backup_enabled;
            s.config = next;
            drop(s);
            if wake_llm {
                llm_worker::wake();
            }
            if wake_backup {
                backup_worker::notify_input();
                backup_worker::wake();
            }
        }
        "quick" | "journal" | "flash" => trigger(app, &op),
        "copy" => copy(data["text"].as_str().ok_or(INVALID)?)?,
        "open_url" => native::open_url(data["url"].as_str().ok_or(INVALID)?)?,
        "retry" | "discard" | "recover" => {
            let i = s
                .failed
                .iter()
                .position(|f| f.data["request_id"] == data["id"])
                .ok_or(INVALID)?;
            let snapshot = &s.failed[i];
            if op == "recover" {
                snapshot.recover()?;
                return Ok(Value::Null);
            }
            if op == "retry" {
                let saved = snapshot.save(c)?;
                if snapshot.is_text() {
                    if let Some(id) = saved["id"].as_str() {
                        llm_worker::enqueue_if_active(c, id);
                    }
                }
            }
            s.failed.remove(i);
        }
        "exit" => {
            if s.draft {
                let token = uuid();
                s.pending_exit = Some(token.clone());
                drop(s);
                app.emit_to("quick", "flush_exit", &token)
                    .map_err(|_| "WRITE_FAILED")?;
                let app = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(15));
                    let state = app.state::<Shared>();
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if s.pending_exit.as_ref() == Some(&token) {
                        s.pending_exit = None;
                        drop(s);
                        let _ = app.emit_to("main", "exit_blocked", ());
                    }
                });
            } else {
                drop(s);
                app.exit(0);
            }
        }
        "ready" => {
            drop(s);
            show_main_once(app);
            prewarm_windows(app.clone());
        }
        "hide" => {
            drop(s);
            let _ = window.hide();
        }
        "latest" => {
            let cfg = c.clone();
            drop(s);
            return with_db_read(app, &cfg, |db| {
                db.query_row("SELECT max(rowid) FROM item", [], |r| {
                    r.get::<_, Option<i64>>(0)
                })
                .map(|id| json!(id))
                .map_err(|_| "READ_FAILED")
            });
        }
        "list" => {
            let cfg = c.clone();
            drop(s);
            return with_db_read(app, &cfg, |db| {
                let view = data["view"].as_str().ok_or(INVALID)?;
                let params = &data["params"];
                let mut page = list(db, view, params)?;
                if params["cursor"].is_null()
                    && params["query"].as_str().unwrap_or("").is_empty()
                {
                    if view == "inbox" {
                        page["programs"] = json!(inbox_sources(db)?);
                    } else if view == "all" {
                        page["programs"] = json!(all_sources(db)?);
                        page["types"] = json!(all_types(db)?);
                    }
                }
                Ok(page)
            });
        }
        "types" => {
            let cfg = c.clone();
            drop(s);
            return with_db_read(app, &cfg, |db| Ok(json!(all_types(db)?)));
        }
        "text_history" => {
            let cfg = c.clone();
            drop(s);
            return with_db_read(app, &cfg, |db| versions::history_page(db, &data));
        }
        "sources" => {
            let cfg = c.clone();
            drop(s);
            return with_db_read(app, &cfg, |db| Ok(json!(sources(db)?)));
        }
        "get" => {
            let cfg = c.clone();
            drop(s);
            return with_db_read(app, &cfg, |db| {
                let id = data["id"].as_str().ok_or(INVALID)?;
                get_item_with_image(db, id, data["trash"] == true)
            });
        }
        _ => {
            let cfg = c.clone();
            drop(s);
            return with_db(app, &cfg, |db| match op.as_str() {
                "copy_item" => {
                    copy_reusable_item(db, &data)?;
                    Ok(Value::Null)
                }
                "create" => {
                    let saved = capture(db, "manual", data)?;
                    if let Some(id) = saved["id"].as_str() {
                        llm_worker::queue_saved(db, &cfg, id);
                    }
                    Ok(saved)
                }
                "bulk_action" => bulk_action(db, &data),
                "clear_inbox" => clear_inbox(db),
                "change" => {
                    let edited = data["action"] == "edit" && cfg.llm_organize_active()
                        && get(db, data["id"].as_str().ok_or(INVALID)?, false)?["content"] != data["content"];
                    change(db, &data)?;
                    if edited {
                        llm_worker::queue_saved(db, &cfg, data["id"].as_str().ok_or(INVALID)?);
                    }
                    Ok(Value::Null)
                }
                _ => organize::run(db, &op, &data),
            });
        }
    }
    Ok(Value::Null)
}

fn main() {
    shinian::log::info("app", "desktop starting");
    let config = Settings::load().unwrap_or_default();
    tauri::Builder::default()
        .manage(Mutex::new(State {
            config: config.clone(),
            ..Default::default()
        }))
        .manage(DbPool::default())
        .manage(ReadDbPool(Mutex::new(shinian::library::CachedDb::default())))
        .invoke_handler(tauri::generate_handler![call])
        .plugin(tauri_plugin_single_instance::init(|a, _, _| {
            show(&window(a, "main"))
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            let warning = shortcuts(app.handle(), &config)
                .err()
                .unwrap_or("")
                .to_owned();
            app.state::<Shared>().lock().unwrap().warning = warning;
            let menu = MenuBuilder::new(app)
                .text("quick", "快速输入")
                .text("flash", "保存剪贴板")
                .text("retrieve", "快速调用")
                .separator()
                .text("inbox", "打开收件箱")
                .text("reuse", "快捷复用")
                .text("reminders", "查看提醒")
                .text("tasks", "查看待办")
                .text("retry", "待重试")
                .text("settings", "设置")
                .separator()
                .text("exit", "退出")
                .build()?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("拾念")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show(&window(tray.app_handle(), "main"));
                    }
                })
                .on_menu_event(|app, event| trigger(app, event.id().as_ref()))
                .build(app)?;
            let fallback_app = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(2500));
                show_main_once(&fallback_app);
            });
            Ok(())
        })
        .on_window_event(|w, e| match e {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = w.emit_to(w.label(), "close", ());
            }
            tauri::WindowEvent::Focused(true) => {
                if matches!(w.label(), "main" | "quick" | "retrieve") {
                    backup_worker::notify_focus();
                }
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("启动失败");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_defaults_include_main_shortcut_and_keep_backwards_compat() {
        let def = Settings::default();
        assert_eq!(def.main, "Ctrl+Alt+M");
        assert_eq!(def.flash, "Ctrl+Alt+C");
        assert_eq!(def.quick, "Ctrl+Alt+I");
        assert_eq!(def.retrieve, "Ctrl+Alt+K");

        let legacy: Settings = serde_json::from_str(r#"{"flash":"Ctrl+Alt+1","quick":"Ctrl+Alt+2"}"#).unwrap();
        assert_eq!(legacy.flash, "Ctrl+Alt+1");
        assert_eq!(legacy.quick, "Ctrl+Alt+2");
        assert_eq!(legacy.main, "Ctrl+Alt+M");
        assert_eq!(legacy.retrieve, "Ctrl+Alt+K");
    }

    #[test]
    fn validate_shortcuts_detects_all_conflict_types() {
        let ok = validate_shortcuts(
            &[
                ("flash", "选区闪存", "Ctrl+Alt+C"),
                ("quick", "快速浮窗", "Ctrl+Alt+I"),
                ("main", "打开主页面", "Ctrl+Alt+M"),
                ("retrieve", "快速调用", "Ctrl+Alt+K"),
            ],
            |_| true,
        );
        assert_eq!(ok["flash"], "");
        assert_eq!(ok["quick"], "");
        assert_eq!(ok["main"], "");
        assert_eq!(ok["retrieve"], "");

        let dup = validate_shortcuts(
            &[
                ("flash", "选区闪存", "Ctrl+Alt+M"),
                ("quick", "快速浮窗", "Ctrl+Alt+I"),
                ("main", "打开主页面", "Ctrl+Alt+M"),
                ("retrieve", "快速调用", "Ctrl+Alt+K"),
            ],
            |_| true,
        );
        assert_eq!(dup["flash"], "与「打开主页面」快捷键冲突");
        assert_eq!(dup["quick"], "");
        assert_eq!(dup["main"], "与「选区闪存」快捷键冲突");
        assert_eq!(dup["retrieve"], "");

        let copy = validate_shortcuts(
            &[
                ("flash", "选区闪存", "Ctrl+C"),
                ("quick", "快速浮窗", "Ctrl+Insert"),
                ("main", "打开主页面", "Ctrl+Alt+M"),
                ("retrieve", "快速调用", "Ctrl+Alt+K"),
            ],
            |_| true,
        );
        assert!(copy["flash"].as_str().unwrap().contains("复制"));
        assert!(copy["quick"].as_str().unwrap().contains("复制"));
        assert_eq!(copy["main"], "");
        assert_eq!(copy["retrieve"], "");

        let occupied_key: Shortcut = "Ctrl+Alt+M".parse().unwrap();
        let occupied = validate_shortcuts(
            &[
                ("flash", "选区闪存", "Ctrl+Alt+C"),
                ("quick", "快速浮窗", "Ctrl+Alt+I"),
                ("main", "打开主页面", "Ctrl+Alt+M"),
                ("retrieve", "快速调用", "Ctrl+Alt+K"),
            ],
            |sc| sc != occupied_key,
        );
        assert_eq!(occupied["flash"], "");
        assert_eq!(occupied["quick"], "");
        assert_eq!(occupied["main"], "已被系统或其他应用占用");
        assert_eq!(occupied["retrieve"], "");
    }

    #[test]
    fn toggle_main_minimizes_only_when_visible_unminimized_and_focused() {
        assert!(should_minimize_main(true, false, true));
        assert!(!should_minimize_main(false, false, false));
        assert!(!should_minimize_main(true, true, false));
        assert!(!should_minimize_main(true, false, false));
    }
}
