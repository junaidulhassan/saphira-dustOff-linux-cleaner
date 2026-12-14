mod system;
mod user;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_channel::{Receiver, Sender};

use super::apps::AppIndex;
use super::disk;
use super::model::{Action, CategoryId, CategoryResult, Item, ScanReport};
use super::procfs;
use super::safety::{self, SafetyGuard};
use super::walker::{self, age_days, disk_bytes, last_used};

#[derive(Clone, Debug)]
pub struct ScanOptions {
    pub cache_age_days: u64,
    pub temp_age_days: u64,
    pub log_age_days: u64,
    pub include_packages: bool,
}

pub enum ScanEvent {
    Planned(Vec<CategoryId>),
    CategoryStarted(CategoryId),
    Progress { files: u64, found: u64, path: String },
    CategoryFinished(CategoryResult),
    Finished(Box<ScanReport>),
    Cancelled,
}

pub enum Candidate {
    Accept { privileged: bool },
    Reject,
}

pub struct Record {
    pub path: PathBuf,
    pub used: i64,
    pub bytes: u64,
    pub privileged: bool,
}

pub struct Group {
    pub files: Vec<PathBuf>,
    pub bytes: u64,
    pub privileged: bool,
    pub newest: i64,
}

impl Group {
    pub fn new() -> Self {
        Self {
            files: Vec::new(),
            bytes: 0,
            privileged: false,
            newest: 0,
        }
    }

    pub fn add_record(&mut self, record: Record) {
        self.bytes += record.bytes;
        self.newest = self.newest.max(record.used);
        self.privileged |= record.privileged;
        self.files.push(record.path);
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn count(&self) -> u64 {
        self.files.len() as u64
    }

    pub fn into_item(self, ctx: &Ctx, title: String, reason: String, confidence: u8, recommended: bool) -> Item {
        ctx.found(self.bytes);
        Item {
            title,
            reason,
            bytes: self.bytes,
            files: self.files.len() as u64,
            privileged: self.privileged,
            confidence,
            recommended,
            action: Action::DeleteFiles(self.files),
        }
    }
}

pub struct Ctx {
    pub opts: ScanOptions,
    pub home: PathBuf,
    pub uid: u32,
    pub now: i64,
    pub guard: SafetyGuard,
    pub open: HashSet<PathBuf>,
    pub procs: HashSet<String>,
    pub apps: AppIndex,
    pub cancel: Arc<AtomicBool>,
    pub running_browsers: RefCell<Vec<String>>,
    tx: Sender<ScanEvent>,
    files: Cell<u64>,
    found: Cell<u64>,
    in_use: Cell<u64>,
    last_report: Cell<Instant>,
}

impl Ctx {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn age(&self, timestamp: i64) -> u64 {
        age_days(timestamp, self.now)
    }

    pub fn is_running(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.procs.contains(*n))
    }

    pub fn candidate(&self, path: &Path, meta: &Metadata) -> Candidate {
        if !meta.is_file() {
            return Candidate::Reject;
        }
        if self.open.contains(path) {
            self.in_use.set(self.in_use.get() + 1);
            return Candidate::Reject;
        }
        if self.guard.check(path, meta).is_err() {
            return Candidate::Reject;
        }
        Candidate::Accept {
            privileged: safety::needs_root(path, meta, self.uid),
        }
    }

    pub fn record(&self, path: &Path, meta: &Metadata) -> Option<Record> {
        match self.candidate(path, meta) {
            Candidate::Accept { privileged } => Some(Record {
                path: path.to_path_buf(),
                used: last_used(meta),
                bytes: disk_bytes(meta),
                privileged,
            }),
            Candidate::Reject => None,
        }
    }

    pub fn tick(&self, path: &Path) {
        self.files.set(self.files.get() + 1);
        if self.last_report.get().elapsed() >= Duration::from_millis(50) {
            self.last_report.set(Instant::now());
            let _ = self.tx.send_blocking(ScanEvent::Progress {
                files: self.files.get(),
                found: self.found.get(),
                path: path.to_string_lossy().into_owned(),
            });
        }
    }

    pub fn found(&self, bytes: u64) {
        self.found.set(self.found.get() + bytes);
    }

    pub fn send(&self, event: ScanEvent) {
        let _ = self.tx.send_blocking(event);
    }
}

type Scanner = fn(&Ctx) -> CategoryResult;

pub fn spawn(opts: ScanOptions) -> (Receiver<ScanEvent>, Arc<AtomicBool>) {
    let (tx, rx) = async_channel::unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::spawn(move || run(opts, tx, flag));
    (rx, cancel)
}

fn run(opts: ScanOptions, tx: Sender<ScanEvent>, cancel: Arc<AtomicBool>) {
    let started = Instant::now();
    let home = safety::home_dir();
    let uid = safety::current_uid();
    let mut plan: Vec<(CategoryId, Scanner)> = vec![
        (CategoryId::PackageCache, system::package_cache),
        (CategoryId::AppCache, user::app_cache),
        (CategoryId::BrowserCache, user::browser_cache),
        (CategoryId::Thumbnails, user::thumbnails),
        (CategoryId::DeveloperCache, user::developer_cache),
        (CategoryId::TempFiles, user::temp_files),
        (CategoryId::CrashReports, system::crash_reports),
        (CategoryId::SystemLogs, system::system_logs),
        (CategoryId::SnapRevisions, system::snap_revisions),
        (CategoryId::ResidualConfigs, system::residual_configs),
    ];
    if opts.include_packages {
        plan.push((CategoryId::UnusedPackages, system::unused_packages));
    }
    let _ = tx.send_blocking(ScanEvent::Planned(plan.iter().map(|(id, _)| *id).collect()));
    let ctx = Ctx {
        guard: SafetyGuard::for_user(&home, uid),
        open: procfs::open_files(),
        procs: procfs::process_names(),
        apps: AppIndex::build(&home),
        opts,
        home,
        uid,
        now: walker::now(),
        cancel,
        running_browsers: RefCell::new(Vec::new()),
        tx,
        files: Cell::new(0),
        found: Cell::new(0),
        in_use: Cell::new(0),
        last_report: Cell::new(Instant::now()),
    };
    let mut categories = Vec::new();
    for (id, scanner) in plan {
        if ctx.cancelled() {
            ctx.send(ScanEvent::Cancelled);
            return;
        }
        ctx.send(ScanEvent::CategoryStarted(id));
        let before_files = ctx.files.get();
        let before_in_use = ctx.in_use.get();
        let mut result = scanner(&ctx).finalize();
        result.examined = ctx.files.get() - before_files;
        result.skipped_in_use = ctx.in_use.get() - before_in_use;
        ctx.send(ScanEvent::CategoryFinished(result.clone()));
        categories.push(result);
    }
    if ctx.cancelled() {
        ctx.send(ScanEvent::Cancelled);
        return;
    }
    let (trash_bytes, trash_files) = disk::tree_size(&ctx.home.join(".local/share/Trash/files"), &ctx.cancel);
    let leftovers = user::leftover_data(&ctx);
    let report = ScanReport {
        categories,
        disk: disk::root(),
        trash_bytes,
        trash_files,
        leftovers,
        duration_ms: started.elapsed().as_millis() as u64,
        finished_at: walker::now(),
        examined: ctx.files.get(),
        skipped_in_use: ctx.in_use.get(),
        running_browsers: ctx.running_browsers.borrow().clone(),
    };
    ctx.send(ScanEvent::Finished(Box::new(report)));
}
