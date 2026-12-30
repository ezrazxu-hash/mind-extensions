use crate::{atomic_replace, db_error, uuid, Result, INVALID};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};
const DPAPI_PREFIX: &str = "dpapi:";

#[cfg(windows)]
fn dpapi_protect(plain: &str) -> std::result::Result<String, ()> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    use std::ptr;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB},
    };
    let bytes = plain.as_bytes();
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| ())?,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &in_blob,
            ptr::null(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err(());
    }
    let encrypted = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let encoded = B64.encode(slice);
        LocalFree(out_blob.pbData as _);
        encoded
    };
    Ok(format!("{DPAPI_PREFIX}{encrypted}"))
}

#[cfg(windows)]
fn dpapi_unprotect(stored: &str) -> std::result::Result<String, ()> {
    let Some(b64) = stored.strip_prefix(DPAPI_PREFIX) else {
        return Ok(stored.to_owned());
    };
    let mut cipher = B64.decode(b64).map_err(|_| ())?;
    if cipher.is_empty() {
        return Ok(String::new());
    }
    use std::ptr;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    let in_blob = CRYPT_INTEGER_BLOB {
        cbData: cipher.len().try_into().map_err(|_| ())?,
        pbData: cipher.as_mut_ptr(),
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &in_blob,
            ptr::null_mut(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };
    if ok == 0 || out_blob.pbData.is_null() {
        return Err(());
    }
    let plain = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let res = String::from_utf8(slice.to_vec()).map_err(|_| ());
        LocalFree(out_blob.pbData as _);
        res
    }?;
    Ok(plain)
}

#[cfg(not(windows))]
fn dpapi_protect(plain: &str) -> std::result::Result<String, ()> {
    Ok(plain.to_owned())
}

#[cfg(not(windows))]
fn dpapi_unprotect(stored: &str) -> std::result::Result<String, ()> {
    Ok(stored
        .strip_prefix(DPAPI_PREFIX)
        .unwrap_or(stored)
        .to_owned())
}

const UNAVAILABLE: &str = "LIBRARY_UNAVAILABLE";
static CUSTOM_HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn set_home_dir(path: PathBuf) {
    let _ = CUSTOM_HOME.set(path);
}

pub fn home_dir() -> PathBuf {
    if let Some(custom) = CUSTOM_HOME.get() {
        return custom.clone();
    }
    if let Some(override_dir) = env::var_os("SHINIAN_HOME") {
        return PathBuf::from(override_dir);
    }
    if let Some(local_appdata) = env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local_appdata).join("Shinian");
    }
    if let Some(user_home) = env::var_os("HOME") {
        #[cfg(target_vendor = "apple")]
        return PathBuf::from(user_home)
            .join("Library")
            .join("Application Support")
            .join("Shinian");
        #[cfg(not(target_vendor = "apple"))]
        return PathBuf::from(user_home)
            .join(".local")
            .join("share")
            .join("Shinian");
    }
    env::temp_dir().join("Shinian")
}

