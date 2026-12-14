use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use super::disk::DiskStats;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CategoryId {
    PackageCache,
    AppCache,
    BrowserCache,
    Thumbnails,
    DeveloperCache,
    TempFiles,
    CrashReports,
    SystemLogs,
    SnapRevisions,
    ResidualConfigs,
    UnusedPackages,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Safe,
    Low,
    Review,
}

impl Risk {
    pub fn label(self) -> &'static str {
        match self {
            Risk::Safe => "Safe",
            Risk::Low => "Low risk",
            Risk::Review => "Review",
        }
    }

    pub fn css(self) -> &'static str {
        match self {
            Risk::Safe => "risk-safe",
            Risk::Low => "risk-low",
            Risk::Review => "risk-review",
        }
    }
}

pub struct CategoryInfo {
    pub title: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub risk: Risk,
}

impl CategoryId {
    pub const ALL: [CategoryId; 11] = [
        CategoryId::PackageCache,
        CategoryId::AppCache,
        CategoryId::BrowserCache,
        CategoryId::Thumbnails,
        CategoryId::DeveloperCache,
        CategoryId::TempFiles,
        CategoryId::CrashReports,
        CategoryId::SystemLogs,
        CategoryId::SnapRevisions,
        CategoryId::ResidualConfigs,
        CategoryId::UnusedPackages,
    ];

    pub fn info(self) -> CategoryInfo {
        match self {
            CategoryId::PackageCache => CategoryInfo {
                title: "Package Cache",
                description: "Downloaded installers of software that is already installed",
                icon: "package-x-generic-symbolic",
                risk: Risk::Safe,
            },
            CategoryId::AppCache => CategoryInfo {
                title: "Application Cache",
                description: "Stale cache data and leftovers of removed applications",
                icon: "application-x-executable-symbolic",
                risk: Risk::Safe,
            },
            CategoryId::BrowserCache => CategoryInfo {
                title: "Browser Cache",
                description: "Temporary web content that browsers download again on demand",
                icon: "web-browser-symbolic",
                risk: Risk::Safe,
            },
            CategoryId::Thumbnails => CategoryInfo {
                title: "Thumbnails",
                description: "Previews of files that no longer exist",
                icon: "image-x-generic-symbolic",
                risk: Risk::Safe,
            },
            CategoryId::DeveloperCache => CategoryInfo {
                title: "Developer Caches",
                description: "Package manager downloads from pip, npm, Cargo and others",
                icon: "utilities-terminal-symbolic",
                risk: Risk::Low,
            },
            CategoryId::TempFiles => CategoryInfo {
                title: "Temporary Files",
                description: "Your old temporary files that no application is using",
                icon: "document-open-recent-symbolic",
                risk: Risk::Safe,
            },
            CategoryId::CrashReports => CategoryInfo {
                title: "Crash Reports",
                description: "Diagnostic reports and memory dumps from crashed programs",
                icon: "dialog-warning-symbolic",
                risk: Risk::Safe,
            },
            CategoryId::SystemLogs => CategoryInfo {
                title: "Old Logs",
                description: "Rotated log archives and archived system journals",
                icon: "text-x-generic-symbolic",
                risk: Risk::Safe,
            },
            CategoryId::SnapRevisions => CategoryInfo {
                title: "Old Snap Revisions",
                description: "Previous versions of Snap apps kept after updates",
                icon: "software-update-available-symbolic",
                risk: Risk::Safe,
            },
            CategoryId::ResidualConfigs => CategoryInfo {
                title: "Leftover Package Settings",
                description: "System settings left behind by removed packages",
                icon: "preferences-system-symbolic",
                risk: Risk::Low,
            },
            CategoryId::UnusedPackages => CategoryInfo {
                title: "Unused Packages",
                description: "Dependencies and old kernels nothing needs anymore",
                icon: "applications-system-symbolic",
                risk: Risk::Review,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Action {
    DeleteFiles(Vec<PathBuf>),
    RemoveSnapRevision { name: String, revision: String },
    PurgePackage(String),
    RemovePackage(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub title: String,
    pub reason: String,
    pub bytes: u64,
    pub files: u64,
    pub action: Action,
    pub privileged: bool,
    pub confidence: u8,
    pub recommended: bool,
}

#[derive(Clone, Debug)]
pub struct CategoryResult {
    pub id: CategoryId,
    pub items: Vec<Item>,
    pub examined: u64,
    pub skipped_in_use: u64,
    pub note: Option<String>,
}

impl CategoryResult {
    pub fn new(id: CategoryId) -> Self {
        Self {
            id,
            items: Vec::new(),
            examined: 0,
            skipped_in_use: 0,
            note: None,
        }
    }

    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|i| i.bytes).sum()
    }

    pub fn files(&self) -> u64 {
        self.items.iter().map(|i| i.files).sum()
    }

    pub fn finalize(mut self) -> Self {
        self.items.retain(|i| i.bytes > 0 || !matches!(i.action, Action::DeleteFiles(_)));
        self.items.sort_by(|a, b| b.bytes.cmp(&a.bytes));
        self
    }
}

#[derive(Clone, Debug)]
pub struct LeftoverData {
    pub location: String,
    pub bytes: u64,
    pub idle_days: u64,
}

#[derive(Clone, Debug)]
pub struct ScanReport {
    pub categories: Vec<CategoryResult>,
    pub disk: DiskStats,
    pub trash_bytes: u64,
    pub trash_files: u64,
    pub leftovers: Vec<LeftoverData>,
    pub duration_ms: u64,
    pub finished_at: i64,
    pub examined: u64,
    pub skipped_in_use: u64,
    pub running_browsers: Vec<String>,
}

impl ScanReport {
    pub fn total_bytes(&self) -> u64 {
        self.categories.iter().map(|c| c.bytes()).sum()
    }

    pub fn total_files(&self) -> u64 {
        self.categories.iter().map(|c| c.files()).sum()
    }

    pub fn category(&self, id: CategoryId) -> Option<&CategoryResult> {
        self.categories.iter().find(|c| c.id == id)
    }

    pub fn non_empty(&self) -> impl Iterator<Item = &CategoryResult> {
        self.categories.iter().filter(|c| !c.items.is_empty())
    }
}
