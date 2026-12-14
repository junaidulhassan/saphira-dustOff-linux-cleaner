use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use super::walker;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DiskStats {
    pub total: u64,
    pub used: u64,
    pub available: u64,
}

impl DiskStats {
    pub fn used_fraction(&self) -> f64 {
        let capacity = self.used + self.available;
        if capacity == 0 {
            0.0
        } else {
            self.used as f64 / capacity as f64
        }
    }

    pub fn fraction_of(&self, bytes: u64) -> f64 {
        let capacity = self.used + self.available;
        if capacity == 0 {
            0.0
        } else {
            bytes as f64 / capacity as f64
        }
    }
}

pub fn stats(path: &Path) -> DiskStats {
    let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
        return DiskStats::default();
    };
    let mut raw: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c_path.as_ptr(), &mut raw) } != 0 {
        return DiskStats::default();
    }
    let frsize = raw.f_frsize as u64;
    DiskStats {
        total: raw.f_blocks as u64 * frsize,
        used: (raw.f_blocks as u64).saturating_sub(raw.f_bfree as u64) * frsize,
        available: raw.f_bavail as u64 * frsize,
    }
}

pub fn root() -> DiskStats {
    stats(Path::new("/"))
}

pub fn tree_size(root: &Path, cancel: &AtomicBool) -> (u64, u64) {
    let mut bytes = 0;
    let mut files = 0;
    walker::walk(root, cancel, |_, meta| {
        if meta.is_file() {
            bytes += walker::disk_bytes(meta);
            files += 1;
        }
        walker::Visit::Descend
    });
    (bytes, files)
}
