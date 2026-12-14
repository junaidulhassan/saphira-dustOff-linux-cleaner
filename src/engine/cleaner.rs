use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};

use super::disk::{self, DiskStats};
use super::model::{Action, CategoryId, Item};
use super::procfs;
use super::safety::{self, SafetyGuard};
use super::walker::disk_bytes;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum HelperTask {
    Delete(PathBuf),
    SnapRevision { name: String, revision: String },
    PurgePackage(String),
    RemovePackages(Vec<String>),
}

pub struct Job {
    pub category: CategoryId,
    pub item: Item,
}

pub enum CleanEvent {
    Progress {
        category: CategoryId,
        freed: u64,
        removed: u64,
        current: String,
    },
    Phase(String),
    Finished(Box<CleanReport>),
}

#[derive(Clone, Debug)]
pub struct Failure {
    pub target: String,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct CleanReport {
    pub freed: u64,
    pub removed: u64,
    pub per_category: Vec<(CategoryId, u64)>,
    pub failures: Vec<Failure>,
    pub skipped_in_use: u64,
    pub cancelled: bool,
    pub auth_denied: bool,
    pub duration_ms: u64,
    pub disk_before: DiskStats,
    pub disk_after: DiskStats,
}

struct Pending {
    category: CategoryId,
    task: HelperTask,
    label: String,
    planned: u64,
}

struct Runner {
    tx: Sender<CleanEvent>,
    cancel: Arc<AtomicBool>,
    guard: SafetyGuard,
    open: HashSet<PathBuf>,
    uid: u32,
    freed: u64,
    removed: u64,
    per_category: BTreeMap<CategoryId, u64>,
    failures: Vec<Failure>,
    skipped_in_use: u64,
    auth_denied: bool,
    last_event: Instant,
    prune: HashMap<PathBuf, PathBuf>,
}

impl Runner {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn credit(&mut self, category: CategoryId, bytes: u64, current: &str, force: bool) {
        self.freed += bytes;
        self.removed += 1;
        *self.per_category.entry(category).or_insert(0) += bytes;
        if force || self.last_event.elapsed() >= Duration::from_millis(40) {
            self.last_event = Instant::now();
            let _ = self.tx.send_blocking(CleanEvent::Progress {
                category,
                freed: self.freed,
                removed: self.removed,
                current: current.to_string(),
            });
        }
    }

    fn fail(&mut self, target: impl Into<String>, reason: impl Into<String>) {
        if self.failures.len() < 5000 {
            self.failures.push(Failure {
                target: target.into(),
                reason: reason.into(),
            });
        }
    }

    fn delete(&mut self, category: CategoryId, path: &Path, pending: &mut Vec<Pending>) {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return;
        };
        if self.open.contains(path) {
            self.skipped_in_use += 1;
            return;
        }
        if let Err(reason) = self.guard.check(path, &meta) {
            self.fail(path.to_string_lossy(), reason);
            return;
        }
        let bytes = disk_bytes(&meta);
        if safety::needs_root(path, &meta, self.uid) {
            pending.push(Pending {
                category,
                task: HelperTask::Delete(path.to_path_buf()),
                label: path.to_string_lossy().into_owned(),
                planned: bytes,
            });
            return;
        }
        match fs::remove_file(path) {
            Ok(()) => {
                self.credit(category, bytes, &path.to_string_lossy(), false);
                if let (Some(parent), Some(boundary)) = (path.parent(), self.guard.prune_boundary(path)) {
                    self.prune.entry(parent.to_path_buf()).or_insert(boundary);
                }
            }
            Err(e) => self.fail(path.to_string_lossy(), e.to_string()),
        }
    }

    fn prune_empty_dirs(&mut self) {
        let mut dirs: Vec<(PathBuf, PathBuf)> = self.prune.drain().collect();
        dirs.sort_by_key(|(d, _)| std::cmp::Reverse(d.components().count()));
        for (dir, boundary) in dirs {
            let mut current = dir;
            while current.starts_with(&boundary) && current != boundary {
                match fs::symlink_metadata(&current) {
                    Ok(m) if m.is_dir() => {}
                    _ => break,
                }
                if fs::remove_dir(&current).is_err() {
                    break;
                }
                match current.parent() {
                    Some(p) => current = p.to_path_buf(),
                    None => break,
                }
            }
        }
    }

