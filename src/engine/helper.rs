use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::cleaner::HelperTask;
use super::procfs;
use super::safety::SafetyGuard;
use super::walker::disk_bytes;

const MAX_TASKS: usize = 500_000;

pub fn run(plan: &str) -> i32 {
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("The privileged helper must be started through pkexec.");
        return 1;
    }
    let plan_path = Path::new(plan);
    let Ok(meta) = fs::symlink_metadata(plan_path) else {
        return 2;
    };
    if !meta.is_file() || meta.len() > 256 * 1024 * 1024 {
        return 2;
    }
    let Ok(data) = fs::read(plan_path) else {
        return 2;
    };
    let Ok(tasks) = serde_json::from_slice::<Vec<HelperTask>>(&data) else {
        return 2;
    };
    if tasks.len() > MAX_TASKS {
        return 2;
    }
    let guard = SafetyGuard::for_system();
    let open = procfs::open_files();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for (index, task) in tasks.iter().enumerate() {
        if !matches!(task, HelperTask::Delete(_))
            && writeln!(out, "START\t{index}").and_then(|_| out.flush()).is_err()
        {
            return 0;
        }
        let result = match task {
            HelperTask::Delete(path) => delete(&guard, &open, path),
            HelperTask::SnapRevision { name, revision } => snap_revision(name, revision),
            HelperTask::PurgePackage(name) => purge(name),
            HelperTask::RemovePackages(names) => remove_packages(names),
        };
        let line = match result {
            Ok(bytes) => format!("OK\t{index}\t{bytes}"),
            Err(e) => format!("ERR\t{index}\t{}", e.replace(['\t', '\n', '\r'], " ")),
        };
        if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
            return 0;
        }
    }
    0
}

fn delete(guard: &SafetyGuard, open: &HashSet<PathBuf>, path: &Path) -> Result<u64, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "No longer exists".to_string())?;
    if open.contains(path) {
        return Err("In use by a running program".into());
    }
    guard.check(path, &meta).map_err(|e| e.to_string())?;
    let bytes = disk_bytes(&meta);
    fs::remove_file(path).map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn run_command(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LC_ALL", "C")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let last = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Command failed");
        Err(last.trim().to_string())
    }
}

fn valid_package(name: &str) -> bool {
    let mut chars = name.chars();
    let first_ok = chars.next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false);
    first_ok
        && name.len() < 128
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | ':'))
}

fn valid_snap(name: &str) -> bool {
    !name.is_empty()
        && name.len() < 64
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn snap_revision(name: &str, revision: &str) -> Result<u64, String> {
    if !valid_snap(name) || revision.is_empty() || !revision.chars().all(|c| c.is_ascii_digit()) {
        return Err("Invalid snap revision".into());
    }
    let listing = run_command("snap", &["list", "--all", name])?;
    let disabled = listing.lines().skip(1).any(|line| {
        let cols: Vec<&str> = line.split_whitespace().collect();
        cols.len() >= 4 && cols[0] == name && cols[2] == revision && cols.last().map(|n| n.contains("disabled")).unwrap_or(false)
    });
    if !disabled {
        return Err("This revision is active and was left untouched".into());
    }
    let bytes = fs::metadata(format!("/var/lib/snapd/snaps/{name}_{revision}.snap"))
        .map(|m| m.len())
        .unwrap_or(0);
    let flag = format!("--revision={revision}");
    run_command("snap", &["remove", name, &flag])?;
    Ok(bytes)
}

fn purge(name: &str) -> Result<u64, String> {
    if !valid_package(name) {
        return Err("Invalid package name".into());
    }
    let status = run_command("dpkg-query", &["-W", "-f=${db:Status-Abbrev}", name])?;
    if !status.trim_start().starts_with("rc") {
        return Err("This package is installed and was left untouched".into());
    }
    run_command("dpkg", &["--purge", name])?;
    Ok(0)
}

fn base(name: &str) -> &str {
    name.split(':').next().unwrap_or(name)
}

fn removal_set(simulation: &str) -> HashSet<String> {
    simulation
        .lines()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|l| l.split_whitespace().next())
        .map(|n| base(n).to_string())
        .collect()
}

fn remove_packages(names: &[String]) -> Result<u64, String> {
    if names.is_empty() || names.iter().any(|n| !valid_package(n)) {
        return Err("Invalid package list".into());
    }
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim().to_string();
    if !kernel.is_empty() && names.iter().any(|n| n.contains(&kernel)) {
        return Err("The running kernel is never removed".into());
    }
    let unused = removal_set(&run_command("apt-get", &["-s", "autoremove"])?);
    if let Some(name) = names.iter().find(|n| !unused.contains(base(n))) {
        return Err(format!("{name} is needed again and was kept"));
    }
    let requested: HashSet<&str> = names.iter().map(|n| base(n)).collect();
    let mut args: Vec<&str> = vec!["-s", "remove"];
    args.extend(names.iter().map(|s| s.as_str()));
    let simulated = removal_set(&run_command("apt-get", &args)?);
    if simulated.iter().any(|n| !requested.contains(n.as_str())) {
        return Err("Removing these packages would affect other software, so nothing was changed".into());
    }
    let mut real: Vec<&str> = vec!["-y", "remove"];
    real.extend(names.iter().map(|s| s.as_str()));
    run_command("apt-get", &real)?;
    Ok(0)
}
