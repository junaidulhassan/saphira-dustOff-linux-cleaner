use std::rc::Rc;

use adw::prelude::*;

use super::charts::anim::{self, Tween};
use super::charts::ring::RingGauge;
use super::widgets::{self, StatCard};
use super::window::AppState;
use crate::engine::{disk, format, walker};

pub struct OverviewPage {
    pub root: gtk::ScrolledWindow,
    ring: RingGauge,
    headline: gtk::Label,
    usage: gtk::Label,
    health: gtk::Label,
    reclaim: StatCard,
    reclaimed: StatCard,
    last: StatCard,
    trash: StatCard,
    tween: Tween,
}

impl OverviewPage {
    pub fn new(state: &Rc<AppState>) -> Rc<Self> {
        let content = widgets::content_box(22);

        let hero = gtk::Box::new(gtk::Orientation::Horizontal, 36);
        hero.add_css_class("card");
        hero.add_css_class("dust-card");
        hero.add_css_class("hero-card");
        let ring = RingGauge::new(220, 20.0);
        hero.append(&ring.area);

        let text = gtk::Box::new(gtk::Orientation::Vertical, 8);
        text.set_valign(gtk::Align::Center);
        text.set_hexpand(true);
        text.append(&widgets::label("SYSTEM DISK", &["caption-heading", "dim-label"]));
        let headline = widgets::label("Checking your disk…", &["hero-title"]);
        text.append(&headline);
        let usage = widgets::label("", &["dim-label"]);
        text.append(&usage);
        let health = widgets::badge("", "health-good");
        health.set_halign(gtk::Align::Start);
        text.append(&health);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        actions.set_margin_top(14);
        let scan = widgets::pill_button("_Scan System", "system-search-symbolic", "suggested-action");
        scan.set_tooltip_text(Some("Find reclaimable space (Ctrl+R)"));
        scan.set_action_name(Some("win.scan"));
        actions.append(&scan);
        let insights = widgets::pill_button("View _Insights", "x-office-document-symbolic", "");
        insights.set_action_name(Some("win.page"));
        insights.set_action_target_value(Some(&"insights".to_variant()));
        actions.append(&insights);
        text.append(&actions);
        text.append(&widgets::label(
            "Scanning never removes anything. You review every item before cleaning.",
            &["caption", "dim-label"],
        ));
        hero.append(&text);
        content.append(&hero);

        let stats = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        stats.set_homogeneous(true);
        let reclaim = widgets::stat_card("edit-clear-all-symbolic", "Reclaimable Now");
        let reclaimed = widgets::stat_card("security-high-symbolic", "Reclaimed All-Time");
        let last = widgets::stat_card("document-open-recent-symbolic", "Last Cleanup");
        let trash = widgets::stat_card("user-trash-symbolic", "In Trash");
        for card in [&reclaim, &reclaimed, &last, &trash] {
            stats.append(&card.root);
        }
        content.append(&stats);

        let safeguards = adw::PreferencesGroup::builder()
            .title("Built-in Safeguards")
            .description("DustOff is designed to free space without ever harming your system or your data.")
            .build();
        let rows = [
            ("folder-documents-symbolic", "Personal folders are never scanned", "Documents, Pictures, Downloads, Desktop and your settings are completely off-limits."),
            ("user-trash-symbolic", "Your Trash is left alone", "Files you moved to Trash stay there until you decide to empty it yourself."),
            ("changes-prevent-symbolic", "Files in use are skipped", "Anything a running app has open is never touched, and open browsers are not pre-selected."),
            ("security-high-symbolic", "Every file is verified twice", "Each path is checked against strict safety rules when found and again right before removal."),
            ("system-lock-screen-symbolic", "System changes need your permission", "Items owned by the system are removed only after you authorize them with your password."),
        ];
        for (icon, title, subtitle) in rows {
            let row = adw::ActionRow::builder().title(title).subtitle(subtitle).use_markup(false).build();
            row.add_prefix(&widgets::icon_bubble(icon, "good"));
            safeguards.add(&row);
        }
        content.append(&safeguards);

        let page = Rc::new(Self {
            root: widgets::page(&content, 1040),
            ring,
            headline,
            usage,
            health,
            reclaim,
            reclaimed,
            last,
            trash,
            tween: Tween::default(),
        });
        let _ = state;
        page
    }

    pub fn refresh(&self, state: &AppState) {
        let disk = disk::root();
        let used = disk.used_fraction();
        let report = state.report.borrow().clone();
        let reclaimable = report.as_ref().map(|r| r.total_bytes()).unwrap_or(0);
        let secondary = disk.fraction_of(reclaimable.min(disk.used));
        self.ring.set_text(&format::percent(used), "used");
        self.ring.set_tooltip(vec![
            "System disk".into(),
            format!("{} used of {}", format::size(disk.used), format::size(disk.used + disk.available)),
            if reclaimable > 0 {
                format!("{} reclaimable (orange)", format::size(reclaimable))
            } else {
                "Run a scan to find reclaimable space".into()
            },
        ]);
        self.ring.set_values(used, secondary, 1100);
        self.headline.set_label(&format!("{} free", format::size(disk.available)));
        self.usage.set_label(&format!(
            "{} of {} in use",
            format::size(disk.used),
            format::size(disk.used + disk.available)
        ));
        let (text, class) = if used >= 0.9 {
            ("Critically low on space", "health-critical")
        } else if used >= 0.75 {
            ("Space is getting tight", "health-fair")
        } else {
            ("Healthy", "health-good")
        };
        for c in ["health-good", "health-fair", "health-critical"] {
            self.health.remove_css_class(c);
        }
        self.health.add_css_class(class);
        self.health.set_label(text);

        match &report {
            Some(r) => {
                anim::count_up(&self.reclaim.value, &self.tween, 0, reclaimable, 900, format::size);
                self.reclaim.caption.set_label(&format!(
                    "Found {}",
                    format::relative(r.finished_at, walker::now())
                ));
                self.trash.value.set_label(&format::size(r.trash_bytes));
                self.trash.caption.set_label("Never emptied by DustOff");
            }
            None => {
                self.reclaim.value.set_label("—");
                self.reclaim.caption.set_label("Run a scan to find out");
                self.trash.value.set_label("—");
                self.trash.caption.set_label("Never emptied by DustOff");
            }
        }
        let history = state.history.borrow();
        let total: u64 = history.iter().map(|h| h.freed).sum();
        self.reclaimed.value.set_label(&format::size(total));
        self.reclaimed
            .caption
            .set_label(&format::plural(history.len() as u64, "cleanup", "cleanups"));
        match history.last() {
            Some(entry) => {
                self.last.value.set_label(&format::size(entry.freed));
                self.last.caption.set_label(&format!("Freed {}", format::relative(entry.timestamp, walker::now())));
            }
            None => {
                self.last.value.set_label("Never");
                self.last.caption.set_label("No cleanups yet");
            }
        }
    }
}
