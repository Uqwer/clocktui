use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_temp_path(target: &Path) -> PathBuf {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut name = target
        .file_name()
        .map(|s| s.to_os_string())
        .unwrap_or_else(|| "file".into());
    name.push(format!(".{}.{}.{}.tmp", std::process::id(), nanos, seq));
    target.with_file_name(name)
}

/// Atomically write `data` to `path` via a freshly created temp file in the same directory + rename.
///
/// - Never follows a symlink at `path`: `rename` replaces the symlink itself with a new regular file.
/// - Never truncates or partially overwrites `path` if writing fails midway.
pub fn atomic_write(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = unique_temp_path(path);
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicU64, Ordering};

    static DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    fn test_dir(tag: &str) -> PathBuf {
        let n = DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "clocktui-fsutil-{}-{}-{}",
            tag,
            std::process::id(),
            n
        ))
    }

    #[test]
    fn atomic_write_replaces_symlink_without_touching_target() {
        let dir = test_dir("symlink");
        fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.txt");
        let link = dir.join("config.toml");
        fs::write(&victim, b"IMPORTANT DATA").unwrap();
        symlink(&victim, &link).unwrap();

        atomic_write(&link, b"ui_mode = \"simple\"\n").unwrap();

        assert_eq!(fs::read_to_string(&victim).unwrap(), "IMPORTANT DATA");
        assert!(!fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&link).unwrap(), "ui_mode = \"simple\"\n");
        let _ = fs::remove_dir_all(dir);
    }
}
