use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::cli::CliOverrides;
use crate::fsutil::atomic_write;
use crate::state::UiMode;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub ui_mode: UiMode,
    pub hour_12: bool,
    pub fullscreen: bool,
    pub clock_only: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            ui_mode: UiMode::Immersive,
            hour_12: false,
            fullscreen: false,
            clock_only: false,
        }
    }
}

impl Config {
    pub fn load_from(path: &Path) -> Self {
        Self::load_with_status(path).0
    }

    /// Returns `(config, syntax_invalid)` so callers can warn instead of silently ignoring typos.
    pub fn load_with_status(path: &Path) -> (Self, bool) {
        match fs::read_to_string(path) {
            Ok(text) => match toml::from_str(&text) {
                Ok(cfg) => (cfg, false),
                Err(_) => (Self::default(), true),
            },
            Err(_) => (Self::default(), false),
        }
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        let text = toml::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        atomic_write(path, text.as_bytes())
    }

    pub fn apply_overrides(&mut self, overrides: &CliOverrides) {
        if let Some(mode) = overrides.ui_mode {
            self.ui_mode = mode;
        }
        if overrides.fullscreen {
            self.fullscreen = true;
        }
        if overrides.clock_only {
            self.clock_only = true;
        }
    }
}

#[cfg(unix)]
fn current_euid() -> u32 {
    // SAFETY: geteuid() has no preconditions, never fails, and touches no memory.
    unsafe { libc::geteuid() }
}

#[cfg(not(unix))]
fn current_euid() -> u32 {
    0
}

#[cfg(unix)]
fn dir_is_owned_by(meta: &fs::Metadata, uid: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    meta.uid() == uid
}

#[cfg(not(unix))]
fn dir_is_owned_by(_meta: &fs::Metadata, _uid: u32) -> bool {
    true
}

#[cfg(unix)]
fn set_mode_0700(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(dir)?.permissions();
    perms.set_mode(0o700);
    fs::set_permissions(dir, perms)
}

#[cfg(not(unix))]
fn set_mode_0700(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn mode_is_private(dir: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(dir)
        .map(|m| m.permissions().mode() & 0o077 == 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn mode_is_private(_dir: &Path) -> bool {
    true
}

fn create_private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700).create(dir)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(dir)
    }
}

/// Verify (or create) a real, non-symlink directory owned by `uid` with mode 0700.
/// Never follows a pre-existing symlink and never writes into a directory owned by another user.
fn ensure_private_dir(dir: &Path, uid: u32) -> io::Result<()> {
    for _attempt in 0..2 {
        match fs::symlink_metadata(dir) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        format!("refusing non-directory or symlink path {}", dir.display()),
                    ));
                }
                if !dir_is_owned_by(&meta, uid) {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        format!(
                            "refusing directory not owned by current uid: {}",
                            dir.display()
                        ),
                    ));
                }
                set_mode_0700(dir)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => match create_private_dir(dir) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            },
            Err(e) => return Err(e),
        }

        // Re-verify after creation/chmod: still not a symlink, owned by uid, private mode.
        let verify = fs::symlink_metadata(dir)?;
        if verify.file_type().is_symlink()
            || !verify.is_dir()
            || !dir_is_owned_by(&verify, uid)
            || !mode_is_private(dir)
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("directory failed privacy verification: {}", dir.display()),
            ));
        }
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "directory creation raced repeatedly",
    ))
}

fn private_base_dir_in(base_temp: &Path, uid: u32) -> PathBuf {
    base_temp.join(format!("clocktui-uid-{uid}"))
}

fn fallback_private_base() -> PathBuf {
    private_base_dir_in(&env::temp_dir(), current_euid())
}

fn resolve_base_dir(
    xdg: Option<PathBuf>,
    home: Option<PathBuf>,
    fallback: impl FnOnce() -> PathBuf,
) -> PathBuf {
    if let Some(dir) = xdg.filter(|p| p.is_absolute()) {
        return dir;
    }
    if let Some(home) = home.filter(|p| p.is_absolute()) {
        return home.join(".config");
    }
    fallback()
}

fn cache_base_dir() -> PathBuf {
    if let Some(dir) = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return dir;
    }
    if let Some(home) = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return home.join(".cache");
    }
    fallback_private_base()
}

/// Ensure parent directory of `path` exists safely (0700 non-symlink verification for temp fallback).
fn ensure_app_parent_dir(base_dir: &Path, app_dir: &Path, is_fallback: bool) -> io::Result<()> {
    if is_fallback {
        let uid = current_euid();
        ensure_private_dir(base_dir, uid)?;
        ensure_private_dir(app_dir, uid)?;
        Ok(())
    } else {
        fs::create_dir_all(app_dir)
    }
}

pub fn config_path() -> PathBuf {
    let base = resolve_base_dir(
        env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        env::var_os("HOME").map(PathBuf::from),
        fallback_private_base,
    );
    base.join("clocktui").join("config.toml")
}

fn using_fallback_config_dir() -> bool {
    let xdg_ok = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .is_some_and(|p| p.is_absolute());
    let home_ok = env::var_os("HOME")
        .map(PathBuf::from)
        .is_some_and(|p| p.is_absolute());
    !xdg_ok && !home_ok
}