    fn run_privileged(&mut self, pending: Vec<Pending>) {
        let pkexec = Path::new("/usr/bin/pkexec");
        if !pkexec.exists() {
            self.fail("System items", "Administrator tool pkexec is not installed");
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            self.fail("System items", "Could not locate the application");
            return;
        };
        let _ = self.tx.send_blocking(CleanEvent::Phase("Waiting for administrator permission…".into()));
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let plan_path = runtime.join(format!("saphira-dustoff-{}-{nanos}.json", std::process::id()));
        let tasks: Vec<HelperTask> = pending.iter().map(|p| p.task.clone()).collect();
        let written = serde_json::to_vec(&tasks).ok().and_then(|data| {
            let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&plan_path).ok()?;
            file.write_all(&data).ok()
        });
        if written.is_none() {
            self.fail("System items", "Could not prepare the cleaning plan");
            return;
        }
        let child = Command::new(pkexec)
            .arg(&exe)
            .arg("--privileged-helper")
            .arg(&plan_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_file(&plan_path);
                self.fail("System items", e.to_string());
                return;
            }
        };
        let mut responded = false;
        let mut answered = vec![false; pending.len()];
        if let Some(stdout) = child.stdout.take() {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if !responded {
                    responded = true;
                    let _ = self.tx.send_blocking(CleanEvent::Phase("Removing system items…".into()));
                }
                let parts: Vec<&str> = line.splitn(3, '\t').collect();
                let Some(index) = parts.get(1).and_then(|i| i.parse::<usize>().ok()) else {
                    continue;
                };
                let Some(task) = pending.get(index) else { continue };
                match parts[0] {
                    "START" => {
                        let _ = self.tx.send_blocking(CleanEvent::Phase(format!("Removing {}…", task.label)));
                    }
                    "OK" => {
                        answered[index] = true;
                        let reported = parts.get(2).and_then(|b| b.parse::<u64>().ok()).unwrap_or(0);
                        let bytes = if reported > 0 { reported } else { task.planned };
                        let (category, label) = (task.category, task.label.clone());
                        self.credit(category, bytes, &label, true);
                    }
                    "ERR" => {
                        answered[index] = true;
                        let reason = parts.get(2).copied().unwrap_or("Unknown error").to_string();
                        let label = task.label.clone();
                        self.fail(label, reason);
                    }
                    _ => {}
                }
                if self.cancelled() {
                    break;
                }
            }
        }
        let status = child.wait();
        let _ = fs::remove_file(&plan_path);
        if !responded {
            let code = status.ok().and_then(|s| s.code());
            if matches!(code, Some(126) | Some(127)) {
                self.auth_denied = true;
            } else {
                self.fail("System items", "The administrator helper could not run");
            }
        } else if !self.cancelled() {
            for (i, done) in answered.iter().enumerate() {
                if !done {
                    let label = pending[i].label.clone();
                    self.fail(label, "Not processed");
                }
            }
        }
    }
}

pub fn spawn(jobs: Vec<Job>) -> (Receiver<CleanEvent>, Arc<AtomicBool>) {
    let (tx, rx) = async_channel::unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::spawn(move || run(jobs, tx, flag));
    (rx, cancel)
}

fn run(jobs: Vec<Job>, tx: Sender<CleanEvent>, cancel: Arc<AtomicBool>) {
    let started = Instant::now();
    let disk_before = disk::root();
    let home = safety::home_dir();
    let uid = safety::current_uid();
    let _ = tx.send_blocking(CleanEvent::Phase("Preparing…".into()));
    let mut runner = Runner {
        tx: tx.clone(),
        cancel,
        guard: SafetyGuard::for_user(&home, uid),
        open: procfs::open_files(),
        uid,
        freed: 0,
        removed: 0,
        per_category: BTreeMap::new(),
        failures: Vec::new(),
        skipped_in_use: 0,
        auth_denied: false,
        last_event: Instant::now(),
        prune: HashMap::new(),
    };
    let mut pending = Vec::new();
    let mut packages: Vec<(String, u64)> = Vec::new();
    let _ = tx.send_blocking(CleanEvent::Phase("Removing files…".into()));
    for job in jobs {
        if runner.cancelled() {
            break;
        }
        match job.item.action {
            Action::DeleteFiles(paths) => {
                for path in paths {
                    if runner.cancelled() {
                        break;
                    }
                    runner.delete(job.category, &path, &mut pending);
                }
            }
            Action::RemoveSnapRevision { name, revision } => pending.push(Pending {
                category: job.category,
                label: format!("{name} revision {revision}"),
                task: HelperTask::SnapRevision { name, revision },
                planned: job.item.bytes,
            }),
            Action::PurgePackage(name) => pending.push(Pending {
                category: job.category,
                label: format!("settings of {name}"),
                task: HelperTask::PurgePackage(name),
                planned: job.item.bytes,
            }),
            Action::RemovePackage(name) => packages.push((name, job.item.bytes)),
        }
    }
    if !packages.is_empty() {
        let planned_bytes = packages.iter().map(|(_, b)| *b).sum();
        let names: Vec<String> = packages.into_iter().map(|(n, _)| n).collect();
        pending.push(Pending {
            category: CategoryId::UnusedPackages,
            label: format!("{} unused packages", names.len()),
            task: HelperTask::RemovePackages(names),
            planned: planned_bytes,
        });
    }
    runner.prune_empty_dirs();
    if !pending.is_empty() && !runner.cancelled() {
        runner.run_privileged(pending);
    }
    let report = CleanReport {
        freed: runner.freed,
        removed: runner.removed,
        per_category: runner.per_category.iter().map(|(k, v)| (*k, *v)).collect(),
        failures: std::mem::take(&mut runner.failures),
        skipped_in_use: runner.skipped_in_use,
        cancelled: runner.cancelled(),
        auth_denied: runner.auth_denied,
        duration_ms: started.elapsed().as_millis() as u64,
        disk_before,
        disk_after: disk::root(),
    };
    let _ = tx.send_blocking(CleanEvent::Finished(Box::new(report)));
}
