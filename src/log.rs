use chrono::{SecondsFormat, Utc};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[cfg(not(test))]
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_BACKUPS: usize = 3;
static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn log_dir() -> PathBuf {
    if env::var_os("LOCALAPPDATA").is_some()
        || env::var_os("SHINIAN_HOME").is_some()
        || cfg!(target_vendor = "apple")
    {
        crate::library::home_dir().join("logs")
    } else {
        env::temp_dir().join("shinian").join("logs")
    }
}

pub fn log_path() -> PathBuf {
    log_dir().join("shinian.log")
}

fn rotated_path(base: &Path, index: usize) -> PathBuf {
    let name = base
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("shinian.log");
    base.with_file_name(format!("{name}.{index}"))
}

fn rotate_if_needed(path: &Path, max_bytes: u64) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() < max_bytes {
        return;
    }
    for i in (1..=MAX_BACKUPS).rev() {
        let dst = rotated_path(path, i);
        let _ = fs::remove_file(&dst);
        if i > 1 {
            let src = rotated_path(path, i - 1);
            if src.exists() {
                let _ = fs::rename(&src, &dst);
            }
        }
    }
    let _ = fs::rename(path, rotated_path(path, 1));
}

fn write_line_to(path: &Path, max_bytes: u64, level: &str, target: &str, msg: &str) {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    rotate_if_needed(path, max_bytes);
    let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) else {
        return;
    };
    let ts = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let sanitized = msg.replace('\r', " ").replace('\n', " | ");
    let _ = writeln!(file, "{ts} [{level}] [{target}] {sanitized}");
}

pub fn info(target: &str, msg: &str) {
    #[cfg(not(test))]
    write_line_to(&log_path(), MAX_BYTES, "INFO", target, msg);
    #[cfg(test)]
    let _ = (target, msg);
}

pub fn warn(target: &str, msg: &str) {
    #[cfg(not(test))]
    write_line_to(&log_path(), MAX_BYTES, "WARN", target, msg);
    #[cfg(test)]
    let _ = (target, msg);
}

pub fn error(target: &str, msg: &str) {
    #[cfg(not(test))]
    write_line_to(&log_path(), MAX_BYTES, "ERROR", target, msg);
    #[cfg(test)]
    let _ = (target, msg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_log_writes_and_rotates() {
        let dir = env::temp_dir().join(format!("shinian-log-test-{}", crate::uuid()));
        let file = dir.join("shinian.log");
        write_line_to(&file, 32, "ERROR", "db", "line1\nwith-newline");
        let content = fs::read_to_string(&file).unwrap();
        assert!(content.contains("[ERROR] [db] line1 | with-newline"));

        // Exceed 32 bytes to trigger rotation.
        write_line_to(&file, 32, "WARN", "search", "second-entry-after-rotate");
        assert!(rotated_path(&file, 1).exists());
        let latest = fs::read_to_string(&file).unwrap();
        assert!(latest.contains("second-entry-after-rotate"));

        let _ = fs::remove_dir_all(&dir);
    }
}
