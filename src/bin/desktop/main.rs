#![windows_subsystem = "windows"]
mod clipboard;
mod native;
use arboard::Clipboard;
use base64::{engine::general_purpose::STANDARD, Engine};
use clipboard::Snapshot;
use native::Target;
use serde_json::{json, Value};
use shinian::{library::Settings, *};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Mutex,
};
use tauri::{
    menu::MenuBuilder,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WebviewWindow,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[derive(Default)]
struct State {
    config: Settings,
    target: Target,
    source: Option<String>,
    draft: bool,
    failed: Vec<Snapshot>,
    warning: String,
}
type Shared = Mutex<State>;
fn window(app: &AppHandle, name: &str) -> WebviewWindow {
    app.get_webview_window(name).unwrap()
}
fn show(w: &WebviewWindow) {
    let _ = w.show();
    let _ = w.unminimize();
    let _ = w.set_focus();
}
fn toast(app: &AppHandle, msg: &str) {
    static VERSION: AtomicUsize = AtomicUsize::new(0);
    let n = VERSION.fetch_add(1, Ordering::Relaxed) + 1;
    let w = window(app, "toast");
    let _ = native::position(&w, true);
    let _ = w.emit_to("toast", "toast", msg);
    let _ = w.show();
    let duration = if msg.contains("未保存") {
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
fn trigger(app: &AppHandle, action: &str) {
    let app = app.clone();
    let action = action.to_owned();
    let target = Target::current();
    std::thread::spawn(move || {
        let state = app.state::<Shared>();
        let mut s = state.lock().unwrap();
        if matches!(action.as_str(), "quick" | "flash" | "selection") {
            if s.config.library_id.is_empty() {
                return toast(&app, "请先在设置中初始化本地库");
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
                Ok(_) => {
                    let _ = app.emit_to("main", "refresh", ());
                    toast(
                        &app,
                        if selected {
                            "已复制并保存选中内容"
                        } else {
                            "已保存剪贴板内容"
                        },
                    )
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
fn shortcuts(app: &AppHandle, c: &Settings) -> Result<()> {
    let flash = c.flash.parse::<Shortcut>().map_err(|_| "FLASH_KEY")?;
    let quick = c.quick.parse::<Shortcut>().map_err(|_| "QUICK_KEY")?;
    if flash == quick {
        return Err("SAME_KEY");
    }
    // Our simulated copy must never trigger a second global shortcut.
    for key in [flash, quick] {
        if key.mods == Modifiers::CONTROL && matches!(key.key, Code::KeyC | Code::Insert) {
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
    first.map_err(|_| "FLASH_KEY")?;
    second.map_err(|_| "QUICK_KEY")
}
fn copy(text: &str) -> Result<()> {
    Clipboard::new()
        .and_then(|mut c| c.set_text(text))
        .map_err(|_| "CLIPBOARD")
}

#[tauri::command]
async fn call(window: WebviewWindow, op: String, mut data: Value) -> Result<Value> {
    let app = window.app_handle();
    let state = app.state::<Shared>();
    let mut s = state.lock().unwrap();
    if window.label() == "quick" {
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
                toast(app, "已保存到收件箱");
            }
            "hide" => s.draft = data["draft"] == true,
            _ => return Err("FORBIDDEN"),
        }

        let focused = window.is_focused().unwrap_or(false);
        let _ = window.hide();
        if focused {
            s.target.restore()
        }
        return Ok(Value::Null);
    }
    if window.label() != "main" {
        return Err("FORBIDDEN");
    }
    let c = &s.config;
    match op.as_str() {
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
            let mode = data["mode"].as_str().ok_or(INVALID)?;
            let path = if mode == "default" {
                c.path.clone()
            } else {
                rfd::FileDialog::new().pick_folder().ok_or("CANCEL")?
            };
            let next = c.select(path, if mode == "default" { "create" } else { mode })?;
            next.save()?;
            s.config = next;
        }
        "folder" => {
            std::process::Command::new("explorer.exe")
                .arg(&c.path)
                .spawn()
                .map_err(|_| "LIBRARY_UNAVAILABLE")?;
        }
        "settings" => {
            let mut next: Settings = serde_json::from_value(data).map_err(|_| INVALID)?;
            next.path = c.path.clone();
            next.library_id = c.library_id.clone();
            let changed = (next.flash.as_str(), next.quick.as_str()) != (&c.flash, &c.quick);
            if let Err(e) = (if changed {
                shortcuts(app, &next)
            } else {
                Ok(())
            })
            .and_then(|_| next.save())
            {
                if changed {
                    let _ = shortcuts(app, c);
                }
                return Err(e);
            }
            if changed {
                s.warning.clear()
            }
            if !next.source {
                s.source = None;
                let _ = app.emit_to("quick", "privacy", ());
            }
            s.config = next;
        }
        "quick" | "flash" => trigger(app, &op),
        "copy" => copy(data["text"].as_str().ok_or(INVALID)?)?,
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
                snapshot.save(c)?;
            }
            s.failed.remove(i);
        }
        "exit" => app.exit(0),
        "hide" => {
            let _ = window.hide();
        }
        _ => {
            let mut db = c.open()?;
            match op.as_str() {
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
                    if view == "inbox" && params["cursor"].is_null() {
                        page["programs"] = json!(inbox_sources(&db)?);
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
                "create" => return capture(&mut db, "manual", data),
                "change" => change(&db, &data)?,
                _ => return Err(INVALID),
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
                .separator()
                .text("inbox", "打开收件箱")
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