fn home() -> PathBuf {
    home_dir()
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
            types: vec!["资料".into()],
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
            daily: ReportScheduleItem::default(),
            weekly: ReportScheduleItem {
                time: "17:30".into(),
                types: vec!["资料".into(), "想法".into()],
                auto_save_note: true,
                ..Default::default()
            },
            monthly: ReportScheduleItem {
                time: "18:00".into(),
                types: vec!["资料".into(), "想法".into(), "代码".into(), "模板".into()],
                auto_save_note: true,
                ..Default::default()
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
    pub clip: String,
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
    pub llm_auto_classify: bool,
    pub llm_auto_tags: bool,
    pub llm_journal_summary: bool,
    pub show_review_nav: bool,
    pub auto_organize_on_project: bool,
    pub report_schedules: ReportSchedules,
    pub backup_enabled: bool,
    pub backup_auto_pull: bool,
    pub backup_on_exit: bool,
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
            clip: String::new(),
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
            llm_auto_classify: false,
            llm_auto_tags: false,
            llm_journal_summary: false,
            show_review_nav: false,
            auto_organize_on_project: true,
            report_schedules: ReportSchedules::default(),
            backup_enabled: false,
            backup_auto_pull: true,
            backup_on_exit: false,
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
    pub fn journal_summary_active(&self) -> bool {
        self.llm_enabled && self.llm_journal_summary && self.llm_endpoint().is_ok()
    }
    pub fn llm_organize_active(&self) -> bool {
        self.llm_enabled && (self.llm_auto_title || self.llm_auto_classify || self.llm_auto_tags)
    }
    pub fn default_reminder_method(&self) -> &str {
        match self.reminder_method.as_str() {
            "app" | "popup" | "system" => &self.reminder_method,
            _ if self.notifications => "system",
            _ => "app",
        }
    }
    fn secret_fields_mut(&mut self) -> [&mut String; 5] {
        [
            &mut self.bark_url,
            &mut self.llm_api_key,
            &mut self.backup_s3_access_key,
            &mut self.backup_s3_secret_key,
            &mut self.backup_password,
        ]
    }
    pub fn load() -> Result<Self> {
        let data = fs::read(home().join("settings.json")).map_err(|_| UNAVAILABLE)?;
        let mut settings: Self = serde_json::from_slice(&data).map_err(|_| UNAVAILABLE)?;
        let mut has_legacy_plaintext = false;
        for field in settings.secret_fields_mut() {
            if field.is_empty() {
                continue;
            }
            if field.starts_with(DPAPI_PREFIX) {
                match dpapi_unprotect(field) {
                    Ok(plain) => *field = plain,
                    Err(()) => field.clear(),
                }
            } else {
                #[cfg(windows)]
                {
                    has_legacy_plaintext = true;
                }
            }
        }
        if has_legacy_plaintext {
            let _ = settings.save();
        }
        Ok(settings)
    }
    fn draft_path(&self) -> Result<PathBuf> {
        let id = uuid::Uuid::parse_str(&self.library_id).map_err(|_| INVALID)?;
        Ok(home().join(format!("quick-{id}.draft")))
    }
    pub fn read_draft(&self) -> Result<serde_json::Value> {
        let draft=Self::read_protected(self.draft_path()?)?;
        if !draft.is_null() && !["content","note","png"].iter().any(|key|draft[*key].as_str().is_some_and(|s|!s.is_empty())){
            return Err("READ_FAILED");
        }
        Ok(draft)
    }
    fn merge_path(&self,key:&str)->Result<PathBuf>{
        if key.len()!=64 || !key.bytes().all(|b|b.is_ascii_hexdigit()){return Err(INVALID)}
        let id=uuid::Uuid::parse_str(&self.library_id).map_err(|_|INVALID)?;
        Ok(home().join(format!("merge-{id}-{key}.draft")))
    }
    pub fn read_merge_draft(&self,key:&str)->Result<serde_json::Value>{
        Self::read_protected(self.merge_path(key)?)
    }
    pub fn write_merge_draft(&self,key:&str,value:&serde_json::Value)->Result<()>{
        if !value.is_null() && !value.is_object(){return Err(INVALID)}
        Self::write_protected(self.merge_path(key)?,value)
    }
    fn read_protected(path:PathBuf)->Result<serde_json::Value>{
        match fs::read_to_string(path) {
            Ok(raw) => {
                #[cfg(windows)]
                if !raw.starts_with(DPAPI_PREFIX) {
                    return Err("READ_FAILED");
                }
                let draft: serde_json::Value =
                    serde_json::from_str(&dpapi_unprotect(&raw).map_err(|_| "READ_FAILED")?)
                        .map_err(|_| "READ_FAILED")?;
                if !draft.is_object() {
                    return Err("READ_FAILED");
                }
                Ok(draft)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::Value::Null),
            _ => Err("READ_FAILED"),
        }
    }
    pub fn write_draft(&self, value: &serde_json::Value) -> Result<()> {
        Self::write_protected(self.draft_path()?,value)
    }
    fn write_protected(path:PathBuf,value:&serde_json::Value)->Result<()>{
        if value.is_null() {
            return match fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                _ => Err("WRITE_FAILED"),
            };
        }
        fs::create_dir_all(home()).map_err(|_| "WRITE_FAILED")?;
        let tmp = path.with_extension(format!("tmp.{}", uuid()));
        let encrypted = dpapi_protect(&value.to_string()).map_err(|_| "WRITE_FAILED")?;
        let result = fs::File::create(&tmp)
            .and_then(|mut f| f.write_all(encrypted.as_bytes()).and_then(|_| f.sync_all()))
            .and_then(|_| atomic_replace(&tmp, &path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result.map_err(|_| "WRITE_FAILED")
    }
    pub fn save(&self) -> Result<()> {
        let mut disk = self.clone();
        for field in disk.secret_fields_mut() {
            if !field.is_empty() && !field.starts_with(DPAPI_PREFIX) {
                *field = dpapi_protect(field).map_err(|_| "WRITE_FAILED")?;
            }
        }
        let payload = serde_json::to_vec_pretty(&disk).map_err(|_| "WRITE_FAILED")?;
        let dir = home();
        fs::create_dir_all(&dir).map_err(|_| "WRITE_FAILED")?;
        let tmp = dir.join(format!("settings.tmp.{}", uuid()));
        let write_res = fs::File::create(&tmp)
            .and_then(|mut f| f.write_all(&payload).and_then(|_| f.sync_all()));
        if write_res.is_err() {
            let _ = fs::remove_file(&tmp);
            return Err("WRITE_FAILED");
        }
        if atomic_replace(&tmp, &dir.join("settings.json")).is_err() {
            let _ = fs::remove_file(&tmp);
            return Err("WRITE_FAILED");
        }
        Ok(())
    }
    /// Reader connections never run migrations, index maintenance or write pragmas.
    pub fn open_reader(&self) -> Result<Connection> {
        if self.library_id.is_empty() {
            return Err(UNAVAILABLE);
        }
        let db = Connection::open_with_flags(
            self.path.join("items.db"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|_| UNAVAILABLE)?;
        db.busy_timeout(Duration::from_millis(5000))
            .map_err(|_| UNAVAILABLE)?;
        let id: String = db
            .query_row(
                "SELECT id FROM library,pragma_user_version WHERE user_version IN (8,9)",
                [],
                |r| r.get(0),
            )
            .map_err(|_| UNAVAILABLE)?;
        if id != self.library_id {
            return Err(UNAVAILABLE);
        }
        Ok(db)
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
                    for (_, sql) in MIGRATIONS {
                        db.execute_batch(sql).map_err(|_| UNAVAILABLE)?;
                    }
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
        crate::search::ensure_search_index(&db);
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
const MIGRATIONS: &[(i32, &str)] = &[
    (0, include_str!("schema.sql")),
    (1, include_str!("organize.sql")),
    (2, include_str!("reminders.sql")),
    (3, include_str!("recurrence.sql")),
    (4, include_str!("llm.sql")),
    (5, include_str!("reports.sql")),
    (6, include_str!("task_reminders.sql")),
    (7, include_str!("projects.sql")),
    (8, include_str!("memory.sql")),
];

#[cfg(test)]
pub(crate) fn init_memory_db() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    for (_, sql) in MIGRATIONS {
        db.execute_batch(sql).unwrap();
    }
    migrate_journal(&db).unwrap();
    db
}

const PERF_INDEXES: &str = "
CREATE INDEX IF NOT EXISTS idx_item_status_recent ON item(status, created_at DESC, id DESC) WHERE deleted_at IS NULL;
CREATE INDEX IF NOT EXISTS idx_item_stage_recent ON item(stage, created_at DESC, id DESC) WHERE deleted_at IS NULL;
";

#[derive(Default)]
pub struct CachedDb {
    key: Option<(PathBuf, String)>,
    conn: Option<Connection>,
}

impl CachedDb {
    pub fn open(&mut self, settings: &Settings) -> Result<&mut Connection> {
        if settings.library_id.is_empty() {
            self.invalidate();
            return Err(UNAVAILABLE);
        }
        let want = (settings.path.clone(), settings.library_id.clone());
        if self.key.as_ref() != Some(&want) || self.conn.is_none() {
            let conn = settings.open()?;
            crate::search::ensure_search_index(&conn);
            self.conn = Some(conn);
            self.key = Some(want);
        }
        self.conn.as_mut().ok_or(UNAVAILABLE)
    }

    pub fn open_reader(&mut self, settings: &Settings) -> Result<&Connection> {
        if settings.library_id.is_empty() {
            self.invalidate();
            return Err(UNAVAILABLE);
        }
        let want = (settings.path.clone(), settings.library_id.clone());
        if self.key.as_ref() != Some(&want) || self.conn.is_none() {
            let conn = settings.open_reader()?;
            self.conn = Some(conn);
            self.key = Some(want);
        }
        self.conn.as_ref().ok_or(UNAVAILABLE)
    }

    pub fn invalidate(&mut self) {
        self.conn = None;
        self.key = None;
    }
}

// Local queue and capture receipts do not change the synced item schema.
fn migrate_journal(db: &Connection) -> Result<()> {
    if db.table_exists(None, "journal_schema").map_err(db_error)? {
        return Ok(());
    }
    let tx = crate::immediate_tx(db)?;
    if !tx.table_exists(None, "journal_schema").map_err(db_error)? {
        tx.execute_batch(include_str!("journal.sql")).map_err(db_error)?;
    }
    tx.commit().map_err(db_error)
}

pub(crate) fn migrate_connection(db: &Connection) -> Result<()> {
    let version: i32 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|_| UNAVAILABLE)?;
    if (1..=8).contains(&version) {
        for &(from_ver, sql) in &MIGRATIONS[1..] {
            if version <= from_ver {
                db.execute_batch(sql).map_err(|_| UNAVAILABLE)?;
            }
        }
    }
    migrate_journal(db)?;
    let _ = db.execute_batch(PERF_INDEXES);
    crate::versions::migrate(db).map_err(|_|UNAVAILABLE)
}

fn open(path: &Path) -> Result<(Connection, String)> {
    let db = Connection::open_with_flags(path.join("items.db"), OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| {
            crate::log::error("library", &format!("open items.db failed: {e}"));
            UNAVAILABLE
        })?;
    db.busy_timeout(Duration::from_millis(5000))
        .map_err(|e| {
            crate::log::error("library", &format!("set busy_timeout failed: {e}"));
            UNAVAILABLE
        })?;
    db.pragma_update(None, "foreign_keys", true)
        .map_err(|e| {
            crate::log::error("library", &format!("enable foreign_keys failed: {e}"));
            UNAVAILABLE
        })?;
    let _ = db.pragma_update(None, "synchronous", "NORMAL");
    if db.is_readonly("main").map_err(|e| {
        crate::log::error("library", &format!("check readonly failed: {e}"));
        UNAVAILABLE
    })? {
        crate::log::error("library", "items.db is read-only");
        return Err(UNAVAILABLE);
    }
    let version: i32 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| {
            crate::log::error("library", &format!("read user_version failed: {e}"));
            UNAVAILABLE
        })?;
    if (1..=8).contains(&version) {
        db.backup(
            "main",
            path.join(format!("backup-v{version}-{}.db", uuid())),
            None,
        )
        .map_err(|e| {
            crate::log::error("library", &format!("pre-migration backup failed: {e}"));
            UNAVAILABLE
        })?;
        migrate_connection(&db)?;
    }
    let id = db
        .query_row(
            "SELECT id FROM library,pragma_user_version WHERE user_version=9",
            [],
            |r| r.get(0),
        )
        .map_err(|e| {
            crate::log::error("library", &format!("verify library id/version failed: {e}"));
            UNAVAILABLE
        })?;
    if version == 9 {
        migrate_journal(&db)?;
        let _ = db.execute_batch(PERF_INDEXES);
        crate::versions::migrate(&db).map_err(|_| UNAVAILABLE)?;
    }
    Ok((db, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_preserves_queued_tasks_and_respects_opt_in() {
        let mut db = Connection::open_in_memory().unwrap();
        for (_,sql) in MIGRATIONS { db.execute_batch(sql).unwrap(); }
        db.execute_batch("INSERT INTO llm_job(id,kind,payload,next_run_at,created_at,updated_at)
            VALUES ('old','auto_title',json_object('task','journal_summary'),'0','0','0'),
                   ('title','auto_title','{}','0','0','0')").unwrap();
        migrate_journal(&db).unwrap();
        migrate_journal(&db).unwrap();
        let cfg:Settings=serde_json::from_str(r#"{"llm_enabled":true}"#).unwrap();
        assert!(!cfg.llm_journal_summary);
        assert_eq!(crate::llm::claim_enabled_job(&mut db,true,false).unwrap().unwrap().id,"title");
        assert!(crate::llm::claim_enabled_job(&mut db,true,false).unwrap().is_none());
        assert_eq!(crate::llm::claim_enabled_job(&mut db,false,true).unwrap().unwrap().kind,"journal_summary");
    }

    #[test]
    fn merge_drafts_are_isolated_and_clearable() {
        let settings = Settings { library_id: crate::uuid(), ..Default::default() };
        let key = "a".repeat(64);
        let data = serde_json::json!({"content":"private-merge-draft"});
        settings.write_merge_draft(&key, &data).unwrap();
        assert_eq!(settings.read_merge_draft(&key).unwrap(), data);
        assert!(settings.read_merge_draft(&"b".repeat(64)).unwrap().is_null());
        assert!(settings.read_merge_draft("../").is_err());
        #[cfg(windows)]
        assert!(!fs::read_to_string(settings.merge_path(&key).unwrap()).unwrap().contains("private-merge-draft"));
        settings.write_merge_draft(&key, &serde_json::Value::Null).unwrap();
        assert!(settings.read_merge_draft(&key).unwrap().is_null());
    }

    #[test]
    fn dpapi_round_trip_and_legacy_plaintext() {
        let secret = "sk-test-secret-12345";
        let protected = dpapi_protect(secret).expect("dpapi protect");
        #[cfg(windows)]
        {
            assert!(protected.starts_with(DPAPI_PREFIX));
            assert_ne!(protected, secret);
        }
        assert_eq!(dpapi_unprotect(&protected).unwrap(), secret);
        assert_eq!(
            dpapi_unprotect("legacy-plain-value").unwrap(),
            "legacy-plain-value"
        );
        assert_eq!(dpapi_protect("").unwrap(), "");
    }
}
