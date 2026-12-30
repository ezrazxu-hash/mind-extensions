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
use rusqlite::{backup::Backup, params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

static PROGRESS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn report_progress(stage: &str, current: usize, total: usize) {
    let mut progress = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
    *progress = if total > 0 { format!("{stage} · {current}/{total}") } else { stage.into() };
}

pub fn current_progress() -> String {
    PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

type HmacSha256 = Hmac<Sha256>;

const ENC_MAGIC: &[u8; 12] = b"SHINIAN_ENC1";
const ENC_CHECK_PLAIN: &[u8] = b"SHINIAN_BACKUP_KEY_OK_V1";
const PBKDF2_ITERS: u32 = 210_000;
const MANIFEST_KEY: &str = "manifest.json";
const DELTA_COMPACT_COUNT: usize = 50;
const MAX_SAFETY_BACKUPS: usize = 5;
const PK_SEP: char = '\x1f';

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupConfig {
    #[serde(skip)]
    pub sync_title: String,
    pub auto_pull: bool,
    pub on_exit: bool,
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
            sync_title: String::new(),
            auto_pull: true,
            on_exit: false,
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
            sync_title: String::new(),
            auto_pull: s.backup_auto_pull,
            on_exit: s.backup_on_exit,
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

    pub fn apply_to_settings(&self, s: &mut Settings) {
        s.backup_auto_pull = self.auto_pull;
        s.backup_on_exit = self.on_exit;
        s.backup_enabled = self.enabled;
        s.backup_backend = if self.backend.trim().is_empty() {
            "s3".into()
        } else {
            self.backend.trim().to_owned()
        };
        s.backup_local_dir = self.local_dir.clone();
        s.backup_s3_endpoint = self.s3_endpoint.clone();
        s.backup_s3_region = self.s3_region.clone();
        s.backup_s3_bucket = self.s3_bucket.clone();
        s.backup_s3_prefix = self.s3_prefix.clone();
        s.backup_s3_access_key = self.s3_access_key.clone();
        s.backup_s3_secret_key = self.s3_secret_key.clone();
        s.backup_s3_path_style = self.s3_path_style;
        s.backup_password = self.password.clone();
        s.backup_interval_min = self.interval_min;
        s.backup_keep = if self.keep == 0 { 20 } else { self.keep };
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_snapshot_id: Option<String>,
    pub snapshots: Vec<SnapshotMeta>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deltas: Vec<DeltaMeta>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    recent_syncs: Vec<String>,
}

impl Manifest {
    pub fn current_head_id(&self) -> Option<&str> {
        self.deltas
            .last()
            .map(|d| d.id.as_str())
            .or_else(|| self.latest_id.as_deref().filter(|s| !s.is_empty()))
            .or_else(|| self.snapshots.first().map(|s| s.id.as_str()))
    }

    pub fn effective_base_id(&self) -> Option<&str> {
        self.base_snapshot_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.snapshots.first().map(|s| s.id.as_str()))
    }

    /// Returns the deltas strictly after `head` if `head` is on the current base+delta chain.
    pub fn deltas_after<'a>(&'a self, head: &str) -> Option<&'a [DeltaMeta]> {
        if head.is_empty() {
            return None;
        }
        if self.effective_base_id() == Some(head) {
            return Some(&self.deltas[..]);
        }
        let pos = self.deltas.iter().position(|d| d.id == head)?;
        Some(&self.deltas[pos + 1..])
    }

    pub fn pending_delta_count(&self, head: &str) -> usize {
        if let Some(slice) = self.deltas_after(head) {
            slice.len()
        } else if self.current_head_id().is_some_and(|h| h != head) {
            self.deltas.len().max(1)
        } else {
            0
        }
    }

    pub fn pending_change_count(&self, head: &str) -> usize {
        if let Some(slice) = self.deltas_after(head) {
            let sum: usize = slice.iter().map(|d| d.change_count).sum();
            if sum > 0 { sum } else { slice.len() }
        } else if self.current_head_id().is_some_and(|h| h != head) {
            let delta_sum: usize = self.deltas.iter().map(|d| d.change_count).sum();
            if head.is_empty() {
                let base = self.snapshots.first().map(|s| s.item_count.max(0) as usize).unwrap_or(0);
                (base + delta_sum).max(1)
            } else {
                delta_sum.max(self.deltas.len()).max(1)
            }
        } else {
            0
        }
    }

    pub fn active_blob_keys(&self) -> HashSet<String> {
        self.snapshots
            .iter()
            .flat_map(|s| s.blob_keys.iter().cloned())
            .chain(self.deltas.iter().flat_map(|d| d.blob_keys.iter().cloned()))
            .collect()
    }

    pub fn latest_head_meta(&self) -> Option<SnapshotMeta> {
        if let Some(d) = self.deltas.last() {
            let base = self.snapshots.first();
            return Some(SnapshotMeta {
                id: d.id.clone(),
                key: d.key.clone(),
                created_at: d.created_at.clone(),
                device: d.device.clone(),
                item_count: base.map(|b| b.item_count).unwrap_or(0),
                asset_count: base.map(|b| b.asset_count).unwrap_or(0),
                image_count: base.map(|b| b.image_count).unwrap_or(0),
                db_bytes: d.bytes,
                uploaded_blobs: d.uploaded_blobs,
                encrypted: d.encrypted,
                sha256: d.sha256.clone(),
                blob_keys: d.blob_keys.clone(),
                pending_changes: 0,
            });
        }
        self.snapshots.first().cloned()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeltaMeta {
    pub id: String,
    pub parent_id: String,
    pub key: String,
    pub created_at: String,
    pub device: String,
    pub change_count: usize,
    pub bytes: u64,
    pub uploaded_blobs: usize,
    pub encrypted: bool,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blob_keys: Vec<String>,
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
    #[serde(skip)]
    pub pending_changes: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupResult {
    pub snapshot: SnapshotMeta,
    pub snapshots: Vec<SnapshotMeta>,
    pub uploaded_blobs: usize,
    pub skipped_blobs: usize,
    pub pruned: usize,
    #[serde(default)]
    pub cleanup_failed: usize,
    pub ms: u64,
    #[serde(default)]
    pub incremental: bool,
    #[serde(default)]
    pub change_count: usize,
    #[serde(default)]
    pub delta_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreMode {
    Overwrite,
    Merge,
}

impl RestoreMode {
    pub fn from_str(s: Option<&str>) -> Self {
        match s.map(str::trim) {
            Some("merge") => Self::Merge,
            _ => Self::Overwrite,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Overwrite => "overwrite",
            Self::Merge => "merge",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RestoreResult {
    #[serde(skip)]
    pub summary: PullSummary,
    pub snapshot_id: String,
    pub library_id: String,
    pub item_count: i64,
    pub restored_blobs: usize,
    pub safety_backup: Option<String>,
    pub ms: u64,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub added_items: usize,
    #[serde(default)]
    pub updated_items: usize,
    #[serde(default)]
    pub merged_projects: usize,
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

#[derive(Clone, Debug)]
pub enum ManifestFetch {
    NotModified,
    Missing,
    Loaded { bytes: Vec<u8>, tag: Option<String> },
}

pub trait BackupStorage: Send + Sync {
    fn put(&self, key: &str, data: &[u8]) -> std::result::Result<(), String>;
    fn get(&self, key: &str) -> std::result::Result<Option<Vec<u8>>, String>;
    fn exists(&self, key: &str) -> std::result::Result<bool, String>;
    fn delete(&self, key: &str) -> std::result::Result<(), String>;

    fn get_manifest_conditional(
        &self,
        _cached_tag: Option<&str>,
    ) -> std::result::Result<ManifestFetch, String> {
        match self.get(MANIFEST_KEY)? {
            Some(bytes) => Ok(ManifestFetch::Loaded { bytes, tag: None }),
            None => Ok(ManifestFetch::Missing),
        }
    }

    fn last_manifest_tag(&self) -> Option<String> {
        None
    }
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
            Ok(Box::new(LocalDirStorage {
                root: path,
                manifest_hash: std::sync::Mutex::new(None),
            }))
        }
        "s3" => Ok(Box::new(S3Storage::new(cfg)?)),
        _ => Err("不支持的备份存储类型".into()),
    }
}

struct LocalDirStorage {
    root: PathBuf,
    manifest_hash: std::sync::Mutex<Option<Option<String>>>,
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
        // Serialize compare-and-replace across processes sharing this directory.
        let _guard = if key == MANIFEST_KEY {
            fs::create_dir_all(&self.root).map_err(|e|e.to_string())?;
            let file=fs::OpenOptions::new().read(true).write(true).create(true).truncate(false)
                .open(self.root.join(".manifest.lock")).map_err(|e|e.to_string())?;
            file.try_lock().map_err(|_|"备份目录正被其他客户端写入，请稍后重试".to_string())?;
            Some(file)
        } else { None };
        if key == MANIFEST_KEY {
            if let Some(expected) = self
                .manifest_hash
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
            {
                let current = match fs::read(&dest) {
                    Ok(bytes) => Some(sha256_hex(&bytes)),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => return Err(format!("校验本地 manifest 失败: {e}")),
                };
                if current != expected {
                    return Err("云端快照已变化，已停止提交，请刷新后重试".into());
                }
            }
        }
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
        })?;
        if key == MANIFEST_KEY {
            *self.manifest_hash.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(Some(sha256_hex(data)));
        }
        Ok(())
    }

    fn get(&self, key: &str) -> std::result::Result<Option<Vec<u8>>, String> {
        let path = self.resolve(key)?;
        match fs::read(&path) {
            Ok(bytes) => {
                if key == MANIFEST_KEY {
                    *self.manifest_hash.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(Some(sha256_hex(&bytes)));
                }
                Ok(Some(bytes))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if key == MANIFEST_KEY {
                    *self.manifest_hash.lock().unwrap_or_else(|e| e.into_inner()) = Some(None);
                }
                Ok(None)
            }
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

    fn get_manifest_conditional(
        &self,
        cached_tag: Option<&str>,
    ) -> std::result::Result<ManifestFetch, String> {
        let path = self.resolve(MANIFEST_KEY)?;
        match fs::read(&path) {
            Ok(bytes) => {
                let hash = sha256_hex(&bytes);
                *self.manifest_hash.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(Some(hash.clone()));
                if cached_tag.is_some_and(|t| t == hash) {
                    Ok(ManifestFetch::NotModified)
                } else {
                    Ok(ManifestFetch::Loaded {
                        bytes,
                        tag: Some(hash),
                    })
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                *self.manifest_hash.lock().unwrap_or_else(|e| e.into_inner()) = Some(None);
                Ok(ManifestFetch::Missing)
            }
            Err(e) => Err(format!("读取备份文件失败: {e}")),
        }
    }

    fn last_manifest_tag(&self) -> Option<String> {
        self.manifest_hash
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .flatten()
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
    manifest_etag: std::sync::Mutex<Option<String>>,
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

    fn send(&self, method: &str, key: &str, payload: &[u8]) -> Result<(u16, Vec<u8>), String> {
        let (status, body, _) = self.send_ext(method, key, payload, None)?;
        Ok((status, body))
    }

    fn send_ext(
        &self,
        method: &str,
        key: &str,
        payload: &[u8],
        if_none_match: Option<&str>,
    ) -> Result<(u16, Vec<u8>, Option<String>), String> {
        // An ambiguous manifest commit must never be retried blindly.
        for attempt in 0..=2 {
            let result = self.send_once(method, key, payload, if_none_match);
            let transient = match &result {
                Ok((status, _, _)) => matches!(status, 408 | 429 | 500 | 502 | 503 | 504),
                Err(e) => e.starts_with("网络连接失败") || e.starts_with("读取云端响应失败"),
            };
            if !transient || attempt == 2 || (key == MANIFEST_KEY && method == "PUT") {
                return result;
            }
            std::thread::sleep(Duration::from_millis(300 << attempt));
        }
        unreachable!()
    }

    fn send_once(
        &self,
        method: &str,
        key: &str,
        payload: &[u8],
        if_none_match: Option<&str>,
    ) -> std::result::Result<(u16, Vec<u8>, Option<String>), String> {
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
        if method == "GET" && key == MANIFEST_KEY {
            if let Some(tag) = if_none_match.filter(|t| !t.is_empty()) {
                req = req.set("If-None-Match", tag);
            }
        }
        // Each backup owns one storage instance. Reuse the GET response for conditional PUT.
        if method == "PUT" && key == MANIFEST_KEY {
            let current_etag = self
                .manifest_etag
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            req = match current_etag.as_deref() {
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
        let resp_etag = r.header("ETag").map(str::to_owned);
        if key == MANIFEST_KEY {
            if method == "GET" && status == 200 {
                if let Some(ref tag) = resp_etag {
                    *self.manifest_etag.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(tag.clone());
                }
            } else if method == "GET" && status == 304 {
                let effective = resp_etag.or_else(|| if_none_match.map(str::to_owned));
                if let Some(ref tag) = effective {
                    *self.manifest_etag.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(tag.clone());
                }
                return Ok((304, Vec::new(), effective));
            } else if method == "PUT" && (200..300).contains(&status) {
                *self.manifest_etag.lock().unwrap_or_else(|e| e.into_inner()) = resp_etag.clone();
            }
        }
        if key == MANIFEST_KEY && matches!(status, 409 | 412) {
            return Err("云端快照已变化，已停止提交，请刷新后重试".into());
        }
        let mut buf = Vec::new();
        if method != "HEAD" && status != 304 {
            r.into_reader().read_to_end(&mut buf)
                .map_err(|e| format!("读取云端响应失败: {e}"))?;
        }
        Ok((status, buf, resp_etag))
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

    fn get_manifest_conditional(
        &self,
        cached_tag: Option<&str>,
    ) -> std::result::Result<ManifestFetch, String> {
        let (status, body, etag) = self.send_ext("GET", MANIFEST_KEY, b"", cached_tag)?;
        if status == 304 {
            Ok(ManifestFetch::NotModified)
        } else if (200..300).contains(&status) {
            Ok(ManifestFetch::Loaded {
                bytes: body,
                tag: etag,
            })
        } else if status == 404 {
            Ok(ManifestFetch::Missing)
        } else {
            Err(format_s3_error("下载失败", status, &body))
        }
    }

    fn last_manifest_tag(&self) -> Option<String> {
        self.manifest_etag
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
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
    static KEY_CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<([u8; 32], [u8; 32])>>> =
        std::sync::OnceLock::new();
    let mut hasher = Sha256::new();
    hasher.update((password.len() as u64).to_le_bytes());
    hasher.update(password.as_bytes());
    hasher.update(salt);
    let cache_id: [u8; 32] = hasher.finalize().into();

    let cache = KEY_CACHE.get_or_init(|| std::sync::Mutex::new(Vec::with_capacity(4)));
    if let Some((_, key)) = cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(id, _)| *id == cache_id)
    {
        return *key;
    }

    let mut key = [0u8; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, PBKDF2_ITERS, &mut key);

    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if !guard.iter().any(|(id, _)| *id == cache_id) {
        if guard.len() >= 4 {
            guard.remove(0);
        }
        guard.push((cache_id, key));
    }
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

fn parse_and_validate_manifest(bytes: &[u8]) -> std::result::Result<Manifest, String> {
    let m: Manifest = serde_json::from_slice(bytes)
        .map_err(|e| format!("解析远端 manifest.json 失败: {e}"))?;
    if !m.deltas.is_empty() {
        let mut parent = m.snapshots.first().map(|s| s.id.as_str());
        if parent != m.effective_base_id()
            || m.snapshots.first().is_none_or(|s| s.encrypted != m.encrypted)
        {
            return Err("基础快照与增量清单不匹配".into());
        }
        for d in &m.deltas {
            if parent != Some(d.parent_id.as_str()) || d.encrypted != m.encrypted {
                return Err("云端增量链不完整，请检查备份".into());
            }
            parent = Some(&d.id);
        }
    }
    Ok(m)
}

static MANIFEST_CACHE: std::sync::OnceLock<std::sync::Mutex<HashMap<String, (String, Manifest)>>> =
    std::sync::OnceLock::new();

fn manifest_cache_lock() -> &'static std::sync::Mutex<HashMap<String, (String, Manifest)>> {
    MANIFEST_CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

pub(super) fn store_manifest_cache(remote_fp: &str, tag: String, manifest: Manifest) {
    if remote_fp.is_empty() || tag.is_empty() {
        return;
    }
    let mut guard = manifest_cache_lock().lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() >= 8 && !guard.contains_key(remote_fp) {
        guard.clear();
    }
    guard.insert(remote_fp.to_owned(), (tag, manifest));
}

pub(super) fn invalidate_manifest_cache(remote_fp: &str) {
    manifest_cache_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(remote_fp);
}

fn load_manifest(storage: &dyn BackupStorage) -> std::result::Result<Option<Manifest>, String> {
    match storage.get(MANIFEST_KEY)? {
        None => Ok(None),
        Some(bytes) => parse_and_validate_manifest(&bytes).map(Some),
    }
}

pub(super) fn load_manifest_cached(
    storage: &dyn BackupStorage,
    remote_fp: &str,
) -> std::result::Result<Option<Manifest>, String> {
    let cached = manifest_cache_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(remote_fp)
        .cloned();
    let cached_tag = cached.as_ref().map(|(t, _)| t.as_str());
    match storage.get_manifest_conditional(cached_tag)? {
        ManifestFetch::NotModified => Ok(cached.map(|(_, m)| m)),
        ManifestFetch::Missing => {
            invalidate_manifest_cache(remote_fp);
            Ok(None)
        }
        ManifestFetch::Loaded { bytes, tag } => {
            let m = parse_and_validate_manifest(&bytes)?;
            if let Some(t) = tag {
                store_manifest_cache(remote_fp, t, m.clone());
            } else {
                invalidate_manifest_cache(remote_fp);
            }
            Ok(Some(m))
        }
    }
}

#[path = "backup_sync.rs"]
mod sync;
#[path = "sync_log.rs"]
mod sync_log;
pub use sync::{
    compare_latest, analyze_merge, apply_merge_with_resolutions, apply_reviewed_merge, pull_latest, pull_incremental, ConflictChoice, ItemConflict,
    MergeApplyResult, MergePlan, PullResult, PullSummary,
};

pub fn remote_fingerprint(cfg: &BackupConfig) -> String {
    let raw = match cfg.backend.trim() {
        "local" => format!("local:{}", cfg.local_dir.trim()),
        _ => format!(
            "s3:{}:{}:{}",
            cfg.s3_endpoint.trim().trim_end_matches('/'),
            cfg.s3_bucket.trim(),
            cfg.s3_prefix.trim().trim_matches('/')
        ),
    };
    sha256_hex(raw.as_bytes())[..24].to_owned()
}

pub(super) fn read_local_sync_state(
    db: &Connection,
) -> std::result::Result<(String, bool, usize, bool, i64, String), String> {
    let (head, raw_clean, needs_base, rev, remote_fp): (String, bool, bool, i64, String) = db
        .query_row(
            "SELECT head, rev=saved, saved < 0, rev, remote_fp FROM _backup_state",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .map_err(|e| format!("读取备份状态失败: {e}"))?;
    let changelog_count: usize = db
        .query_row("SELECT COUNT(*) FROM _sync_changelog", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|e| format!("统计待备份记录失败: {e}"))? as usize;
    // A new, empty library starts with saved=-1. That sentinel alone is not an edit.
    if !raw_clean && head.is_empty() && changelog_count == 0 {
        let has_data: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM item) OR EXISTS(SELECT 1 FROM project)
                     OR EXISTS(SELECT 1 FROM tag) OR EXISTS(SELECT 1 FROM ai_report)
                     OR EXISTS(SELECT 1 FROM review_prompt) OR EXISTS(SELECT 1 FROM ai_report_run)",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !has_data {
            return Ok((head, false, 0, needs_base, rev, remote_fp));
        }
    }
    let dirty = !raw_clean || changelog_count > 0;
    let dirty_count = if changelog_count > 0 {
        changelog_count
    } else if !raw_clean {
        1
    } else {
        0
    };
    Ok((head, dirty, dirty_count, needs_base, rev, remote_fp))
}

pub fn local_change_summary(
    settings: &Settings,
    cfg: &BackupConfig,
) -> std::result::Result<(bool, usize, String, i64), String> {
    let db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    let fp = remote_fingerprint(cfg);
    ensure_remote_state(&db, &fp).map_err(|e| format!("初始化备份目标状态失败: {e}"))?;
    let (head, dirty, dirty_count, _, rev, _) = read_local_sync_state(&db)?;
    Ok((dirty, dirty_count, head, rev))
}

/// Lightweight remote check (`If-None-Match` / `304`) that also reconciles any ambiguous
/// `pending_head` commit before reporting whether local or remote is ahead.
pub fn probe_remote(
    settings: &Settings,
    cfg: &BackupConfig,
) -> std::result::Result<(bool, usize, String, i64, BackupOutcome), String> {
    probe_with_manifest(settings, cfg).map(|(state, _)| state)
}

fn probe_with_manifest(
    settings: &Settings,
    cfg: &BackupConfig,
) -> Result<((bool, usize, String, i64, BackupOutcome), Option<Manifest>), String> {
    let storage = build_storage(cfg)?;
    let db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    let fp = remote_fingerprint(cfg);
    ensure_remote_state(&db, &fp).map_err(|e| format!("初始化备份目标状态失败: {e}"))?;
    let manifest = load_manifest_cached(storage.as_ref(), &fp)?;
    reconcile_pending_commit(&db, manifest.as_ref(), &fp)?;
    let (head, dirty, dirty_count, _, rev, _) = read_local_sync_state(&db)?;

    let outcome = match manifest.as_ref().and_then(Manifest::latest_head_meta) {
        Some(mut remote) if remote.id != head => {
            let pending = manifest
                .as_ref()
                .map(|m| m.pending_delta_count(&head))
                .unwrap_or(1);
            remote.pending_changes = manifest
                .as_ref()
                .map(|m| m.pending_change_count(&head))
                .unwrap_or(pending);
            if dirty {
                BackupOutcome::Conflict(remote, pending)
            } else {
                BackupOutcome::RemoteAhead(remote, pending)
            }
        }
        None if !head.is_empty() => {
            return Err("云端备份清单缺失，请检查备份目标".into());
        }
        _ => BackupOutcome::Unchanged,
    };
    Ok(((dirty, dirty_count, head, rev, outcome), manifest))
}

fn ensure_remote_state(db: &Connection, remote_fp: &str) -> rusqlite::Result<()> {
    let current_fp: String = db.query_row("SELECT remote_fp FROM _backup_state", [], |r| r.get(0))?;
    if current_fp == remote_fp {
        return Ok(());
    }
    if current_fp.is_empty() {
        db.execute("UPDATE _backup_state SET remote_fp = ?1", [remote_fp])?;
    } else {
        let tx = db.unchecked_transaction()?;
        tx.execute(
            "UPDATE _backup_state
             SET saved = -1, head = '', remote_fp = ?1,
                 pending_head = '', pending_rev = -1, pending_seq = 0",
            [remote_fp],
        )?;
        tx.execute_batch("DELETE FROM text_base; DELETE FROM _sync_changelog;")?;
        tx.commit()?;
    }
    Ok(())
}

pub(super) fn reconcile_pending_commit(
    db: &Connection,
    manifest: Option<&Manifest>,
    remote_fp: &str,
) -> std::result::Result<(), String> {
    let (pending_head, pending_rev, pending_seq, cur_fp): (String, i64, i64, String) = db
        .query_row(
            "SELECT pending_head, pending_rev, pending_seq, remote_fp FROM _backup_state",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|e| format!("读取待确认备份状态失败: {e}"))?;
    if pending_head.is_empty() || cur_fp != remote_fp {
        return Ok(());
    }
    let landed_on_remote = manifest.is_some_and(|m| {
        m.current_head_id() == Some(pending_head.as_str())
            || m.deltas.iter().any(|d| d.id == pending_head)
            || m.snapshots.iter().any(|s| s.id == pending_head)
    });
    let tx = db
        .unchecked_transaction()
        .map_err(|e| format!("恢复待确认备份状态事务失败: {e}"))?;
    if landed_on_remote {
        tx.execute(
            "UPDATE _backup_state
             SET saved = CASE WHEN saved < ?1 THEN ?1 ELSE saved END,
                 head = ?2,
                 pending_head = '',
                 pending_rev = -1,
                 pending_seq = 0",
            params![pending_rev, &pending_head],
        )
        .map_err(|e| format!("推进已确认备份状态失败: {e}"))?;
        tx.execute("DELETE FROM text_base WHERE head<>?",[&pending_head]).map_err(|e|e.to_string())?;
        if pending_seq > 0 {
            tx.execute("DELETE FROM _sync_changelog WHERE seq <= ?1", [pending_seq])
                .map_err(|e| format!("清理已确认变更日志失败: {e}"))?;
        }
    } else {
        tx.execute(
            "UPDATE _backup_state SET pending_head = '', pending_rev = -1, pending_seq = 0",
            [],
        )
        .map_err(|e| format!("重置未提交备份状态失败: {e}"))?;
    }
    tx.commit()
        .map_err(|e| format!("提交待确认备份状态恢复失败: {e}"))
}

pub(super) fn commit_manifest_idempotent(
    src_db: &Connection,
    storage: &dyn BackupStorage,
    manifest: &Manifest,
    remote_fp: &str,
    new_head_id: &str,
    snapshot_rev: i64,
    snapshot_max_seq: i64,
) -> std::result::Result<(), String> {
    let manifest_bytes =
        serde_json::to_vec_pretty(manifest).map_err(|e| format!("序列化 manifest 失败: {e}"))?;
    src_db
        .execute(
            "UPDATE _backup_state
             SET pending_head = ?1, pending_rev = ?2, pending_seq = ?3, remote_fp = ?4",
            params![new_head_id, snapshot_rev, snapshot_max_seq, remote_fp],
        )
        .map_err(|e| format!("写入待确认提交状态失败: {e}"))?;

    if let Err(err) = storage.put(MANIFEST_KEY, &manifest_bytes) {
        invalidate_manifest_cache(remote_fp);
        if err.contains("云端快照已变化") {
            let _ = src_db.execute(
                "UPDATE _backup_state SET pending_head = '', pending_rev = -1, pending_seq = 0",
                [],
            );
        }
        return Err(err);
    }

    if let Some(tag) = storage.last_manifest_tag() {
        store_manifest_cache(remote_fp, tag, manifest.clone());
    } else {
        invalidate_manifest_cache(remote_fp);
    }

    let tx = src_db
        .unchecked_transaction()
        .map_err(|e| format!("更新本地备份状态事务失败: {e}"))?;
    tx.execute(
        "UPDATE _backup_state
         SET saved = ?1, head = ?2, remote_fp = ?3,
             pending_head = '', pending_rev = -1, pending_seq = 0",
        params![snapshot_rev, new_head_id, remote_fp],
    )
    .map_err(|e| format!("已上传，但记录本地备份状态失败: {e}"))?;
    tx.execute("DELETE FROM text_base WHERE head<>?",[new_head_id]).map_err(|e|e.to_string())?;
    tx.execute("DELETE FROM _sync_changelog WHERE seq <= ?1", [snapshot_max_seq])
        .map_err(|e| format!("清理本地变更日志失败: {e}"))?;
    tx.commit().map_err(|e| format!("提交本地备份状态失败: {e}"))
}

// Created once on first backup; seamlessly upgrades legacy _backup_state to coalesced changelog triggers.
fn track_changes(db: &Connection) -> rusqlite::Result<()> {
    let has_state = db.table_exists(None, "_backup_state")?;
    let has_changelog = db.table_exists(None, "_sync_changelog")?;
    let has_call_history_tbl = db.table_exists(None, "call_history")?;
    let has_v2_trigger: bool = db
        .query_row(
            "SELECT EXISTS(
               SELECT 1 FROM sqlite_master
               WHERE type='trigger' AND name='sync_log_item_INSERT'
                 AND sql LIKE '%DELETE FROM _sync_changelog%'
             )",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    let has_call_history_trigger: bool = !has_call_history_tbl
        || db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='trigger' AND name='sync_log_call_history_INSERT')",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false);
    let has_owner = has_changelog
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('_sync_changelog') WHERE name='owner')",
            [],
            |r| r.get::<_, bool>(0),
        )?;
    let has_unique_target = has_changelog
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='index' AND name='idx_sync_changelog_target')",
            [],
            |r| r.get::<_, bool>(0),
        )?;
    let has_pending_cols = has_state
        && db.query_row(
            "SELECT COUNT(*) = 3 FROM pragma_table_info('_backup_state')
             WHERE name IN ('pending_head','pending_rev','pending_seq')",
            [],
            |r| r.get::<_, bool>(0),
        )?;
    if has_state
        && has_changelog
        && has_v2_trigger
        && has_call_history_trigger
        && has_owner
        && has_unique_target
        && has_pending_cols
    {
        return crate::versions::migrate(db);
    }

    let tx = db.unchecked_transaction()?;
    if !has_state {
        tx.execute_batch(
            "CREATE TABLE _backup_state(
               rev INTEGER,
               saved INTEGER,
               head TEXT,
               remote_fp TEXT NOT NULL DEFAULT '',
               pending_head TEXT NOT NULL DEFAULT '',
               pending_rev INTEGER NOT NULL DEFAULT -1,
               pending_seq INTEGER NOT NULL DEFAULT 0
             );
             INSERT INTO _backup_state VALUES(0, -1, '', '', '', -1, 0);",
        )?;
    } else {
        for (col, ddl) in [
            ("remote_fp", "TEXT NOT NULL DEFAULT ''"),
            ("pending_head", "TEXT NOT NULL DEFAULT ''"),
            ("pending_rev", "INTEGER NOT NULL DEFAULT -1"),
            ("pending_seq", "INTEGER NOT NULL DEFAULT 0"),
        ] {
            let exists: bool = tx
                .query_row(
                    "SELECT COUNT(*) > 0 FROM pragma_table_info('_backup_state') WHERE name=?1",
                    [col],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !exists {
                tx.execute_batch(&format!(
                    "ALTER TABLE _backup_state ADD COLUMN {col} {ddl};"
                ))?;
            }
        }
    }

    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS _sync_changelog(
           seq INTEGER PRIMARY KEY AUTOINCREMENT,
           tbl TEXT NOT NULL,
           pk TEXT NOT NULL,
           op TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS _backup_known_blobs(
           remote_fp TEXT NOT NULL,
           blob_key TEXT NOT NULL,
           PRIMARY KEY(remote_fp, blob_key)
         );",
    )?;

    if !has_owner {
        tx.execute_batch("ALTER TABLE _sync_changelog ADD COLUMN owner TEXT;")?;
    }
    if !has_unique_target {
        tx.execute_batch(
            "DELETE FROM _sync_changelog
             WHERE seq NOT IN (SELECT MAX(seq) FROM _sync_changelog GROUP BY tbl, pk);
             CREATE UNIQUE INDEX IF NOT EXISTS idx_sync_changelog_target ON _sync_changelog(tbl, pk);",
        )?;
    }
    let mut table_pks: Vec<(&str, &str, &str)> = vec![
        ("item", "NEW.id", "OLD.id"),
        ("tag", "NEW.id", "OLD.id"),
        (
            "item_tag",
            "NEW.item_id || char(31) || NEW.tag_id",
            "OLD.item_id || char(31) || OLD.tag_id",
        ),
        ("task", "NEW.id", "OLD.id"),
        ("reminder", "NEW.item_id", "OLD.item_id"),
        ("asset", "NEW.id", "OLD.id"),
        ("image", "NEW.item_id", "OLD.item_id"),
        ("review_prompt", "NEW.day", "OLD.day"),
        ("project", "NEW.id", "OLD.id"),
        (
            "project_item",
            "NEW.project_id || char(31) || NEW.item_id",
            "OLD.project_id || char(31) || OLD.item_id",
        ),
        ("ai_report", "NEW.id", "OLD.id"),
        ("ai_report_run", "NEW.period", "OLD.period"),
    ];
    if has_call_history_tbl {
        table_pks.push(("call_history", "NEW.item_id", "OLD.item_id"));
    }

    for &(table, new_pk, old_pk) in &table_pks {
        for op in ["INSERT", "UPDATE", "DELETE"] {
            let _ = tx.execute_batch(&format!("DROP TRIGGER IF EXISTS backup_{table}_{op};"));
            let _ = tx.execute_batch(&format!("DROP TRIGGER IF EXISTS sync_log_{table}_{op};"));
            let (pk_expr, log_op) = if op == "DELETE" {
                (old_pk, "delete")
            } else {
                (new_pk, "upsert")
            };
            let owner = match (table, op) {
                ("task" | "asset", "DELETE") => "OLD.item_id",
                ("task" | "asset", _) => "NEW.item_id",
                _ => "NULL",
            };
            tx.execute_batch(&format!(
                "CREATE TRIGGER sync_log_{table}_{op} AFTER {op} ON {table}
                 BEGIN
                   UPDATE _backup_state SET rev=rev+1;
                   DELETE FROM _sync_changelog WHERE tbl='{table}' AND pk={pk_expr};
                   INSERT INTO _sync_changelog(tbl, pk, op, owner) VALUES('{table}', {pk_expr}, '{log_op}', {owner});
                 END;"
            ))?;
        }
    }
    crate::versions::migrate(&tx)?;
    tx.commit()
}

pub enum BackupOutcome {
    Saved(BackupResult),
    Unchanged,
    RemoteAhead(SnapshotMeta, usize),
    Conflict(SnapshotMeta, usize),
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
    let fp = remote_fingerprint(cfg);
    Ok(load_manifest_cached(storage.as_ref(), &fp)?.unwrap_or_default())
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
    remote_known_blobs: &HashSet<String>,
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
    // Bound both concurrency and buffered bytes. Large objects run on their own.
    let mut ids = ids.into_iter();
    let total = ids.len();
    while ids.len() > 0 {
        let mut batch = Vec::new();
        let mut bytes = 0;
        while batch.len() < 3 && bytes < 8 * 1024 * 1024 {
            let Some(id) = ids.next() else { break };
            let data: Vec<u8> = fetch_stmt
            .query_row([&id], |r| r.get(0))
            .map_err(|e| format!("读取{label}数据失败: {e}"))?;
            let hash = sha256_hex(&data);
            let key = blob_object_key(blob_dir, &hash, enc_key.is_some());
            if seen_keys.insert(key.clone()) {
                if remote_known_blobs.contains(&key) {
                    skipped += 1;
                } else {
                    bytes += data.len();
                    batch.push((key, data));
                }
            }
            index_stmt.execute(params![table.kind, &id, &hash])
                .map_err(|e| format!("记录{label}索引失败: {e}"))?;
            clear_stmt.execute([&id]).map_err(|e| format!("清理快照{label}失败: {e}"))?;
            let done = total - ids.len();
            if batch.is_empty() && (done % 16 == 0 || done == total) {
                report_progress(&format!("备份{label}"), done, total);
            }
        }
        report_progress(&format!("备份{label}"), total - ids.len(), total);
        if batch.is_empty() {
            continue;
        }
        std::thread::scope(|scope| -> Result<(), String> {
            let mut jobs = Vec::new();
            for (key,data) in batch {
                jobs.push(scope.spawn(move || -> Result<bool,String> {
                    if storage.exists(&key)? { return Ok(false); }
                    let payload = match enc_key {
                        Some(k) => encrypt_bytes(k, &data)?,
                        None => data,
                    };
                    storage.put(&key,&payload)?;
                    Ok(true)
                }));
            }
            for job in jobs {
                if job.join().map_err(|_| "附件上传线程中断")?? { uploaded += 1; }
                else { skipped += 1; }
            }
            Ok(())
        })?;
    }
    Ok((uploaded, skipped))
}

pub fn run_backup(
    settings: &Settings,
    cfg: &BackupConfig,
    manual: bool,
    confirmed_head: Option<&str>,
) -> std::result::Result<BackupOutcome, String> {
    run_backup_ex(settings, cfg, manual, confirmed_head, false)
}

pub fn run_backup_ex(
    settings: &Settings,
    cfg: &BackupConfig,
    manual: bool,
    confirmed_head: Option<&str>,
    force_full: bool,
) -> std::result::Result<BackupOutcome, String> {
    run_backup_with_compact_limit(
        settings,
        cfg,
        manual,
        confirmed_head,
        force_full,
        DELTA_COMPACT_COUNT,
    )
}

pub(crate) fn run_backup_with_compact_limit(
    settings: &Settings,
    cfg: &BackupConfig,
    manual: bool,
    confirmed_head: Option<&str>,
    force_full: bool,
    compact_limit: usize,
) -> std::result::Result<BackupOutcome, String> {
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    report_progress("检查云端版本", 0, 0);
    let src_db = settings.open().map_err(|e| format!("无法打开本地库: {e}"))?;
    track_changes(&src_db).map_err(|e| format!("启用备份变更记录失败: {e}"))?;
    crate::versions::drain(&src_db)?;
    let fp = remote_fingerprint(cfg);
    ensure_remote_state(&src_db, &fp).map_err(|e| format!("初始化备份目标状态失败: {e}"))?;

    if force_full {
        invalidate_manifest_cache(&fp);
    }
    let remote_manifest = load_manifest_cached(storage.as_ref(), &fp)?;
    reconcile_pending_commit(&src_db, remote_manifest.as_ref(), &fp)?;

    let (head, local_dirty, _, needs_base, _, _) = read_local_sync_state(&src_db)?;
    let changelog_count: i64 = src_db
        .query_row("SELECT COUNT(*) FROM _sync_changelog", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;

    let mut manifest = remote_manifest.unwrap_or_else(|| Manifest {
        version: 2,
        library_id: settings.library_id.clone(),
        ..Default::default()
    });
    if manifest.version < 2 {
        manifest.version = 2;
    }
    if manifest.library_id.is_empty() {
        manifest.library_id = settings.library_id.clone();
    }

    if let Some(mut latest_meta) = manifest.latest_head_meta() {
        let remote_head = latest_meta.id.as_str();
        if remote_head != head && !(manual && confirmed_head == Some(remote_head)) {
            let pending = manifest.pending_delta_count(&head);
            latest_meta.pending_changes = manifest.pending_change_count(&head);
            if !local_dirty {
                return Ok(BackupOutcome::RemoteAhead(latest_meta, pending));
            }
            return Ok(BackupOutcome::Conflict(latest_meta, pending));
        }
        if !local_dirty && !force_full {
            return Ok(BackupOutcome::Unchanged);
        }
    }
    if !manual && (!local_dirty || cfg.interval_min == 0) {
        return Ok(BackupOutcome::Unchanged);
    }
    if manifest.encrypted && cfg.password.is_empty() {
        return Err("BACKUP_PASSWORD_REQUIRED".into());
    }
    let enc_key = prepare_backup_key(&cfg.password, &mut manifest)?;
    let encrypted = enc_key.is_some();

    // Trust active blob_keys from the freshly fetched manifest during normal delta/compaction;
    // keep force_full verifying every blob via HEAD as a repair escape hatch.
    let remote_known_blobs = if force_full {
        HashSet::new()
    } else {
        manifest.active_blob_keys()
    };

    // Decide whether we can push a lightweight incremental Delta instead of a full Base Snapshot.
    let base_bytes = manifest.snapshots.first().map(|s| s.db_bytes).unwrap_or(0);
    let deltas_bytes: u64 = manifest.deltas.iter().map(|d| d.bytes).sum();
    let can_delta = !force_full && !needs_base
        && !head.is_empty()
        && manifest.current_head_id() == Some(head.as_str())
        && manifest.effective_base_id().is_some()
        && manifest.encrypted == encrypted
        && changelog_count > 0
        && manifest.deltas.len() < compact_limit
        && (base_bytes == 0 || deltas_bytes * 2 < base_bytes);

    if can_delta {
        return sync::push_delta(
            &src_db,
            storage.as_ref(),
            &mut manifest,
            &fp,
            &head,
            enc_key.as_ref(),
            &remote_known_blobs,
            &cfg.sync_title,
            started,
        );
    }

    // Full Base Snapshot path (first backup, force_full, encryption change, or Compaction)
    let old_deltas = std::mem::take(&mut manifest.deltas);

    let tmp_path = std::env::temp_dir().join(format!("shinian-backup-{}.db", uuid()));
    let _cleanup = TempFileGuard(tmp_path.clone());
    report_progress("创建本地快照", 0, 0);
    sqlite_backup_to_path(&src_db, &tmp_path)?;
    let snapshot_rev: i64;
    let snapshot_max_seq: i64;
    let history_seq:i64;
    let sync_details;

    let (item_count, asset_count, image_count, uploaded_blobs, skipped_blobs, blob_keys) = {
        let tmp_db =
            Connection::open(&tmp_path).map_err(|e| format!("打开临时快照库失败: {e}"))?;
        sync_details = sync_log::details(&tmp_db, head.is_empty())?;
        // Capture the revision & changelog watermark actually copied, before stripping attachments.
        history_seq=tmp_db.query_row("SELECT coalesce(max(seq),0) FROM text_version",[],|r|r.get(0)).map_err(|e|e.to_string())?;
        crate::versions::drain(&tmp_db)?;
        crate::versions::verify(&tmp_db)?;
        tmp_db.execute_batch("DELETE FROM text_base; UPDATE text_version SET pending=0 WHERE pending=1;").map_err(|e|e.to_string())?;
        snapshot_rev = tmp_db
            .query_row("SELECT rev FROM _backup_state", [], |r| r.get(0))
            .map_err(|e| format!("读取快照版本失败: {e}"))?;
        snapshot_max_seq = tmp_db
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM _sync_changelog",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        tmp_db
            .execute_batch(
                "PRAGMA journal_mode=MEMORY;
                 PRAGMA synchronous=OFF;
                 PRAGMA temp_store=MEMORY;
                 DELETE FROM llm_job;
                 DELETE FROM journal_receipt;
                 DELETE FROM _sync_changelog;
                 DELETE FROM _backup_known_blobs;
                 DROP TABLE IF EXISTS asset_source_path;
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
            &remote_known_blobs,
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
            &remote_known_blobs,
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
            .execute_batch("PRAGMA journal_mode=DELETE; VACUUM;")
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
    report_progress("上传全量快照", 0, 0);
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
        blob_keys: blob_keys.clone(),
        pending_changes: 0,
    };

    manifest.version = 2;
    manifest.record_sync(&cfg.sync_title, sync_details, &meta.id, &meta.created_at,
        &meta.device, meta.item_count as usize, false, enc_key.as_ref())?;
    manifest.encrypted = encrypted;
    manifest.updated_at = created_at;
    manifest.latest_id = Some(snap_id.clone());
    manifest.base_snapshot_id = Some(snap_id);
    manifest.snapshots.insert(0, meta.clone());

    let keep = cfg.keep.max(1) as usize;
    let mut pruned_snaps = Vec::new();
    while manifest.snapshots.len() > keep {
        if let Some(old) = manifest.snapshots.pop() {
            pruned_snaps.push(old);
        }
    }
    let pruned = pruned_snaps.len();

    commit_manifest_idempotent(
        &src_db,
        storage.as_ref(),
        &manifest,
        &fp,
        &meta.id,
        snapshot_rev,
        snapshot_max_seq,
    )?;
    src_db.execute("UPDATE text_version SET pending=0 WHERE pending=1 AND seq<=?",[history_seq]).map_err(|e|e.to_string())?;

    let mut cleanup_failed = 0;
    // Delete pruned snapshot files and compacted old delta files after manifest commit succeeds.
    for old in &pruned_snaps {
        if storage.delete(&old.key).is_err() { cleanup_failed += 1; }
    }
    for old_d in &old_deltas {
        if storage.delete(&old_d.key).is_err() { cleanup_failed += 1; }
    }

    // Safely GC unreferenced blobs only when every remaining snapshot tracks its blob_keys.
    let all_tracked = manifest
        .snapshots
        .iter()
        .all(|s| !s.blob_keys.is_empty() || (s.asset_count == 0 && s.image_count == 0));
    if all_tracked && (!pruned_snaps.is_empty() || !old_deltas.is_empty()) {
        let referenced: HashSet<&str> = manifest
            .snapshots
            .iter()
            .flat_map(|s| s.blob_keys.iter().map(String::as_str))
            .chain(
                manifest
                    .deltas
                    .iter()
                    .flat_map(|d| d.blob_keys.iter().map(String::as_str)),
            )
            .collect();
        let mut deleted_blobs = HashSet::new();
        for old in &pruned_snaps {
            for key in &old.blob_keys {
                if !referenced.contains(key.as_str()) && deleted_blobs.insert(key.as_str()) {
                    if storage.delete(key).is_err() { cleanup_failed += 1; }
                }
            }
        }
        for old_d in &old_deltas {
            for key in &old_d.blob_keys {
                if !referenced.contains(key.as_str()) && deleted_blobs.insert(key.as_str()) {
                    if storage.delete(key).is_err() { cleanup_failed += 1; }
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
        cleanup_failed,
        ms: started.elapsed().as_millis() as u64,
        incremental: false,
        change_count: changelog_count as usize,
        delta_count: 0,
    }))
}

fn check_pull_state(db: &Connection, head: &str, fp: &str) -> Result<(), String> {
    let (cur_head, local_dirty, _, _, _, cur_fp) = read_local_sync_state(db)?;
    if local_dirty || cur_head != head || cur_fp != fp {
        return Err("拉取期间本地数据已变化，请重新检查并合并".into());
    }
    Ok(())
}

pub fn restore_snapshot(
    settings: &Settings,
    cfg: &BackupConfig,
    snapshot_id: Option<&str>,
) -> std::result::Result<RestoreResult, String> {
    restore_snapshot_with_mode(settings, cfg, snapshot_id, RestoreMode::Overwrite)
}

pub fn restore_snapshot_with_mode(
    settings: &Settings,
    cfg: &BackupConfig,
    snapshot_id: Option<&str>,
    mode: RestoreMode,
) -> std::result::Result<RestoreResult, String> {
    restore_checked(settings, cfg, snapshot_id, mode, None)
}

pub fn verify_latest(settings: &Settings, cfg: &BackupConfig) -> Result<RestoreResult, String> {
    // Exercise the real restore path without local blob reuse or writes to the live library.
    let mut isolated = settings.clone();
    isolated.path = std::env::temp_dir().join(format!("shinian-check-{}", uuid()));
    fs::create_dir(&isolated.path).map_err(|e| format!("创建校验目录失败: {e}"))?;
    let result = restore_snapshot(&isolated, cfg, None);
    fs::remove_dir_all(&isolated.path).map_err(|e| format!("清理校验目录失败: {e}"))?;
    result
}

struct StagedRestore {
    file: TempFileGuard,
    restored_blobs: usize,
    library_id: String,
    item_count: i64,
    final_head_id: String,
}

fn stage_restore(settings: &Settings, cfg: &BackupConfig, storage: &dyn BackupStorage,
    manifest: &Manifest, snapshot_id: Option<&str>) -> Result<StagedRestore, String> {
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
        Some(verify_restore_key(&cfg.password, manifest)?)
    } else {
        None
    };

    report_progress("下载快照", 0, 0);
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
    let tmp_path = std::env::temp_dir().join(format!("shinian-restore-{}.db", uuid()));
    let _cleanup = TempFileGuard(tmp_path.clone());
    let mut output = fs::File::create(&tmp_path).map_err(|e| format!("创建临时恢复库失败: {e}"))?;
    std::io::copy(&mut decoder, &mut output).map_err(|e| format!("解压快照失败: {e}"))?;
    drop(output);
    drop(gz_bytes);

    let fp = remote_fingerprint(cfg);
    let target_db_path = settings.path.join("items.db");
    let local_ro = if target_db_path.is_file() {
        Connection::open_with_flags(&target_db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()
    } else {
        None
    };

    let (restored_blobs, library_id, item_count, final_head_id) = {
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
            let total = entries.len();
            for (index,(kind, ref_id, hash)) in entries.into_iter().enumerate() {
                report_progress("恢复附件", index + 1, total);
                let local_hit = local_ro
                    .as_ref()
                    .and_then(|ldb| sync::find_local_blob_bytes(ldb, &kind, &ref_id, &hash));
                let plain = if let Some(bytes) = local_hit {
                    bytes
                } else {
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
                    restored_blobs += 1;
                    plain
                };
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
            }
            tmp_db
                .execute_batch("DROP TABLE _backup_blobs;")
                .map_err(|e| format!("清理临时索引表失败: {e}"))?;
        }
        let mut final_head_id = target.id.clone();
        // When restoring the latest snapshot and deltas exist on top of it, replay deltas as well.
        if snapshot_id.is_none()
            && !manifest.deltas.is_empty()
            && manifest.effective_base_id() == Some(target.id.as_str())
        {
            crate::library::migrate_connection(&tmp_db)
                .map_err(|e| format!("升级临时恢复库结构失败: {e}"))?;
            let (_, downloaded_delta_blobs) = sync::replay_deltas_onto_db(
                &tmp_db,
                local_ro.as_ref(),
                storage,
                manifest,
                &manifest.deltas,
                enc_key.as_ref(),
            )?;
            restored_blobs += downloaded_delta_blobs;
            if let Some(last) = manifest.deltas.last() {
                final_head_id = last.id.clone();
            }
        }
        // Older libraries install tracking after their normal schema migration.
        if tmp_db.table_exists(None, "project").map_err(|e| e.to_string())? {
            track_changes(&tmp_db).map_err(|e| format!("初始化恢复版本失败: {e}"))?;
            tmp_db
                .execute(
                    "UPDATE _backup_state SET saved=rev, head=?1, remote_fp=?2",
                    params![&final_head_id, &fp],
                )
                .map_err(|e| format!("记录恢复版本失败: {e}"))?;
            let _ = tmp_db.execute("DELETE FROM _sync_changelog", []);
        }
        report_progress("校验数据库", 0, 0);
        crate::versions::verify(&tmp_db)?;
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
        (restored_blobs, library_id, item_count, final_head_id)
    };
    drop(local_ro);

    Ok(StagedRestore { file: _cleanup, restored_blobs, library_id, item_count, final_head_id })
}

pub(super) fn create_safety_backup(
    library_dir: &Path,
    target_db_path: &Path,
    action_label: &str,
) -> Result<Option<String>, String> {
    if !target_db_path.is_file() {
        return Ok(None);
    }
    let backup_name = format!(
        "items.before-restore-{}-{}.db",
        Utc::now().format("%Y%m%d-%H%M%S"),
        uuid()
    );
    let safety_path = library_dir.join(&backup_name);
    let cur_db =
        Connection::open_with_flags(target_db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("无法读取原数据库，已中止{action_label}: {e}"))?;
    sqlite_backup_to_path(&cur_db, &safety_path)
        .map_err(|e| format!("安全副本创建失败，已中止{action_label}: {e}"))?;
    drop(cur_db);
    prune_safety_backups(library_dir, MAX_SAFETY_BACKUPS);
    Ok(Some(safety_path.to_string_lossy().into_owned()))
}

fn prune_safety_backups(library_dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(library_dir) else {
        return;
    };
    let mut backups: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("items.before-restore-") && name.ends_with(".db") {
                Some((name, e.path()))
            } else {
                None
            }
        })
        .collect();
    if backups.len() <= keep {
        return;
    }
    backups.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old_path) in backups.into_iter().skip(keep) {
        let _ = fs::remove_file(&old_path);
    }
}

fn restore_checked(
    settings: &Settings, cfg: &BackupConfig, snapshot_id: Option<&str>, mode: RestoreMode,
    pull: Option<(&str, &str)>,
) -> Result<RestoreResult, String> {
    let started = Instant::now();
    let storage = build_storage(cfg)?;
    let fp = remote_fingerprint(cfg);
    let manifest = load_manifest_cached(storage.as_ref(), &fp)?
        .ok_or_else(|| "远端尚未找到任何备份记录".to_owned())?;
    if pull.is_some_and(|(_, expected)| manifest.current_head_id() != Some(expected)) {
        return Err("云端版本已变化，请重新拉取".into());
    }
    let StagedRestore { file: _cleanup, restored_blobs, library_id, item_count, final_head_id } =
        stage_restore(settings, cfg, storage.as_ref(), &manifest, snapshot_id)?;
    let tmp_path = _cleanup.0.clone();
    let target_db_path = settings.path.join("items.db");

    // Ensure target library directory exists
    fs::create_dir_all(&settings.path).map_err(|e| format!("创建本地库目录失败: {e}"))?;

    // Safety backup of existing local DB before overwriting (rotates beyond MAX_SAFETY_BACKUPS)
    let safety_backup = create_safety_backup(&settings.path, &target_db_path, "恢复")?;

    if mode == RestoreMode::Merge && target_db_path.is_file() {
        let merge_stats = merge_snapshot_into_local(&tmp_path, &target_db_path, &final_head_id, None)?;
        return Ok(RestoreResult {
            summary: PullSummary::default(),
            snapshot_id: final_head_id,
            library_id: merge_stats.library_id,
            item_count: merge_stats.item_count,
            restored_blobs,
            safety_backup,
            ms: started.elapsed().as_millis() as u64,
            mode: mode.as_str().to_owned(),
            added_items: merge_stats.added_items,
            updated_items: merge_stats.updated_items,
            merged_projects: merge_stats.merged_projects,
        });
    }

    // Safely overwrite target items.db using SQLite's native Backup API
    let src_restored =
        Connection::open(&tmp_path).map_err(|e| format!("重新打开临时恢复库失败: {e}"))?;
    let mut dst_live =
        Connection::open(&target_db_path).map_err(|e| format!("打开目标本地库失败: {e}"))?;
    let _ = dst_live.busy_timeout(Duration::from_secs(5));
    let mut summary = PullSummary::default();
    if let Some((head, _)) = pull {
        crate::library::migrate_connection(&src_restored).map_err(|e| e.to_string())?;
        drop(src_restored);
        dst_live.execute("ATTACH DATABASE ?1 AS incoming", [tmp_path.to_string_lossy().as_ref()])
            .map_err(|e| e.to_string())?;
        let tx = dst_live.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        check_pull_state(&tx, head, &fp)?;
        summary = PullSummary::full(&tx)?;
        // SQLite backup cannot run inside a destination transaction. Replace the data
        // under the same write lock as the check, including on compacted histories.
        let tables = [
            "library", "item", "tag", "project", "task", "reminder", "asset", "image",
            "item_tag", "project_item", "review_prompt", "ai_report", "ai_report_run",
            "call_history",
        ];
        let has_local_asset_paths = tx
            .table_exists(Some("main"), "asset_source_path")
            .unwrap_or(false);
        if has_local_asset_paths {
            tx.execute_batch(
                "DROP TABLE IF EXISTS temp._saved_asset_paths;
                 CREATE TEMP TABLE _saved_asset_paths AS SELECT asset_id, path FROM main.asset_source_path;",
            )
            .map_err(|e| e.to_string())?;
        }
        tx.execute_batch("DELETE FROM main.llm_job;
            CREATE TEMP TABLE old_revisions AS
                SELECT id,revision,body,status,deleted_at,stage,reviewed FROM main.item;
            CREATE UNIQUE INDEX temp.old_rev_id ON old_revisions(id);").map_err(|e| e.to_string())?;
        for table in tables.iter().rev() {
            tx.execute_batch(&format!("DELETE FROM main.{table};")).map_err(|e| e.to_string())?;
        }
        for table in tables {
            tx.execute_batch(&format!("INSERT INTO main.{table} SELECT * FROM incoming.{table};"))
                .map_err(|e| format!("拉取 {table} 失败: {e}"))?;
        }
        tx.execute_batch("UPDATE main.item SET revision=max(item.revision, o.revision +
                ((item.body,item.status,item.deleted_at,item.stage,item.reviewed)
                    IS NOT (o.body,o.status,o.deleted_at,o.stage,o.reviewed)))
                FROM temp.old_revisions o WHERE item.id=o.id;
            DROP TABLE temp.old_revisions;
            DELETE FROM main.text_base;
            DELETE FROM main.version_queue;
            DELETE FROM main.text_tombstone;
            INSERT INTO main.text_tombstone SELECT * FROM incoming.text_tombstone;
            DELETE FROM main.text_version;
            INSERT INTO main.text_version SELECT * FROM incoming.text_version;")
            .map_err(|e|format!("恢复文字历史失败: {e}"))?;
        if has_local_asset_paths {
            tx.execute_batch(
                "INSERT OR IGNORE INTO main.asset_source_path(asset_id, path)
                 SELECT asset_id, path FROM temp._saved_asset_paths
                 WHERE asset_id IN (SELECT id FROM main.asset);
                 DROP TABLE IF EXISTS temp._saved_asset_paths;",
            )
            .map_err(|e| e.to_string())?;
        }
        tx.execute_batch("DELETE FROM main._sync_changelog; DELETE FROM main._backup_known_blobs;")
            .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE main._backup_state
             SET saved=rev, head=?1, pending_head='', pending_rev=-1, pending_seq=0",
            [&final_head_id],
        )
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
    } else {
        run_sqlite_backup(&src_restored, &mut dst_live)?;
    }
    let _ = dst_live.execute_batch("PRAGMA journal_mode=WAL;");

    Ok(RestoreResult {
        summary,
        snapshot_id: final_head_id,
        library_id,
        item_count,
        restored_blobs,
        safety_backup,
        ms: started.elapsed().as_millis() as u64,
        mode: RestoreMode::Overwrite.as_str().to_owned(),
        added_items: 0,
        updated_items: 0,
        merged_projects: 0,
    })
}

struct MergeStats {
    conflict_copies: usize,
    library_id: String,
    item_count: i64,
    added_items: usize,
    updated_items: usize,
    merged_projects: usize,
}

fn merge_snapshot_into_local(
    src_path: &Path,
    dst_path: &Path,
    snapshot_id: &str,
    plan: Option<(&HashMap<String, ConflictChoice>, &str, i64, bool, bool)>,
) -> std::result::Result<MergeStats, String> {
    // Ensure both databases are migrated to the latest schema before merging.
    {
        let src = Connection::open(src_path).map_err(|e| format!("打开临时快照库失败: {e}"))?;
        crate::library::migrate_connection(&src).map_err(|e| format!("升级临时快照库结构失败: {e}"))?;
    }
    let mut dst = Connection::open(dst_path).map_err(|e| format!("打开目标本地库失败: {e}"))?;
    let _ = dst.busy_timeout(Duration::from_secs(5));
    let _ = dst.pragma_update(None, "foreign_keys", true);
    crate::library::migrate_connection(&dst).map_err(|e| format!("升级本地库结构失败: {e}"))?;
    track_changes(&dst).map_err(|e| format!("初始化备份变更记录失败: {e}"))?;

    let src_str = src_path.to_string_lossy().into_owned();
    dst.execute("ATTACH DATABASE ?1 AS remote", [&src_str])
        .map_err(|e| format!("挂载临时快照库失败: {e}"))?;

    let merge_res = (|| -> std::result::Result<MergeStats, String> {
        let tx = dst
            .transaction()
            .map_err(|e| format!("开启合并事务失败: {e}"))?;

        let mut conflict_copies = 0;
        let mut keep_local = HashSet::new();
        let mut replace = HashSet::new();
        crate::versions::flush(&tx)?;
        crate::versions::receive_snapshot(&tx)?;
        let mut updated_items = 0usize;
        if let Some((choices, device, rev, strict, historical)) = plan {
            sync::check_revision(&tx, rev)?;
            let review=sync::review::snapshot(&tx,"remote",historical)?;
            review.validate(choices,strict)?;
            // A clean row follows the reviewed remote state even with clock skew.
            replace.extend(review.incoming_updates.iter().cloned());
            for conflict in &review.conflicts {
                let id=&conflict.id;
                let choice=choices.get(id).unwrap_or(&ConflictChoice::KeepBoth);
                if let ConflictChoice::Text(answers)=choice{
                    let (remote,remote_rev):(String,i64)=tx.query_row("SELECT body,revision FROM remote.item WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|e|e.to_string())?;
                    let (body,rev)=review.resolve(&tx,id,answers,&remote,remote_rev)?;
                    sync::review::write_text(&tx,id,&body,rev)?;
                    updated_items += 1;
                    keep_local.insert(id.clone());
                    continue;
                }
                if *choice == ConflictChoice::KeepLocal {
                    if let Some((at,body))=tx.query_row("SELECT updated_at,body FROM remote.item WHERE id=?",[id],
                        |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional().map_err(|e|e.to_string())? {
                        crate::versions::remember_once(&tx,id,&at,&body,"云端")?;
                    }
                    keep_local.insert(id.clone());
                    continue;
                }
                let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM remote.item WHERE id=?1)",
                    [id], |r| r.get(0)).map_err(|e| e.to_string())?;
                if !exists && !review.removals.contains(id) { return Err("远端记录已变化，请重新分析冲突".into()); }
                if *choice == ConflictChoice::KeepBoth &&
                    sync::clone_local_item_as_conflict_copy(&tx, id, device)?.is_some() {
                    conflict_copies += 1;
                }
                if !exists{continue}
                replace.insert(id.clone());
            }
            for id in &replace {
                for table in ["task", "asset", "image", "reminder", "project_item", "item_tag"] {
                    tx.execute(&format!("DELETE FROM main.{table} WHERE item_id=?1"), [id])
                        .map_err(|e| format!("替换关联数据失败: {e}"))?;
                }
            }
            for id in review.removals.difference(&keep_local){
                updated_items += tx.execute("DELETE FROM main.item WHERE id=?",[id]).map_err(|e|e.to_string())?;
            }
        }
        // 1. Merge items (by id, also guarding UNIQUE(author, request))
        let mut added_items = 0usize;
        let mut remote_newer_items: HashSet<String> = HashSet::new();
        let mut item_id_map: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = tx
                .prepare(
                    "SELECT id, author, request, digest, body, created_at, updated_at,
                            revision, status, deleted_at, stage, reviewed
                     FROM remote.item",
                )
                .map_err(|e| format!("读取远端记录失败: {e}"))?;
            let rows: Vec<(
                String,
                String,
                String,
                Vec<u8>,
                String,
                String,
                String,
                i64,
                String,
                Option<String>,
                String,
                Option<String>,
            )> = stmt
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                        r.get(11)?,
                    ))
                })
                .map_err(|e| format!("遍历远端记录失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端记录失败: {e}"))?;

            for (
                id,
                author,
                request,
                digest,
                body,
                created_at,
                updated_at,
                revision,
                status,
                deleted_at,
                stage,
                reviewed,
            ) in rows
            {
                if keep_local.contains(&id) { continue; }
                let local_by_id: Option<(String, i64)> = tx
                    .query_row(
                        "SELECT updated_at, revision FROM main.item WHERE id = ?1",
                        [&id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok();

                if let Some((local_upd, local_rev)) = local_by_id {
                    item_id_map.insert(id.clone(), id.clone());
                    if replace.contains(&id) || (plan.is_none() &&
                        (updated_at > local_upd || (updated_at == local_upd && revision > local_rev))) {
                        tx.execute(
                            "UPDATE main.item
                             SET digest=?2, body=?3, updated_at=?4, revision=max(revision,?5)+1,
                                 status=?6, deleted_at=?7, stage=?8, reviewed=?9
                             WHERE id=?1",
                            params![
                                &id, digest, body, updated_at, revision, status, deleted_at, stage,
                                reviewed
                            ],
                        )
                        .map_err(|e| format!("更新合并记录失败: {e}"))?;
                        updated_items += 1;
                        remote_newer_items.insert(id);
                    }
                    continue;
                }

                // Check UNIQUE(author, request) collision with a different id
                let local_by_req: Option<(String, String, i64)> = tx
                    .query_row(
                        "SELECT id, updated_at, revision FROM main.item WHERE author = ?1 AND request = ?2",
                        params![&author, &request],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .ok();

                if let Some((local_id, local_upd, local_rev)) = local_by_req {
                    item_id_map.insert(id, local_id.clone());
                    if updated_at > local_upd || (updated_at == local_upd && revision > local_rev) {
                        tx.execute(
                            "UPDATE main.item
                             SET digest=?2, body=?3, updated_at=?4, revision=max(revision,?5)+1,
                                 status=?6, deleted_at=?7, stage=?8, reviewed=?9
                             WHERE id=?1",
                            params![
                                &local_id, digest, body, updated_at, revision, status, deleted_at,
                                stage, reviewed
                            ],
                        )
                        .map_err(|e| format!("更新同请求记录失败: {e}"))?;
                        updated_items += 1;
                        remote_newer_items.insert(local_id);
                    }
                    continue;
                }

                tx.execute(
                    "INSERT INTO main.item(id, author, request, digest, body, created_at, updated_at, revision, status, deleted_at, stage, reviewed)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        &id, author, request, digest, body, created_at, updated_at, revision,
                        status, deleted_at, stage, reviewed
                    ],
                )
                .map_err(|e| format!("插入合并记录失败: {e}"))?;
                added_items += 1;
                item_id_map.insert(id.clone(), id.clone());
                remote_newer_items.insert(id);
            }
        }

        // 2. Merge tags (deduplicate by NOCASE name)
        let mut tag_id_map: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = tx
                .prepare("SELECT id, name FROM remote.tag")
                .map_err(|e| format!("读取远端标签失败: {e}"))?;
            let tags: Vec<(String, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|e| format!("遍历远端标签失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端标签失败: {e}"))?;

            for (rid, rname) in tags {
                let existing: Option<String> = tx
                    .query_row(
                        "SELECT id FROM main.tag WHERE name = ?1 COLLATE NOCASE",
                        [&rname],
                        |r| r.get(0),
                    )
                    .ok();
                if let Some(lid) = existing {
                    tag_id_map.insert(rid, lid);
                } else {
                    tx.execute(
                        "INSERT OR IGNORE INTO main.tag(id, name) VALUES(?1, ?2)",
                        params![&rid, &rname],
                    )
                    .map_err(|e| format!("插入合并标签失败: {e}"))?;
                    let final_id: String = tx
                        .query_row(
                            "SELECT id FROM main.tag WHERE name = ?1 COLLATE NOCASE",
                            [&rname],
                            |r| r.get(0),
                        )
                        .unwrap_or_else(|_| rid.clone());
                    tag_id_map.insert(rid, final_id);
                }
            }
        }

        // 3. Merge item_tag
        {
            let mut stmt = tx
                .prepare("SELECT item_id, tag_id FROM remote.item_tag")
                .map_err(|e| format!("读取远端标签关联失败: {e}"))?;
            let pairs: Vec<(String, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|e| format!("遍历远端标签关联失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端标签关联失败: {e}"))?;

            for (ritem, rtag) in pairs {
                let Some(litem) = item_id_map.get(&ritem) else {
                    continue;
                };
                let Some(ltag) = tag_id_map.get(&rtag) else {
                    continue;
                };
                tx.execute(
                    "INSERT OR IGNORE INTO main.item_tag(item_id, tag_id) VALUES(?1, ?2)",
                    params![litem, ltag],
                )
                .map_err(|e| format!("合并标签关联失败: {e}"))?;
            }
        }

        // 4. Merge tasks
        {
            let mut stmt = tx
                .prepare(
                    "SELECT id, item_id, description, state, created, completed,
                            alarm_due, alarm_state, alarm_method, alarm_repeat
                     FROM remote.task",
                )
                .map_err(|e| format!("读取远端待办失败: {e}"))?;
            let tasks: Vec<(
                String,
                String,
                String,
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
                String,
                String,
            )> = stmt
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                    ))
                })
                .map_err(|e| format!("遍历远端待办失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端待办失败: {e}"))?;

            for (
                id,
                ritem,
                description,
                state,
                created,
                completed,
                alarm_due,
                alarm_state,
                alarm_method,
                alarm_repeat,
            ) in tasks
            {
                let Some(litem) = item_id_map.get(&ritem) else {
                    continue;
                };
                let local_state: Option<String> = tx
                    .query_row("SELECT state FROM main.task WHERE id = ?1", [&id], |r| r.get(0))
                    .ok();
                if let Some(lstate) = local_state {
                    if remote_newer_items.contains(litem) || (state == "done" && lstate != "done") {
                        tx.execute(
                            "UPDATE main.task
                             SET description=?2, state=?3, completed=?4,
                                 alarm_due=?5, alarm_state=?6, alarm_method=?7, alarm_repeat=?8
                             WHERE id=?1",
                            params![
                                &id,
                                description,
                                state,
                                completed,
                                alarm_due,
                                alarm_state,
                                alarm_method,
                                alarm_repeat
                            ],
                        )
                        .map_err(|e| format!("更新合并待办失败: {e}"))?;
                    }
                } else {
                    tx.execute(
                        "INSERT OR IGNORE INTO main.task(id, item_id, description, state, created, completed, alarm_due, alarm_state, alarm_method, alarm_repeat)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                        params![
                            &id,
                            litem,
                            description,
                            state,
                            created,
                            completed,
                            alarm_due,
                            alarm_state,
                            alarm_method,
                            alarm_repeat
                        ],
                    )
                    .map_err(|e| format!("插入合并待办失败: {e}"))?;
                }
            }
        }

        // 5. Merge reminders
        {
            let mut stmt = tx
                .prepare("SELECT item_id, due, state, method, repeat FROM remote.reminder")
                .map_err(|e| format!("读取远端提醒失败: {e}"))?;
            let rems: Vec<(String, Option<String>, Option<String>, String, String)> = stmt
                .query_map([], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })
                .map_err(|e| format!("遍历远端提醒失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端提醒失败: {e}"))?;

            for (ritem, due, state, method, repeat) in rems {
                let Some(litem) = item_id_map.get(&ritem) else {
                    continue;
                };
                if remote_newer_items.contains(litem) {
                    tx.execute(
                        "INSERT INTO main.reminder(item_id, due, state, method, repeat)
                         VALUES(?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT(item_id) DO UPDATE SET
                           due=excluded.due, state=excluded.state,
                           method=excluded.method, repeat=excluded.repeat",
                        params![litem, due, state, method, repeat],
                    )
                    .map_err(|e| format!("合并提醒失败: {e}"))?;
                } else {
                    tx.execute(
                        "INSERT OR IGNORE INTO main.reminder(item_id, due, state, method, repeat)
                         VALUES(?1, ?2, ?3, ?4, ?5)",
                        params![litem, due, state, method, repeat],
                    )
                    .map_err(|e| format!("合并提醒失败: {e}"))?;
                }
            }
        }

        // 6. Merge assets & images
        {
            let mut stmt = tx
                .prepare("SELECT id, item_id, name, kind, extracted, data FROM remote.asset")
                .map_err(|e| format!("读取远端附件失败: {e}"))?;
            let assets: Vec<(String, String, Option<String>, Option<String>, Option<String>, Vec<u8>)> = stmt
                .query_map([], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
                })
                .map_err(|e| format!("遍历远端附件失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端附件失败: {e}"))?;

            for (id, ritem, name, kind, extracted, data) in assets {
                let Some(litem) = item_id_map.get(&ritem) else {
                    continue;
                };
                let existing_len: Option<i64> = tx
                    .query_row("SELECT length(data) FROM main.asset WHERE id = ?1", [&id], |r| {
                        r.get(0)
                    })
                    .ok();
                if let Some(len) = existing_len {
                    if len == 0 && !data.is_empty() {
                        tx.execute(
                            "UPDATE main.asset SET data = ?1 WHERE id = ?2",
                            params![data, &id],
                        )
                        .map_err(|e| format!("回填合并附件失败: {e}"))?;
                    }
                } else {
                    tx.execute(
                        "INSERT OR IGNORE INTO main.asset(id, item_id, name, kind, extracted, data)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                        params![id, litem, name, kind, extracted, data],
                    )
                    .map_err(|e| format!("插入合并附件失败: {e}"))?;
                }
            }
        }
        {
            let mut stmt = tx
                .prepare("SELECT item_id, png FROM remote.image")
                .map_err(|e| format!("读取远端图片失败: {e}"))?;
            let images: Vec<(String, Vec<u8>)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|e| format!("遍历远端图片失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端图片失败: {e}"))?;

            for (ritem, png) in images {
                let Some(litem) = item_id_map.get(&ritem) else {
                    continue;
                };
                let existing_len: Option<i64> = tx
                    .query_row(
                        "SELECT length(png) FROM main.image WHERE item_id = ?1",
                        [litem],
                        |r| r.get(0),
                    )
                    .ok();
                if let Some(len) = existing_len {
                    if len == 0 && !png.is_empty() {
                        tx.execute(
                            "UPDATE main.image SET png = ?1 WHERE item_id = ?2",
                            params![png, litem],
                        )
                        .map_err(|e| format!("回填合并图片失败: {e}"))?;
                    }
                } else {
                    tx.execute(
                        "INSERT OR IGNORE INTO main.image(item_id, png) VALUES(?1, ?2)",
                        params![litem, png],
                    )
                    .map_err(|e| format!("插入合并图片失败: {e}"))?;
                }
            }
        }

        // 7. Merge review_prompt
        tx.execute(
            "INSERT OR IGNORE INTO main.review_prompt(day) SELECT day FROM remote.review_prompt",
            [],
        )
        .map_err(|e| format!("合并回顾记录失败: {e}"))?;

        // 8. Merge projects & project_item
        let mut merged_projects = 0usize;
        {
            let mut stmt = tx
                .prepare(
                    "SELECT id, name, description, color, summary, created_at, updated_at
                     FROM remote.project",
                )
                .map_err(|e| format!("读取远端项目失败: {e}"))?;
            let projs: Vec<(String, String, String, String, String, String, String)> = stmt
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                })
                .map_err(|e| format!("遍历远端项目失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端项目失败: {e}"))?;

            for (id, name, description, color, summary, created_at, updated_at) in projs {
                let local_upd: Option<String> = tx
                    .query_row(
                        "SELECT updated_at FROM main.project WHERE id = ?1",
                        [&id],
                        |r| r.get(0),
                    )
                    .ok();
                if let Some(lupd) = local_upd {
                    if updated_at > lupd {
                        tx.execute(
                            "UPDATE main.project
                             SET name=?2, description=?3, color=?4, summary=?5, updated_at=?6
                             WHERE id=?1",
                            params![&id, name, description, color, summary, updated_at],
                        )
                        .map_err(|e| format!("更新合并项目失败: {e}"))?;
                        merged_projects += 1;
                    }
                } else {
                    tx.execute(
                        "INSERT INTO main.project(id, name, description, color, summary, created_at, updated_at)
                         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![&id, name, description, color, summary, created_at, updated_at],
                    )
                    .map_err(|e| format!("插入合并项目失败: {e}"))?;
                    merged_projects += 1;
                }
            }

            let mut pi_stmt = tx
                .prepare("SELECT project_id, item_id, position, added_at FROM remote.project_item")
                .map_err(|e| format!("读取远端项目关联失败: {e}"))?;
            let pi_rows: Vec<(String, String, i64, String)> = pi_stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .map_err(|e| format!("遍历远端项目关联失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端项目关联失败: {e}"))?;

            for (pid, ritem, pos, added_at) in pi_rows {
                let Some(litem) = item_id_map.get(&ritem) else {
                    continue;
                };
                tx.execute(
                    "INSERT OR IGNORE INTO main.project_item(project_id, item_id, position, added_at)
                     VALUES(?1, ?2, ?3, ?4)",
                    params![pid, litem, pos, added_at],
                )
                .map_err(|e| format!("合并项目关联失败: {e}"))?;
            }
        }

        // 9. Merge ai_report & ai_report_run
        tx.execute(
            "INSERT OR IGNORE INTO main.ai_report(
                id, period, mode, title, date_from, date_to, types_json, tag,
                include_done_tasks, instruction, source_ids_json, done_task_count, content, created_at
             )
             SELECT id, period, mode, title, date_from, date_to, types_json, tag,
                    include_done_tasks, instruction, source_ids_json, done_task_count, content, created_at
             FROM remote.ai_report",
            [],
        )
        .map_err(|e| format!("合并 AI 报告失败: {e}"))?;

        tx.execute(
            "INSERT INTO main.ai_report_run(period, last_slot, updated_at)
             SELECT period, last_slot, updated_at FROM remote.ai_report_run
             WHERE true
             ON CONFLICT(period) DO UPDATE SET
               last_slot = CASE WHEN excluded.updated_at > main.ai_report_run.updated_at THEN excluded.last_slot ELSE main.ai_report_run.last_slot END,
               updated_at = CASE WHEN excluded.updated_at > main.ai_report_run.updated_at THEN excluded.updated_at ELSE main.ai_report_run.updated_at END",
            [],
        )
        .map_err(|e| format!("合并报告运行状态失败: {e}"))?;

        // 10. Merge call_history (monotonic max of usage count & recency)
        {
            let mut stmt = tx
                .prepare("SELECT item_id, uses, last_used FROM remote.call_history")
                .map_err(|e| format!("读取远端调用历史失败: {e}"))?;
            let rows: Vec<(String, i64, i64)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(|e| format!("遍历远端调用历史失败: {e}"))?
                .collect::<rusqlite::Result<_>>()
                .map_err(|e| format!("收集远端调用历史失败: {e}"))?;
            for (ritem, uses, last_used) in rows {
                let Some(litem) = item_id_map.get(&ritem) else {
                    continue;
                };
                tx.execute(
                    "INSERT INTO main.call_history(item_id, uses, last_used) VALUES(?1, ?2, ?3)
                     ON CONFLICT(item_id) DO UPDATE SET
                       uses = MAX(main.call_history.uses, excluded.uses),
                       last_used = MAX(main.call_history.last_used, excluded.last_used)
                     WHERE excluded.uses > main.call_history.uses
                        OR excluded.last_used > main.call_history.last_used",
                    params![litem, uses, last_used],
                )
                .map_err(|e| format!("合并调用历史失败: {e}"))?;
            }
        }

        tx.execute("DELETE FROM main.text_version WHERE NOT EXISTS (SELECT 1 FROM main.item WHERE id=text_version.item)", []).map_err(|e|e.to_string())?;
        let historical = plan.is_some_and(|(_,_,_,_,historical)| historical);
        if !historical {
            tx.execute("DELETE FROM main.text_base", []).map_err(|e|e.to_string())?;
        }
        if plan.is_some_and(|(_,_,_,_,historical)|!historical) {
            tx.execute("INSERT INTO main.text_base(item,head,fp,body,metadata)
                SELECT r.id,?1,s.remote_fp,r.body,json_array(r.status,r.stage,r.reviewed,r.deleted_at) FROM remote.item r JOIN main.item l ON l.id=r.id CROSS JOIN main._backup_state s
                WHERE (l.body,l.status,l.stage,l.reviewed,l.deleted_at) IS NOT (r.body,r.status,r.stage,r.reviewed,r.deleted_at)",[snapshot_id]).map_err(|e|e.to_string())?;
        }
        // Update backup head to the merged snapshot and bump rev so merged state can be uploaded cleanly.
        tx.execute(
            "UPDATE main._backup_state
             SET rev = rev + 1, saved = -1, head = CASE WHEN ?2 THEN head ELSE ?1 END,
                 pending_head = '', pending_rev = -1, pending_seq = 0",
            params![snapshot_id, historical],
        )
        .map_err(|e| format!("更新合并备份状态失败: {e}"))?;

        let library_id: String = tx
            .query_row("SELECT id FROM main.library LIMIT 1", [], |r| r.get(0))
            .map_err(|e| format!("读取本地库 ID 失败: {e}"))?;
        let item_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM main.item WHERE deleted_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        crate::versions::replayed(&tx)?;
        tx.commit().map_err(|e| format!("提交合并事务失败: {e}"))?;

        Ok(MergeStats {
            conflict_copies,
            library_id,
            item_count,
            added_items,
            updated_items,
            merged_projects,
        })
    })();

    let _ = dst.execute("DETACH DATABASE remote", []);
    merge_res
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
                ("GET", "", "503 Busy\r\nContent-Length: 0\r\n\r\n"),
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
                let response = response.replacen("\r\n", "\r\nConnection: close\r\n", 1);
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
        assert!(matches!(auto(&a), Saved(r) if !r.incremental));
        a.open().unwrap().execute_batch("BEGIN; UPDATE tag SET name='rollback'; ROLLBACK;").unwrap();
        assert!(matches!(auto(&a), Unchanged));
        // Manual backup without force also skips when unchanged.
        assert!(matches!(run_backup(&a, &cfg, true, None).unwrap(), Unchanged));
        b.library_id = restore_snapshot(&b, &cfg, None).unwrap().library_id;
        assert!(matches!(auto(&b), Unchanged));
        a.open().unwrap().execute("UPDATE tag SET name='two'", []).unwrap();
        let Saved(latest) = auto(&a) else { panic!() };
        assert!(latest.incremental);
        // B has NO local edits -> RemoteAhead (Fast-Forward), NOT Conflict!
        assert!(matches!(auto(&b), RemoteAhead(_, 1)));
        // Once B edits locally -> true Conflict!
        b.open().unwrap().execute("UPDATE tag SET name='three'", []).unwrap();
        assert!(matches!(auto(&b), Conflict(_, 1)));
        assert!(matches!(run_backup(&b, &cfg, true, Some("stale")).unwrap(), Conflict(_, 1)));
        assert_eq!(list_snapshots(&cfg).unwrap().snapshots.len(), 1);
        assert_eq!(list_snapshots(&cfg).unwrap().deltas.len(), 1);
        assert!(matches!(run_backup(&b, &cfg, true, Some(&latest.snapshot.id)).unwrap(), Saved(_)));
        // Restoring an older base snapshot must not silently publish it as the latest.
        let older_base = list_snapshots(&cfg).unwrap().snapshots[1].id.clone();
        restore_snapshot(&b, &cfg, Some(&older_base)).unwrap();
        assert!(matches!(auto(&b), RemoteAhead(_, _)));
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

        // Second forced full backup skips both existing blobs (deduplication!)
        let BackupOutcome::Saved(r2) = run_backup_ex(&settings_a, &cfg, true, None, true).unwrap() else { panic!() };
        assert_eq!(r2.uploaded_blobs, 0);
        assert_eq!(r2.skipped_blobs, 2);

        // A missing local password must not silently turn automatic uploads into plaintext.
        let mut empty = cfg.clone();
        empty.interval_min = 5;
        empty.password.clear();
        settings_a.open().unwrap().execute("INSERT INTO tag VALUES('x','new')", []).unwrap();
        assert!(matches!(run_backup(&settings_a, &empty, false, None),
            Err(msg) if msg == "BACKUP_PASSWORD_REQUIRED"));

        assert!(matches!(run_backup_ex(&settings_a, &empty, true, None, true),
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

        // Recreate the previous flat layout and verify old snapshots still restore on a fresh library.
        let mut old = list_snapshots(&cfg).unwrap();
        for key in &mut old.snapshots[0].blob_keys {
            let flat = format!("blobs/{}", key.rsplit('/').next().unwrap());
            fs::copy(backup_dir.join(&*key), backup_dir.join(&flat)).unwrap();
            *key = flat;
        }
        fs::write(backup_dir.join(MANIFEST_KEY), serde_json::to_vec(&old).unwrap()).unwrap();
        // On updated_b which already has both blobs locally, 0 blobs need to be re-downloaded!
        assert_eq!(restore_snapshot(&updated_b, &cfg, None).unwrap().restored_blobs, 0);
        // On a fresh library c, both flat blobs are downloaded and restored.
        let settings_c = make_test_settings(&base.join("lib_c"));
        assert_eq!(restore_snapshot(&settings_c, &cfg, None).unwrap().restored_blobs, 2);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn restore_merge_preserves_local_and_merges_remote() {
        let base = std::env::temp_dir().join(format!("shinian-merge-test-{}", uuid()));
        let lib_a = base.join("lib_a");
        let lib_b = base.join("lib_b");
        let backup_dir = base.join("cloud");

        let settings_a = make_test_settings(&lib_a);
        let settings_b = make_test_settings(&lib_b);

        // Library A (remote) has remote-only item + shared tag "Work"
        let mut db_a = settings_a.open().unwrap();
        let remote_item = crate::capture(
            &mut db_a,
            "manual",
            serde_json::json!({
                "request_id": "req-remote-1",
                "title": "远端记录",
                "content": "来自云端的内容"
            }),
        )
        .unwrap();
        let remote_id = remote_item["id"].as_str().unwrap().to_owned();
        db_a.execute("INSERT INTO tag(id, name) VALUES('tag-remote', 'Work')", []).unwrap();
        db_a.execute(
            "INSERT INTO item_tag(item_id, tag_id) VALUES(?1, 'tag-remote')",
            [&remote_id],
        )
        .unwrap();
        drop(db_a);

        // Library B (local) has local-only item + same-name tag "work" with different ID
        let mut db_b = settings_b.open().unwrap();
        let local_item = crate::capture(
            &mut db_b,
            "manual",
            serde_json::json!({
                "request_id": "req-local-1",
                "title": "本地独有记录",
                "content": "不能被覆盖掉"
            }),
        )
        .unwrap();
        let local_id = local_item["id"].as_str().unwrap().to_owned();
        db_b.execute("INSERT INTO tag(id, name) VALUES('tag-local', 'work')", []).unwrap();
        db_b.execute(
            "INSERT INTO item_tag(item_id, tag_id) VALUES(?1, 'tag-local')",
            [&local_id],
        )
        .unwrap();
        drop(db_b);

        let cfg = BackupConfig {
            enabled: true,
            backend: "local".into(),
            local_dir: backup_dir.to_string_lossy().into_owned(),
            keep: 5,
            ..Default::default()
        };
        assert!(matches!(run_backup(&settings_a, &cfg, true, None).unwrap(), BackupOutcome::Saved(_)));

        let merged = restore_snapshot_with_mode(&settings_b, &cfg, None, RestoreMode::Merge).unwrap();
        assert_eq!(merged.mode, "merge");
        assert_eq!(merged.added_items, 1);
        assert_eq!(merged.item_count, 2);
        assert_eq!(merged.library_id, settings_b.library_id);

        let db_b = settings_b.open().unwrap();
        let count: i64 = db_b
            .query_row("SELECT COUNT(*) FROM item WHERE deleted_at IS NULL", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2);
        // Tag "Work" should be mapped to existing local tag "tag-local" without duplicate
        let tag_count: i64 = db_b.query_row("SELECT COUNT(*) FROM tag", [], |r| r.get(0)).unwrap();
        assert_eq!(tag_count, 1);
        let mapped_tag: String = db_b
            .query_row("SELECT tag_id FROM item_tag WHERE item_id = ?1", [&remote_id], |r| r.get(0))
            .unwrap();
        assert_eq!(mapped_tag, "tag-local");
        drop(db_b);

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn incremental_delta_push_pull_and_tombstone_delete() {
        let base = std::env::temp_dir().join(format!("shinian-delta-test-{}", uuid()));
        let settings_a = make_test_settings(&base.join("a"));
        let mut settings_b = make_test_settings(&base.join("b"));
        let cfg = BackupConfig {
            enabled: true,
            backend: "local".into(),
            local_dir: base.join("cloud").to_string_lossy().into_owned(),
            password: "delta-pass".into(),
            interval_min: 10,
            keep: 5,
            ..Default::default()
        };

        let mut cfg = cfg;
        cfg.sync_title = "  同步测试手记  ".into();
        // Initial seed on A + full backup
        let mut db_a = settings_a.open().unwrap();
        let it = crate::capture(
            &mut db_a,
            "manual",
            serde_json::json!({
                "request_id": "d-1",
                "title": "初始笔记",
                "content": "第一版正文",
                "tags": ["待删标签", "保留标签"],
                "plan": { "op": "task_create", "description": "待删任务" }
            }),
        )
        .unwrap();
        let item_id = it["id"].as_str().unwrap().to_owned();
        drop(db_a);

        let BackupOutcome::Saved(r0) = run_backup(&settings_a, &cfg, true, None).unwrap() else {
            panic!("expected initial full snapshot");
        };
        assert!(!r0.incremental);

        let initial = list_snapshots(&cfg).unwrap();
        assert!(!serde_json::to_string(&initial).unwrap().contains("同步测试手记"));
        assert_eq!(initial.sync_log(&cfg.password).unwrap()[0].title, "同步测试手记");
        cfg.sync_title.clear();
        // B restores initial snapshot
        let restored = restore_snapshot(&settings_b, &cfg, None).unwrap();
        settings_b.library_id = restored.library_id;

        // A edits item, deletes 1 tag link & deletes the task -> pushes lightweight incremental Delta!
        let db_a = settings_a.open().unwrap();
        db_a.execute(
            "UPDATE item SET body = json_set(body, '$.content', '第二版增量正文'), updated_at = '2026-12-22T12:00:00Z', revision = revision + 1 WHERE id = ?1",
            [&item_id],
        )
        .unwrap();
        db_a.execute(
            "DELETE FROM item_tag WHERE item_id = ?1 AND tag_id IN (SELECT id FROM tag WHERE name = '待删标签')",
            [&item_id],
        )
        .unwrap();
        db_a.execute("DELETE FROM task WHERE item_id = ?1", [&item_id]).unwrap();
        drop(db_a);

        let BackupOutcome::Saved(r1) = run_backup(&settings_a, &cfg, false, None).unwrap() else {
            panic!("expected incremental delta push");
        };
        assert!(r1.incremental);
        assert_eq!(r1.delta_count, 1);

        let recent = list_snapshots(&cfg).unwrap().sync_log(&cfg.password).unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].details[0], ("更新".into(), "初始笔记".into()));
        assert!(recent[0].title.contains("初始笔记"));
        assert_eq!(recent[1].title, "同步测试手记");
        // B detects RemoteAhead and pulls incrementally (0 full snapshot download!)
        assert!(matches!(
            run_backup(&settings_b, &cfg, false, None).unwrap(),
            BackupOutcome::RemoteAhead(_, 1)
        ));
        let pulled = pull_latest(&settings_b, &cfg).unwrap();
        assert!(pulled.incremental);
        assert_eq!(pulled.applied_deltas, 1);
        assert_eq!(pulled.summary.updated, 1);
        assert_eq!(pulled.summary.details.len(), 1);
        assert_eq!(pulled.downloaded_blobs, 0);

        let db_b = settings_b.open().unwrap();
        let body: String = db_b
            .query_row("SELECT body FROM item WHERE id = ?1", [&item_id], |r| r.get(0))
            .unwrap();
        assert!(body.contains("第二版增量正文"));
        let task_cnt: i64 = db_b
            .query_row("SELECT COUNT(*) FROM task WHERE item_id = ?1", [&item_id], |r| r.get(0))
            .unwrap();
        assert_eq!(task_cnt, 0, "deleted task must not resurrect");
        let tag_cnt: i64 = db_b
            .query_row("SELECT COUNT(*) FROM item_tag WHERE item_id = ?1", [&item_id], |r| r.get(0))
            .unwrap();
        assert_eq!(tag_cnt, 1, "deleted item_tag must not resurrect");
        drop(db_b);

        // After pull, B is cleanly synced (Unchanged)
        assert!(matches!(
            run_backup(&settings_b, &cfg, false, None).unwrap(),
            BackupOutcome::Unchanged
        ));

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn delta_compaction_triggers_new_base_snapshot() {
        let base = std::env::temp_dir().join(format!("shinian-compact-test-{}", uuid()));
        let a = make_test_settings(&base.join("a"));
        let cfg = BackupConfig {
            enabled: true,
            backend: "local".into(),
            local_dir: base.join("cloud").to_string_lossy().into_owned(),
            interval_min: 5,
            keep: 5,
            ..Default::default()
        };
        a.open().unwrap().execute("INSERT INTO tag VALUES('t0','init')", []).unwrap();
        let BackupOutcome::Saved(r0) = run_backup_with_compact_limit(&a, &cfg, true, None, false, 2).unwrap() else {
            panic!()
        };
        assert!(!r0.incremental);

        // Delta 1 & Delta 2 stay incremental
        a.open().unwrap().execute("INSERT INTO tag VALUES('t1','d1')", []).unwrap();
        let BackupOutcome::Saved(r1) = run_backup_with_compact_limit(&a, &cfg, true, None, false, 2).unwrap() else {
            panic!()
        };
        assert!(r1.incremental);

        a.open().unwrap().execute("INSERT INTO tag VALUES('t2','d2')", []).unwrap();
        let BackupOutcome::Saved(r2) = run_backup_with_compact_limit(&a, &cfg, true, None, false, 2).unwrap() else {
            panic!()
        };
        assert!(r2.incremental);
        assert_eq!(list_snapshots(&cfg).unwrap().deltas.len(), 2);

        // 3rd push hits compact_limit=2 -> compacts into a new full Base Snapshot and clears deltas!
        a.open().unwrap().execute("INSERT INTO tag VALUES('t3','d3')", []).unwrap();
        let BackupOutcome::Saved(r3) = run_backup_with_compact_limit(&a, &cfg, true, None, false, 2).unwrap() else {
            panic!()
        };
        assert!(!r3.incremental);
        let m = list_snapshots(&cfg).unwrap();
        assert_eq!(m.snapshots.len(), 2);
        assert_eq!(m.deltas.len(), 0);
        assert_eq!(m.sync_log(&cfg.password).unwrap().len(), 4);

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn automatic_backup_skips_empty_libraries_and_clean_missing_remote() {
        let dir = std::env::temp_dir().join(format!("shinian-empty-{}", uuid()));
        let settings = make_test_settings(&dir.join("local"));
        let cfg = BackupConfig {
            enabled: true, backend: "local".into(),
            local_dir: dir.join("cloud").to_string_lossy().into_owned(),
            ..Default::default()
        };
        assert!(!local_change_summary(&settings, &cfg).unwrap().0);
        let mut db = settings.open().unwrap();
        crate::capture(&mut db, "manual", serde_json::json!({
            "request_id":"new", "title":"新记录", "content":"正文"
        })).unwrap();
        drop(db);
        assert!(local_change_summary(&settings, &cfg).unwrap().0);
        assert!(matches!(run_backup(&settings, &cfg, false, None).unwrap(), BackupOutcome::Saved(_)));
        assert!(!local_change_summary(&settings, &cfg).unwrap().0);
        let manifest = dir.join("cloud").join(MANIFEST_KEY);
        fs::remove_file(&manifest).unwrap();
        assert!(matches!(run_backup(&settings, &cfg, false, None).unwrap(), BackupOutcome::Unchanged));
        assert!(!manifest.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    mod regression {
        include!("backup_regression.rs");
    }

    fn paired_libraries() -> (PathBuf, Settings, Settings, BackupConfig, String) {
        let dir = std::env::temp_dir().join(format!("shinian-sync-{}", uuid()));
        let a = make_test_settings(&dir.join("a"));
        let mut b = make_test_settings(&dir.join("b"));
        let cfg = BackupConfig {
            enabled: true, backend: "local".into(), keep: 1,
            local_dir: dir.join("cloud").to_string_lossy().into_owned(),
            ..Default::default()
        };
        let mut db = a.open().unwrap();
        let id = crate::capture(&mut db, "manual", serde_json::json!({
            "request_id":"pair", "title":"测试", "content":"原文"
        })).unwrap()["id"].as_str().unwrap().to_string();
        db.execute("INSERT INTO task(id,item_id,description,created) VALUES('todo',?1,'task','now')", [&id]).unwrap();
        db.execute("INSERT INTO reminder(item_id,due,state) VALUES(?1,'tomorrow','scheduled')", [&id]).unwrap();
        drop(db);
        run_backup(&a,&cfg,true,None).unwrap();
        b.library_id = restore_snapshot(&b,&cfg,None).unwrap().library_id;
        (dir,a,b,cfg,id)
    }

    #[test]
    fn reviewed_text_requires_answers_and_rejects_stale_plans(){
        for full in [false,true]{
            let (dir,a,b,cfg,id)=paired_libraries();
            for (s,value) in [(&a,"云端"),(&b,"本机")]{
                let db=s.open().unwrap();
                crate::change(&db,&serde_json::json!({"action":"edit","id":id,"revision":1,"title":"测试","content":value,"tags":[]})).unwrap();
            }
            run_backup_ex(&a,&cfg,true,None,full).unwrap();
            let p=analyze_merge(&b,&cfg,None).unwrap();
            assert!(p.conflicts[0].text_plan.is_some(),"{p:?}");
            let apply=|answers|apply_reviewed_merge(&b,&cfg,None,HashMap::from([(id.clone(),ConflictChoice::Text(answers))]),false,Some((&p.target_id,p.local_rev)));
            assert!(apply(Default::default()).is_err());
            let answers=std::collections::BTreeMap::from([("content:0".into(),"共同结论".into())]);
            apply(answers.clone()).unwrap();
            assert!(apply(answers).is_err());
            let db=b.open().unwrap();
            let body:String=db.query_row("SELECT body->>'$.content' FROM item WHERE id=?",[&id],|r|r.get(0)).unwrap();
            assert_eq!(body,"共同结论");
            drop(db);
            fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn concurrent_text_edits_merge_and_history_roundtrips() {
        let (dir,a,b,cfg,id)=paired_libraries();
        let edit=|s:&Settings,body:&str| {
            let db=s.open().unwrap();
            db.execute("UPDATE item SET body=json_set(body,'$.content',?1),revision=revision+1 WHERE id=?2",params![body,id]).unwrap();
        };
        edit(&a,"甲\n乙\n丙");
        run_backup(&a,&cfg,true,None).unwrap();
        pull_latest(&b,&cfg).unwrap();
        edit(&a,"新甲\n乙\n丙");
        edit(&b,"甲\n乙\n新丙");
        run_backup(&a,&cfg,true,None).unwrap();
        let p=analyze_merge(&b,&cfg,None).unwrap();
        assert!(p.conflicts[0].text_plan.is_some(),"{p:?}");
        let choice=ConflictChoice::Text(Default::default());
        let r=apply_reviewed_merge(&b,&cfg,None,HashMap::from([(id.clone(),choice)]),true,Some((&p.target_id,p.local_rev))).unwrap();
        assert!(r.push_error.is_none(),"{r:?}");
        pull_latest(&a,&cfg).unwrap();
        for s in [&a,&b]{
            let db=s.open().unwrap();
            let content:String=db.query_row("SELECT body->>'$.content' FROM item WHERE id=?",[&id],|r|r.get(0)).unwrap();
            assert_eq!(content,"新甲\n乙\n新丙");
            let history=crate::versions::history(&db,&id,i64::MAX).unwrap();
            for text in ["新甲\n乙\n丙","甲\n乙\n新丙","新甲\n乙\n新丙"] {
                assert!(history.as_array().unwrap().iter().any(|v|v["content"]==text),"{history}");
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reupload_after_retention_and_verify_without_local_reuse() {
        let (dir,a,_,cfg,id) = paired_libraries();
        let db = a.open().unwrap();
        let add = || db.execute("INSERT INTO image VALUES(?1,X'1122')", [&id]).unwrap();
        add();
        run_backup(&a,&cfg,true,None).unwrap();
        let key = list_snapshots(&cfg).unwrap().deltas[0].blob_keys[0].clone();
        db.execute("INSERT INTO _backup_known_blobs VALUES(?1,?2)", params![remote_fingerprint(&cfg), &key]).unwrap();
        db.execute("DELETE FROM image", []).unwrap();
        run_backup_ex(&a,&cfg,true,None,true).unwrap();
        let path = dir.join("cloud").join(&key);
        assert!(!path.exists());
        add();
        let BackupOutcome::Saved(result) = run_backup(&a,&cfg,true,None).unwrap() else { panic!() };
        assert!(result.incremental);
        assert_eq!(result.uploaded_blobs,1);
        assert_eq!(verify_latest(&a,&cfg).unwrap().snapshot_id,result.snapshot.id);
        fs::remove_file(path).unwrap();
        assert!(verify_latest(&a,&cfg).unwrap_err().contains("缺少附件"));
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pull_report_counts_each_item_once_across_deltas() {
        let (dir, a, b, cfg, id) = paired_libraries();
        let mut db = a.open().unwrap();
        crate::capture(&mut db, "manual", serde_json::json!({
            "request_id":"new", "title":"新增笔记", "content":"正文"
        })).unwrap();
        db.execute("UPDATE task SET state='doing'", []).unwrap();
        run_backup(&a, &cfg, false, None).unwrap();
        db.execute("UPDATE item SET deleted_at='now' WHERE id=?1", [&id]).unwrap();
        run_backup(&a, &cfg, false, None).unwrap();
        let report = pull_incremental(&b, &cfg).unwrap();
        assert_eq!(report.applied_deltas, 2);
        let s = report.summary;
        assert_eq!((s.added, s.updated, s.deleted), (1, 0, 1));
        assert!(s.details.contains(&("移入回收站".into(), "测试".into(), "任务".into())));
        assert!(s.details.iter().any(|d| d.0 == "新增" && d.1 == "新增笔记"));
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn guarded_pull_rejects_late_edits_and_handles_compaction() {
        let (dir,a,b,cfg,_) = paired_libraries();
        let old = list_snapshots(&cfg).unwrap().snapshots[0].id.clone();
        a.open().unwrap().execute("INSERT INTO tag VALUES('cloud','cloud')", []).unwrap();
        run_backup_ex(&a,&cfg,true,None,true).unwrap();
        assert!(pull_incremental(&b,&cfg).unwrap_err().contains("需要全量恢复"));
        let result = pull_latest(&b,&cfg).unwrap();
        assert!(!result.incremental);
        assert_ne!(result.head_id,old);
        assert_eq!(result.summary.other["标签差异行"], 1);
        let db = b.open().unwrap();
        let fp = remote_fingerprint(&cfg);
        check_pull_state(&db,&result.head_id,&fp).unwrap();
        db.execute("UPDATE task SET state='doing'", []).unwrap();
        assert!(check_pull_state(&db,&result.head_id,&fp).is_err());
        assert!(restore_checked(&b,&cfg,None,RestoreMode::Overwrite,Some((&result.head_id,&result.head_id))).is_err());
        assert_eq!(db.query_row("SELECT state FROM task", [], |r| r.get::<_,String>(0)).unwrap(),"doing");
        drop(db);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn selected_task_state_converges_on_both_devices() {
        for choice in [ConflictChoice::KeepLocal, ConflictChoice::KeepRemote] {
            let (dir,a,b,cfg,id) = paired_libraries();
            a.open().unwrap().execute("UPDATE task SET state='done'", []).unwrap();
            b.open().unwrap().execute("UPDATE task SET state='doing'", []).unwrap();
            run_backup(&a,&cfg,true,None).unwrap();
            let plan = analyze_merge(&b,&cfg,None).unwrap();
            let result = apply_reviewed_merge(&b,&cfg,None,HashMap::from([(id,choice.clone())]),
                true,Some((&plan.target_id,plan.local_rev))).unwrap();
            assert!(!result.pending && result.push_error.is_none());
            if choice == ConflictChoice::KeepLocal {
                assert!(result.push_result.as_ref().is_some_and(|r| r.incremental),
                    "KeepLocal merge should converge via incremental delta push");
            }
            pull_latest(&a,&cfg).unwrap();
            for device in [&a,&b] {
                let state:String = device.open().unwrap().query_row("SELECT state FROM task",[],|r| r.get(0)).unwrap();
                assert_eq!(state,if choice==ConflictChoice::KeepLocal {"doing"} else {"done"});
            }
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn keep_local_merge_clears_remote_only_children_via_incremental_delta() {
        let (dir, a, b, cfg, id) = paired_libraries();
        // Remote A adds a new task, removes existing reminder, adds a remote-only tag,
        // and adds a same-name tag ("Shared") with a different tag ID from local B.
        {
            let db_a = a.open().unwrap();
            db_a.execute(
                "INSERT INTO task(id,item_id,description,created) VALUES('remote-only-task',?1,'remote','now')",
                [&id],
            ).unwrap();
            db_a.execute("DELETE FROM reminder WHERE item_id=?1", [&id]).unwrap();
            db_a.execute("INSERT INTO tag(id,name) VALUES('tag-r','RemoteTag')", []).unwrap();
            db_a.execute("INSERT INTO item_tag(item_id,tag_id) VALUES(?1,'tag-r')", [&id]).unwrap();
            db_a.execute("INSERT INTO tag(id,name) VALUES('tag-shared-a','Shared')", []).unwrap();
            db_a.execute("INSERT INTO item_tag(item_id,tag_id) VALUES(?1,'tag-shared-a')", [&id]).unwrap();
        }
        run_backup(&a, &cfg, true, None).unwrap();

        // Local B edits the original task and also attaches same-name tag ("shared") under its own ID.
        {
            let db_b = b.open().unwrap();
            db_b.execute("UPDATE task SET state='doing' WHERE id='todo'", []).unwrap();
            db_b.execute("INSERT INTO tag(id,name) VALUES('tag-shared-b','shared')", []).unwrap();
            db_b.execute("INSERT INTO item_tag(item_id,tag_id) VALUES(?1,'tag-shared-b')", [&id]).unwrap();
        }

        let plan = analyze_merge(&b, &cfg, None).unwrap();
        assert_eq!(plan.conflicts.len(), 1);
        assert!(plan.conflicts[0].differences.iter().any(|d| d.0 == "关联数据"));
        let result = apply_reviewed_merge(
            &b,
            &cfg,
            None,
            HashMap::from([(id.clone(), ConflictChoice::KeepLocal)]),
            true,
            Some((&plan.target_id, plan.local_rev)),
        ).unwrap();
        assert!(result.pushed);
        assert!(!result.pending);
        assert!(result.push_result.as_ref().is_some_and(|r| r.incremental));

        // Remote A pulls B's incremental delta -> remote-only task & tag link must be removed, reminder restored.
        let pulled = pull_latest(&a, &cfg).unwrap();
        assert!(pulled.incremental);
        let db_a = a.open().unwrap();
        let remote_task_exists: bool = db_a
            .query_row("SELECT EXISTS(SELECT 1 FROM task WHERE id='remote-only-task')", [], |r| r.get(0))
            .unwrap();
        assert!(!remote_task_exists, "remote-only child task must be deleted after KeepLocal delta");
        let todo_state: String = db_a
            .query_row("SELECT state FROM task WHERE id='todo'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(todo_state, "doing");
        let rem_exists: bool = db_a
            .query_row("SELECT EXISTS(SELECT 1 FROM reminder WHERE item_id=?1)", [&id], |r| r.get(0))
            .unwrap();
        assert!(rem_exists, "local reminder must be restored on remote");
        let tag_link_exists: bool = db_a
            .query_row("SELECT EXISTS(SELECT 1 FROM item_tag WHERE item_id=?1 AND tag_id='tag-r')", [&id], |r| r.get(0))
            .unwrap();
        assert!(!tag_link_exists, "remote-only item_tag must be deleted");
        let shared_tag_kept: bool = db_a
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM item_tag it JOIN tag t ON t.id=it.tag_id WHERE it.item_id=?1 AND t.name='Shared' COLLATE NOCASE)",
                [&id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(shared_tag_kept, "same-name tag kept locally must not be deleted on remote");
        drop(db_a);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn compaction_skips_head_for_manifest_known_blobs_while_force_full_verifies() {
        struct CountingStorage {
            inner: LocalDirStorage,
            exists_calls: std::sync::atomic::AtomicUsize,
        }
        impl BackupStorage for CountingStorage {
            fn put(&self, key: &str, data: &[u8]) -> std::result::Result<(), String> {
                self.inner.put(key, data)
            }
            fn get(&self, key: &str) -> std::result::Result<Option<Vec<u8>>, String> {
                self.inner.get(key)
            }
            fn exists(&self, key: &str) -> std::result::Result<bool, String> {
                self.exists_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                self.inner.exists(key)
            }
            fn delete(&self, key: &str) -> std::result::Result<(), String> {
                self.inner.delete(key)
            }
        }

        let (dir, a, _, cfg, id) = paired_libraries();
        a.open().unwrap().execute("INSERT INTO image VALUES(?1,X'AABBCCDD')", [&id]).unwrap();
        run_backup(&a, &cfg, true, None).unwrap();
        let manifest = list_snapshots(&cfg).unwrap();
        let known = manifest.active_blob_keys();
        assert_eq!(known.len(), 1);

        let tmp = dir.join("tmp.db");
        sqlite_backup_to_path(&a.open().unwrap(), &tmp).unwrap();
        let tmp_db = Connection::open(&tmp).unwrap();
        tmp_db.execute_batch("CREATE TABLE _backup_blobs(kind TEXT, ref_id TEXT, sha256 TEXT, PRIMARY KEY(kind, ref_id));").unwrap();

        let storage = CountingStorage {
            inner: LocalDirStorage { root: dir.join("cloud"), manifest_hash: std::sync::Mutex::new(None) },
            exists_calls: std::sync::atomic::AtomicUsize::new(0),
        };
        let mut seen = HashSet::new();
        let (up, sk) = offload_blobs(
            &tmp_db,
            &storage,
            None,
            "blobs",
            &mut seen,
            &known,
            &BlobTable {
                kind: "image",
                label: "图片",
                ids_sql: "SELECT item_id FROM image WHERE length(png) > 0",
                fetch_sql: "SELECT png FROM image WHERE item_id = ?1",
                clear_sql: "UPDATE image SET png = X'' WHERE item_id = ?1",
            },
        ).unwrap();
        assert_eq!(up, 0);
        assert_eq!(sk, 1);
        assert_eq!(seen.len(), 1);
        assert_eq!(storage.exists_calls.load(std::sync::atomic::Ordering::SeqCst), 0,
            "known active blobs should skip HEAD entirely during compaction");
        drop(tmp_db);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn related_conflicts_are_reviewed_for_incremental_and_full_merges() {
        for full in [false,true] {
            let (dir,a,b,cfg,id) = paired_libraries();
            a.open().unwrap().execute("UPDATE task SET state='done'", []).unwrap();
            b.open().unwrap().execute("UPDATE task SET state='doing'", []).unwrap();
            run_backup_ex(&a,&cfg,true,None,full).unwrap();
            let p = analyze_merge(&b,&cfg,None).unwrap();
            assert_eq!(p.conflicts.len(),1);
            assert_eq!(p.conflicts[0].id,id);
            b.open().unwrap().execute("UPDATE task SET alarm_due='later'", []).unwrap();
            assert!(apply_reviewed_merge(&b,&cfg,None,HashMap::new(),false,Some((&p.target_id,p.local_rev))).is_err());
            let p = analyze_merge(&b,&cfg,None).unwrap();
            let r = apply_reviewed_merge(&b,&cfg,None,HashMap::from([(id.clone(),ConflictChoice::KeepBoth)]),
                false,Some((&p.target_id,p.local_rev))).unwrap();
            assert!(r.pending);
            assert_eq!(r.conflict_copies,1);
            let db = b.open().unwrap();
            assert_eq!(db.query_row("SELECT state FROM task WHERE item_id=?1", [&id], |r| r.get::<_,String>(0)).unwrap(),"done");
            assert_eq!(db.query_row("SELECT state FROM task WHERE item_id!=?1", [&id], |r| r.get::<_,String>(0)).unwrap(),"doing");
            assert_eq!(db.query_row("SELECT count(*) FROM reminder", [], |r| r.get::<_,i64>(0)).unwrap(),2);
            drop(db);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn three_way_merge_no_conflict_and_keep_both_conflict_copy() {
        let base = std::env::temp_dir().join(format!("shinian-3way-test-{}", uuid()));
        let a = make_test_settings(&base.join("a"));
        let mut b = make_test_settings(&base.join("b"));
        let cfg = BackupConfig {
            enabled: true,
            backend: "local".into(),
            local_dir: base.join("cloud").to_string_lossy().into_owned(),
            interval_min: 5,
            keep: 5,
            ..Default::default()
        };

        // Seed 2 items on A
        let mut db_a = a.open().unwrap();
        let id1 = crate::capture(
            &mut db_a,
            "manual",
            serde_json::json!({ "request_id": "c-1", "title": "笔记一", "content": "原始内容1" }),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let id2 = crate::capture(
            &mut db_a,
            "manual",
            serde_json::json!({ "request_id": "c-2", "title": "笔记二", "content": "原始内容2" }),
        )
        .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        drop(db_a);

        assert!(matches!(run_backup(&a, &cfg, true, None).unwrap(), BackupOutcome::Saved(_)));
        b.library_id = restore_snapshot(&b, &cfg, None).unwrap().library_id;

        // Case 1: A edits item 1, B edits item 2 -> 0 conflicts!
        a.open()
            .unwrap()
            .execute(
                "UPDATE item SET body = json_set(body, '$.content', 'A改了笔记1'), updated_at = '2026-12-22T12:01:00Z', revision = revision + 1 WHERE id = ?1",
                [&id1],
            )
            .unwrap();
        assert!(matches!(run_backup(&a, &cfg, false, None).unwrap(), BackupOutcome::Saved(_)));

        b.open()
            .unwrap()
            .execute(
                "UPDATE item SET body = json_set(body, '$.content', 'B改了笔记2'), updated_at = '2026-12-22T12:02:00Z', revision = revision + 1 WHERE id = ?1",
                [&id2],
            )
            .unwrap();
        assert!(matches!(run_backup(&b, &cfg, false, None).unwrap(), BackupOutcome::Conflict(_, 1)));

        let plan1 = analyze_merge(&b, &cfg, None).unwrap();
        assert!(plan1.incremental);
        assert_eq!(plan1.conflicts.len(), 0);
        assert_eq!(plan1.remote_updated, 1);
        assert_eq!(plan1.local_kept, 1);

        let applied1 = apply_merge_with_resolutions(&b, &cfg, None, HashMap::new(), true).unwrap();
        assert!(applied1.incremental);
        assert!(applied1.pushed);
        assert_eq!(applied1.conflict_copies, 0);

        // Pull merged result onto A so both are synced again
        pull_latest(&a, &cfg).unwrap();

        // Case 2: Both A and B edit item 1 -> true conflict -> KeepBoth creates conflict copy!
        a.open()
            .unwrap()
            .execute(
                "UPDATE item SET body = json_set(body, '$.content', 'A端新想法'), updated_at = '2026-12-22T13:00:00Z', revision = revision + 1 WHERE id = ?1",
                [&id1],
            )
            .unwrap();
        assert!(matches!(run_backup(&a, &cfg, false, None).unwrap(), BackupOutcome::Saved(_)));

        b.open()
            .unwrap()
            .execute(
                "UPDATE item SET body = json_set(body, '$.content', 'B端新想法'), updated_at = '2026-12-22T13:01:00Z', revision = revision + 1 WHERE id = ?1",
                [&id1],
            )
            .unwrap();

        let plan2 = analyze_merge(&b, &cfg, None).unwrap();
        assert_eq!(plan2.conflicts.len(), 1);
        assert_eq!(plan2.conflicts[0].id, id1);
        assert_eq!(plan2.conflicts[0].differences, vec![("正文".into(), "B端新想法".into(), "A端新想法".into())]);
        assert_eq!(plan2.conflicts[0].conflict_kind, "both_modified");

        let mut choices = HashMap::new();
        choices.insert(id1.clone(), ConflictChoice::KeepBoth);
        let applied2 = apply_merge_with_resolutions(&b, &cfg, None, choices, true).unwrap();
        assert_eq!(applied2.conflict_copies, 1);
        assert!(applied2.pushed);

        let db_b = b.open().unwrap();
        let orig_body: String = db_b
            .query_row("SELECT body FROM item WHERE id = ?1", [&id1], |r| r.get(0))
            .unwrap();
        assert!(orig_body.contains("A端新想法"));
        let copy_count: i64 = db_b
            .query_row(
                "SELECT COUNT(*) FROM item WHERE id != ?1 AND body LIKE '%B端新想法%' AND body LIKE '%冲突副本%'",
                [&id1],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(copy_count, 1, "conflict copy preserving B's content must exist");
        drop(db_b);

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn tag_rename_delta_preserves_item_tag_relations_and_handles_name_collision() {
        let (dir, a, b, cfg, id1) = paired_libraries();
        let id2 = {
            let mut db_a = a.open().unwrap();
            let second = crate::capture(
                &mut db_a,
                "manual",
                serde_json::json!({ "request_id": "pair-2", "title": "第二条", "content": "内容2" }),
            )
            .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned();
            db_a.execute("INSERT INTO tag(id, name) VALUES('t-rename', 'OldTag')", [])
                .unwrap();
            db_a.execute("INSERT INTO item_tag(item_id, tag_id) VALUES(?1, 't-rename')", [&id1])
                .unwrap();
            db_a.execute("INSERT INTO item_tag(item_id, tag_id) VALUES(?1, 't-rename')", [&second])
                .unwrap();
            second
        };
        assert!(matches!(run_backup(&a, &cfg, true, None).unwrap(), BackupOutcome::Saved(_)));
        pull_latest(&b, &cfg).unwrap();

        // A renames the tag without touching item_tag rows -> must NOT cascade-delete item_tag on B!
        a.open()
            .unwrap()
            .execute("UPDATE tag SET name = 'RenamedTag' WHERE id = 't-rename'", [])
            .unwrap();
        let BackupOutcome::Saved(delta_res) = run_backup(&a, &cfg, true, None).unwrap() else {
            panic!("expected delta backup");
        };
        assert!(delta_res.incremental);

        let pulled = pull_latest(&b, &cfg).unwrap();
        assert!(pulled.incremental);

        let db_b = b.open().unwrap();
        let tag_name: String = db_b
            .query_row("SELECT name FROM tag WHERE id = 't-rename'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tag_name, "RenamedTag");
        let linked_count: i64 = db_b
            .query_row(
                "SELECT COUNT(*) FROM item_tag WHERE tag_id = 't-rename'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(linked_count, 2, "renaming tag must preserve all item_tag links");
        drop(db_b);

        // Collision case: B creates local tag 't-local-dup' named 'Unified', while A renames 't-rename' to 'Unified'.
        b.open()
            .unwrap()
            .execute("INSERT INTO tag(id, name) VALUES('t-local-dup', 'unified')", [])
            .unwrap();
        a.open()
            .unwrap()
            .execute("UPDATE tag SET name = 'Unified' WHERE id = 't-rename'", [])
            .unwrap();
        run_backup(&a, &cfg, true, None).unwrap();
        let merged = apply_merge_with_resolutions(&b, &cfg, None, HashMap::new(), true).unwrap();
        assert!(merged.pushed);

        let db_b = b.open().unwrap();
        let unified_links: i64 = db_b
            .query_row(
                "SELECT COUNT(*) FROM item_tag it JOIN tag t ON t.id = it.tag_id
                 WHERE t.name = 'Unified' COLLATE NOCASE AND it.item_id IN (?1, ?2)",
                params![&id1, &id2],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(unified_links, 2, "colliding tag rename must migrate item_tag links");
        drop(db_b);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn call_history_syncs_incrementally_and_survives_compacted_pull_and_merge() {
        let (dir, a, b, cfg, id) = paired_libraries();
        {
            let db_a = a.open().unwrap();
            db_a.execute(
                "INSERT INTO call_history(item_id, uses, last_used) VALUES(?1, 3, 1700000100)",
                [&id],
            )
            .unwrap();
        }
        let BackupOutcome::Saved(r1) = run_backup(&a, &cfg, true, None).unwrap() else {
            panic!()
        };
        assert!(r1.incremental);

        let pulled = pull_latest(&b, &cfg).unwrap();
        assert!(pulled.incremental);
        assert_eq!(pulled.summary.other.get("调用记录").copied(), Some(1));
        {
            let db_b = b.open().unwrap();
            let (uses, last_used): (i64, i64) = db_b
                .query_row(
                    "SELECT uses, last_used FROM call_history WHERE item_id = ?1",
                    [&id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!((uses, last_used), (3, 1700000100));
        }

        // A bumps usage and forces a full compacted snapshot; B pulls via full-table replacement fallback.
        {
            let db_a = a.open().unwrap();
            db_a.execute(
                "UPDATE call_history SET uses = 7, last_used = 1700000500 WHERE item_id = ?1",
                [&id],
            )
            .unwrap();
        }
        run_backup_ex(&a, &cfg, true, None, true).unwrap();
        let pulled_full = pull_latest(&b, &cfg).unwrap();
        assert!(!pulled_full.incremental);
        {
            let db_b = b.open().unwrap();
            let (uses, last_used): (i64, i64) = db_b
                .query_row(
                    "SELECT uses, last_used FROM call_history WHERE item_id = ?1",
                    [&id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!((uses, last_used), (7, 1700000500));
        }

        // Usage telemetry alone on B while A edits note text must merge with 0 conflicts!
        {
            let db_a = a.open().unwrap();
            db_a.execute(
                "UPDATE item SET body = json_set(body, '$.content', 'A更新正文'), updated_at = '2026-12-24T10:00:00Z', revision = revision + 1 WHERE id = ?1",
                [&id],
            )
            .unwrap();
            let db_b = b.open().unwrap();
            db_b.execute(
                "UPDATE call_history SET uses = 12, last_used = 1700000900 WHERE item_id = ?1",
                [&id],
            )
            .unwrap();
        }
        run_backup(&a, &cfg, true, None).unwrap();
        let plan = analyze_merge(&b, &cfg, None).unwrap();
        assert_eq!(plan.conflicts.len(), 0, "call_history telemetry must not trigger content conflict");
        let merged = apply_reviewed_merge(
            &b,
            &cfg,
            None,
            HashMap::new(),
            true,
            Some((&plan.target_id, plan.local_rev)),
        )
        .unwrap();
        assert_eq!(merged.conflict_copies, 0);
        assert!(merged.pushed);
        pull_latest(&a, &cfg).unwrap();
        let (a_uses, _): (i64, i64) = a
            .open()
            .unwrap()
            .query_row(
                "SELECT uses, last_used FROM call_history WHERE item_id = ?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(a_uses, 12);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pending_commit_reconciles_after_interrupted_manifest_response_without_self_conflict() {
        let (dir, a, _, cfg, id) = paired_libraries();
        let base_head = list_snapshots(&cfg).unwrap().snapshots[0].id.clone();

        // Push a delta normally first, then rewind local _backup_state to simulate a crash
        // immediately after remote manifest PUT succeeded but before local DB finalized!
        a.open()
            .unwrap()
            .execute("INSERT INTO tag(id, name) VALUES('t-crash', 'CrashSafe')", [])
            .unwrap();
        let BackupOutcome::Saved(pushed) = run_backup(&a, &cfg, true, None).unwrap() else {
            panic!()
        };
        let committed_delta_id = pushed.snapshot.id;

        {
            let db_a = a.open().unwrap();
            let rev: i64 = db_a
                .query_row("SELECT rev FROM _backup_state", [], |r| r.get(0))
                .unwrap();
            db_a.execute(
                "INSERT OR REPLACE INTO _sync_changelog(tbl, pk, op, owner) VALUES('tag', 't-crash', 'upsert', NULL)",
                [],
            )
            .unwrap();
            let crashed_seq: i64 = db_a
                .query_row("SELECT MAX(seq) FROM _sync_changelog", [], |r| r.get(0))
                .unwrap();
            // Also simulate a post-crash edit (`seq > pending_seq`) before network recovered!
            db_a.execute(
                "UPDATE item SET body = json_set(body, '$.note', '崩溃后新笔记'), revision = revision + 1 WHERE id = ?1",
                [&id],
            )
            .unwrap();
            // Rewind head to base_head while keeping pending_head = committed_delta_id
            db_a.execute(
                "UPDATE _backup_state SET head = ?1, saved = 0, pending_head = ?2, pending_rev = ?3, pending_seq = ?4",
                params![&base_head, &committed_delta_id, rev, crashed_seq],
            )
            .unwrap();
        }

        // Next backup must reconcile `committed_delta_id` without false Conflict and push ONLY the post-crash edit as delta #2!
        let outcome = run_backup(&a, &cfg, false, None).unwrap();
        let BackupOutcome::Saved(next_delta) = outcome else {
            panic!("expected clean incremental push after pending commit reconciliation");
        };
        assert!(next_delta.incremental);
        assert_eq!(next_delta.change_count, 1);
        assert_eq!(next_delta.delta_count, 2);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn s3_conditional_get_304_reuses_cached_manifest_and_preserves_if_match() {
        use std::io::{BufRead, BufReader};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = BackupConfig {
            backend: "s3".into(),
            s3_endpoint: format!("http://{}", listener.local_addr().unwrap()),
            s3_bucket: "cache-test".into(),
            s3_prefix: "p1".into(),
            s3_access_key: "ak".into(),
            s3_secret_key: "sk".into(),
            s3_path_style: true,
            ..Default::default()
        };
        let fp = remote_fingerprint(&cfg);
        invalidate_manifest_cache(&fp);

        let manifest_json = r#"{"version":2,"library_id":"lib-1","encrypted":false,"updated_at":"2026-12-24T00:00:00Z","latest_id":"s1","base_snapshot_id":"s1","snapshots":[{"id":"s1","key":"snapshots/s1.db.gz","created_at":"2026-12-24T00:00:00Z","device":"PC"}]}"#;
        let body_len = manifest_json.len();
        let server_body = manifest_json.to_owned();

        let server = std::thread::spawn(move || {
            let steps = [
                (
                    "GET",
                    "",
                    format!("200 OK\r\nETag: \"etag-v1\"\r\nContent-Length: {body_len}\r\n\r\n{server_body}"),
                ),
                (
                    "GET",
                    "if-none-match: \"etag-v1\"",
                    "304 Not Modified\r\nETag: \"etag-v1\"\r\nContent-Length: 0\r\n\r\n".to_owned(),
                ),
                (
                    "PUT",
                    "if-match: \"etag-v1\"",
                    "200 OK\r\nETag: \"etag-v2\"\r\nContent-Length: 0\r\n\r\n".to_owned(),
                ),
            ];
            for (method, expected_hdr, resp) in steps {
                let (mut socket, _) = listener.accept().unwrap();
                socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut reader = BufReader::new(&socket);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert!(line.starts_with(method) && line.contains("/manifest.json "));
                let mut headers = String::new();
                let mut content_len = 0usize;
                loop {
                    line.clear();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    let lower = line.to_ascii_lowercase();
                    if let Some(rest) = lower.strip_prefix("content-length:") {
                        content_len = rest.trim().parse().unwrap_or(0);
                    }
                    headers.push_str(&lower);
                }
                if !expected_hdr.is_empty() {
                    assert!(
                        headers.contains(expected_hdr),
                        "missing header `{expected_hdr}` in:\n{headers}"
                    );
                }
                if content_len > 0 {
                    let mut drain = vec![0u8; content_len];
                    reader.read_exact(&mut drain).unwrap();
                }
                let wire = resp.replacen("\r\n", "\r\nConnection: close\r\n", 1);
                write!(socket, "HTTP/1.1 {wire}").unwrap();
            }
        });

        let s1 = S3Storage::new(&cfg).unwrap();
        let m1 = load_manifest_cached(&s1, &fp).unwrap().unwrap();
        assert_eq!(m1.latest_id.as_deref(), Some("s1"));

        // Second storage instance gets 304 Not Modified (0 bytes body!) and still arms If-Match for PUT!
        let s2 = S3Storage::new(&cfg).unwrap();
        let m2 = load_manifest_cached(&s2, &fp).unwrap().unwrap();
        assert_eq!(m2.latest_id.as_deref(), Some("s1"));
        s2.put(MANIFEST_KEY, b"{}").unwrap();
        assert_eq!(s2.last_manifest_tag().as_deref(), Some("\"etag-v2\""));

        invalidate_manifest_cache(&fp);
        server.join().unwrap();
    }

    #[test]
    fn changelog_coalesces_repeated_edits_and_rotates_safety_backups() {
        let (dir, a, _, _cfg, id) = paired_libraries();
        let db = a.open().unwrap();
        for i in 0..20 {
            db.execute(
                "UPDATE item SET body = json_set(body, '$.note', ?2), revision = revision + 1 WHERE id = ?1",
                params![&id, format!("edit-{i}")],
            )
            .unwrap();
        }
        let row_count: i64 = db
            .query_row("SELECT COUNT(*) FROM _sync_changelog", [], |r| r.get(0))
            .unwrap();
        assert_eq!(row_count, 1, "repeated edits to the same item must coalesce in _sync_changelog");
        drop(db);

        let db_path = a.path.join("items.db");
        for _ in 0..(MAX_SAFETY_BACKUPS + 3) {
            assert!(create_safety_backup(&a.path, &db_path, "测试").unwrap().is_some());
        }
        let safety_files = fs::read_dir(&a.path)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.starts_with("items.before-restore-") && n.ends_with(".db")
            })
            .count();
        assert_eq!(safety_files, MAX_SAFETY_BACKUPS);

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn empty_library_pull_probe_reconcile_tag_swap_and_local_asset_paths() {
        let dir = std::env::temp_dir().join(format!("shinian-audit-{}", uuid()));
        let a = make_test_settings(&dir.join("a"));
        let mut fresh_b = make_test_settings(&dir.join("b"));
        let cfg = BackupConfig {
            enabled: true,
            backend: "local".into(),
            local_dir: dir.join("cloud").to_string_lossy().into_owned(),
            interval_min: 5,
            keep: 3,
            ..Default::default()
        };

        // 1. Attach a local markdown file on A (creates machine-local `asset_source_path`)
        let local_md = dir.join("local-secret-path.md");
        fs::write(&local_md, "# 标题\n\n本地原件内容").unwrap();
        let (id1, id2, asset_id) = {
            let mut db_a = a.open().unwrap();
            let attached = crate::archive::attach(&db_a, None, &local_md).unwrap();
            let i1 = attached.as_str().unwrap().to_owned();
            let aid: String = db_a
                .query_row("SELECT id FROM asset WHERE item_id = ?1", [&i1], |r| r.get(0))
                .unwrap();
            assert_eq!(
                crate::archive::asset_source(&db_a, &aid).unwrap().as_deref(),
                Some(local_md.as_path())
            );
            let i2 = crate::capture(
                &mut db_a,
                "manual",
                serde_json::json!({ "request_id": "swap-2", "title": "记录2", "content": "内容2" }),
            )
            .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned();
            db_a.execute("INSERT INTO tag(id, name) VALUES('t-a', 'Alpha'), ('t-b', 'Beta')", [])
                .unwrap();
            db_a.execute("INSERT INTO item_tag(item_id, tag_id) VALUES(?1, 't-a')", [&i1])
                .unwrap();
            db_a.execute("INSERT INTO item_tag(item_id, tag_id) VALUES(?1, 't-b')", [&i2])
                .unwrap();
            (i1, i2, aid)
        };
        assert!(matches!(run_backup(&a, &cfg, true, None).unwrap(), BackupOutcome::Saved(_)));

        // 2. Brand-new empty library `fresh_b` must report RemoteAhead (NOT Conflict!)
        //    and `pull_latest` must succeed without false "本地存在未同步的修改" error!
        assert!(matches!(
            run_backup(&fresh_b, &cfg, false, None).unwrap(),
            BackupOutcome::RemoteAhead(_, _)
        ));
        let initial_pull = pull_latest(&fresh_b, &cfg).unwrap();
        assert!(!initial_pull.incremental);
        fresh_b.library_id = initial_pull.library_id;
        {
            let db_b = fresh_b.open().unwrap();
            // Device A's local filesystem path must NOT leak to Device B via cloud snapshot!
            assert!(crate::archive::asset_source(&db_b, &asset_id).unwrap().is_none());
        }

        // 3. Swap two tag names in a SINGLE delta batch (`t-a: Alpha -> Beta`, `t-b: Beta -> Alpha`)
        {
            let db_a = a.open().unwrap();
            db_a.execute("UPDATE tag SET name = '__tmp__' WHERE id = 't-a'", []).unwrap();
            db_a.execute("UPDATE tag SET name = 'Alpha' WHERE id = 't-b'", []).unwrap();
            db_a.execute("UPDATE tag SET name = 'Beta' WHERE id = 't-a'", []).unwrap();
        }
        let BackupOutcome::Saved(swap_delta) = run_backup(&a, &cfg, true, None).unwrap() else {
            panic!("expected delta push for tag swap");
        };
        assert!(swap_delta.incremental);

        // Simulate interrupted response before local finalize -> `probe_remote` must reconcile `pending_head`!
        {
            let db_a = a.open().unwrap();
            let rev: i64 = db_a.query_row("SELECT rev FROM _backup_state", [], |r| r.get(0)).unwrap();
            db_a.execute(
                "INSERT INTO _sync_changelog(tbl, pk, op, owner) VALUES('tag', 't-a', 'upsert', NULL)",
                [],
            )
            .unwrap();
            let seq: i64 = db_a.query_row("SELECT MAX(seq) FROM _sync_changelog", [], |r| r.get(0)).unwrap();
            db_a.execute(
                "UPDATE _backup_state SET head = ?1, saved = 0, pending_head = ?2, pending_rev = ?3, pending_seq = ?4",
                params![&initial_pull.head_id, &swap_delta.snapshot.id, rev, seq],
            )
            .unwrap();
        }
        let (dirty_after_probe, _, reconciled_head, _, probe_out) = probe_remote(&a, &cfg).unwrap();
        assert!(!dirty_after_probe);
        assert_eq!(reconciled_head, swap_delta.snapshot.id);
        assert!(matches!(probe_out, BackupOutcome::Unchanged));

        // B pulls tag swap delta -> both tags and their distinct item_tag associations must be preserved!
        let swap_pull = pull_latest(&fresh_b, &cfg).unwrap();
        assert!(swap_pull.incremental);
        {
            let db_b = fresh_b.open().unwrap();
            let tag_of_1: String = db_b
                .query_row(
                    "SELECT t.name FROM item_tag it JOIN tag t ON t.id = it.tag_id WHERE it.item_id = ?1",
                    [&id1],
                    |r| r.get(0),
                )
                .unwrap();
            let tag_of_2: String = db_b
                .query_row(
                    "SELECT t.name FROM item_tag it JOIN tag t ON t.id = it.tag_id WHERE it.item_id = ?1",
                    [&id2],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(tag_of_1, "Beta");
            assert_eq!(tag_of_2, "Alpha");
        }

        // 4. B forces a compacted full snapshot; A pulls via compacted table-replacement fallback ->
        //    A's local `asset_source_path` must STILL survive intact!
        fresh_b
            .open()
            .unwrap()
            .execute("INSERT INTO tag(id, name) VALUES('t-c', 'Gamma')", [])
            .unwrap();
        run_backup_ex(&fresh_b, &cfg, true, None, true).unwrap();
        let compacted_pull = pull_latest(&a, &cfg).unwrap();
        assert!(!compacted_pull.incremental);
        {
            let db_a = a.open().unwrap();
            assert_eq!(
                crate::archive::asset_source(&db_a, &asset_id).unwrap().as_deref(),
                Some(local_md.as_path()),
                "local asset_source_path must survive compacted pull fallback"
            );
        }

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn manifest_pending_change_count_covers_incremental_and_fallback_paths() {
        let m = Manifest {
            version: 2,
            base_snapshot_id: Some("snap-1".into()),
            snapshots: vec![SnapshotMeta {
                id: "snap-1".into(),
                item_count: 10,
                ..Default::default()
            }],
            deltas: vec![
                DeltaMeta { id: "d-1".into(), change_count: 2, ..Default::default() },
                DeltaMeta { id: "d-2".into(), change_count: 5, ..Default::default() },
            ],
            ..Default::default()
        };
        assert_eq!(m.pending_change_count("d-2"), 0);
        assert_eq!(m.pending_change_count("d-1"), 5);
        assert_eq!(m.pending_change_count("snap-1"), 7);
        assert_eq!(m.pending_change_count(""), 17);
        assert_eq!(m.pending_change_count("other-base"), 7);

        let legacy = Manifest {
            version: 2,
            base_snapshot_id: Some("snap-1".into()),
            snapshots: vec![SnapshotMeta { id: "snap-1".into(), ..Default::default() }],
            deltas: vec![
                DeltaMeta { id: "d-1".into(), change_count: 0, ..Default::default() },
                DeltaMeta { id: "d-2".into(), change_count: 0, ..Default::default() },
            ],
            ..Default::default()
        };
        assert_eq!(legacy.pending_change_count("snap-1"), 2);
    }
}
