use std::ffi::CString;
use std::fs::{self, Metadata};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    AnyFile,
    RotatedLogs,
    PackageFiles,
    CrashFiles,
    OwnedByUser,
    SnapCache,
}

#[derive(Clone, Debug)]
struct Zone {
    root: PathBuf,
    rule: Rule,
    prunable: bool,
}

#[derive(Clone, Debug)]
pub struct SafetyGuard {
    zones: Vec<Zone>,
    protected: Vec<PathBuf>,
    uid: u32,
}

const SYSTEM_PROTECTED: [&str; 19] = [
    "/bin",
    "/boot",
    "/dev",
    "/efi",
    "/etc",
    "/lib",
    "/lib32",
    "/lib64",
    "/opt",
    "/proc",
    "/root",
    "/run",
    "/sbin",
    "/snap",
    "/srv",
    "/sys",
    "/usr",
    "/var/lib/dpkg",
    "/var/lib/apt",
];

const HOME_PROTECTED: [&str; 18] = [
    ".local/share/Trash",
    ".local/share/keyrings",
    ".ssh",
    ".gnupg",
    ".pki",
    ".config",
    ".mozilla",
    ".thunderbird",
    "Desktop",
    "Documents",
    "Downloads",
    "Music",
    "Pictures",
    "Public",
    "Templates",
    "Videos",
    ".local/share/saphira-dustoff",
    ".cache/saphira-dustoff",
];

impl SafetyGuard {
    pub fn for_user(home: &Path, uid: u32) -> Self {
        let mut guard = Self::for_system();
        guard.uid = uid;
        let user_zones = [
            (".cache", Rule::AnyFile, true),
            (".thumbnails", Rule::AnyFile, true),
            (".npm/_cacache", Rule::AnyFile, true),
            (".cargo/registry/cache", Rule::AnyFile, true),
            ("snap", Rule::SnapCache, true),
            (".local/share/xorg", Rule::RotatedLogs, false),
            (".xsession-errors.old", Rule::AnyFile, false),
        ];
        for (rel, rule, prunable) in user_zones {
            guard.zones.push(Zone {
                root: home.join(rel),
                rule,
                prunable,
            });
        }
        for root in ["/tmp", "/var/tmp"] {
            guard.zones.push(Zone {
                root: PathBuf::from(root),
                rule: Rule::OwnedByUser,
                prunable: false,
            });
        }
        for rel in HOME_PROTECTED {
            guard.protected.push(home.join(rel));
        }
        guard
    }

    pub fn for_system() -> Self {
        let zones = vec![
            Zone {
                root: PathBuf::from("/var/crash"),
                rule: Rule::CrashFiles,
                prunable: false,
            },
            Zone {
                root: PathBuf::from("/var/lib/systemd/coredump"),
                rule: Rule::AnyFile,
                prunable: false,
            },
            Zone {
                root: PathBuf::from("/var/log"),
                rule: Rule::RotatedLogs,
                prunable: false,
            },
            Zone {
                root: PathBuf::from("/var/cache/apt/archives"),
                rule: Rule::PackageFiles,
                prunable: false,
            },
        ];
        Self {
            zones,
            protected: SYSTEM_PROTECTED.iter().map(PathBuf::from).collect(),
            uid: 0,
        }
    }

