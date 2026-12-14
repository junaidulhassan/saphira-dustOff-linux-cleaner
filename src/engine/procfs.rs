use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

fn pids() -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .map(|n| n.bytes().all(|b| b.is_ascii_digit()))
                .unwrap_or(false)
        })
        .map(|e| e.path())
        .collect()
}

pub fn open_files() -> HashSet<PathBuf> {
    let mut open = HashSet::new();
    let own_pid = std::process::id().to_string();
    for proc_dir in pids() {
        if proc_dir.file_name().and_then(|n| n.to_str()) == Some(own_pid.as_str()) {
            continue;
        }
        if let Ok(fds) = fs::read_dir(proc_dir.join("fd")) {
            for fd in fds.flatten() {
                if let Ok(target) = fs::read_link(fd.path()) {
                    if target.is_absolute() {
                        open.insert(target);
                    }
                }
            }
        }
        if let Ok(maps) = fs::read_to_string(proc_dir.join("maps")) {
            for line in maps.lines() {
                if let Some(idx) = line.find('/') {
                    let path = line[idx..].trim_end_matches(" (deleted)");
                    open.insert(PathBuf::from(path));
                }
            }
        }
    }
    open
}

pub fn process_names() -> HashSet<String> {
    let mut names = HashSet::new();
    for proc_dir in pids() {
        if let Ok(comm) = fs::read_to_string(proc_dir.join("comm")) {
            names.insert(comm.trim().to_ascii_lowercase());
        }
        if let Ok(exe) = fs::read_link(proc_dir.join("exe")) {
            if let Some(name) = exe.file_name().and_then(|n| n.to_str()) {
                names.insert(name.to_ascii_lowercase());
            }
        }
    }
    names
}

pub fn package_manager_busy() -> bool {
    const TOOLS: [&str; 5] = ["apt", "apt-get", "dpkg", "aptitude", "synaptic"];
    pids().iter().any(|proc_dir| {
        let comm = fs::read_to_string(proc_dir.join("comm")).unwrap_or_default();
        let comm = comm.trim();
        if TOOLS.contains(&comm) {
            return true;
        }
        if comm == "unattended-upgr" {
            let cmdline = fs::read(proc_dir.join("cmdline")).unwrap_or_default();
            let text = String::from_utf8_lossy(&cmdline);
            return !text.contains("unattended-upgrade-shutdown");
        }
        false
    })
}
