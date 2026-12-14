use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct AppIndex {
    names: HashSet<String>,
    long_names: Vec<String>,
}

const GENERIC: [&str; 40] = [
    "autostart", "dconf", "fontconfig", "gtk20", "gtk30", "gtk40", "pulse", "ibus", "systemd",
    "environmentd", "menus", "goa10", "enchant", "gnomesession", "evolution", "tracker",
    "tracker3", "keyrings", "applications", "icons", "fonts", "themes", "sounds", "mime",
    "recentlyused", "gvfsmetadata", "nautilus", "backgrounds", "flatpak", "containers",
    "mesashadercache", "mesashadercachedb", "nvidia", "gstreamer10", "babl", "pipewire",
    "wireplumber", "xdgdesktopportal", "ubuntuadvantage", "session",
];

impl AppIndex {
    pub fn build(home: &Path) -> Self {
        let mut names = HashSet::new();
        for g in GENERIC {
            names.insert(g.to_string());
        }
        if let Ok(out) = Command::new("dpkg-query")
            .args(["-W", "-f=${Package}\n"])
            .env("LC_ALL", "C")
            .output()
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                add(&mut names, line);
            }
        }
        let desktop_dirs = [
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
            PathBuf::from("/var/lib/snapd/desktop/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
            home.join(".local/share/applications"),
            home.join(".local/share/flatpak/exports/share/applications"),
        ];
        for dir in desktop_dirs {
            scan_desktop_dir(&dir, &mut names);
        }
        let mut bin_dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        bin_dirs.extend([
            PathBuf::from("/usr/bin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/snap/bin"),
            PathBuf::from("/usr/games"),
            home.join(".local/bin"),
        ]);
        for dir in bin_dirs {
            list_names(&dir, &mut names);
        }
        for dir in [
            PathBuf::from("/snap"),
            PathBuf::from("/opt"),
            PathBuf::from("/var/lib/flatpak/app"),
            home.join(".local/share/flatpak/app"),
            home.join("snap"),
            home.join("Applications"),
            home.join(".var/app"),
        ] {
            list_names(&dir, &mut names);
        }
        let long_names = names.iter().filter(|n| n.len() >= 5).cloned().collect();
        Self { names, long_names }
    }

    pub fn knows(&self, dir_name: &str) -> bool {
        let n = normalize(dir_name);
        if n.len() < 4 || self.names.contains(&n) {
            return true;
        }
        if let Some(last) = dir_name.rsplit('.').next() {
            let l = normalize(last);
            if l.len() < 4 || self.names.contains(&l) {
                return true;
            }
        }
        for sep in ['-', '_', ' ', '.'] {
            if let Some(first) = dir_name.split(sep).next() {
                let f = normalize(first);
                if f.len() >= 5 && f != n && self.names.contains(&f) {
                    return true;
                }
            }
        }
        if n.len() >= 5 {
            return self
                .long_names
                .iter()
                .any(|name| name.starts_with(&n) || n.starts_with(name.as_str()));
        }
        false
    }
}

pub fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn add(names: &mut HashSet<String>, raw: &str) {
    let n = normalize(raw);
    if !n.is_empty() {
        names.insert(n);
    }
    let base = raw.split(':').next().unwrap_or(raw);
    if let Some(last) = base.rsplit('.').next() {
        let l = normalize(last);
        if l.len() >= 3 {
            names.insert(l);
        }
    }
}

fn list_names(dir: &Path, names: &mut HashSet<String>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                add(names, name);
            }
        }
    }
}

fn scan_desktop_dir(dir: &Path, names: &mut HashSet<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        add(names, stem);
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines().take(200) {
            if let Some(exec) = line.strip_prefix("Exec=") {
                if let Some(cmd) = exec.split_whitespace().find(|t| !t.contains('=') && *t != "env") {
                    let bin = cmd.rsplit('/').next().unwrap_or(cmd);
                    add(names, bin);
                }
            } else if let Some(class) = line.strip_prefix("StartupWMClass=") {
                add(names, class);
            } else if let Some(name) = line.strip_prefix("Name=") {
                add(names, name);
            }
        }
    }
}
