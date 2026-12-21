use crate::{library::Settings, uuid};
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{SecondsFormat, Utc};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use hmac::{Hmac, Mac};
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use rusqlite::{backup::Backup, params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

type HmacSha256 = Hmac<Sha256>;

const ENC_MAGIC: &[u8; 12] = b"SHINIAN_ENC1";
const ENC_CHECK_PLAIN: &[u8] = b"SHINIAN_BACKUP_KEY_OK_V1";
const PBKDF2_ITERS: u32 = 210_000;
const MANIFEST_KEY: &str = "manifest.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupConfig {
    pub enabled: bool,
    pub backend: String, // "s3" | "local"
    pub local_dir: String,
    pub s3_endpoint: String,
    pub s3_region: String,
    pub s3_bucket: String,
    pub s3_prefix: String,
    pub s3_access_key: String,
    pub s3_secret_key: String,
    pub s3_path_style: bool,
    pub password: String,
    pub interval_min: u32,
    pub keep: u32,
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: "s3".into(),
            local_dir: String::new(),
            s3_endpoint: String::new(),
            s3_region: String::new(),
            s3_bucket: String::new(),
            s3_prefix: "shinian".into(),
            s3_access_key: String::new(),
            s3_secret_key: String::new(),
            s3_path_style: false,
            password: String::new(),
            interval_min: 30,
            keep: 20,
        }
    }
}

impl BackupConfig {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            enabled: s.backup_enabled,
            backend: if s.backup_backend.trim().is_empty() {
                "s3".into()
            } else {
                s.backup_backend.trim().to_owned()
            },
            local_dir: s.backup_local_dir.clone(),
            s3_endpoint: s.backup_s3_endpoint.clone(),
            s3_region: s.backup_s3_region.clone(),
            s3_bucket: s.backup_s3_bucket.clone(),
            s3_prefix: s.backup_s3_prefix.clone(),
            s3_access_key: s.backup_s3_access_key.clone(),
            s3_secret_key: s.backup_s3_secret_key.clone(),
            s3_path_style: s.backup_s3_path_style,
            password: s.backup_password.clone(),
            interval_min: s.backup_interval_min,
            keep: if s.backup_keep == 0 { 20 } else { s.backup_keep },
        }
    }

    pub fn is_configured(&self) -> bool {
        match self.backend.as_str() {
            "local" => !self.local_dir.trim().is_empty(),
            "s3" => {
                !self.s3_endpoint.trim().is_empty()
                    && !self.s3_bucket.trim().is_empty()
                    && !self.s3_access_key.trim().is_empty()
                    && !self.s3_secret_key.trim().is_empty()
            }
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Manifest {
    pub version: u32,
    pub library_id: String,
    pub encrypted: bool,
    pub enc_salt: Option<String>,
    pub enc_check: Option<String>,
    pub updated_at: String,
    pub latest_id: Option<String>,
    pub snapshots: Vec<SnapshotMeta>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapshotMeta {
    pub id: String,
    pub key: String,
    pub created_at: String,
    pub device: String,
    pub item_count: i64,
    pub asset_count: i64,
    pub image_count: i64,
    pub db_bytes: u64,
    pub uploaded_blobs: usize,
    pub encrypted: bool,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blob_keys: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupResult {
    pub snapshot: SnapshotMeta,
    pub snapshots: Vec<SnapshotMeta>,
    pub uploaded_blobs: usize,
    pub skipped_blobs: usize,
    pub pruned: usize,
    pub ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RestoreResult {
    pub snapshot_id: String,
    pub library_id: String,
    pub item_count: i64,
    pub restored_blobs: usize,
    pub safety_backup: Option<String>,
    pub ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TestResult {
    pub ok: bool,
    pub ms: u64,
    pub snapshot_count: usize,
    pub latest_at: Option<String>,
    pub encrypted: bool,
    pub error: Option<String>,
}

pub trait BackupStorage: Send + Sync {
    fn put(&self, key: &str, data: &[u8]) -> std::result::Result<(), String>;
    fn get(&self, key: &str) -> std::result::Result<Option<Vec<u8>>, String>;
    fn exists(&self, key: &str) -> std::result::Result<bool, String>;
    fn delete(&self, key: &str) -> std::result::Result<(), String>;
}

pub fn build_storage(cfg: &BackupConfig) -> std::result::Result<Box<dyn BackupStorage>, String> {
    match cfg.backend.trim() {
        "local" => {
            let raw = cfg.local_dir.trim();
            if raw.is_empty() {
                return Err("请先选择或填写本地同步目录".into());
            }
            let path = PathBuf::from(raw);
            if !path.is_absolute() {
                return Err("本地同步目录必须是绝对路径".into());
            }
            Ok(Box::new(LocalDirStorage { root: path }))
        }
        "s3" => Ok(Box::new(S3Storage::new(cfg)?)),
        _ => Err("不支持的备份存储类型".into()),
    }
}

struct LocalDirStorage {
    root: PathBuf,
}

impl LocalDirStorage {
    fn resolve(&self, key: &str) -> std::result::Result<PathBuf, String> {
        let mut p = self.root.clone();
        for part in key.split('/') {
            if part.is_empty()
                || part == "."
                || part == ".."
                || part.contains('\\')
                || part.contains(':')
            {
                return Err(format!("非法备份路径键: {key}"));
            }
            p.push(part);
        }
        Ok(p)
    }
}

impl BackupStorage for LocalDirStorage {
    fn put(&self, key: &str, data: &[u8]) -> std::result::Result<(), String> {
        let dest = self.resolve(key)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建备份目录失败: {e}"))?;
        }
        let tmp_name = format!(".{}.tmp", uuid());
        let tmp = dest.with_file_name(tmp_name);
        {
            let mut f = fs::File::create(&tmp).map_err(|e| format!("写入临时文件失败: {e}"))?;
            f.write_all(data)
                .and_then(|_| f.sync_all())
                .map_err(|e| format!("写入备份文件失败: {e}"))?;
        }
        crate::atomic_replace(&tmp, &dest).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("替换备份文件失败: {e}")
        })
    }

    fn get(&self, key: &str) -> std::result::Result<Option<Vec<u8>>, String> {
        let path = self.resolve(key)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("读取备份文件失败: {e}")),
        }
    }

    fn exists(&self, key: &str) -> std::result::Result<bool, String> {
        Ok(self.resolve(key)?.is_file())
    }

    fn delete(&self, key: &str) -> std::result::Result<(), String> {
        let path = self.resolve(key)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("删除备份文件失败: {e}")),
        }
    }
}

struct S3Storage {
    scheme: String,
    host: String,
    bucket: String,
    region: String,
    prefix: String,
    access_key: String,
    secret_key: String,
    path_style: bool,
    agent: ureq::Agent,
    manifest_etag: std::sync::OnceLock<String>,
}