    pub fn check(&self, path: &Path, meta: &Metadata) -> Result<(), &'static str> {
        if !path.is_absolute() {
            return Err("Path is not absolute");
        }
        if path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        {
            return Err("Path is not normalized");
        }
        if path == Path::new("/") {
            return Err("Protected location");
        }
        if path.components().any(|c| match c {
            Component::Normal(name) => name.as_bytes().starts_with(b".Trash"),
            _ => false,
        }) {
            return Err("Trash is never touched");
        }
        if self.protected.iter().any(|p| path.starts_with(p)) {
            return Err("Protected location");
        }
        let kind = meta.file_type();
        if !(kind.is_file() || kind.is_symlink()) {
            return Err("Not a regular file");
        }
        let Some(zone) = self.zone_for(path) else {
            return Err("Outside of cleanable areas");
        };
        self.verify_real_location(path, zone)?;
        let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        match zone.rule {
            Rule::AnyFile => Ok(()),
            Rule::RotatedLogs => {
                if is_rotated_log(&name) || is_archived_journal(&name) {
                    Ok(())
                } else {
                    Err("Active log files are never removed")
                }
            }
            Rule::PackageFiles => {
                if name.ends_with(".deb") {
                    Ok(())
                } else {
                    Err("Not a downloaded package")
                }
            }
            Rule::CrashFiles => {
                if is_crash_file(&name) {
                    Ok(())
                } else {
                    Err("Not a crash report")
                }
            }
            Rule::OwnedByUser => {
                if meta.uid() == self.uid && self.uid != 0 {
                    Ok(())
                } else {
                    Err("File belongs to another user")
                }
            }
            Rule::SnapCache => {
                let rel = path.strip_prefix(&zone.root).map_err(|_| "Invalid path")?;
                let parts: Vec<_> = rel.components().collect();
                let ok = parts.len() > 3
                    && matches!(parts[1], Component::Normal(n) if n == "common")
                    && matches!(parts[2], Component::Normal(n) if n == ".cache");
                if ok {
                    Ok(())
                } else {
                    Err("Only Snap cache folders are cleaned")
                }
            }
        }
    }

    fn zone_for(&self, path: &Path) -> Option<&Zone> {
        self.zones
            .iter()
            .filter(|z| path.starts_with(&z.root))
            .filter(|z| path != z.root || z.rule == Rule::AnyFile && !z.prunable)
            .max_by_key(|z| z.root.components().count())
    }

    fn verify_real_location(&self, path: &Path, zone: &Zone) -> Result<(), &'static str> {
        let parent = path.parent().ok_or("Invalid path")?;
        let real_parent = fs::canonicalize(parent).map_err(|_| "Folder is not accessible")?;
        let zone_anchor = if path == zone.root {
            zone.root.parent().unwrap_or(Path::new("/")).to_path_buf()
        } else {
            zone.root.clone()
        };
        let real_zone = fs::canonicalize(&zone_anchor).map_err(|_| "Folder is not accessible")?;
        if !real_parent.starts_with(&real_zone) {
            return Err("Path escapes through a symbolic link");
        }
        let rel_given = parent.strip_prefix(&zone_anchor).unwrap_or(Path::new(""));
        let rel_real = real_parent.strip_prefix(&real_zone).unwrap_or(Path::new(""));
        if rel_given != rel_real {
            return Err("Path goes through a symbolic link");
        }
        Ok(())
    }

    pub fn prune_boundary(&self, path: &Path) -> Option<PathBuf> {
        let zone = self.zone_for(path)?;
        if !zone.prunable {
            return None;
        }
        let rel = path.strip_prefix(&zone.root).ok()?;
        let keep_depth = if zone.rule == Rule::SnapCache { 4 } else { 1 };
        let mut boundary = zone.root.clone();
        for (i, part) in rel.components().enumerate() {
            if i >= keep_depth {
                break;
            }
            boundary.push(part);
        }
        Some(boundary)
    }
}

pub fn is_rotated_log(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    for ext in [".gz", ".xz", ".bz2", ".zst", ".lz4", ".old"] {
        if lower.ends_with(ext) {
            return true;
        }
    }
    if let Some((_, tail)) = lower.rsplit_once('.') {
        if !tail.is_empty() && tail.len() <= 3 && tail.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    if let Some((_, tail)) = lower.rsplit_once('-') {
        if tail.len() == 8 && tail.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
    }
    false
}

pub fn rotation_base(name: &str) -> String {
    let mut base = name.to_string();
    for ext in [".gz", ".xz", ".bz2", ".zst", ".lz4", ".old"] {
        if let Some(stripped) = base.strip_suffix(ext) {
            base = stripped.to_string();
            break;
        }
    }
    if let Some((head, tail)) = base.rsplit_once('.') {
        if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
            base = head.to_string();
        }
    }
    if let Some((head, tail)) = base.rsplit_once('-') {
        if tail.len() == 8 && tail.chars().all(|c| c.is_ascii_digit()) {
            base = head.to_string();
        }
    }
    base
}

pub fn is_archived_journal(name: &str) -> bool {
    (name.contains('@') && name.ends_with(".journal")) || name.ends_with(".journal~")
}

