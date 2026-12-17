use crate::{uuid, Result, INVALID};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Duration,
};

const UNAVAILABLE: &str = "LIBRARY_UNAVAILABLE";
fn home() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("Shinian")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportScheduleItem {
    pub enabled: bool,
    pub time: String,
    pub weekday: u32,
    pub month_day: String,
    pub types: Vec<String>,
    pub include_done_tasks: bool,
    pub auto_save_note: bool,
    pub push_bark: bool,
}
impl Default for ReportScheduleItem {
    fn default() -> Self {
        Self {
            enabled: false,
            time: "18:30".into(),
            weekday: 5,
            month_day: "last".into(),
            types: vec!["日常任务".into()],
            include_done_tasks: true,
            auto_save_note: false,
            push_bark: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportSchedules {
    pub daily: ReportScheduleItem,
    pub weekly: ReportScheduleItem,
    pub monthly: ReportScheduleItem,
}
impl Default for ReportSchedules {
    fn default() -> Self {
        Self {
            daily: ReportScheduleItem {
                enabled: false,
                time: "18:30".into(),
                weekday: 5,
                month_day: "last".into(),
                types: vec!["日常任务".into()],
                include_done_tasks: true,
                auto_save_note: false,
                push_bark: false,
            },
            weekly: ReportScheduleItem {
                enabled: false,
                time: "17:30".into(),
                weekday: 5,
                month_day: "last".into(),
                types: vec!["日常任务".into(), "问题".into()],
                include_done_tasks: true,
                auto_save_note: true,
                push_bark: false,
            },
            monthly: ReportScheduleItem {
                enabled: false,
                time: "18:00".into(),
                weekday: 5,
                month_day: "last".into(),
                types: vec![
                    "日常任务".into(),
                    "知识".into(),
                    "参考".into(),
                    "想法".into(),
                ],
                include_done_tasks: true,
                auto_save_note: true,
                push_bark: false,
            },
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub path: PathBuf,
    pub library_id: String,
    pub flash: String,
    pub quick: String,
    pub main: String,
    pub retrieve: String,
    pub source: bool,
    pub read: bool,
    pub write: bool,
    pub notifications: bool,
    pub reminder_method: String,
    pub bark_enabled: bool,
    pub bark_url: String,
    pub bark_group: String,
    pub bark_include_body: bool,
    pub llm_enabled: bool,
    pub llm_provider: String,
    pub llm_base_url: String,
    pub llm_model: String,
    pub llm_api_key: String,
    pub llm_auto_title: bool,
    pub report_schedules: ReportSchedules,
    pub backup_enabled: bool,
    pub backup_backend: String,
    pub backup_local_dir: String,
    pub backup_s3_endpoint: String,
    pub backup_s3_region: String,
    pub backup_s3_bucket: String,
    pub backup_s3_prefix: String,
    pub backup_s3_access_key: String,
    pub backup_s3_secret_key: String,
    pub backup_s3_path_style: bool,
    pub backup_password: String,
    pub backup_interval_min: u32,
    pub backup_keep: u32,
    pub review: String,
    pub weekday: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            path: home().join("Library"),
            library_id: String::new(),
            flash: "Ctrl+Alt+C".into(),
            quick: "Ctrl+Alt+I".into(),
            main: "Ctrl+Alt+M".into(),
            retrieve: "Ctrl+Alt+K".into(),
            source: true,
            read: false,
            write: false,
            notifications: false,
            reminder_method: String::new(),
            bark_enabled: false,
            bark_url: String::new(),
            bark_group: "拾念".into(),
            bark_include_body: false,
            llm_enabled: false,
            llm_provider: "deepseek".into(),
            llm_base_url: String::new(),
            llm_model: String::new(),
            llm_api_key: String::new(),
            llm_auto_title: false,
            report_schedules: ReportSchedules::default(),
            backup_enabled: false,
            backup_backend: "s3".into(),
            backup_local_dir: String::new(),
            backup_s3_endpoint: String::new(),
            backup_s3_region: String::new(),
            backup_s3_bucket: String::new(),
            backup_s3_prefix: "shinian".into(),
            backup_s3_access_key: String::new(),
            backup_s3_secret_key: String::new(),
            backup_s3_path_style: false,
            backup_password: String::new(),
            backup_interval_min: 30,
            backup_keep: 20,
            review: String::new(),
            weekday: 1,
        }
    }
}
impl Settings {
    pub fn llm_endpoint(&self) -> Result<crate::llm::ResolvedEndpoint> {
        crate::llm::resolve_endpoint(
            &self.llm_provider,
            &self.llm_base_url,
            &self.llm_model,
            &self.llm_api_key,
        )
    }
    pub fn llm_auto_title_active(&self) -> bool {
        self.llm_enabled && self.llm_auto_title && self.llm_endpoint().is_ok()
    }
    pub fn default_reminder_method(&self) -> &str {
        match self.reminder_method.as_str() {
            "app" | "popup" | "system" => &self.reminder_method,
            _ if self.notifications => "system",
            _ => "app",
        }
    }
    pub fn load() -> Result<Self> {
        let data = fs::read(home().join("settings.json")).map_err(|_| UNAVAILABLE)?;
        serde_json::from_slice(&data).map_err(|_| UNAVAILABLE)
    }
    pub fn save(&self) -> Result<()> {
        let dir = home();
        let tmp = dir.join("settings.tmp");
        fs::create_dir_all(&dir)
            .and_then(|_| fs::write(&tmp, serde_json::to_vec_pretty(self)?))
            .and_then(|_| fs::rename(tmp, dir.join("settings.json")))
            .map_err(|_| "WRITE_FAILED")
    }
    pub fn open(&self) -> Result<Connection> {
        if self.library_id.is_empty() {
            return Err(UNAVAILABLE);
        }
        let (db, id) = open(&self.path)?;
        if id != self.library_id {
            return Err(UNAVAILABLE);
        }
        Ok(db)
    }
    pub fn select(&self, path: PathBuf, mode: &str) -> Result<Self> {
        if !path.is_absolute() {
            return Err(INVALID);
        }
        let file = path.join("items.db");
        if mode != "open" {
            if mode == "migrate" && (path.starts_with(&self.path) || self.path.starts_with(&path)) {
                return Err(INVALID);
            }
            fs::create_dir_all(&path).map_err(|_| UNAVAILABLE)?;
            if fs::read_dir(&path)
                .map_err(|_| UNAVAILABLE)?
                .next()
                .is_some()
            {
                return Err("NOT_EMPTY");
            }
            match mode {
                "create" => {
                    let db = Connection::open(&file).map_err(|_| UNAVAILABLE)?;
                    db.execute_batch(include_str!("schema.sql"))
                        .map_err(|_| UNAVAILABLE)?;
                    db.execute_batch(include_str!("organize.sql"))
                        .map_err(|_| UNAVAILABLE)?;
                    db.execute_batch(include_str!("reminders.sql"))
                        .map_err(|_| UNAVAILABLE)?;
                    db.execute_batch(include_str!("recurrence.sql"))
                        .map_err(|_| UNAVAILABLE)?;
                    db.execute_batch(include_str!("llm.sql"))
                        .map_err(|_| UNAVAILABLE)?;
                    db.execute_batch(include_str!("reports.sql"))
                        .map_err(|_| UNAVAILABLE)?;
                    db.execute_batch(include_str!("task_reminders.sql"))
                        .map_err(|_| UNAVAILABLE)?;
                    db.execute("INSERT INTO library VALUES(?)", [uuid()])
                        .map_err(|_| UNAVAILABLE)?;
                }
                "migrate" => self
                    .open()?
                    .backup("main", &file, None)
                    .map_err(|_| "WRITE_FAILED")?,
                _ => return Err(INVALID),
            }
        }
        let (db, id) = open(&path)?;
        if db
            .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .as_deref()
            != Ok("ok")
        {
            return Err(UNAVAILABLE);
        }
        db.execute_batch("BEGIN IMMEDIATE; UPDATE library SET id=id; ROLLBACK;")
            .map_err(|_| UNAVAILABLE)?;
        let mut next = self.clone();
        if mode != "migrate" {
            next.read = false;
            next.write = false
        }
        next.path = path;
        next.library_id = id;
        Ok(next)
    }
}
fn open(path: &Path) -> Result<(Connection, String)> {
    let db = Connection::open_with_flags(path.join("items.db"), OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|_| UNAVAILABLE)?;
    db.busy_timeout(Duration::from_millis(350))
        .map_err(|_| UNAVAILABLE)?;
    db.pragma_update(None, "foreign_keys", true)
        .map_err(|_| UNAVAILABLE)?;
    if db.is_readonly("main").map_err(|_| UNAVAILABLE)? {
        return Err(UNAVAILABLE);
    }
    let version: i32 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|_| UNAVAILABLE)?;
    if matches!(version, 1 | 2 | 3 | 4 | 5 | 6) {
        db.backup(
            "main",
            path.join(format!("backup-v{version}-{}.db", uuid())),
            None,
        )
        .map_err(|_| UNAVAILABLE)?;
        if version == 1 {
            db.execute_batch(include_str!("organize.sql"))
                .map_err(|_| UNAVAILABLE)?;
        }
        if version <= 2 {
            db.execute_batch(include_str!("reminders.sql"))
                .map_err(|_| UNAVAILABLE)?;
        }
        if version <= 3 {
            db.execute_batch(include_str!("recurrence.sql"))
                .map_err(|_| UNAVAILABLE)?;
        }
        if version <= 4 {
            db.execute_batch(include_str!("llm.sql"))
                .map_err(|_| UNAVAILABLE)?;
        }
        if version <= 5 {
            db.execute_batch(include_str!("reports.sql"))
                .map_err(|_| UNAVAILABLE)?;
        }
        db.execute_batch(include_str!("task_reminders.sql"))
            .map_err(|_| UNAVAILABLE)?;
    }
    let id = db
        .query_row(
            "SELECT id FROM library,pragma_user_version WHERE user_version=7",
            [],
            |r| r.get(0),
        )
        .map_err(|_| UNAVAILABLE)?;
    Ok((db, id))
}