impl S3Storage {
    fn new(cfg: &BackupConfig) -> std::result::Result<Self, String> {
        let raw = cfg.s3_endpoint.trim().trim_end_matches('/');
        if raw.is_empty() {
            return Err("请填写 OSS / S3 Endpoint 地址".into());
        }
        let (scheme, rest) = if let Some(r) = raw.strip_prefix("https://") {
            ("https".to_owned(), r)
        } else if let Some(r) = raw.strip_prefix("http://") {
            ("http".to_owned(), r)
        } else {
            return Err("Endpoint 必须以 https:// 或 http:// 开头".into());
        };
        let host = rest.split('/').next().unwrap_or("").trim().to_owned();
        if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("Endpoint 格式不正确".into());
        }
        let bucket = cfg.s3_bucket.trim().to_owned();
        if bucket.is_empty() || bucket.contains('/') || bucket.chars().any(char::is_whitespace) {
            return Err("请填写有效的 Bucket 名称".into());
        }
        let access_key = cfg.s3_access_key.trim().to_owned();
        let secret_key = cfg.s3_secret_key.trim().to_owned();
        if access_key.is_empty() || secret_key.is_empty() {
            return Err("请填写 Access Key ID 和 Secret Access Key".into());
        }
        let region = {
            let r = cfg.s3_region.trim();
            if r.is_empty() {
                infer_region_from_host(&host).unwrap_or_else(|| "us-east-1".into())
            } else {
                r.to_owned()
            }
        };
        let prefix = cfg.s3_prefix.trim().trim_matches('/').to_owned();
        let tls = native_tls::TlsConnector::new()
            .map_err(|e| format!("初始化 TLS 失败: {e}"))?;
        let agent = ureq::AgentBuilder::new()
            .tls_connector(std::sync::Arc::new(tls))
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .timeout_write(Duration::from_secs(60))
            .build();
        Ok(Self {
            scheme,
            host,
            bucket,
            region,
            prefix,
            access_key,
            secret_key,
            path_style: cfg.s3_path_style,
            agent,
            manifest_etag: Default::default(),
        })
    }

    fn full_key(&self, key: &str) -> String {
        let clean = key.trim_start_matches('/');
        if self.prefix.is_empty() {
            clean.to_owned()
        } else {
            format!("{}/{clean}", self.prefix)
        }
    }

    fn request_target(&self, key: &str) -> (String, String, String) {
        let obj_key = self.full_key(key);
        let encoded_key = encode_s3_path(&obj_key);
        if self.path_style {
            let canonical_uri = format!("/{}/{}", encode_s3_segment(&self.bucket), encoded_key);
            let url = format!("{}://{}{}", self.scheme, self.host, canonical_uri);
            (self.host.clone(), canonical_uri, url)
        } else {
            let host = format!("{}.{}", self.bucket, self.host);
            let canonical_uri = format!("/{encoded_key}");
            let url = format!("{}://{}{}", self.scheme, host, canonical_uri);
            (host, canonical_uri, url)
        }
    }

    fn sign_headers(
        &self,
        method: &str,
        host: &str,
        canonical_uri: &str,
        payload: &[u8],
        now: chrono::DateTime<Utc>,
    ) -> (String, String, String) {
        let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
        let date_stamp = now.format("%Y%m%d").to_string();
        let payload_hash = sha256_hex(payload);

        let canonical_headers = format!(
            "host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n"
        );
        let signed_headers = "host;x-amz-content-sha256;x-amz-date";
        let canonical_request = format!(
            "{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
        );
        let scope = format!("{date_stamp}/{}/s3/aws4_request", self.region);
        let string_to_sign = format!(
            "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
            sha256_hex(canonical_request.as_bytes())
        );

        let k_date = hmac_sha256(format!("AWS4{}", self.secret_key).as_bytes(), date_stamp.as_bytes());
        let k_region = hmac_sha256(&k_date, self.region.as_bytes());
        let k_service = hmac_sha256(&k_region, b"s3");
        let k_signing = hmac_sha256(&k_service, b"aws4_request");
        let signature = format!("{:x}", hmac_sha256(&k_signing, string_to_sign.as_bytes()));

        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
            self.access_key
        );
        (amz_date, payload_hash, authorization)
    }

    fn send(
        &self,
        method: &str,
        key: &str,
        payload: &[u8],
    ) -> std::result::Result<(u16, Vec<u8>), String> {
        let (host, canonical_uri, url) = self.request_target(key);
        let (amz_date, payload_hash, auth) =
            self.sign_headers(method, &host, &canonical_uri, payload, Utc::now());
        let mut req = self
            .agent
            .request(method, &url)
            .set("Host", &host)
            .set("x-amz-date", &amz_date)
            .set("x-amz-content-sha256", &payload_hash)
            .set("Authorization", &auth);
        if method == "PUT" {
            req = req.set("Content-Type", "application/octet-stream");
        }
        // Each backup owns one storage instance. Reuse the GET response for conditional PUT.
        if method == "PUT" && key == MANIFEST_KEY {
            req = match self.manifest_etag.get() {
                Some(tag) => req.set("If-Match", tag),
                None => req.set("If-None-Match", "*"),
            };
        }
        let resp = if method == "PUT" {
            req.send_bytes(payload)
        } else {
            req.call()
        };
        let (status, r) = match resp {
            Ok(r) => (r.status(), r),
            Err(ureq::Error::Status(code, r)) => (code, r),
            Err(ureq::Error::Transport(t)) => return Err(format!("网络连接失败: {t}")),
        };
        if method == "GET" && key == MANIFEST_KEY && status == 200 {
            if let Some(tag) = r.header("ETag") {
                let _ = self.manifest_etag.set(tag.to_owned());
            }
        }
        if key == MANIFEST_KEY && matches!(status, 409 | 412) {
            return Err("云端快照已变化，已停止提交，请刷新后重试".into());
        }
        let mut buf = Vec::new();
        if method != "HEAD" {
            r.into_reader().read_to_end(&mut buf)
                .map_err(|e| format!("读取云端响应失败: {e}"))?;
        }
        Ok((status, buf))
    }
}