/// Save app config to its real config path with secure parent dir handling on temp fallback.
pub fn save_app_config(cfg: &Config) -> io::Result<()> {
    let path = config_path();
    let app_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let base = app_dir.parent().unwrap_or(app_dir);
    ensure_app_parent_dir(base, app_dir, using_fallback_config_dir())?;
    cfg.save_to(&path)
}

fn using_fallback_cache_dir() -> bool {
    let xdg_ok = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .is_some_and(|p| p.is_absolute());
    let home_ok = env::var_os("HOME")
        .map(PathBuf::from)
        .is_some_and(|p| p.is_absolute());
    !xdg_ok && !home_ok
}

pub fn verified_cache_dir() -> io::Result<PathBuf> {
    let base = cache_base_dir();
    let app_dir = base.join("clocktui");
    ensure_app_parent_dir(&base, &app_dir, using_fallback_cache_dir())?;
    Ok(app_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::sync::atomic::{AtomicU64, Ordering};

    static DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    fn test_dir(tag: &str) -> PathBuf {
        let n = DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        env::temp_dir().join(format!("clocktui-cfg-{}-{}-{}", tag, std::process::id(), n))
    }

    #[test]
    fn roundtrip_toml() {
        let path = test_dir("roundtrip").join("config.toml");
        let cfg = Config {
            ui_mode: UiMode::Simple,
            hour_12: true,
            fullscreen: false,
            clock_only: true,
        };
        cfg.save_to(&path).unwrap();
        assert_eq!(Config::load_from(&path), cfg);
        if let Some(p) = path.parent() {
            let _ = fs::remove_dir_all(p);
        }
    }

    #[test]
    fn malformed_config_reported_and_defaults_returned() {
        let dir = test_dir("bad");
        let path = dir.join("config.toml");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, "ui_mode = [not valid").unwrap();
        let (cfg, invalid) = Config::load_with_status(&path);
        assert!(invalid);
        assert_eq!(cfg, Config::default());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cli_overrides_take_precedence() {
        let mut cfg = Config {
            ui_mode: UiMode::Simple,
            hour_12: false,
            fullscreen: false,
            clock_only: false,
        };
        cfg.apply_overrides(&CliOverrides {
            ui_mode: Some(UiMode::Immersive),
            fullscreen: true,
            clock_only: false,
            test_sound: false,
            version: false,
            help: false,
        });
        assert_eq!(cfg.ui_mode, UiMode::Immersive);
        assert!(cfg.fullscreen);
    }

    #[test]
    fn relative_home_and_relative_xdg_ignored() {
        let p = resolve_base_dir(
            Some(PathBuf::from("rel-xdg")),
            Some(PathBuf::from("rel-home")),
            || PathBuf::from("/private-fallback"),
        );
        assert_eq!(p, PathBuf::from("/private-fallback"));
    }

    #[test]
    fn config_symlink_does_not_overwrite_victim() {
        let dir = test_dir("cfglink");
        fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.toml");
        let cfg_path = dir.join("config.toml");
        fs::write(&victim, "do not touch").unwrap();
        symlink(&victim, &cfg_path).unwrap();

        Config {
            ui_mode: UiMode::Simple,
            ..Config::default()
        }
        .save_to(&cfg_path)
        .unwrap();

        assert_eq!(fs::read_to_string(&victim).unwrap(), "do not touch");
        assert_eq!(Config::load_from(&cfg_path).ui_mode, UiMode::Simple);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn private_base_dir_creates_0700_and_rejects_planted_symlinks() {
        let uid = current_euid();
        // 1) Legitimate path: base + inner clocktui created private 0700.
        let tmp1 = test_dir("priv-ok");
        fs::create_dir_all(&tmp1).unwrap();
        let base1 = private_base_dir_in(&tmp1, uid);
        ensure_app_parent_dir(&base1, &base1.join("clocktui"), true).unwrap();
        assert!(mode_is_private(&base1));
        assert!(mode_is_private(&base1.join("clocktui")));

        // 2) Planted symlink at base -> rejected, nothing written through symlink.
        let tmp2 = test_dir("priv-sym-base");
        fs::create_dir_all(&tmp2).unwrap();
        let attacker_dir = tmp2.join("attacker_chosen");
        fs::create_dir_all(&attacker_dir).unwrap();
        let base2 = private_base_dir_in(&tmp2, uid);
        symlink(&attacker_dir, &base2).unwrap();
        assert!(ensure_app_parent_dir(&base2, &base2.join("clocktui"), true).is_err());
        assert!(
            !attacker_dir.join("clocktui").exists(),
            "must not write through symlinked base"
        );

        // 3) Planted symlink at inner `clocktui` subdir -> rejected, nothing written inside target.
        let tmp3 = test_dir("priv-sym-sub");
        fs::create_dir_all(&tmp3).unwrap();
        let base3 = private_base_dir_in(&tmp3, uid);
        ensure_private_dir(&base3, uid).unwrap();
        let sub_redir = tmp3.join("sub_redir");
        fs::create_dir_all(&sub_redir).unwrap();
        symlink(&sub_redir, base3.join("clocktui")).unwrap();
        assert!(ensure_app_parent_dir(&base3, &base3.join("clocktui"), true).is_err());
        assert_eq!(fs::read_dir(&sub_redir).unwrap().count(), 0);

        let _ = fs::remove_dir_all(tmp1);
        let _ = fs::remove_dir_all(tmp2);
        let _ = fs::remove_dir_all(tmp3);
    }
}
