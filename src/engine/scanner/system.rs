use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;

use super::{Ctx, Group};
use crate::engine::format;
use crate::engine::model::{Action, CategoryId, CategoryResult, Item};
use crate::engine::procfs;
use crate::engine::safety::{is_archived_journal, is_crash_file, is_rotated_log, rotation_base};
use crate::engine::walker::{self, disk_bytes, Visit};

fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn package_cache(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::PackageCache);
    let mut group = Group::new();
    if let Ok(entries) = fs::read_dir("/var/cache/apt/archives") {
        for entry in entries.flatten() {
            let path = entry.path();
            ctx.tick(&path);
            if path.extension().and_then(|e| e.to_str()) != Some("deb") {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if let Some(record) = ctx.record(&path, &meta) {
                    group.add_record(record);
                }
            }
        }
    }
    if !group.is_empty() {
        let busy = procfs::package_manager_busy();
        let (reason, recommended) = if busy {
            ("The package manager is busy · try again when it finishes".to_string(), false)
        } else {
            (
                format!("{} already applied to your system", format::plural(group.count(), "installer", "installers")),
                true,
            )
        };
        result.items.push(group.into_item(ctx, "Downloaded package files".into(), reason, 99, recommended));
    }
    result
}

fn program_from_crash(stem: &str) -> String {
    let exe = stem.split('.').next().unwrap_or(stem).replace('_', "/");
    exe.rsplit('/').find(|s| !s.is_empty()).unwrap_or("Unknown program").to_string()
}

pub fn crash_reports(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::CrashReports);
    let mut reports: BTreeMap<String, Group> = BTreeMap::new();
    if let Ok(entries) = fs::read_dir("/var/crash") {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            ctx.tick(&path);
            if !is_crash_file(&name) {
                continue;
            }
            let stem = name
                .trim_end_matches(".uploaded")
                .trim_end_matches(".upload")
                .trim_end_matches(".crash")
                .to_string();
            if let Ok(meta) = entry.metadata() {
                if let Some(record) = ctx.record(&path, &meta) {
                    reports.entry(stem).or_insert_with(Group::new).add_record(record);
                }
            }
        }
    }
    for (stem, group) in reports {
        let program = program_from_crash(&stem);
        let reason = format!("Crash report from {} ago", format::days(ctx.age(group.newest)));
        result.items.push(group.into_item(ctx, program, reason, 95, true));
    }
    if let Ok(entries) = fs::read_dir("/var/lib/systemd/coredump") {
        for entry in entries.flatten() {
            let path = entry.path();
            ctx.tick(&path);
            let Ok(meta) = entry.metadata() else { continue };
            let Some(record) = ctx.record(&path, &meta) else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            let program = name.split('.').nth(1).unwrap_or("Unknown program").to_string();
            let mut group = Group::new();
            group.add_record(record);
            let reason = format!("Memory dump of a crash {} ago", format::days(ctx.age(group.newest)));
            result.items.push(group.into_item(ctx, format!("{program} (core dump)"), reason, 95, true));
        }
    }
    result
}

pub fn system_logs(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::SystemLogs);
    let threshold = ctx.opts.log_age_days;
    let mut rotated: BTreeMap<String, Group> = BTreeMap::new();
    let root = Path::new("/var/log");
    walker::walk(root, &ctx.cancel, |path, meta| {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if meta.is_dir() {
            return if name == "journal" || name == "installer" { Visit::Skip } else { Visit::Descend };
        }
        ctx.tick(path);
        if !is_rotated_log(&name) || ctx.age(meta.mtime()) < threshold {
            return Visit::Skip;
        }
        if let Some(record) = ctx.record(path, meta) {
            let parent = path.parent().and_then(|p| p.strip_prefix(root).ok()).map(|p| p.to_path_buf()).unwrap_or_default();
            let key = parent.join(rotation_base(&name)).to_string_lossy().into_owned();
            rotated.entry(key).or_insert_with(Group::new).add_record(record);
        }
        Visit::Skip
    });
    for (key, group) in rotated {
        let reason = if group.count() == 1 {
            format!("Old archive from {} ago", format::days(ctx.age(group.newest)))
        } else {
            format!(
                "{} old archives · newest from {} ago",
                format::count(group.count()),
                format::days(ctx.age(group.newest))
            )
        };
        result.items.push(group.into_item(ctx, key, reason, 90, true));
    }
    let mut journal = Group::new();
    walker::walk(Path::new("/var/log/journal"), &ctx.cancel, |path, meta| {
        if meta.is_dir() {
            return Visit::Descend;
        }
        ctx.tick(path);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if is_archived_journal(&name) && ctx.age(meta.mtime()) >= threshold {
            if let Some(record) = ctx.record(path, meta) {
                journal.add_record(record);
            }
        }
        Visit::Skip
    });
    if !journal.is_empty() {
        let reason = format!(
            "{} older than {} · current logs are kept",
            format::plural(journal.count(), "archived journal", "archived journals"),
            format::days(threshold)
        );
        result.items.push(journal.into_item(ctx, "System journal archives".into(), reason, 85, true));
    }
    let mut session = Group::new();
    let candidates = [ctx.home.join(".xsession-errors.old")];
    for path in candidates {
        if let Ok(meta) = fs::symlink_metadata(&path) {
            if let Some(record) = ctx.record(&path, &meta) {
                session.add_record(record);
            }
        }
    }
    if let Ok(entries) = fs::read_dir(ctx.home.join(".local/share/xorg")) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !is_rotated_log(&name) {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if let Some(record) = ctx.record(&path, &meta) {
                    session.add_record(record);
                }
            }
        }
    }
    if !session.is_empty() {
        let reason = "Logs of earlier desktop sessions".to_string();
        result.items.push(session.into_item(ctx, "Old session logs".into(), reason, 90, true));
    }
    result
}