impl BackupStorage for S3Storage {
    fn put(&self, key: &str, data: &[u8]) -> std::result::Result<(), String> {
        let (status, body) = self.send("PUT", key, data)?;
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(format_s3_error("上传失败", status, &body))
        }
    }

    fn get(&self, key: &str) -> std::result::Result<Option<Vec<u8>>, String> {
        let (status, body) = self.send("GET", key, b"")?;
        if (200..300).contains(&status) {
            Ok(Some(body))
        } else if status == 404 {
            Ok(None)
        } else {
            Err(format_s3_error("下载失败", status, &body))
        }
    }

    fn exists(&self, key: &str) -> std::result::Result<bool, String> {
        let (status, body) = self.send("HEAD", key, b"")?;
        if (200..300).contains(&status) {
            Ok(true)
        } else if status == 404 {
            Ok(false)
        } else {
            Err(format_s3_error("检查对象失败", status, &body))
        }
    }

    fn delete(&self, key: &str) -> std::result::Result<(), String> {
        let (status, body) = self.send("DELETE", key, b"")?;
        if (200..300).contains(&status) || status == 404 {
            Ok(())
        } else {
            Err(format_s3_error("删除对象失败", status, &body))
        }
    }
}

fn format_s3_error(action: &str, status: u16, body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let code = extract_xml_tag(&text, "Code");
    let msg = extract_xml_tag(&text, "Message");
    match (code, msg) {
        (Some(c), Some(m)) => format!("{action} (HTTP {status} {c}): {m}"),
        (Some(c), None) => format!("{action} (HTTP {status} {c})"),
        _ => format!("{action} (HTTP {status})"),
    }
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    let val = xml[start..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_owned())
    }
}

fn infer_region_from_host(host: &str) -> Option<String> {
    let clean = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
    if clean.contains(".r2.cloudflarestorage.com") {
        return Some("auto".into());
    }
    if let Some(rest) = clean.strip_suffix(".aliyuncs.com") {
        let seg = rest.rsplit('.').next().unwrap_or("");
        if let Some(region) = seg.strip_prefix("oss-") {
            return Some(format!("oss-{region}"));
        }
    }
    if let Some(rest) = clean.strip_suffix(".myqcloud.com") {
        let parts: Vec<&str> = rest.split('.').collect();
        if let Some(pos) = parts.iter().rposition(|p| *p == "cos") {
            if let Some(r) = parts.get(pos + 1) {
                if !r.is_empty() {
                    return Some((*r).to_owned());
                }
            }
        }
    }
    if let Some(rest) = clean.strip_suffix(".amazonaws.com") {
        let parts: Vec<&str> = rest.split('.').collect();
        if let Some(pos) = parts.iter().position(|p| *p == "s3") {
            if let Some(r) = parts.get(pos + 1) {
                return Some((*r).to_owned());
            }
        }
    }
    None
}

fn encode_s3_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn encode_s3_path(path: &str) -> String {
    path.split('/')
        .map(encode_s3_segment)
        .collect::<Vec<_>>()
        .join("/")
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> hmac::digest::Output<HmacSha256> {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes()
}

fn sha256_hex(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn derive_key(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, PBKDF2_ITERS, &mut key);
    key
}

fn encrypt_bytes(key: &[u8; 32], plaintext: &[u8]) -> std::result::Result<Vec<u8>, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "初始化加密器失败".to_owned())?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext)
        .map_err(|_| "数据加密失败".to_owned())?;
    let mut out = Vec::with_capacity(ENC_MAGIC.len() + nonce_bytes.len() + ciphertext.len());
    out.extend_from_slice(ENC_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn decrypt_bytes(key: &[u8; 32], payload: &[u8]) -> std::result::Result<Vec<u8>, String> {
    if payload.len() < ENC_MAGIC.len() + 12 + 16 || &payload[..ENC_MAGIC.len()] != ENC_MAGIC {
        return Err("备份文件格式无效或已损坏".into());
    }
    let nonce_bytes = &payload[ENC_MAGIC.len()..ENC_MAGIC.len() + 12];
    let ciphertext = &payload[ENC_MAGIC.len() + 12..];
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "初始化解密器失败".to_owned())?;
    cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| "BACKUP_WRONG_PASSWORD".into())
}

pub fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Windows".into())
}

fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn load_manifest(storage: &dyn BackupStorage) -> std::result::Result<Option<Manifest>, String> {
    match storage.get(MANIFEST_KEY)? {
        None => Ok(None),
        Some(bytes) => {
            let m: Manifest = serde_json::from_slice(&bytes)
                .map_err(|e| format!("解析远端 manifest.json 失败: {e}"))?;
            Ok(Some(m))
        }
    }
}

// Created once on first backup. Changes roll back with the original transaction.
fn track_changes(db: &Connection) -> rusqlite::Result<()> {
    if db.table_exists(None, "_backup_state")? {
        return Ok(());
    }
    let tx = db.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE _backup_state(rev INTEGER, saved INTEGER, head TEXT);
                      INSERT INTO _backup_state VALUES(0, -1, '');")?;
    for table in ["item", "tag", "item_tag", "task", "reminder", "asset", "image",
                  "review_prompt", "project", "project_item", "ai_report", "ai_report_run"] {
        for op in ["INSERT", "UPDATE", "DELETE"] {
            tx.execute_batch(&format!(
                "CREATE TRIGGER backup_{table}_{op} AFTER {op} ON {table}
                 BEGIN UPDATE _backup_state SET rev=rev+1; END;"
            ))?;
        }
    }
    tx.commit()
}

pub enum BackupOutcome {
    Saved(BackupResult),
    Unchanged,
    Conflict(SnapshotMeta),
}

pub fn test_connection(cfg: &BackupConfig) -> TestResult {
    let started = Instant::now();
    let probe = || -> std::result::Result<Option<Manifest>, String> {
        let storage = build_storage(cfg)?;
        let probe_key = format!(".shinian_probe_{}", uuid());
        let probe_data = b"shinian-backup-probe";
        storage.put(&probe_key, probe_data)?;
        let read_res = storage.get(&probe_key);
        let _ = storage.delete(&probe_key);
        match read_res? {
            Some(ref bytes) if bytes == probe_data => {}
            _ => return Err("探针读写校验不一致".into()),
        }
        load_manifest(storage.as_ref())
    };
    let ms = started.elapsed().as_millis() as u64;
    match probe() {
        Ok(manifest) => TestResult {
            ok: true,
            ms,
            snapshot_count: manifest.as_ref().map(|m| m.snapshots.len()).unwrap_or(0),
            latest_at: manifest
                .as_ref()
                .and_then(|m| m.snapshots.first())
                .map(|s| s.created_at.clone()),
            encrypted: manifest.as_ref().map(|m| m.encrypted).unwrap_or(false),
            error: None,
        },
        Err(e) => TestResult {
            ok: false,
            ms,
            snapshot_count: 0,
            latest_at: None,
            encrypted: false,
            error: Some(e),
        },
    }
}

pub fn list_snapshots(cfg: &BackupConfig) -> std::result::Result<Manifest, String> {
    let storage = build_storage(cfg)?;
    Ok(load_manifest(storage.as_ref())?.unwrap_or_default())
}

