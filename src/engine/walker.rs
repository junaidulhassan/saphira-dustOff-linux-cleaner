use std::fs::{self, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub enum Visit {
    Descend,
    Skip,
}

pub fn walk<F>(root: &Path, cancel: &AtomicBool, mut visit: F)
where
    F: FnMut(&Path, &Metadata) -> Visit,
{
    let Ok(root_meta) = fs::symlink_metadata(root) else {
        return;
    };
    if !root_meta.is_dir() {
        visit(root, &root_meta);
        return;
    }
    let device = root_meta.dev();
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let path = entry.path();
            if meta.is_dir() {
                if meta.dev() != device {
                    continue;
                }
                if let Visit::Descend = visit(&path, &meta) {
                    stack.push(path);
                }
            } else {
                visit(&path, &meta);
            }
        }
    }
}

pub fn disk_bytes(meta: &Metadata) -> u64 {
    let allocated = meta.blocks() * 512;
    if allocated == 0 {
        meta.len()
    } else {
        allocated
    }
}

pub fn last_used(meta: &Metadata) -> i64 {
    meta.atime().max(meta.mtime())
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn age_days(timestamp: i64, now: i64) -> u64 {
    ((now - timestamp).max(0) / 86_400) as u64
}
