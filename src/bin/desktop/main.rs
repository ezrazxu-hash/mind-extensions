#![windows_subsystem = "windows"]
mod backup_worker;
mod clipboard;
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
    Mutex, Once,
};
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
    failed: Vec<Snapshot>,
    warning: String,
}
type Shared = Mutex<State>;
static MAIN_SHOWN: AtomicBool = AtomicBool::new(false);

fn window(app: &AppHandle, name: &str) -> WebviewWindow {
    if let Some(w) = app.get_webview_window(name) {
        return w;
    }
    let url = WebviewUrl::App("index.html".into());
    let created = match name {
        "quick" => WebviewWindowBuilder::new(app, "quick", url)
            .title("快速输入")
            .visible(false)
            .inner_size(560.0, 365.0)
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
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(duration));
        if VERSION.load(Ordering::Relaxed) == n {
            let _ = w.hide();
        }
    });
}
fn flash_badge(app: &AppHandle, anchor: Option<(i32, i32)>) {
    static VERSION: AtomicUsize = AtomicUsize::new(0);
    let n = VERSION.fetch_add(1, Ordering::Relaxed) + 1;
    let w = window(app, "flash_badge");
    let _ = native::position_near_point(&w, anchor);
    let _ = w.emit_to("flash_badge", "flash_ok", n);
    let _ = w.show();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1180));
        if VERSION.load(Ordering::Relaxed) == n {
            let _ = w.hide();
        }
    });
}
fn trigger(app: &AppHandle, action: &str) {
    let app = app.clone();
    let action = action.to_owned();
    let mut target = Target::current();
    std::thread::spawn(move || {
        let state = app.state::<Shared>();
        let mut s = state.lock().unwrap();
        if matches!(action.as_str(), "quick" | "flash" | "selection" | "retrieve") {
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
            if action == "quick" {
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
                let _ = w.emit_to("quick", "opened", &s.source);
                return;
            }
            let selected = action == "selection";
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
            match snapshot.save(&s.config) {
                Ok(saved) => {
                    if snapshot.is_text() {
                        if let Some(id) = saved["id"].as_str() {
                            llm_worker::enqueue_if_active(&s.config, id);
                        }
                    }
                    let _ = app.emit_to("main", "refresh", ());
                    flash_badge(&app, anchor);
                }
                Err(code) => {
                    snapshot.code = code;
                    s.failed.push(snapshot);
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
    let quick = data["quick"].as_str().ok_or(INVALID)?;
    let main = data["main"].as_str().ok_or(INVALID)?;
    let retrieve = data["retrieve"].as_str().unwrap_or("Ctrl+Alt+K");
    let keys = app.global_shortcut();
    Ok(validate_shortcuts(
        &[
            ("flash", "选区闪存", flash),
            ("quick", "快速浮窗", quick),
            ("main", "打开主页面", main),
            ("retrieve", "快速调用", retrieve),
        ],
        |sc| {
            if keys.is_registered(sc) {
                return true;
            }
            if keys.register(sc).is_ok() {
                let _ = keys.unregister(sc);
                true
            } else {
                false
            }
        },
    ))
}
fn shortcuts(app: &AppHandle, c: &Settings) -> Result<()> {
    let flash = c.flash.parse::<Shortcut>().map_err(|_| "FLASH_KEY")?;
    let quick = c.quick.parse::<Shortcut>().map_err(|_| "QUICK_KEY")?;
    let main = c.main.parse::<Shortcut>().map_err(|_| "MAIN_KEY")?;
    let retrieve = c.retrieve.parse::<Shortcut>().map_err(|_| "RETRIEVE_KEY")?;
    let all = [flash, quick, main, retrieve];
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            if all[i] == all[j] {
                return Err("SAME_KEY");
            }
        }
    }
    // Our simulated copy must never trigger a second global shortcut.
    for key in all {
        if is_copy_key(key) {
            return Err("COPY_KEY");
        }
    }
    let keys = app.global_shortcut();
    keys.unregister_all().map_err(|_| "SHORTCUT")?;
    let first = keys.on_shortcut(flash, |a, _, e| {
        if e.state == ShortcutState::Pressed {
            trigger(a, "selection")
        }
    });
    let second = keys.on_shortcut(quick, |a, _, e| {
        if e.state == ShortcutState::Pressed {
            trigger(a, "quick")
        }
    });
    let third = keys.on_shortcut(main, |a, _, e| {
        if e.state == ShortcutState::Pressed {
            toggle_main(&window(a, "main"));
        }
    });
    let fourth = keys.on_shortcut(retrieve, |a, _, e| {
        if e.state == ShortcutState::Pressed {
            trigger(a, "retrieve")
        }
    });
    first.map_err(|_| "FLASH_KEY")?;
    second.map_err(|_| "QUICK_KEY")?;
    third.map_err(|_| "MAIN_KEY")?;
    fourth.map_err(|_| "RETRIEVE_KEY")
}
fn copy(text: &str) -> Result<()> {
    Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|_| "CLIPBOARD")
}

fn backup_cfg_from_data(data: &Value, c: &Settings) -> backup::BackupConfig {
    let mut cfg = backup::BackupConfig::from_settings(c);
    if let Some(obj) = data.as_object() {
        if let Some(v) = obj.get("backup_enabled").and_then(Value::as_bool) {
            cfg.enabled = v;
        }
        if let Some(v) = obj.get("backup_backend").and_then(Value::as_str) {
            cfg.backend = v.to_owned();
        }
        if let Some(v) = obj.get("backup_local_dir").and_then(Value::as_str) {
            cfg.local_dir = v.to_owned();
        }
        if let Some(v) = obj.get("backup_s3_endpoint").and_then(Value::as_str) {
            cfg.s3_endpoint = v.to_owned();
        }
        if let Some(v) = obj.get("backup_s3_region").and_then(Value::as_str) {
            cfg.s3_region = v.to_owned();
        }
        if let Some(v) = obj.get("backup_s3_bucket").and_then(Value::as_str) {
            cfg.s3_bucket = v.to_owned();
        }
        if let Some(v) = obj.get("backup_s3_prefix").and_then(Value::as_str) {
            cfg.s3_prefix = v.to_owned();
        }
        if let Some(v) = obj.get("backup_s3_access_key").and_then(Value::as_str) {
            cfg.s3_access_key = v.to_owned();
        }
        if let Some(v) = obj.get("backup_s3_secret_key").and_then(Value::as_str) {
            cfg.s3_secret_key = v.to_owned();
        }
        if let Some(v) = obj.get("backup_s3_path_style").and_then(Value::as_bool) {
            cfg.s3_path_style = v;
        }
        if let Some(v) = obj.get("backup_password").and_then(Value::as_str) {
            cfg.password = v.to_owned();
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
    if window.label() == "main" && op == "check_shortcuts" {
        return check_shortcuts(app, &data);
    }
    let state = app.state::<Shared>();
    if window.label() == "main"
        && matches!(op.as_str(), "llm_regenerate_title" | "llm_generate_summary")
    {
        let id = data["id"].as_str().ok_or(INVALID)?.to_owned();
        let (cfg, endpoint, content, source_app) = {
            let s = state.lock().unwrap();
            let c = &s.config;
            let endpoint = c.llm_endpoint()?;
            let db = c.open()?;
            let item = get(&db, &id, false)?;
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
            (c.clone(), endpoint, content, source_app)
        };
        let is_title = op == "llm_regenerate_title";
        let result = tauri::async_runtime::spawn_blocking(move || {
            if is_title {
                llm::generate_title(&endpoint, &content, source_app.as_deref())
            } else {
                llm::generate_summary(&endpoint, &content, source_app.as_deref())
            }
        })
        .await
        .map_err(|_| "LLM_FAILED")?;
        return match result {
            Ok(text) => {
                let db = cfg.open()?;
                let updated = if is_title {
                    llm::save_ai_title(&db, &id, &text)?
                } else {
                    llm::save_ai_summary(&db, &id, &text)?
                };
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
    if window.label() == "main"
        && matches!(
            op.as_str(),
            "backup_test" | "backup_list" | "backup_now" | "backup_restore"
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
                let res =
                    tauri::async_runtime::spawn_blocking(move || backup::test_connection(&cfg))
                        .await
                        .map_err(|_| "BACKUP_FAILED")?;
                return Ok(serde_json::to_value(res).unwrap_or(Value::Null));
            }
            "backup_list" => {
                let res =
                    tauri::async_runtime::spawn_blocking(move || backup::list_snapshots(&cfg))
                        .await
                        .map_err(|_| "BACKUP_FAILED")?;
                return match res {
                    Ok(manifest) => Ok(json!({ "ok": true, "manifest": manifest })),
                    Err(err) => Ok(json!({ "ok": false, "error": err })),
                };
            }
            "backup_now" => {
                backup_worker::set_running(app, true);
                let res = tauri::async_runtime::spawn_blocking(move || {
                    backup::run_backup(&settings_copy, &cfg)
                })
                .await
                .map_err(|_| "BACKUP_FAILED")?;
                return match res {
                    Ok(r) => {
                        backup_worker::mark_backed_up(app, &r);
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
                backup_worker::set_running(app, true);
                let res = tauri::async_runtime::spawn_blocking(move || {
                    backup::restore_snapshot(&settings_copy, &cfg, snap_id.as_deref())
                })
                .await
                .map_err(|_| "BACKUP_FAILED")?;
                return match res {
                    Ok(r) => {
                        let mut next = state.lock().unwrap().config.clone();
                        next.library_id = r.library_id.clone();
                        let _ = next.save();
                        let fp = next
                            .open()
                            .ok()
                            .and_then(|db| backup::db_fingerprint(&db).ok());
                        state.lock().unwrap().config = next;
                        backup_worker::mark_restored(app, &r.snapshot_id, fp);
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
            let (bark_url, bark_group, title, body) = {
                let s = state.lock().unwrap();
                let c = &s.config;
                if !c.bark_enabled || c.bark_url.trim().is_empty() {
                    return Err("BARK_INVALID_URL");
                }
                let db = c.open()?;
                let rep = reports::get_report(&db, &id)?;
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
                (c.bark_url.clone(), c.bark_group.clone(), rep.title, preview)
            };
            tauri::async_runtime::spawn_blocking(move || {
                reminders::bark(&bark_url, &bark_group, &title, &body)
            })
            .await
            .map_err(|_| "BARK_FAILED")??;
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
        let types: Vec<String> = data["types"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .filter(|s| !s.trim().is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let tag = data["tag"].as_str().unwrap_or("").trim().to_owned();
        let include_done_tasks = data["include_done_tasks"].as_bool().unwrap_or(true);
        let instruction = data["instruction"].as_str().unwrap_or("").trim().to_owned();
        let auto_save_note = data["auto_save_note"].as_bool().unwrap_or(false);
        let push_bark = data["push_bark"].as_bool().unwrap_or(false);
        let replace_id = data["replace_id"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);

        let (cfg, endpoint, ctx) = {
            let s = state.lock().unwrap();
            let c = &s.config;
            let endpoint = c.llm_endpoint()?;
            let db = c.open()?;
            let ctx = reports::collect_sources(
                &db,
                &date_from,
                &date_to,
                &types,
                &tag,
                include_done_tasks,
            )?;
            (c.clone(), endpoint, ctx)
        };

        let gen_period = period.clone();
        let gen_from = date_from.clone();
        let gen_to = date_to.clone();
        let gen_types = types.clone();
        let gen_tag = tag.clone();
        let gen_inst = instruction.clone();
        let source_ids: Vec<String> = ctx.items.iter().map(|i| i.id.clone()).collect();
        let done_task_count = ctx.done_tasks.len();

        let result = tauri::async_runtime::spawn_blocking(move || {
            reports::generate_report_markdown(
                &endpoint, &gen_period, &gen_from, &gen_to, &gen_types, &gen_tag, &ctx, &gen_inst,
            )
        })
        .await
        .map_err(|_| "LLM_FAILED")?;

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
                    created_at: chrono::Utc::now()
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                };
                let mut db = cfg.open()?;
                reports::save_report(&db, &rep)?;
                let mut saved_note_id: Option<String> = None;
                if auto_save_note {
                    if let Ok(note_res) = reports::save_report_as_note(&mut db, &rep) {
                        saved_note_id = note_res["id"].as_str().map(str::to_owned);
                    }
                }
                let mut pushed_bark = false;
                if push_bark && cfg.bark_enabled && !cfg.bark_url.trim().is_empty() {
                    let url = cfg.bark_url.clone();
                    let group = cfg.bark_group.clone();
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
    let mut s = state.lock().unwrap();
    if window.label() == "quick" {
        let mut notify_saved = false;
        match op.as_str() {
            "save" => {
                if s.config.source && data["keep"] == true {
                    if let Some(name) = &s.source {
                        data["source"] = json!({"app":name})
                    }
                }
                data.as_object_mut().ok_or(INVALID)?.remove("keep");
                capture(&mut s.config.open()?, "quick", data)?;
                s.draft = false;
                let _ = app.emit_to("main", "refresh", ());
                notify_saved = true;
            }
            "hide" => s.draft = data["draft"] == true,
            _ => return Err("FORBIDDEN"),
        }
        let target = s.target;
        drop(s);
        if notify_saved {
            toast(app, "已保存到收件箱");
        }
        let focused = window.is_focused().unwrap_or(false);
        let _ = window.hide();
        if focused {
            target.restore()
        }
        return Ok(Value::Null);
    }
    if window.label() == "retrieve" {
        match op.as_str() {
            "hide" => {
                let target = s.target;
                drop(s);
                let focused = window.is_focused().unwrap_or(false);
                let _ = window.hide();
                if focused {
                    target.restore();
                }
                return Ok(Value::Null);
            }
            "paste" | "copy_only" => {
                let db = s.config.open()?;
                let id = data["id"].as_str().ok_or(INVALID)?;
                let item = get(&db, id, false)?;
                let text = item["content"].as_str().ok_or(INVALID)?;
                copy(text)?;
                let target = s.target;
                let do_paste = op == "paste" && target.can_paste();
                let app = app.clone();
                let _ = window.hide();
                drop(s);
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
                let db = s.config.open()?;
                return list(&db, "reuse", &data["params"]);
            }
            "get" => {
                let db = s.config.open()?;
                let id = data["id"].as_str().ok_or(INVALID)?;
                return get(&db, id, false);
            }
            "change" => {
                if data["action"].as_str() != Some("star") {
                    return Err("FORBIDDEN");
                }
                let db = s.config.open()?;
                change(&db, &data)?;
                let _ = app.emit_to("main", "refresh", ());
                return Ok(Value::Null);
            }
            "create" => {
                let mut db = s.config.open()?;
                let created = capture(&mut db, "manual", data)?;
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
        "test_notification" => match data["method"].as_str() {
            Some("system") => {
                drop(s);
                reminders::system(app.clone(), "测试提醒 · 已开启 Windows 通知")
                    .map_err(|_| "NOTIFICATIONS_OFF")?
            }
            Some("popup") => {
                drop(s);
                toast(app, "测试提醒 · 拾念桌面浮窗");
            }
            Some("bark") => {
                let url = data["url"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&c.bark_url)
                    .to_owned();
                let group = data["group"]
                    .as_str()
                    .unwrap_or(&c.bark_group)
                    .to_owned();
                drop(s);
                reminders::bark(&url, &group, "拾念 · 测试推送", "Bark 已连通，提醒到期时将推送到你的 iPhone")?;
            }
            _ => return Err(INVALID),
        },
        "test_llm" => {
            let provider = data["provider"]
                .as_str()
                .unwrap_or(&c.llm_provider)
                .to_owned();
            let base_url = data["base_url"]
                .as_str()
                .unwrap_or(&c.llm_base_url)
                .to_owned();
            let model = data["model"].as_str().unwrap_or(&c.llm_model).to_owned();
            let api_key = data["api_key"]
                .as_str()
                .unwrap_or(&c.llm_api_key)
                .to_owned();
            drop(s);
            let endpoint = llm::resolve_endpoint(&provider, &base_url, &model, &api_key)?;
            return match llm::chat_completion(
                &endpoint,
                "You are a helpful assistant.",
                "请只回复两个字母：OK",
                16,
            ) {
                Ok((reply, ms)) => Ok(json!({
                    "ok": true,
                    "reply": reply.trim(),
                    "model": endpoint.model,
                    "ms": ms
                })),
                Err(err) => Ok(json!({
                    "ok": false,
                    "error": err
                })),
            };
        }
        "llm_status" => {
            let db = c.open()?;
            return llm::queue_stats(&db);
        }
        "llm_retry" => {
            let db = c.open()?;
            let count = llm::retry_failed(&db)?;
            llm_worker::wake();
            return Ok(json!({ "count": count }));
        }
        "llm_clear_summary" => {
            let id = data["id"].as_str().ok_or(INVALID)?;
            let db = c.open()?;
            llm::clear_ai_summary(&db, id)?;
            let _ = app.emit_to("main", "refresh", ());
            return Ok(Value::Null);
        }
        "report_list" => {
            let db = c.open()?;
            let period = data["period"].as_str();
            let list = reports::list_reports(&db, period)?;
            return Ok(json!({
                "reports": list,
                "schedules": c.report_schedules
            }));
        }
        "report_sources" => {
            let db = c.open()?;
            let ids: Vec<String> = data["ids"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            return Ok(json!(reports::source_summaries(&db, &ids)?));
        }
        "report_preview" => {
            let db = c.open()?;
            let date_from = data["date_from"].as_str().ok_or(INVALID)?;
            let date_to = data["date_to"].as_str().ok_or(INVALID)?;
            let types: Vec<String> = data["types"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let tag = data["tag"].as_str().unwrap_or("");
            let include_done_tasks = data["include_done_tasks"].as_bool().unwrap_or(true);
            let ctx = reports::collect_sources(
                &db,
                date_from,
                date_to,
                &types,
                tag,
                include_done_tasks,
            )?;
            return Ok(json!({
                "item_count": ctx.items.len(),
                "done_task_count": ctx.done_tasks.len()
            }));
        }
        "report_delete" => {
            let id = data["id"].as_str().ok_or(INVALID)?;
            let db = c.open()?;
            reports::delete_report(&db, id)?;
            let _ = app.emit_to("main", "reports_updated", ());
            return Ok(Value::Null);
        }
        "report_save_note" => {
            let id = data["id"].as_str().ok_or(INVALID)?;
            let mut db = c.open()?;
            let rep = reports::get_report(&db, id)?;
            let created = reports::save_report_as_note(&mut db, &rep)?;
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
        "backup_pick_dir" => {
            drop(s);
            let dir = rfd::FileDialog::new().pick_folder().ok_or("CANCEL")?;
            return Ok(json!({ "path": dir.to_string_lossy() }));
        }
        "backup_status" => {
            drop(s);
            return Ok(serde_json::to_value(backup_worker::status()).unwrap_or(Value::Null));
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
            let cli = std::env::current_exe()
                .unwrap()
                .with_file_name("shinian.exe");
            let db = c.open().ok();
            let ready = db.is_some();
            let info_json = json!({
                "config": c,
                "ready": ready,
                "cli": cli.is_file().then_some(cli),
                "warning": s.warning,
                "failed": s.failed,
                "draft": s.draft
            });
            if let Some(db) = db {
                let overview = organize::run(&db, "overview", &Value::Null)?;
                let mut page = list(&db, "inbox", &json!({}))?;
                page["programs"] = json!(inbox_sources(&db)?);
                let detail = if let Some(first_id) = page["items"]
                    .as_array()
                    .and_then(|arr| arr.first())
                    .and_then(|item| item["id"].as_str())
                {
                    let mut item = get(&db, first_id, false)?;
                    if item["format"] == "image" {
                        item["png"] = json!(STANDARD.encode(image_bytes(&db, first_id)?));
                    }
                    Some(item)
                } else {
                    None
                };
                return Ok(json!({
                    "info": info_json,
                    "overview": overview,
                    "page": page,
                    "detail": detail
                }));
            }
            return Ok(json!({ "info": info_json }));
        }
        "info" => {
            let cli = std::env::current_exe()
                .unwrap()
                .with_file_name("shinian.exe");
            return Ok(
                json!({"config":c,"ready":c.open().is_ok(),"cli":cli.is_file().then_some(cli),"warning":s.warning,"failed":s.failed,"draft":s.draft}),
            );
        }
        "select" => {
            if s.draft || !s.failed.is_empty() {
                return Err("UNSAVED");
            }
            let mode = data["mode"].as_str().ok_or(INVALID)?.to_owned();
            let old = c.clone();
            drop(s);
            let path = if mode == "default" {
                old.path.clone()
            } else {
                rfd::FileDialog::new().pick_folder().ok_or("CANCEL")?
            };
            let next = old.select(path, if mode == "default" { "create" } else { &mode })?;
            next.save()?;
            let mut s = state.lock().unwrap();
            s.config = next;
            s.package = None;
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
                next.quick.as_str(),
                next.main.as_str(),
                next.retrieve.as_str(),
            ) != (&old.flash, &old.quick, &old.main, &old.retrieve);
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
                backup_worker::wake();
            }
        }
        "quick" | "flash" => trigger(app, &op),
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
            drop(s);
            app.exit(0);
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
        _ => {
            let mut db = c.open()?;
            match op.as_str() {
                "attach" => {
                    drop(s);
                    let path = rfd::FileDialog::new()
                        .add_filter("原件", &["png", "jpg", "jpeg", "html", "htm", "pdf"])
                        .pick_file()
                        .ok_or("CANCEL")?;
                    return archive::attach(&db, data["id"].as_str(), &path);
                }
                "asset" => {
                    return Ok(json!(STANDARD.encode(archive::asset(
                        &db,
                        data["id"].as_str().ok_or(INVALID)?
                    )?)))
                }
                "export" => {
                    drop(s);
                    let dir = rfd::FileDialog::new().pick_folder().ok_or("CANCEL")?;
                    return archive::export(&db, &dir, data["id"].as_str());
                }
                "preview_import" => {
                    drop(s);
                    let path = rfd::FileDialog::new().pick_folder().ok_or("CANCEL")?;
                    let report = archive::import(&db, &path, None)?;
                    state.lock().unwrap().package = Some(path);
                    return Ok(report);
                }
                "import" => {
                    return archive::import(&db, &s.package.take().ok_or(INVALID)?, Some(&data))
                }
                "latest" => {
                    return db
                        .query_row("SELECT max(rowid) FROM item", [], |r| {
                            r.get::<_, Option<i64>>(0)
                        })
                        .map(|id| json!(id))
                        .map_err(|_| "READ_FAILED")
                }
                "list" => {
                    let view = data["view"].as_str().ok_or(INVALID)?;
                    let params = &data["params"];
                    let mut page = list(&db, view, params)?;
                    if params["cursor"].is_null()
                        && params["query"].as_str().unwrap_or("").is_empty()
                    {
                        if view == "inbox" {
                            page["programs"] = json!(inbox_sources(&db)?);
                        } else if view == "all" {
                            page["programs"] = json!(all_sources(&db)?);
                        }
                    }
                    return Ok(page);
                }
                "sources" => return Ok(json!(sources(&db)?)),
                "get" => {
                    let id = data["id"].as_str().ok_or(INVALID)?;
                    let mut item = get(&db, id, data["trash"] == true)?;
                    if item["format"] == "image" {
                        item["png"] = json!(STANDARD.encode(image_bytes(&db, id)?));
                    }
                    return Ok(item);
                }
                "copy_image" => {
                    clipboard::copy_image(&image_bytes(&db, data["id"].as_str().ok_or(INVALID)?)?)?
                }
                "copy_item" => {
                    let id = data["id"].as_str().ok_or(INVALID)?;
                    let item = get(&db, id, false)?;
                    copy(item["content"].as_str().ok_or(INVALID)?)?;
                }
                "create" => return capture(&mut db, "manual", data),
                "change" => change(&db, &data)?,
                _ => return organize::run(&db, &op, &data),
            }
        }
    }
    Ok(Value::Null)
}

fn main() {
    let config = Settings::load().unwrap_or_default();
    tauri::Builder::default()
        .manage(Mutex::new(State {
            config: config.clone(),
            ..Default::default()
        }))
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
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.emit_to(w.label(), "close", ());
            }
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
