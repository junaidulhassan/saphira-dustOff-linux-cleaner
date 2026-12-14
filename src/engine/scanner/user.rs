use std::fs;
use std::path::{Path, PathBuf};

use super::{Ctx, Group, Record};
use crate::engine::format;
use crate::engine::model::{CategoryId, CategoryResult, Item, LeftoverData};
use crate::engine::thumbnails::{self, Source};
use crate::engine::walker::{self, disk_bytes, last_used, Visit};

const LEFTOVER_IDLE_DAYS: u64 = 30;
const DATA_IDLE_DAYS: u64 = 120;

const CACHE_SKIP: [&str; 28] = [
    "thumbnails",
    "mozilla",
    "google-chrome",
    "google-chrome-beta",
    "google-chrome-unstable",
    "chromium",
    "BraveSoftware",
    "microsoft-edge",
    "microsoft-edge-beta",
    "vivaldi",
    "opera",
    "epiphany",
    "pip",
    "yarn",
    "go-build",
    "composer",
    "pnpm",
    "dconf",
    "ibus",
    "tracker",
    "tracker3",
    "fontconfig",
    "keyring",
    "flatpak",
    "gnome-shell",
    "gvfsd",
    "saphira-dustoff",
    "doc",
];

struct Browser {
    name: &'static str,
    procs: &'static [&'static str],
    dirs: &'static [&'static str],
}

const BROWSERS: [Browser; 8] = [
    Browser {
        name: "Firefox",
        procs: &["firefox", "firefox-bin", "firefox-esr"],
        dirs: &[".cache/mozilla/firefox", "snap/firefox/common/.cache/mozilla/firefox"],
    },
    Browser {
        name: "Google Chrome",
        procs: &["chrome", "google-chrome"],
        dirs: &[".cache/google-chrome", ".cache/google-chrome-beta", ".cache/google-chrome-unstable"],
    },
    Browser {
        name: "Chromium",
        procs: &["chromium", "chromium-browse", "chromium-browser"],
        dirs: &[".cache/chromium", "snap/chromium/common/.cache/chromium"],
    },
    Browser {
        name: "Brave",
        procs: &["brave", "brave-browser"],
        dirs: &[".cache/BraveSoftware"],
    },
    Browser {
        name: "Microsoft Edge",
        procs: &["msedge", "microsoft-edge"],
        dirs: &[".cache/microsoft-edge", ".cache/microsoft-edge-beta"],
    },
    Browser {
        name: "Vivaldi",
        procs: &["vivaldi-bin", "vivaldi"],
        dirs: &[".cache/vivaldi"],
    },
    Browser {
        name: "Opera",
        procs: &["opera"],
        dirs: &[".cache/opera"],
    },
    Browser {
        name: "GNOME Web",
        procs: &["epiphany"],
        dirs: &[".cache/epiphany"],
    },
];

fn is_structural(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".db", ".sqlite", ".sqlite3", "-wal", "-shm", "-journal", ".lock", ".idx", ".tdb", ".index"]
        .iter()
        .any(|ext| lower.ends_with(ext))
        || lower == "index"
        || lower == "lock"
        || lower == "cachedir.tag"
}

fn sorted_entries(dir: &Path) -> Vec<fs::DirEntry> {
    let mut entries: Vec<_> = fs::read_dir(dir).map(|r| r.flatten().collect()).unwrap_or_default();
    entries.sort_by_key(|e| e.file_name());
    entries
}

fn collect(ctx: &Ctx, root: &Path) -> Vec<Record> {
    let mut records = Vec::new();
    walker::walk(root, &ctx.cancel, |path, meta| {
        if meta.is_dir() {
            return Visit::Descend;
        }
        ctx.tick(path);
        if let Some(record) = ctx.record(path, meta) {
            records.push(record);
        }
        Visit::Skip
    });
    records
}

fn cache_item(ctx: &Ctx, dir: &Path, title: String, installed: bool) -> Option<Item> {
    let records = collect(ctx, dir);
    if records.is_empty() {
        return None;
    }
    let total = records.len() as u64;
    let newest = records.iter().map(|r| r.used).max().unwrap_or(0);
    let idle = ctx.age(newest);
    if !installed && idle >= LEFTOVER_IDLE_DAYS {
        let mut group = Group::new();
        records.into_iter().for_each(|r| group.add_record(r));
        let reason = format!("Leftover of an app that is no longer installed · idle for {}", format::days(idle));
        return Some(group.into_item(ctx, title, reason, 92, true));
    }
    let threshold = ctx.opts.cache_age_days;
    let active = idle < threshold;
    let mut group = Group::new();
    for record in records {
        if ctx.age(record.used) < threshold {
            continue;
        }
        let name = record.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if active && is_structural(&name) {
            continue;
        }
        group.add_record(record);
    }
    if group.is_empty() {
        return None;
    }
    let reason = if group.count() == total {
        format!("Unused for {} · rebuilt automatically when needed", format::days(idle))
    } else {
        format!(
            "{} of {} files unused for over {}",
            format::count(group.count()),
            format::count(total),
            format::days(threshold)
        )
    };
    Some(group.into_item(ctx, title, reason, 82, true))
}