fn unlock_manifest_key(
    password: &str,
    salt_b64: &str,
    check_b64: &str,
) -> std::result::Result<[u8; 32], String> {
    let salt = STANDARD
        .decode(salt_b64)
        .map_err(|_| "远端加密盐格式损坏".to_owned())?;
    let check = STANDARD
        .decode(check_b64)
        .map_err(|_| "远端加密校验数据损坏".to_owned())?;
    let key = derive_key(password, &salt);
    if decrypt_bytes(&key, &check)? != ENC_CHECK_PLAIN {
        return Err("BACKUP_WRONG_PASSWORD".into());
    }
    Ok(key)
}

fn prepare_backup_key(
    password: &str,
    manifest: &mut Manifest,
) -> std::result::Result<Option<[u8; 32]>, String> {
    if password.is_empty() {
        return Ok(None);
    }
    if let (Some(salt_b64), Some(check_b64)) = (&manifest.enc_salt, &manifest.enc_check) {
        return Ok(Some(unlock_manifest_key(password, salt_b64, check_b64)?));
    }
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let key = derive_key(password, &salt);
    let check = encrypt_bytes(&key, ENC_CHECK_PLAIN)?;
    manifest.enc_salt = Some(STANDARD.encode(salt));
    manifest.enc_check = Some(STANDARD.encode(check));
    Ok(Some(key))
}

fn verify_restore_key(
    password: &str,
    manifest: &Manifest,
) -> std::result::Result<[u8; 32], String> {
    if password.is_empty() {
        return Err("BACKUP_PASSWORD_REQUIRED".into());
    }
    let salt_b64 = manifest
        .enc_salt
        .as_deref()
        .ok_or_else(|| "远端缺少加密盐，无法解密".to_owned())?;
    let check_b64 = manifest
        .enc_check
        .as_deref()
        .ok_or_else(|| "远端缺少密钥校验信息".to_owned())?;
    unlock_manifest_key(password, salt_b64, check_b64)
}

fn run_sqlite_backup(src: &Connection, dst: &mut Connection) -> std::result::Result<(), String> {
    let backup = Backup::new(src, dst).map_err(|e| format!("初始化数据库快照失败: {e}"))?;
    backup
        .run_to_completion(128, Duration::from_millis(5), None)
        .map_err(|e| format!("导出数据库快照失败: {e}"))
}

fn sqlite_backup_to_path(src: &Connection, dst_path: &Path) -> std::result::Result<(), String> {
    let mut dst = Connection::open(dst_path).map_err(|e| format!("创建临时数据库失败: {e}"))?;
    run_sqlite_backup(src, &mut dst)
}

struct BlobTable<'a> {
    kind: &'a str,
    label: &'a str,
    ids_sql: &'a str,
    fetch_sql: &'a str,
    clear_sql: &'a str,
}

fn offload_blobs(
    tmp_db: &Connection,
    storage: &dyn BackupStorage,
    enc_key: Option<&[u8; 32]>,
    blob_dir: &str,
    seen_keys: &mut HashSet<String>,
    table: &BlobTable<'_>,
) -> std::result::Result<(usize, usize), String> {
    let label = table.label;
    let ids: Vec<String> = {
        let mut stmt = tmp_db
            .prepare(table.ids_sql)
            .map_err(|e| format!("读取{label}列表失败: {e}"))?;
        let iter = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| format!("遍历{label}失败: {e}"))?;
        iter.collect::<rusqlite::Result<_>>()
            .map_err(|e| format!("读取{label}索引失败: {e}"))?
    };
    let mut fetch_stmt = tmp_db
        .prepare(table.fetch_sql)
        .map_err(|e| format!("准备读取{label}失败: {e}"))?;
    let mut index_stmt = tmp_db
        .prepare("INSERT OR REPLACE INTO _backup_blobs(kind, ref_id, sha256) VALUES(?1, ?2, ?3)")
        .map_err(|e| format!("准备记录{label}索引失败: {e}"))?;
    let mut clear_stmt = tmp_db
        .prepare(table.clear_sql)
        .map_err(|e| format!("准备清理{label}失败: {e}"))?;

    let (mut uploaded, mut skipped) = (0usize, 0usize);
    for id in ids {
        let data: Vec<u8> = fetch_stmt
            .query_row([&id], |r| r.get(0))
            .map_err(|e| format!("读取{label}数据失败: {e}"))?;
        let hash = sha256_hex(&data);
        let blob_key = blob_object_key(blob_dir, &hash, enc_key.is_some());
        if seen_keys.insert(blob_key.clone()) {
            if storage.exists(&blob_key)? {
                skipped += 1;
            } else {
                let payload = match enc_key {
                    Some(k) => encrypt_bytes(k, &data)?,
                    None => data,
                };
                storage.put(&blob_key, &payload)?;
                uploaded += 1;
            }
        }
        index_stmt
            .execute(params![table.kind, &id, &hash])
            .map_err(|e| format!("记录{label}索引失败: {e}"))?;
        clear_stmt
            .execute([&id])
            .map_err(|e| format!("清理快照{label}失败: {e}"))?;
    }
    Ok((uploaded, skipped))
}

