use std::collections::BTreeMap;

use super::format;
use super::model::{CategoryId, ScanReport};
use super::store::HistoryEntry;
use super::walker;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Info,
    Warning,
}

#[derive(Clone, Debug)]
pub struct Insight {
    pub icon: &'static str,
    pub title: String,
    pub body: String,
    pub tone: Tone,
}

fn insight(icon: &'static str, tone: Tone, title: String, body: String) -> Insight {
    Insight { icon, title, body, tone }
}

pub fn generate(report: &ScanReport, history: &[HistoryEntry]) -> Vec<Insight> {
    let mut out = Vec::new();
    let disk = report.disk;
    let used = disk.used_fraction();
    let total = report.total_bytes();

    if used >= 0.9 {
        out.push(insight(
            "dialog-warning-symbolic",
            Tone::Warning,
            "Your disk is almost full".into(),
            format!(
                "{} used with only {} free. Low space slows updates down and can stop apps from saving your work.",
                format::percent(used),
                format::size(disk.available)
            ),
        ));
    } else if used >= 0.75 {
        out.push(insight(
            "drive-harddisk-symbolic",
            Tone::Info,
            "Disk space is getting tight".into(),
            format!("{} used · {} still free.", format::percent(used), format::size(disk.available)),
        ));
    } else {
        out.push(insight(
            "drive-harddisk-symbolic",
            Tone::Good,
            "Plenty of free space".into(),
            format!("{} free · only {} of your disk is in use.", format::size(disk.available), format::percent(used)),
        ));
    }

    if total > 0 {
        let after = disk.fraction_of(disk.used.saturating_sub(total));
        out.push(insight(
            "edit-clear-all-symbolic",
            Tone::Good,
            format!("Cleaning can free {}", format::size(total)),
            format!(
                "Disk usage would drop from {} to {}, leaving {} free.",
                format::percent(used),
                format::percent(after),
                format::size(disk.available + total)
            ),
        ));
        if let Some(top) = report.non_empty().max_by_key(|c| c.bytes()) {
            let share = top.bytes() as f64 / total as f64;
            out.push(insight(
                top.id.info().icon,
                Tone::Info,
                format!("{} is the biggest opportunity", top.id.info().title),
                format!("{} · {} of everything DustOff found.", format::size(top.bytes()), format::percent(share)),
            ));
        }
    } else {
        out.push(insight(
            "object-select-symbolic",
            Tone::Good,
            "Your system is spotless".into(),
            "DustOff found nothing worth removing right now.".into(),
        ));
    }

    if let Some(crashes) = report.category(CategoryId::CrashReports).filter(|c| !c.items.is_empty()) {
        let mut per_program: BTreeMap<String, u64> = BTreeMap::new();
        for item in &crashes.items {
            let program = item.title.trim_end_matches(" (core dump)").to_string();
            *per_program.entry(program).or_insert(0) += 1;
        }
        let (worst, times) = per_program.iter().max_by_key(|(_, n)| **n).map(|(p, n)| (p.clone(), *n)).unwrap_or_default();
        let body = if times > 1 {
            format!("{worst} crashed {times} times. If it keeps happening, try updating or reinstalling it.")
        } else {
            format!(
                "Reports from {}. They are only useful for bug reports and safe to remove.",
                per_program.keys().take(3).cloned().collect::<Vec<_>>().join(", ")
            )
        };
        out.push(insight(
            "dialog-warning-symbolic",
            if times > 2 { Tone::Warning } else { Tone::Info },
            format!("{} on file", format::plural(crashes.items.len() as u64, "crash report", "crash reports")),
            body,
        ));
    }

    if !report.running_browsers.is_empty() {
        out.push(insight(
            "web-browser-symbolic",
            Tone::Info,
            format!("Close {} for a deeper clean", report.running_browsers.join(" and ")),
            "Caches of open browsers are not pre-selected, so your browsing is never disrupted.".into(),
        ));
    }

    if report.trash_bytes > 0 {
        out.push(insight(
            "user-trash-symbolic",
            Tone::Info,
            format!("Your Trash holds {}", format::size(report.trash_bytes)),
            format!(
                "{} waiting there. DustOff never empties your Trash — open Files and empty it yourself when you are sure.",
                format::plural(report.trash_files, "item is", "items are")
            ),
        ));
    }

    if !report.leftovers.is_empty() {
        let bytes: u64 = report.leftovers.iter().map(|l| l.bytes).sum();
        let largest = &report.leftovers[0];
        out.push(insight(
            "folder-symbolic",
            Tone::Info,
            "Data from apps you may have removed".into(),
            format!(
                "{} ({}) look orphaned and have been idle for months. DustOff keeps them because they may hold your settings or saved work. Largest: {}, idle for {}.",
                format::plural(report.leftovers.len() as u64, "folder", "folders"),
                format::size(bytes),
                largest.location,
                format::days(largest.idle_days)
            ),
        ));
    }

    if let Some(unused) = report.category(CategoryId::UnusedPackages).filter(|c| !c.items.is_empty()) {
        out.push(insight(
            "applications-system-symbolic",
            Tone::Info,
            format!("{} no longer needed", format::plural(unused.items.len() as u64, "package is", "packages are")),
            format!(
                "Together they use {}. They are not pre-selected, so review the list before removing them.",
                format::size(unused.bytes())
            ),
        ));
    }

    if let Some(snaps) = report.category(CategoryId::SnapRevisions).filter(|c| !c.items.is_empty()) {
        out.push(insight(
            "software-update-available-symbolic",
            Tone::Info,
            format!("{} of Snap apps are kept", format::plural(snaps.items.len() as u64, "old version", "old versions")),
            format!("Snap keeps previous versions after updates. Removing them frees {}.", format::size(snaps.bytes())),
        ));
    }

    if report.skipped_in_use > 0 {
        out.push(insight(
            "changes-prevent-symbolic",
            Tone::Info,
            format!("{} skipped because they are in use", format::plural(report.skipped_in_use, "file was", "files were")),
            "They will be considered next time, once the apps using them are closed.".into(),
        ));
    }

    if !history.is_empty() {
        let freed: u64 = history.iter().map(|h| h.freed).sum();
        let last = history.last().map(|h| h.timestamp).unwrap_or(0);
        out.push(insight(
            "security-high-symbolic",
            Tone::Good,
            format!("You have reclaimed {} so far", format::size(freed)),
            format!(
                "{} · the last one was {}.",
                format::plural(history.len() as u64, "cleanup", "cleanups"),
                format::relative(last, walker::now())
            ),
        ));
    }
    out
}