pub fn is_crash_file(name: &str) -> bool {
    name.ends_with(".crash") || name.ends_with(".upload") || name.ends_with(".uploaded")
}

pub fn needs_root(path: &Path, meta: &Metadata, uid: u32) -> bool {
    let Some(parent) = path.parent() else {
        return true;
    };
    let Ok(parent_meta) = fs::metadata(parent) else {
        return true;
    };
    let Ok(c_parent) = CString::new(parent.as_os_str().as_bytes()) else {
        return true;
    };
    if unsafe { libc::access(c_parent.as_ptr(), libc::W_OK) } != 0 {
        return true;
    }
    let sticky = parent_meta.mode() & 0o1000 != 0;
    sticky && meta.uid() != uid && parent_meta.uid() != uid
}

pub fn current_uid() -> u32 {
    unsafe { libc::getuid() }
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/nonexistent"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn sandbox(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dustoff-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".cache/app")).unwrap();
        fs::create_dir_all(dir.join("Documents")).unwrap();
        fs::create_dir_all(dir.join(".local/share/Trash/files")).unwrap();
        fs::create_dir_all(dir.join(".config/app")).unwrap();
        fs::write(dir.join(".cache/app/blob"), b"x").unwrap();
        fs::write(dir.join("Documents/precious.txt"), b"x").unwrap();
        fs::write(dir.join(".local/share/Trash/files/old.txt"), b"x").unwrap();
        fs::write(dir.join(".config/app/settings.ini"), b"x").unwrap();
        dir
    }

    fn verdict(guard: &SafetyGuard, path: &Path) -> Result<(), &'static str> {
        let meta = fs::symlink_metadata(path).expect("test file exists");
        guard.check(path, &meta)
    }

    #[test]
    fn cache_files_are_allowed() {
        let home = sandbox("cache");
        let guard = SafetyGuard::for_user(&home, current_uid());
        assert!(verdict(&guard, &home.join(".cache/app/blob")).is_ok());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn personal_data_trash_and_settings_are_refused() {
        let home = sandbox("personal");
        let guard = SafetyGuard::for_user(&home, current_uid());
        assert!(verdict(&guard, &home.join("Documents/precious.txt")).is_err());
        assert!(verdict(&guard, &home.join(".local/share/Trash/files/old.txt")).is_err());
        assert!(verdict(&guard, &home.join(".config/app/settings.ini")).is_err());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn symlinked_folders_cannot_escape_the_cache() {
        let home = sandbox("symlink");
        symlink(home.join("Documents"), home.join(".cache/escape")).unwrap();
        let guard = SafetyGuard::for_user(&home, current_uid());
        assert!(verdict(&guard, &home.join(".cache/escape/precious.txt")).is_err());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn directories_and_system_files_are_refused() {
        let home = sandbox("system");
        let guard = SafetyGuard::for_user(&home, current_uid());
        assert!(verdict(&guard, &home.join(".cache/app")).is_err());
        assert!(verdict(&guard, Path::new("/etc/passwd")).is_err());
        assert!(verdict(&guard, Path::new("/usr/bin/env")).is_err());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn only_rotated_logs_and_packages_qualify() {
        assert!(is_rotated_log("syslog.1"));
        assert!(is_rotated_log("auth.log.2.gz"));
        assert!(is_rotated_log("dpkg.log-20261201"));
        assert!(!is_rotated_log("syslog"));
        assert!(!is_rotated_log("kern.log"));
        assert!(!is_rotated_log("Xorg.0.log"));
        assert!(is_archived_journal("system@abc-0001.journal"));
        assert!(!is_archived_journal("system.journal"));
        assert_eq!(rotation_base("auth.log.2.gz"), "auth.log");
        assert!(is_crash_file("_usr_bin_app.1000.crash"));
        assert!(!is_crash_file("lock"));
    }

    #[test]
    fn relative_and_parent_paths_are_refused() {
        let home = sandbox("relative");
        let guard = SafetyGuard::for_user(&home, current_uid());
        let meta = fs::symlink_metadata(home.join(".cache/app/blob")).unwrap();
        assert!(guard.check(Path::new(".cache/app/blob"), &meta).is_err());
        assert!(guard.check(&home.join(".cache/app/../app/blob"), &meta).is_err());
        let _ = fs::remove_dir_all(&home);
    }
}
