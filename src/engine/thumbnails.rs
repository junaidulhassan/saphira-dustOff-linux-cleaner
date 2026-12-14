use std::ffi::OsString;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

pub enum Source {
    Exists,
    Missing,
    Unknown,
}

pub fn source_uri(path: &Path) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::with_capacity(4096, file);
    let mut signature = [0u8; 8];
    reader.read_exact(&mut signature).ok()?;
    if signature != PNG_SIGNATURE {
        return None;
    }
    for _ in 0..64 {
        let mut header = [0u8; 8];
        reader.read_exact(&mut header).ok()?;
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let kind = &header[4..8];
        if kind == b"IDAT" || kind == b"IEND" {
            return None;
        }
        if kind == b"tEXt" && length < 65_536 {
            let mut data = vec![0u8; length];
            reader.read_exact(&mut data).ok()?;
            reader.seek(SeekFrom::Current(4)).ok()?;
            if let Some(split) = data.iter().position(|b| *b == 0) {
                if &data[..split] == b"Thumb::URI" {
                    return String::from_utf8(data[split + 1..].to_vec()).ok();
                }
            }
        } else {
            reader.seek(SeekFrom::Current(length as i64 + 4)).ok()?;
        }
    }
    None
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = PathBuf::from(OsString::from_vec(out));
    path.is_absolute().then_some(path)
}

pub fn source_state(thumbnail: &Path) -> Source {
    let Some(uri) = source_uri(thumbnail) else {
        return Source::Unknown;
    };
    let Some(original) = uri_to_path(&uri) else {
        return Source::Unknown;
    };
    let removable = ["/media/", "/mnt/", "/run/media/", "/run/user/", "/net/", "/smb/"];
    let text = original.to_string_lossy();
    if removable.iter().any(|r| text.starts_with(r)) {
        return Source::Unknown;
    }
    match std::fs::symlink_metadata(&original) {
        Ok(_) => Source::Exists,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut ancestor = original.parent();
            while let Some(dir) = ancestor {
                if dir.exists() {
                    return if is_mount_root_missing(dir) { Source::Unknown } else { Source::Missing };
                }
                ancestor = dir.parent();
            }
            Source::Unknown
        }
        Err(_) => Source::Unknown,
    }
}

fn is_mount_root_missing(existing_ancestor: &Path) -> bool {
    existing_ancestor == Path::new("/") || existing_ancestor == Path::new("/home")
}