pub fn snap_revisions(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::SnapRevisions);
    if !Path::new("/usr/bin/snap").exists() {
        return result;
    }
    let Some(listing) = command_output("snap", &["list", "--all"]) else {
        return result;
    };
    for line in listing.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 || !cols.last().map(|n| n.contains("disabled")).unwrap_or(false) {
            continue;
        }
        let (name, revision) = (cols[0], cols[2]);
        if !revision.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let file = format!("/var/lib/snapd/snaps/{name}_{revision}.snap");
        ctx.tick(Path::new(&file));
        let bytes = fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
        ctx.found(bytes);
        result.items.push(Item {
            title: format!("{name} · revision {revision}"),
            reason: "Older version kept after an update · not in use".into(),
            bytes,
            files: 1,
            action: Action::RemoveSnapRevision {
                name: name.to_string(),
                revision: revision.to_string(),
            },
            privileged: true,
            confidence: 95,
            recommended: true,
        });
    }
    result
}

fn removal_dates() -> HashMap<String, i64> {
    let mut dates = HashMap::new();
    if let Ok(entries) = fs::read_dir("/var/lib/dpkg/info") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(stem) = name.strip_suffix(".list") {
                let package = stem.split(':').next().unwrap_or(stem).to_string();
                if let Ok(meta) = entry.metadata() {
                    dates.insert(package, meta.mtime());
                }
            }
        }
    }
    dates
}

pub fn residual_configs(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::ResidualConfigs);
    let Some(status) = command_output("dpkg-query", &["-W", "-f=${db:Status-Abbrev}\t${binary:Package}\n"]) else {
        return result;
    };
    let packages: Vec<String> = status
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(s, _)| s.starts_with("rc"))
        .map(|(_, p)| p.trim().to_string())
        .collect();
    if packages.is_empty() {
        return result;
    }
    let mut args = vec!["-W", "-f=${binary:Package}\n${Conffiles}\n"];
    args.extend(packages.iter().map(|s| s.as_str()));
    let conffiles = command_output("dpkg-query", &args).unwrap_or_default();
    let mut sizes: HashMap<String, (u64, u64)> = HashMap::new();
    let mut current = String::new();
    for line in conffiles.lines() {
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            current = line.trim().to_string();
            continue;
        }
        if let Some(path) = line.split_whitespace().next() {
            ctx.tick(Path::new(path));
            if let Ok(meta) = fs::symlink_metadata(path) {
                if meta.is_file() {
                    let entry = sizes.entry(current.clone()).or_insert((0, 0));
                    entry.0 += disk_bytes(&meta);
                    entry.1 += 1;
                }
            }
        }
    }
    let dates = removal_dates();
    for package in packages {
        let (bytes, files) = sizes.get(&package).copied().unwrap_or((0, 0));
        let short = package.split(':').next().unwrap_or(&package).to_string();
        let age = dates.get(&short).map(|t| ctx.age(*t));
        let reason = match age {
            Some(days) => format!("Settings of a package removed {} ago", format::days(days)),
            None => "Settings of a removed package".to_string(),
        };
        ctx.found(bytes);
        result.items.push(Item {
            title: short,
            reason,
            bytes,
            files,
            action: Action::PurgePackage(package),
            privileged: true,
            confidence: 80,
            recommended: age.map(|d| d >= 30).unwrap_or(false),
        });
    }
    result
}

pub fn unused_packages(ctx: &Ctx) -> CategoryResult {
    let mut result = CategoryResult::new(CategoryId::UnusedPackages);
    let Some(simulation) = command_output("apt-get", &["-s", "autoremove"]) else {
        return result;
    };
    let names: Vec<String> = simulation
        .lines()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|l| l.split_whitespace().next())
        .map(|s| s.to_string())
        .collect();
    if names.is_empty() {
        return result;
    }
    let mut args = vec!["-W", "-f=${binary:Package}\t${Package}\t${Installed-Size}\n"];
    args.extend(names.iter().map(|s| s.as_str()));
    let sizes_text = command_output("dpkg-query", &args).unwrap_or_default();
    let mut sizes: HashMap<String, u64> = HashMap::new();
    for line in sizes_text.lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() == 3 {
            let kib = cols[2].trim().parse::<u64>().unwrap_or(0) * 1024;
            sizes.insert(cols[0].to_string(), kib);
            sizes.entry(cols[1].to_string()).or_insert(kib);
        }
    }
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim().to_string();
    for name in names {
        if !kernel.is_empty() && name.contains(&kernel) {
            continue;
        }
        ctx.tick(Path::new(&name));
        let bytes = sizes.get(&name).copied().unwrap_or(0);
        ctx.found(bytes);
        let reason = if name.starts_with("linux-") {
            format!("Old kernel component · your system runs {kernel}")
        } else {
            "Installed as a dependency and no longer needed".to_string()
        };
        result.items.push(Item {
            title: name.clone(),
            reason,
            bytes,
            files: 1,
            action: Action::RemovePackage(name),
            privileged: true,
            confidence: 60,
            recommended: false,
        });
    }
    result
}