pub fn run_backup(
    settings: &Settings,
    cfg: &BackupConfig,
    manual: bool,
    confirmed_head: Option<&str>,
) -> std::result::Result<BackupOutcome, String> {
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    let src_db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&src_db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    let (head, clean): (String, bool) = src_db
        .query_row("SELECT head, rev=saved FROM _backup_state", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| format!("读取备份状态失败: {e}"))?;

    let mut manifest = load_manifest(storage.as_ref())?.unwrap_or_else(|| Manifest {
        version: 1,
        library_id: settings.library_id.clone(),
        ..Default::default()
    });
    if manifest.version == 0 {
        manifest.version = 1;
    }
    if manifest.library_id.is_empty() {
        manifest.library_id = settings.library_id.clone();
    }

    if let Some(latest) = manifest.snapshots.first() {
        if latest.id != head && !(manual && confirmed_head == Some(latest.id.as_str())) {
            return Ok(BackupOutcome::Conflict(latest.clone()));
        }
        if !manual && clean {
            return Ok(BackupOutcome::Unchanged);
        }
    }
    if !manual && cfg.interval_min == 0 {
        return Ok(BackupOutcome::Unchanged);
    }
    if !manual && manifest.encrypted && cfg.password.is_empty() {
        return Err("BACKUP_PASSWORD_REQUIRED".into());
    }
    let enc_key = prepare_backup_key(&cfg.password, &mut manifest)?;
    let encrypted = enc_key.is_some();

    let tmp_path = std::env::temp_dir().join(format!("shinian-backup-{}.db", uuid()));
    let _cleanup = TempFileGuard(tmp_path.clone());
    sqlite_backup_to_path(&src_db, &tmp_path)?;
    let snapshot_rev: i64;

    let (item_count, asset_count, image_count, uploaded_blobs, skipped_blobs, blob_keys) = {
        let tmp_db =
            Connection::open(&tmp_path).map_err(|e| format!("打开临时快照库失败: {e}"))?;
        // Capture the revision actually copied, before stripping attachments.
        snapshot_rev = tmp_db.query_row("SELECT rev FROM _backup_state", [], |r| r.get(0))
            .map_err(|e| format!("读取快照版本失败: {e}"))?;
        tmp_db
            .execute_batch(
                "PRAGMA journal_mode=DELETE;
                 DELETE FROM llm_job;
                 CREATE TABLE IF NOT EXISTS _backup_blobs(
                   kind TEXT NOT NULL,
                   ref_id TEXT NOT NULL,
                   sha256 TEXT NOT NULL,
                   PRIMARY KEY(kind, ref_id)
                 );",
            )
            .map_err(|e| format!("预处理快照库失败: {e}"))?;

        let item_count: i64 = tmp_db
            .query_row("SELECT COUNT(*) FROM item WHERE deleted_at IS NULL", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);
        let asset_count: i64 = tmp_db
            .query_row("SELECT COUNT(*) FROM asset", [], |r| r.get(0))
            .unwrap_or(0);
        let image_count: i64 = tmp_db
            .query_row("SELECT COUNT(*) FROM image", [], |r| r.get(0))
            .unwrap_or(0);

        // A failed first commit can leave ciphertext produced with a different salt.
        let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| encrypted));
        let mut seen_keys = HashSet::new();
        let (up_a, sk_a) = offload_blobs(
            &tmp_db,
            storage.as_ref(),
            enc_key.as_ref(),
            &blob_dir,
            &mut seen_keys,
            &BlobTable {
                kind: "asset",
                label: "附件",
                ids_sql: "SELECT id FROM asset WHERE length(data) > 0",
                fetch_sql: "SELECT data FROM asset WHERE id = ?1",
                clear_sql: "UPDATE asset SET data = X'' WHERE id = ?1",
            },
        )?;
        let (up_i, sk_i) = offload_blobs(
            &tmp_db,
            storage.as_ref(),
            enc_key.as_ref(),
            &blob_dir,
            &mut seen_keys,
            &BlobTable {
                kind: "image",
                label: "图片",
                ids_sql: "SELECT item_id FROM image WHERE length(png) > 0",
                fetch_sql: "SELECT png FROM image WHERE item_id = ?1",
                clear_sql: "UPDATE image SET png = X'' WHERE item_id = ?1",
            },
        )?;
        let (uploaded, skipped) = (up_a + up_i, sk_a + sk_i);

        let mut blob_keys: Vec<String> = seen_keys.into_iter().collect();
        blob_keys.sort();

        tmp_db
            .execute_batch("VACUUM;")
            .map_err(|e| format!("压缩快照库失败: {e}"))?;
        (item_count, asset_count, image_count, uploaded, skipped, blob_keys)
    };

    let mut reader = std::io::BufReader::new(
        fs::File::open(&tmp_path).map_err(|e| format!("读取快照文件失败: {e}"))?,
    );
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    std::io::copy(&mut reader, &mut encoder).map_err(|e| format!("Gzip 压缩失败: {e}"))?;
    let gz_bytes = encoder
        .finish()
        .map_err(|e| format!("完成 Gzip 压缩失败: {e}"))?;
    let plain_sha256 = sha256_hex(&gz_bytes);

    let upload_bytes = match &enc_key {
        Some(k) => encrypt_bytes(k, &gz_bytes)?,
        None => gz_bytes,
    };

    let ts = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let short_id = &uuid()[..8];
    let snap_id = format!("{ts}-{short_id}");
    let ext = if encrypted { "db.gz.enc" } else { "db.gz" };
    let snap_key = format!("snapshots/{snap_id}.{ext}");
    storage.put(&snap_key, &upload_bytes)?;

    let created_at = now_rfc3339();
    let meta = SnapshotMeta {
        id: snap_id.clone(),
        key: snap_key,
        created_at: created_at.clone(),
        device: device_name(),
        item_count,
        asset_count,
        image_count,
        db_bytes: upload_bytes.len() as u64,
        uploaded_blobs,
        encrypted,
        sha256: plain_sha256,
        blob_keys,
    };

    manifest.encrypted = encrypted;
    manifest.updated_at = created_at;
    manifest.latest_id = Some(snap_id);
    manifest.snapshots.insert(0, meta.clone());

    let keep = cfg.keep.max(1) as usize;
    let mut pruned_snaps = Vec::new();
    while manifest.snapshots.len() > keep {
        if let Some(old) = manifest.snapshots.pop() {
            pruned_snaps.push(old);
        }
    }
    let pruned = pruned_snaps.len();

    let manifest_bytes =
        serde_json::to_vec_pretty(&manifest).map_err(|e| format!("序列化 manifest 失败: {e}"))?;
    storage.put(MANIFEST_KEY, &manifest_bytes)?;

    src_db.execute("UPDATE _backup_state SET saved=?1, head=?2", params![snapshot_rev, meta.id])
        .map_err(|e| format!("已上传，但记录本地备份状态失败: {e}"))?;

    // Delete pruned snapshot files after manifest update succeeds.
    for old in &pruned_snaps {
        let _ = storage.delete(&old.key);
    }

    // Safely GC unreferenced blobs only when every remaining snapshot tracks its blob_keys.
    let all_tracked = manifest
        .snapshots
        .iter()
        .all(|s| !s.blob_keys.is_empty() || (s.asset_count == 0 && s.image_count == 0));
    if all_tracked && !pruned_snaps.is_empty() {
        let referenced: HashSet<&str> = manifest
            .snapshots
            .iter()
            .flat_map(|s| s.blob_keys.iter().map(String::as_str))
            .collect();
        let mut deleted_blobs = HashSet::new();
        for old in &pruned_snaps {
            for key in &old.blob_keys {
                if !referenced.contains(key.as_str()) && deleted_blobs.insert(key.as_str()) {
                    let _ = storage.delete(key);
                }
            }
        }
    }

    Ok(BackupOutcome::Saved(BackupResult {
        snapshot: meta,
        snapshots: manifest.snapshots,
        uploaded_blobs,
        skipped_blobs,
        pruned,
        ms: started.elapsed().as_millis() as u64,
    }))
}