pub fn app_cache(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::AppCache);
    let root = ctx.home.join(".cache");
    let mut loose = Group::new();
    for entry in sorted_entries(&root) {
        if ctx.cancelled() {
            break;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if CACHE_SKIP.contains(&name.as_str()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let path = entry.path();
        if meta.is_file() {
            ctx.tick(&path);
            if ctx.age(last_used(&meta)) >= ctx.opts.cache_age_days && !is_structural(&name) {
                if let Some(record) = ctx.record(&path, &meta) {
                    loose.add_record(record);
                }
            }
        } else if meta.is_dir() {
            if let Some(item) = cache_item(ctx, &path, name.clone(), ctx.apps.knows(&name)) {
                result.items.push(item);
            }
        }
    }
    if !loose.is_empty() {
        let reason = format!("Unused for over {}", format::days(ctx.opts.cache_age_days));
        result.items.push(loose.into_item(ctx, "Loose cache files".into(), reason, 85, true));
    }
    for snap in sorted_entries(&ctx.home.join("snap")) {
        let snap_name = snap.file_name().to_string_lossy().into_owned();
        let installed = Path::new("/snap").join(&snap_name).exists();
        let cache_root = snap.path().join("common/.cache");
        for entry in sorted_entries(&cache_root) {
            if ctx.cancelled() {
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if CACHE_SKIP.contains(&name.as_str()) || !entry.path().is_dir() {
                continue;
            }
            let title = if name == snap_name { format!("{name} (Snap)") } else { format!("{name} ({snap_name} Snap)") };
            if let Some(item) = cache_item(ctx, &entry.path(), title, installed) {
                result.items.push(item);
            }
        }
    }
    result
}

pub fn browser_cache(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::BrowserCache);
    let mut running_names = Vec::new();
    for browser in BROWSERS.iter() {
        if ctx.cancelled() {
            break;
        }
        let mut group = Group::new();
        for dir in browser.dirs {
            for record in collect(ctx, &ctx.home.join(dir)) {
                group.add_record(record);
            }
        }
        if group.is_empty() {
            continue;
        }
        let running = ctx.is_running(browser.procs);
        let (reason, confidence) = if running {
            running_names.push(browser.name.to_string());
            (format!("{} is open · close it first for a complete, safe clean", browser.name), 60)
        } else {
            ("Web content that is downloaded again when needed".to_string(), 95)
        };
        result.items.push(group.into_item(ctx, browser.name.to_string(), reason, confidence, !running));
    }
    if !running_names.is_empty() {
        result.note = Some(format!(
            "{} running. Its cache is not pre-selected.",
            if running_names.len() == 1 {
                format!("{} is", running_names[0])
            } else {
                format!("{} are", running_names.join(" and "))
            }
        ));
    }
    ctx.running_browsers.borrow_mut().extend(running_names);
    result
}

pub fn thumbnails(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::Thumbnails);
    let mut orphans = Group::new();
    let mut failed = Group::new();
    for base in [ctx.home.join(".cache/thumbnails"), ctx.home.join(".thumbnails")] {
        for entry in sorted_entries(&base) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_fail = name == "fail";
            walker::walk(&entry.path(), &ctx.cancel, |path, meta| {
                if meta.is_dir() {
                    return Visit::Descend;
                }
                ctx.tick(path);
                if is_fail {
                    if let Some(record) = ctx.record(path, meta) {
                        failed.add_record(record);
                    }
                } else if matches!(thumbnails::source_state(path), Source::Missing) {
                    if let Some(record) = ctx.record(path, meta) {
                        orphans.add_record(record);
                    }
                }
                Visit::Skip
            });
        }
    }
    if !orphans.is_empty() {
        let reason = format!("Previews of {} that no longer exist", format::plural(orphans.count(), "file", "files"));
        result.items.push(orphans.into_item(ctx, "Orphaned previews".into(), reason, 98, true));
    }
    if !failed.is_empty() {
        let reason = "Placeholders for previews that could not be created".to_string();
        result.items.push(failed.into_item(ctx, "Failed preview records".into(), reason, 95, true));
    }
    result
}

