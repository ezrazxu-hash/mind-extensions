use super::*;
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
use windows::{
    core::{IInspectable, HSTRING},
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{NotificationSetting, ToastNotification, ToastNotificationManager},
};

fn bark_agent() -> Result<&'static ureq::Agent> {
    static AGENT: OnceLock<std::result::Result<ureq::Agent, ()>> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            let tls = native_tls::TlsConnector::new().map_err(|_| ())?;
            Ok(ureq::AgentBuilder::new()
                .tls_connector(Arc::new(tls))
                .timeout_connect(Duration::from_secs(10))
                .timeout_read(Duration::from_secs(10))
                .timeout_write(Duration::from_secs(10))
                .build())
        })
        .as_ref()
        .map_err(|_| "BARK_FAILED")
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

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
    let agent = bark_agent()?;
    match agent
        .post(&endpoint)
        .set("Content-Type", "application/json; charset=utf-8")
        .send_string(&payload.to_string())
    {
        Ok(resp) if (200..300).contains(&resp.status()) => Ok(()),
        Ok(resp) => {
            shinian::log::warn("bark", &format!("push failed with HTTP {}", resp.status()));
            Err("BARK_FAILED")
        }
        Err(err) => {
            shinian::log::warn("bark", &format!("push request error: {err}"));
            Err("BARK_FAILED")
        }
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
    let escaped = escape_xml(text);
    doc.LoadXml(&HSTRING::from(format!("<toast><visual><binding template=\"ToastGeneric\"><text>拾念</text><text>{escaped}</text></binding></visual></toast>")))?;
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
            let c = app
                .state::<Shared>()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .config
                .clone();
            let scan_res = with_db(&app, &c, |db| {
                let d = organize::scan(db, &c)?;
                let titles = if d.total > 0 && c.bark_enabled && c.bark_include_body {
                    organize::due_titles(db, 3)
                } else {
                    Vec::new()
                };
                Ok((d, titles))
            });
            if let Ok((d, titles)) = scan_res {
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
            std::thread::sleep(std::time::Duration::from_secs(10));
        });
    });
}