pub fn restore_snapshot(
    settings: &Settings,
    cfg: &BackupConfig,
    snapshot_id: Option<&str>,
) -> std::result::Result<RestoreResult, String> {
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    let manifest = load_manifest(storage.as_ref())?
        .ok_or_else(|| "远端尚未找到任何备份记录".to_owned())?;
    let target = match snapshot_id {
        Some(id) if !id.trim().is_empty() => manifest
            .snapshots
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| "未找到指定的快照版本".to_owned())?,
        _ => manifest
            .snapshots
            .first()
            .ok_or_else(|| "远端没有任何可恢复的快照".to_owned())?,
    };

    let enc_key = if target.encrypted {
        Some(verify_restore_key(&cfg.password, &manifest)?)
    } else {
        None
    };

    let raw_payload = storage
        .get(&target.key)?
        .ok_or_else(|| format!("快照文件缺失: {}", target.key))?;
    let gz_bytes = match &enc_key {
        Some(k) => decrypt_bytes(k, &raw_payload)?,
        None => raw_payload,
    };
    if !target.sha256.is_empty() && sha256_hex(&gz_bytes) != target.sha256 {
        return Err("快照文件 SHA-256 校验失败，文件可能已损坏".into());
    }

    let mut decoder = GzDecoder::new(&gz_bytes[..]);
    let mut db_bytes = Vec::new();
    decoder
        .read_to_end(&mut db_bytes)
        .map_err(|e| format!("解压快照失败: {e}"))?;

    let tmp_path = std::env::temp_dir().join(format!("shinian-restore-{}.db", uuid()));
    let _cleanup = TempFileGuard(tmp_path.clone());
    fs::write(&tmp_path, &db_bytes).map_err(|e| format!("写入临时恢复库失败: {e}"))?;

    let (restored_blobs, library_id, item_count) = {
        let tmp_db =
            Connection::open(&tmp_path).map_err(|e| format!("打开临时恢复库失败: {e}"))?;
        let has_blob_table: bool = tmp_db
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='_backup_blobs'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false);
        let mut restored_blobs = 0usize;
        if has_blob_table {
            let entries: Vec<(String, String, String)> = {
                let mut stmt = tmp_db
                    .prepare("SELECT kind, ref_id, sha256 FROM _backup_blobs")
                    .map_err(|e| format!("读取附件索引失败: {e}"))?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    })
                    .map_err(|e| format!("遍历附件索引失败: {e}"))?;
                rows.collect::<rusqlite::Result<_>>()
                    .map_err(|e| format!("读取附件索引行失败: {e}"))?
            };
            // Legacy encrypted snapshots list flat keys (or no keys at all).
            let scoped = target.encrypted && target.blob_keys.first()
                .is_some_and(|key| key.starts_with("blobs/v2/"));
            let blob_dir = blob_directory(manifest.enc_salt.as_deref().filter(|_| scoped));
            for (kind, ref_id, hash) in entries {
                let blob_key = blob_object_key(&blob_dir, &hash, target.encrypted);
                let payload = storage
                    .get(&blob_key)?
                    .ok_or_else(|| format!("缺少附件数据块: {blob_key}"))?;
                let plain = match &enc_key {
                    Some(k) => decrypt_bytes(k, &payload)?,
                    None => payload,
                };
                if sha256_hex(&plain) != hash {
                    return Err(format!("附件数据块校验失败: {hash}"));
                }
                match kind.as_str() {
                    "asset" => {
                        tmp_db
                            .execute("UPDATE asset SET data = ?1 WHERE id = ?2", params![plain, ref_id])
                            .map_err(|e| format!("回填附件失败: {e}"))?;
                    }
                    "image" => {
                        tmp_db
                            .execute(
                                "UPDATE image SET png = ?1 WHERE item_id = ?2",
                                params![plain, ref_id],
                            )
                            .map_err(|e| format!("回填图片失败: {e}"))?;
                    }
                    _ => {}
                }
                restored_blobs += 1;
            }
            tmp_db
                .execute_batch("DROP TABLE _backup_blobs;")
                .map_err(|e| format!("清理临时索引表失败: {e}"))?;
        }
        // Older libraries install tracking after their normal schema migration.
        if tmp_db.table_exists(None, "project").map_err(|e| e.to_string())? {
            track_changes(&tmp_db).map_err(|e| format!("初始化恢复版本失败: {e}"))?;
            tmp_db.execute("UPDATE _backup_state SET saved=rev, head=?1", [&target.id])
                .map_err(|e| format!("记录恢复版本失败: {e}"))?;
        }
        let integrity: String = tmp_db
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(|e| format!("数据库完整性校验失败: {e}"))?;
        if integrity != "ok" {
            return Err(format!("恢复的数据库校验未通过: {integrity}"));
        }
        let library_id: String = tmp_db
            .query_row("SELECT id FROM library LIMIT 1", [], |r| r.get(0))
            .map_err(|e| format!("读取恢复库 ID 失败: {e}"))?;
        let item_count: i64 = tmp_db
            .query_row("SELECT COUNT(*) FROM item WHERE deleted_at IS NULL", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);
        (restored_blobs, library_id, item_count)
    };

    // Ensure target library directory exists
    fs::create_dir_all(&settings.path).map_err(|e| format!("创建本地库目录失败: {e}"))?;
    let target_db_path = settings.path.join("items.db");

    // Safety backup of existing local DB before overwriting
    let mut safety_backup = None;
    if target_db_path.is_file() {
        let backup_name = format!(
            "items.before-restore-{}-{}.db",
            Utc::now().format("%Y%m%d-%H%M%S"), uuid()
        );
        let safety_path = settings.path.join(&backup_name);
        let cur_db = Connection::open_with_flags(&target_db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("无法读取原数据库，已中止恢复: {e}"))?;
        sqlite_backup_to_path(&cur_db, &safety_path)
            .map_err(|e| format!("安全副本创建失败，已中止恢复: {e}"))?;
        safety_backup = Some(safety_path.to_string_lossy().into_owned());
    }

    // Safely overwrite target items.db using SQLite's native Backup API
    let src_restored =
        Connection::open(&tmp_path).map_err(|e| format!("重新打开临时恢复库失败: {e}"))?;
    let mut dst_live =
        Connection::open(&target_db_path).map_err(|e| format!("打开目标本地库失败: {e}"))?;
    let _ = dst_live.busy_timeout(Duration::from_secs(5));
    run_sqlite_backup(&src_restored, &mut dst_live)?;
    let _ = dst_live.execute_batch("PRAGMA journal_mode=WAL;");

    Ok(RestoreResult {
        snapshot_id: target.id.clone(),
        library_id,
        item_count,
        restored_blobs,
        safety_backup,
        ms: started.elapsed().as_millis() as u64,
    })
}