pub fn developer_cache(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::DeveloperCache);
    let tools: [(&str, &str, &[&str]); 7] = [
        ("Python pip", ".cache/pip", &["pip", "pip3"]),
        ("npm", ".npm/_cacache", &["npm"]),
        ("Yarn", ".cache/yarn", &["yarn"]),
        ("Go build cache", ".cache/go-build", &["go"]),
        ("Cargo downloads", ".cargo/registry/cache", &["cargo"]),
        ("Composer", ".cache/composer", &["composer"]),
        ("pnpm", ".cache/pnpm", &["pnpm"]),
    ];
    for (title, rel, procs) in tools {
        if ctx.cancelled() {
            break;
        }
        let mut group = Group::new();
        for record in collect(ctx, &ctx.home.join(rel)) {
            group.add_record(record);
        }
        if group.is_empty() {
            continue;
        }
        let idle = ctx.age(group.newest);
        let running = ctx.is_running(procs);
        let (reason, confidence, recommended) = if running {
            (format!("{title} is running right now · clean it later"), 40, false)
        } else if idle >= LEFTOVER_IDLE_DAYS {
            (format!("Not used for {} · downloads are fetched again if needed", format::days(idle)), 80, true)
        } else {
            (format!("Used {} ago · keeping it speeds up your builds", format::days(idle)), 55, false)
        };
        result.items.push(group.into_item(ctx, title.to_string(), reason, confidence, recommended));
    }
    result
}

fn skip_temp(name: &str) -> bool {
    const PREFIXES: [&str; 14] = [
        ".X", ".ICE", ".font-unix", ".XIM", ".Test", "systemd-private-", "snap-private-tmp", "ssh-",
        "pulse-", "dbus-", "tracker", "gdm", "saphira-dustoff", "pyright",
    ];
    PREFIXES.iter().any(|p| name.starts_with(p))
}

pub fn temp_files(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::TempFiles);
    let threshold = ctx.opts.temp_age_days;
    for root in ["/tmp", "/var/tmp"] {
        for entry in sorted_entries(Path::new(root)) {
            if ctx.cancelled() {
                break;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if skip_temp(&name) {
                continue;
            }
            let mut records = Vec::new();
            let mut newest = 0i64;
            let mut foreign = false;
            walker::walk(&entry.path(), &ctx.cancel, |path, meta| {
                use std::os::unix::fs::MetadataExt;
                if meta.uid() != ctx.uid {
                    foreign = true;
                    return Visit::Skip;
                }
                if meta.is_dir() {
                    return Visit::Descend;
                }
                ctx.tick(path);
                newest = newest.max(last_used(meta));
                if let Some(record) = ctx.record(path, meta) {
                    records.push(record);
                }
                Visit::Skip
            });
            if records.is_empty() || ctx.age(newest) < threshold {
                continue;
            }
            let mut group = Group::new();
            records.into_iter().for_each(|r| group.add_record(r));
            let reason = format!(
                "{} untouched for {}{}",
                format::plural(group.count(), "file", "files"),
                format::days(ctx.age(newest)),
                if foreign { " · other users' files are kept" } else { "" }
            );
            let title = format!("{root}/{name}");
            result.items.push(group.into_item(ctx, title, reason, 85, true));
        }
    }
    result
}

pub fn leftover_data(ctx: &Ctx) -> Vec<LeftoverData> {
    let mut found = Vec::new();
    for (rel, label) in [(".config", "~/.config"), (".local/share", "~/.local/share")] {
        for entry in sorted_entries(&ctx.home.join(rel)) {
            if ctx.cancelled() {
                return found;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !entry.path().is_dir() || ctx.apps.knows(&name) {
                continue;
            }
            if ["Trash", "keyrings", "saphira-dustoff", "recently-used.xbel"].contains(&name.as_str()) {
                continue;
            }
            let mut bytes = 0u64;
            let mut newest = 0i64;
            let mut seen = 0u32;
            let root: PathBuf = entry.path();
            walker::walk(&root, &ctx.cancel, |_, meta| {
                use std::os::unix::fs::MetadataExt;
                seen += 1;
                newest = newest.max(meta.mtime());
                if meta.is_file() {
                    bytes += disk_bytes(meta);
                }
                if seen > 20_000 {
                    Visit::Skip
                } else {
                    Visit::Descend
                }
            });
            let idle = ctx.age(newest);
            if idle >= DATA_IDLE_DAYS && bytes >= 1_000_000 {
                found.push(LeftoverData {
                    location: format!("{label}/{name}"),
                    bytes,
                    idle_days: idle,
                });
            }
        }
    }
    found.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    found.truncate(10);
    found
}
