use super::draw::Color;
use crate::engine::model::CategoryId;

const LIGHT: [u32; 8] = [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647];
const DARK: [u32; 8] = [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263];

fn dark() -> bool {
    adw::StyleManager::default().is_dark()
}

pub fn slot(index: usize) -> Color {
    let table = if dark() { DARK } else { LIGHT };
    Color::hex(table[index % 8])
}

pub fn other() -> Color {
    if dark() {
        Color::hex(0x7d7d84)
    } else {
        Color::hex(0x9a9aa1)
    }
}

pub fn category_slot(id: CategoryId) -> Option<usize> {
    match id {
        CategoryId::AppCache => Some(0),
        CategoryId::BrowserCache => Some(1),
        CategoryId::SnapRevisions => Some(2),
        CategoryId::PackageCache => Some(3),
        CategoryId::DeveloperCache => Some(4),
        CategoryId::SystemLogs => Some(5),
        CategoryId::TempFiles => Some(6),
        CategoryId::CrashReports => Some(7),
        CategoryId::Thumbnails | CategoryId::ResidualConfigs | CategoryId::UnusedPackages => None,
    }
}

pub fn category(id: CategoryId) -> Color {
    category_slot(id).map(slot).unwrap_or_else(other)
}

pub fn used() -> Color {
    slot(0)
}

pub fn reclaimable() -> Color {
    slot(1)
}

pub fn trash() -> Color {
    slot(2)
}