fn blob_directory(salt: Option<&str>) -> String {
    match salt {
        Some(salt) => format!("blobs/v2/{}", &sha256_hex(salt.as_bytes())[..32]),
        None => "blobs".into(),
    }
}

fn blob_object_key(dir: &str, sha256: &str, encrypted: bool) -> String {
    if encrypted {
        format!("{dir}/{sha256}.enc")
    } else {
        format!("{dir}/{sha256}")
    }
}

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(self.0.with_extension("db-wal"));
        let _ = fs::remove_file(self.0.with_extension("db-shm"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn make_test_settings(dir: &Path) -> Settings {
        let s = Settings::default().select(dir.to_path_buf(), "create").unwrap();
        s
    }

    #[test]
    fn manifest_conditional_put_and_interrupted_download() {
        use std::io::{BufRead, BufReader};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = BackupConfig {
            s3_endpoint: format!("http://{}", listener.local_addr().unwrap()),
            s3_bucket: "test".into(),
            s3_access_key: "test".into(),
            s3_secret_key: "test".into(),
            s3_path_style: true,
            ..Default::default()
        };
        let server = std::thread::spawn(move || {
            for (method, condition, response) in [
                ("GET", "", "404 Not Found\r\nContent-Length: 0\r\n\r\n"),
                ("PUT", "if-none-match: *", "200 OK\r\nContent-Length: 0\r\n\r\n"),
                ("GET", "", "200 OK\r\nETag: \"v1\"\r\nContent-Length: 2\r\n\r\n{}"),
                ("PUT", "if-match: \"v1\"", "412 Precondition Failed\r\nContent-Length: 0\r\n\r\n"),
                ("GET", "", "200 OK\r\nContent-Length: 12\r\n\r\n{}"),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(&socket);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.starts_with(method) && line.contains("/manifest.json "));
                let mut headers = String::new();
                loop {
                    line.clear();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" { break; }
                    headers.push_str(&line.to_ascii_lowercase());
                }
                assert!(headers.contains(condition));
                if method == "PUT" {
                    reader.read_exact(&mut [0u8; 2]).unwrap();
                }
                write!(socket, "HTTP/1.1 {response}").unwrap();
            }
        });
        let first = S3Storage::new(&cfg).unwrap();
        assert!(load_manifest(&first).unwrap().is_none());
        first.put(MANIFEST_KEY, b"{}").unwrap();
        let next = S3Storage::new(&cfg).unwrap();
        assert!(load_manifest(&next).unwrap().is_some());
        assert!(next.put(MANIFEST_KEY, b"{}").unwrap_err().contains("云端快照已变化"));
        assert!(load_manifest(&S3Storage::new(&cfg).unwrap()).is_err());
        server.join().unwrap();
    }

    #[test]
    fn automatic_backup_tracks_edits_and_stops_on_remote_changes() {
        use BackupOutcome::*;
        let base = std::env::temp_dir().join(format!("shinian-test-{}", uuid()));
        let a = make_test_settings(&base.join("a"));
        let mut b = make_test_settings(&base.join("b"));
        let cfg = BackupConfig {
            backend: "local".into(),
            local_dir: base.join("cloud").to_string_lossy().into_owned(),
            interval_min: 5,
            ..Default::default()
        };
        let auto = |s: &Settings| run_backup(s, &cfg, false, None).unwrap();
        a.open().unwrap().execute("INSERT INTO tag VALUES('1','one')", []).unwrap();
        assert!(matches!(auto(&a), Saved(_)));
        a.open().unwrap().execute_batch("BEGIN; UPDATE tag SET name='rollback'; ROLLBACK;").unwrap();
        assert!(matches!(auto(&a), Unchanged));
        b.library_id = restore_snapshot(&b, &cfg, None).unwrap().library_id;
        assert!(matches!(auto(&b), Unchanged));
        a.open().unwrap().execute("UPDATE tag SET name='two'", []).unwrap();
        let Saved(latest) = auto(&a) else { panic!() };
        b.open().unwrap().execute("UPDATE tag SET name='three'", []).unwrap();
        assert!(matches!(auto(&b), Conflict(_)));
        assert!(matches!(run_backup(&b, &cfg, true, Some("stale")).unwrap(), Conflict(_)));
        assert_eq!(list_snapshots(&cfg).unwrap().snapshots.len(), 2);
        assert!(matches!(run_backup(&b, &cfg, true, Some(&latest.snapshot.id)).unwrap(), Saved(_)));
        // Restoring an older revision must not silently publish it as the latest.
        restore_snapshot(&b, &cfg, Some(&latest.snapshot.id)).unwrap();
        assert!(matches!(auto(&b), Conflict(_)));
        let broken = make_test_settings(&base.join("broken"));
        let original = broken.path.join("items.db");
        fs::write(&original, b"unreadable sqlite database").unwrap();
        assert!(restore_snapshot(&broken, &cfg, None).unwrap_err().contains("已中止恢复"));
        assert_eq!(fs::read(original).unwrap(), b"unreadable sqlite database");
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn encrypt_decrypt_roundtrip_and_wrong_password() {
        let salt = [7u8; 16];
        let key = derive_key("my-secret-pass", &salt);
        let plain = b"hello shinian backup data!";
        let enc = encrypt_bytes(&key, plain).unwrap();
        assert_ne!(enc, plain);
        assert_eq!(decrypt_bytes(&key, &enc).unwrap(), plain);

        let wrong_key = derive_key("wrong-pass", &salt);
        assert_eq!(
            decrypt_bytes(&wrong_key, &enc).unwrap_err(),
            "BACKUP_WRONG_PASSWORD"
        );
    }

    #[test]
    fn s3_url_and_sigv4_generation() {
        let cfg = BackupConfig {
            backend: "s3".into(),
            s3_endpoint: "https://oss-cn-hangzhou.aliyuncs.com".into(),
            s3_region: String::new(),
            s3_bucket: "my-bucket".into(),
            s3_prefix: "shinian".into(),
            s3_access_key: "AKIDEXAMPLE".into(),
            s3_secret_key: "SECRETEXAMPLE".into(),
            s3_path_style: false,
            ..Default::default()
        };
        let s3 = S3Storage::new(&cfg).unwrap();
        assert_eq!(s3.region, "oss-cn-hangzhou");
        let (host, uri, url) = s3.request_target("manifest.json");
        assert_eq!(host, "my-bucket.oss-cn-hangzhou.aliyuncs.com");
        assert_eq!(uri, "/shinian/manifest.json");
        assert_eq!(
            url,
            "https://my-bucket.oss-cn-hangzhou.aliyuncs.com/shinian/manifest.json"
        );

        let fixed_time = Utc.with_ymd_and_hms(2026, 12, 15, 8, 0, 0).unwrap();
        let (amz_date, hash, auth) = s3.sign_headers("PUT", &host, &uri, b"abc", fixed_time);
        assert_eq!(amz_date, "20261215T080000Z");
        assert_eq!(hash, sha256_hex(b"abc"));
        assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261215/oss-cn-hangzhou/s3/aws4_request"));

        let mut path_cfg = cfg.clone();
        path_cfg.s3_path_style = true;
        path_cfg.s3_endpoint = "https://acc123.r2.cloudflarestorage.com".into();
        let r2 = S3Storage::new(&path_cfg).unwrap();
        assert_eq!(r2.region, "auto");
        let (r2_host, r2_uri, r2_url) = r2.request_target("blobs/abc");
        assert_eq!(r2_host, "acc123.r2.cloudflarestorage.com");
        assert_eq!(r2_uri, "/my-bucket/shinian/blobs/abc");
        assert_eq!(
            r2_url,
            "https://acc123.r2.cloudflarestorage.com/my-bucket/shinian/blobs/abc"
        );

        let mut cos_cfg = cfg.clone();
        cos_cfg.s3_endpoint = "https://cos.ap-shanghai.myqcloud.com".into();
        cos_cfg.s3_bucket = "my-bucket-1250000000".into();
        let cos = S3Storage::new(&cos_cfg).unwrap();
        assert_eq!(cos.region, "ap-shanghai");
        let (cos_host, cos_uri, cos_url) = cos.request_target("manifest.json");
        assert_eq!(cos_host, "my-bucket-1250000000.cos.ap-shanghai.myqcloud.com");
        assert_eq!(cos_uri, "/shinian/manifest.json");
        assert_eq!(
            cos_url,
            "https://my-bucket-1250000000.cos.ap-shanghai.myqcloud.com/shinian/manifest.json"
        );
    }

    #[test]
    fn backup_dedup_and_restore_encrypted_roundtrip() {
        let base = std::env::temp_dir().join(format!("shinian-test-{}", uuid()));
        let lib_a = base.join("lib_a");
        let lib_b = base.join("lib_b");
        let backup_dir = base.join("cloud");

        let settings_a = make_test_settings(&lib_a);
        let mut db = settings_a.open().unwrap();
        let created = crate::capture(
            &mut db,
            "manual",
            serde_json::json!({
                "request_id": "req-1",
                "title": "加密备份测试",
                "content": "这是一条重要笔记"
            }),
        )
        .unwrap();
        let item_id = created["id"].as_str().unwrap().to_owned();
        let sample_pdf = b"%PDF-1.4\nhello pdf blob content".to_vec();
        let sample_png = b"\x89PNG\r\n\x1a\nfake-png-bytes".to_vec();
        db.execute(
            "INSERT INTO asset(id,item_id,name,kind,extracted,data) VALUES(?1,?2,'doc.pdf','pdf','hello',?3)",
            params!["asset-1", &item_id, &sample_pdf],
        )
        .unwrap();
        db.execute(
            "INSERT INTO image(item_id,png) VALUES(?1,?2)",
            params![&item_id, &sample_png],
        )
        .unwrap();
        drop(db);

        let cfg = BackupConfig {
            enabled: true,
            backend: "local".into(),
            local_dir: backup_dir.to_string_lossy().into_owned(),
            password: "strong-password-123".into(),
            keep: 5,
            ..Default::default()
        };

        let test_res = test_connection(&cfg);
        assert!(test_res.ok, "test_connection failed: {:?}", test_res.error);

        // Simulate losing the first manifest PUT after the encrypted blobs arrived.
        let _ = run_backup(&settings_a, &cfg, true, None).unwrap();
        fs::remove_file(backup_dir.join(MANIFEST_KEY)).unwrap();

        // First committed backup must not reuse ciphertext from the abandoned salt.
        let BackupOutcome::Saved(r1) = run_backup(&settings_a, &cfg, true, None).unwrap() else { panic!() };
        assert_eq!(r1.snapshot.item_count, 1);
        assert!(r1.snapshot.encrypted);

        // Second backup skips both existing blobs (deduplication!)
        let BackupOutcome::Saved(r2) = run_backup(&settings_a, &cfg, true, None).unwrap() else { panic!() };
        assert_eq!(r2.uploaded_blobs, 0);
        assert_eq!(r2.skipped_blobs, 2);

        // A missing local password must not silently turn automatic uploads into plaintext.
        let mut empty = cfg.clone();
        empty.interval_min = 5;
        empty.password.clear();
        settings_a.open().unwrap().execute("INSERT INTO tag VALUES('x','new')", []).unwrap();
        assert!(matches!(run_backup(&settings_a, &empty, false, None),
            Err(msg) if msg == "BACKUP_PASSWORD_REQUIRED"));

        // Wrong password fails fast on restore
        let mut bad_cfg = cfg.clone();
        bad_cfg.password = "wrong".into();
        let settings_b = make_test_settings(&lib_b);
        assert_eq!(
            restore_snapshot(&settings_b, &bad_cfg, None).unwrap_err(),
            "BACKUP_WRONG_PASSWORD"
        );

        // Correct password restores full DB + blobs into lib_b
        let restored = restore_snapshot(&settings_b, &cfg, None).unwrap();
        assert_eq!(restored.item_count, 1);
        assert_eq!(restored.restored_blobs, 2);
        assert_eq!(restored.library_id, settings_a.library_id);
        assert!(restored.safety_backup.is_some());

        let mut updated_b = settings_b.clone();
        updated_b.library_id = restored.library_id;
        let db_b = updated_b.open().unwrap();
        let got_pdf: Vec<u8> = db_b
            .query_row("SELECT data FROM asset WHERE id='asset-1'", [], |r| r.get(0))
            .unwrap();
        let got_png: Vec<u8> = db_b
            .query_row("SELECT png FROM image WHERE item_id=?1", [&item_id], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(r1.uploaded_blobs, 2);
        assert_eq!(r1.skipped_blobs, 0);
        assert_eq!(got_pdf, sample_pdf);
        assert_eq!(got_png, sample_png);

        drop(db_b);

        // Recreate the previous flat layout and verify old snapshots still restore.
        let mut old = list_snapshots(&cfg).unwrap();
        for key in &mut old.snapshots[0].blob_keys {
            let flat = format!("blobs/{}", key.rsplit('/').next().unwrap());
            fs::copy(backup_dir.join(&*key), backup_dir.join(&flat)).unwrap();
            *key = flat;
        }
        fs::write(backup_dir.join(MANIFEST_KEY), serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(restore_snapshot(&updated_b, &cfg, None).unwrap().restored_blobs, 2);
        fs::remove_dir_all(&base).unwrap();
    }
}
