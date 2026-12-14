use super::*;
use std::{
    io::Write,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
};
use windows::{
    core::{IInspectable, HSTRING},
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager},
};

const CREATE_NO_WINDOW: u32 = 0x08000000;

fn normalize_bark_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or("BARK_INVALID_URL")?;
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("BARK_INVALID_URL");
    }
    let (scheme_len, (base, query)) = (
        trimmed.len() - rest.len(),
        match trimmed.split_once('?') {
            Some((b, q)) => (b, Some(q)),
            None => (trimmed, None),
        },
    );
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
    Ok(match query {
        Some(q) if !q.is_empty() => format!("{base}?{q}"),
        _ => base,
    })
}

pub fn bark(url: &str, group: &str, title: &str, body: &str) -> Result<()> {
    let endpoint = normalize_bark_url(url)?;
    let mut payload = json!({
        "title": title,
        "body": body,
    });
    let g = group.trim();
    if !g.is_empty() {
        payload["group"] = json!(g);
    }
    let mut child = Command::new("curl.exe")
        .args([
            "-fsS",
            "--max-time",
            "10",
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json; charset=utf-8",
            "--data-binary",
            "@-",
            &endpoint,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| "BARK_FAILED")?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(payload.to_string().as_bytes())
            .map_err(|_| "BARK_FAILED")?;
    }
    let status = child.wait().map_err(|_| "BARK_FAILED")?;
    if status.success() {
        Ok(())
    } else {
        Err("BARK_FAILED")
    }
}

pub fn system(app: AppHandle, text: &str) -> windows::core::Result<()> {
    // Portable builds have no installer to register their Windows notification identity.
    const APP_ID: &str = "local.shinian.desktop";
    let (key, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))
        .map_err(|_| windows::core::Error::empty())?;
    key.set_value("DisplayName", &"拾念")
        .map_err(|_| windows::core::Error::empty())?;
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(format!("<toast><visual><binding template=\"ToastGeneric\"><text>拾念</text><text>{text}</text></binding></visual></toast>")))?;
    let notice = ToastNotification::CreateToastNotification(&doc)?;
    notice.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, _| {
            trigger(&app, "reminders");
            Ok(())
        },
    ))?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?;
    // Portable builds can send even when Windows has no saved preference yet.
    if notifier
        .Setting()
        .is_ok_and(|mode| mode != NotificationSetting::Enabled)
    {
        return Err(windows::core::Error::empty());
    }
    notifier.Show(&notice)
}

pub fn start(app: AppHandle) {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        std::thread::spawn(move || loop {
            let c = app.state::<Shared>().lock().unwrap().config.clone();
            if let Ok(db) = c.open() {
                if let Ok(d) = organize::scan(&db, &c) {
                    if d.total > 0 || d.review {
                        let _ = app.emit_to("main", "due", (d.total, d.review));
                        let mut popup = d.popup;
                        if d.system > 0
                            && system(app.clone(), &format!("有 {} 条提醒已到期", d.system))
                                .is_err()
                        {
                            popup += d.system;
                        }
                        if popup > 0 {
                            toast(&app, &format!("有 {popup} 条提醒已到期，请打开拾念查看"));
                        }
                        if d.total > 0 && c.bark_enabled && !c.bark_url.trim().is_empty() {
                            let url = c.bark_url.clone();
                            let group = c.bark_group.clone();
                            let body = if c.bark_include_body {
                                let titles = organize::due_titles(&db, 3);
                                if titles.is_empty() {
                                    format!("有 {} 条提醒已到期，请打开拾念查看", d.total)
                                } else if d.total > titles.len() {
                                    format!(
                                        "{} 等 {} 条提醒已到期",
                                        titles.join("；"),
                                        d.total
                                    )
                                } else {
                                    titles.join("；")
                                }
                            } else {
                                format!("有 {} 条提醒已到期，请打开拾念查看", d.total)
                            };
                            std::thread::spawn(move || {
                                let _ = bark(&url, &group, "拾念提醒", &body);
                            });
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(10));
        });
    });
}
