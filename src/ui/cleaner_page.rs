use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use adw::prelude::*;
use gtk::glib;

use super::charts::anim::{self, Tween};
use super::charts::area::LiveAreaChart;
use super::charts::bars::{Bar, Column, ColumnChart, HBarChart};
use super::charts::palette;
use super::charts::ring::{RingGauge, ScanRadar};
use super::results::ResultsView;
use super::widgets;
use super::window::AppState;
use crate::engine::cleaner::{self, CleanEvent, CleanReport, Job};
use crate::engine::format;
use crate::engine::model::{CategoryId, ScanReport};
use crate::engine::scanner::{self, ScanEvent};
use crate::engine::store::HistoryEntry;
use crate::engine::walker;

struct ScanRow {
    id: CategoryId,
    status: gtk::Stack,
    spinner: gtk::Spinner,
    size: gtk::Label,
}

struct CleanRow {
    id: CategoryId,
    bar: gtk::ProgressBar,
    label: gtk::Label,
    planned: u64,
    freed: Cell<u64>,
}

pub struct CleanerPage {
    pub root: gtk::Stack,
    app: Weak<AppState>,
    radar: ScanRadar,
    scan_title: gtk::Label,
    scan_path: gtk::Label,
    scan_list: gtk::ListBox,
    scan_rows: RefCell<Vec<ScanRow>>,
    scan_cancel: RefCell<Option<Arc<AtomicBool>>>,
    results: Rc<ResultsView>,
    clean_ring: RingGauge,
    clean_area: LiveAreaChart,
    clean_title: gtk::Label,
    clean_path: gtk::Label,
    clean_stats: gtk::Label,
    clean_rows_box: gtk::Box,
    clean_rows: RefCell<Vec<CleanRow>>,
    clean_cancel: RefCell<Option<Arc<AtomicBool>>>,
    stop_button: gtk::Button,
    summary: gtk::Box,
    scanning: Cell<bool>,
    cleaning: Cell<bool>,
    quiet: Cell<bool>,
    scan_before_clean: Cell<u64>,
    tween: Tween,
}

impl CleanerPage {
    pub fn new(state: &Rc<AppState>) -> Rc<Self> {
        let root = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(350)
            .vexpand(true)
            .build();

        let start = widgets::pill_button("_Start Scan", "system-search-symbolic", "suggested-action");
        start.set_halign(gtk::Align::Center);
        start.set_action_name(Some("win.scan"));
        start.set_tooltip_text(Some("Ctrl+R"));
        let idle = adw::StatusPage::builder()
            .paintable(&super::logo())
            .title("Ready When You Are")
            .description("DustOff looks for caches, old logs, crash reports and leftovers that are safe to remove.\nYou review everything before a single file is deleted.")
            .child(&start)
            .build();
        root.add_named(&idle, Some("idle"));

        let again = widgets::pill_button("Scan _Again", "view-refresh-symbolic", "");
        again.set_halign(gtk::Align::Center);
        again.set_action_name(Some("win.scan"));
        let spotless = adw::StatusPage::builder()
            .icon_name("object-select-symbolic")
            .title("Nothing to Clean")
            .description("Your system is in great shape. DustOff found no junk worth removing.")
            .child(&again)
            .build();
        root.add_named(&spotless, Some("spotless"));

        let scan_box = gtk::Box::new(gtk::Orientation::Vertical, 14);
        scan_box.set_margin_top(28);
        scan_box.set_margin_bottom(28);
        scan_box.set_margin_start(18);
        scan_box.set_margin_end(18);
        let radar = ScanRadar::new(260);
        scan_box.append(&radar.area);
        let scan_title = gtk::Label::new(Some("Preparing scan…"));
        scan_title.add_css_class("title-2");
        scan_box.append(&scan_title);
        let scan_path = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(70)
            .build();
        scan_path.add_css_class("path-label");
        scan_path.add_css_class("dim-label");
        scan_box.append(&scan_path);
        let scan_list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .margin_top(10)
            .build();
        scan_list.add_css_class("boxed-list");
        scan_box.append(&scan_list);
        let cancel_scan = widgets::pill_button("_Cancel", "process-stop-symbolic", "");
        cancel_scan.set_halign(gtk::Align::Center);
        cancel_scan.set_margin_top(8);
        scan_box.append(&cancel_scan);
        root.add_named(&widgets::page(&scan_box, 620), Some("scanning"));

        let results = ResultsView::new();
        root.add_named(&results.root, Some("results"));

        let clean_box = widgets::content_box(18);
        let live = gtk::Box::new(gtk::Orientation::Horizontal, 32);
        live.add_css_class("card");
        live.add_css_class("dust-card");
        let clean_ring = RingGauge::new(210, 16.0);
        live.append(&clean_ring.area);
        let live_text = gtk::Box::new(gtk::Orientation::Vertical, 6);
        live_text.set_hexpand(true);
        live_text.set_valign(gtk::Align::Center);
        let clean_title = widgets::label("Preparing…", &["title-2"]);
        live_text.append(&clean_title);
        let clean_path = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .xalign(0.0)
            .max_width_chars(60)
            .build();
        clean_path.add_css_class("path-label");
        clean_path.add_css_class("dim-label");
        live_text.append(&clean_path);
        let chart_title = widgets::label("Space freed over time", &["caption-heading", "dim-label"]);
        chart_title.set_margin_top(10);
        live_text.append(&chart_title);
        let clean_area = LiveAreaChart::new(150);
        live_text.append(&clean_area.area);
        let clean_stats = widgets::label("", &["caption", "dim-label", "numeric"]);
        live_text.append(&clean_stats);
        live.append(&live_text);
        clean_box.append(&live);
        let progress_card = widgets::card();
        widgets::card_header(&progress_card, "Progress by Category", "");
        let clean_rows_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
        progress_card.append(&clean_rows_box);
        clean_box.append(&progress_card);
        let stop_button = widgets::pill_button("_Stop", "media-playback-stop-symbolic", "");
        stop_button.set_halign(gtk::Align::Center);
        clean_box.append(&stop_button);
        root.add_named(&widgets::page(&clean_box, 980), Some("cleaning"));

        let summary = widgets::content_box(20);
        root.add_named(&widgets::page(&summary, 980), Some("summary"));
        root.set_visible_child_name("idle");

        let page = Rc::new(Self {
            root,
            app: Rc::downgrade(state),
            radar,
            scan_title,
            scan_path,
            scan_list,
            scan_rows: RefCell::new(Vec::new()),
            scan_cancel: RefCell::new(None),
            results,
            clean_ring,
            clean_area,
            clean_title,
            clean_path,
            clean_stats,
            clean_rows_box,
            clean_rows: RefCell::new(Vec::new()),
            clean_cancel: RefCell::new(None),
            stop_button,
            summary,
            scanning: Cell::new(false),
            cleaning: Cell::new(false),
            quiet: Cell::new(false),
            scan_before_clean: Cell::new(0),
            tween: Tween::default(),
        });

        let weak = Rc::downgrade(&page);
        cancel_scan.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                if let Some(flag) = p.scan_cancel.borrow().as_ref() {
                    flag.store(true, Ordering::Relaxed);
                }
                p.scan_title.set_label("Stopping…");
            }
        });
        let weak = Rc::downgrade(&page);
        page.stop_button.connect_clicked(move |button| {
            if let Some(p) = weak.upgrade() {
                if let Some(flag) = p.clean_cancel.borrow().as_ref() {
                    flag.store(true, Ordering::Relaxed);
                }
                button.set_sensitive(false);
                p.clean_title.set_label("Stopping safely…");
            }
        });
        let weak = Rc::downgrade(&page);
        page.results.clean_button.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.request_clean();
            }
        });
        page.results.rescan_button.set_action_name(Some("win.scan"));
        page
    }

    fn app(&self) -> Option<Rc<AppState>> {
        self.app.upgrade()
    }

    pub fn is_cleaning(&self) -> bool {
        self.cleaning.get()
    }

    pub fn start_scan(self: &Rc<Self>) {
        if self.cleaning.get() {
            if let Some(app) = self.app() {
                app.toast("Please wait until cleaning finishes.");
            }
            return;
        }
        if self.scanning.get() {
            if self.quiet.get() {
                self.quiet.set(false);
                self.show_scan_view();
            }
            return;
        }
        self.begin_scan(false);
    }

    fn begin_scan(self: &Rc<Self>, quiet: bool) {
        let Some(app) = self.app() else { return };
        self.scanning.set(true);
        self.quiet.set(quiet);
        if !quiet {
            self.show_scan_view();
        }
        let (events, cancel) = scanner::spawn(app.scan_options());
        *self.scan_cancel.borrow_mut() = Some(cancel);
        let page = self.clone();
        glib::spawn_future_local(async move {
            let mut planned = 1usize;
            let mut done = 0usize;
            let mut found = 0u64;
            while let Ok(event) = events.recv().await {
                match event {
                    ScanEvent::Planned(ids) => {
                        planned = ids.len().max(1);
                        page.build_scan_rows(&ids);
                    }
                    ScanEvent::CategoryStarted(id) => {
                        page.scan_title.set_label(&format!("Checking {}…", id.info().title));
                        for row in page.scan_rows.borrow().iter() {
                            if row.id == id {
                                row.size.set_label("Scanning…");
                                row.spinner.set_spinning(true);
                                row.status.set_visible_child_name("busy");
                            }
                        }
                    }
                    ScanEvent::Progress { files, found: so_far, path } => {
                        page.radar.update(
                            (done as f64 + 0.5) / planned as f64,
                            &format::size(so_far.max(found)),
                            "found so far",
                            &format!("{} examined", format::plural(files, "file", "files")),
                        );
                        page.scan_path.set_label(&path);
                    }
                    ScanEvent::CategoryFinished(result) => {
                        done += 1;
                        found += result.bytes();
                        for row in page.scan_rows.borrow().iter() {
                            if row.id == result.id {
                                row.spinner.set_spinning(false);
                                row.status.set_visible_child_name("done");
                                row.size.set_label(&if result.items.is_empty() {
                                    "Clean".to_string()
                                } else {
                                    format::size(result.bytes())
                                });
                            }
                        }
                        page.radar.update(done as f64 / planned as f64, &format::size(found), "found so far", "");
                    }
                    ScanEvent::Finished(report) => {
                        page.finish_scan(*report);
                        break;
                    }
                    ScanEvent::Cancelled => {
                        page.radar.stop();
                        if !page.quiet.get() {
                            let has_results = page.app().map(|a| a.report.borrow().is_some()).unwrap_or(false);
                            page.root.set_visible_child_name(if has_results { "results" } else { "idle" });
                            if let Some(app) = page.app() {
                                app.toast("Scan cancelled. Nothing was changed.");
                            }
                        }
                        break;
                    }
                }
            }
            page.scanning.set(false);
            page.quiet.set(false);
        });
    }

    fn show_scan_view(&self) {
        self.radar.update(0.0, "0 bytes", "found so far", "");
        self.radar.start();
        self.scan_title.set_label("Preparing scan…");
        self.scan_path.set_label("Reading running apps and installed software");
        self.root.set_visible_child_name("scanning");
    }

    fn build_scan_rows(&self, ids: &[CategoryId]) {
        self.scan_list.remove_all();
        let mut rows = Vec::new();
        for id in ids {
            let info = id.info();
            let row = adw::ActionRow::builder().title(info.title).use_markup(false).build();
            row.add_css_class("scan-status-row");
            row.add_prefix(&gtk::Image::from_icon_name(info.icon));
            let size = gtk::Label::new(Some("Waiting"));
            size.add_css_class("dim-label");
            size.add_css_class("numeric");
            row.add_suffix(&size);
            let status = gtk::Stack::builder()
                .transition_type(gtk::StackTransitionType::Crossfade)
                .transition_duration(250)
                .build();
            let waiting = gtk::Image::from_icon_name("content-loading-symbolic");
            waiting.add_css_class("dim-label");
            status.add_named(&waiting, Some("wait"));
            let spinner = gtk::Spinner::new();
            status.add_named(&spinner, Some("busy"));
            let done = gtk::Image::from_icon_name("object-select-symbolic");
            done.add_css_class("success");
            status.add_named(&done, Some("done"));
            status.set_visible_child_name("wait");
            row.add_suffix(&status);
            self.scan_list.append(&row);
            rows.push(ScanRow {
                id: *id,
                status,
                spinner,
                size,
            });
        }
        *self.scan_rows.borrow_mut() = rows;
    }

    fn finish_scan(self: &Rc<Self>, report: ScanReport) {
        self.radar.update(1.0, &format::size(report.total_bytes()), "can be freed", "");
        self.radar.stop();
        self.scanning.set(false);
        let Some(app) = self.app() else { return };
        let report = Rc::new(report);
        let total = report.total_bytes();
        *app.report.borrow_mut() = Some(report.clone());
        let smart = app.settings.borrow().smart_select;
        self.results.set_report(&report, smart);
        app.refresh_all();
        if self.quiet.get() {
            self.quiet.set(false);
            return;
        }
        if total == 0 {
            self.root.set_visible_child_name("spotless");
            app.toast("Scan complete. Your system is already clean.");
        } else {
            self.root.set_visible_child_name("results");
            app.toast(&format!("Scan complete · {} can be freed", format::size(total)));
        }
    }

    pub fn request_clean(self: &Rc<Self>) {
        if self.cleaning.get() || self.scanning.get() {
            return;
        }
        let Some(app) = self.app() else { return };
        if app.report.borrow().is_none() || self.root.visible_child_name().as_deref() != Some("results") {
            app.toast("Run a scan and review the results first.");
            return;
        }
        let selection = self.results.selection();
        if selection.items == 0 {
            app.toast("Select at least one item to clean.");
            return;
        }
        let mut body = format!(
            "{} from {} will be permanently removed.\n\nYour personal files and Trash are never touched.",
            format::plural(selection.items, "item", "items"),
            format::plural(selection.categories, "category", "categories")
        );
        if selection.privileged > 0 {
            body.push_str(&format!(
                "\n\n{} belong to the system, so you will be asked for your password.",
                format::plural(selection.privileged, "item", "items")
            ));
        }
        let dialog = adw::AlertDialog::new(Some(&format!("Clean Up {}?", format::size(selection.bytes))), Some(&body));
        dialog.add_responses(&[("cancel", "_Cancel"), ("clean", "_Clean Up")]);
        dialog.set_response_appearance("clean", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let page = self.clone();
        dialog.connect_response(None, move |_, response| {
            if response == "clean" {
                let jobs = page.results.selected_jobs();
                page.start_clean(jobs);
            }
        });
        dialog.present(Some(&app.window));
    }

    fn start_clean(self: &Rc<Self>, jobs: Vec<Job>) {
        if jobs.is_empty() || self.cleaning.get() {
            return;
        }
        self.cleaning.set(true);
        let total_planned: u64 = jobs.iter().map(|j| j.item.bytes).sum();
        let found_total = self.app().and_then(|a| a.report.borrow().as_ref().map(|r| r.total_bytes())).unwrap_or(total_planned);
        self.scan_before_clean.set(found_total);
        let mut planned: BTreeMap<CategoryId, u64> = BTreeMap::new();
        for job in &jobs {
            *planned.entry(job.category).or_insert(0) += job.item.bytes;
        }
        widgets::clear_box(&self.clean_rows_box);
        let mut rows = Vec::new();
        let mut ordered: Vec<(CategoryId, u64)> = planned.into_iter().collect();
        ordered.sort_by(|a, b| b.1.cmp(&a.1));
        for (id, bytes) in ordered {
            let row = gtk::Box::new(gtk::Orientation::Vertical, 6);
            let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            head.append(&widgets::color_dot(move || palette::category(id)));
            let title = widgets::label(id.info().title, &["clean-row-title"]);
            title.set_hexpand(true);
            head.append(&title);
            let label = gtk::Label::new(Some(&format!("0 bytes of {}", format::size(bytes))));
            label.add_css_class("dim-label");
            label.add_css_class("numeric");
            label.add_css_class("caption");
            head.append(&label);
            row.append(&head);
            let bar = gtk::ProgressBar::new();
            bar.add_css_class("clean-progress");
            row.append(&bar);
            self.clean_rows_box.append(&row);
            rows.push(CleanRow {
                id,
                bar,
                label,
                planned: bytes,
                freed: Cell::new(0),
            });
        }
        *self.clean_rows.borrow_mut() = rows;
        self.clean_ring.reset();
        self.clean_ring.set_text("0%", "0 bytes freed");
        self.clean_ring.set_tooltip(vec!["Cleaning progress".into(), format!("{} planned", format::size(total_planned))]);
        self.clean_area.reset();
        self.clean_area.set_live(true);
        self.clean_title.set_label("Preparing…");
        self.clean_path.set_label("");
        self.clean_stats.set_label("");
        self.stop_button.set_sensitive(true);
        self.root.set_visible_child_name("cleaning");

        let started = Instant::now();
        let (events, cancel) = cleaner::spawn(jobs);
        *self.clean_cancel.borrow_mut() = Some(cancel);
        let page = self.clone();
        glib::spawn_future_local(async move {
            let mut last_total = 0u64;
            while let Ok(event) = events.recv().await {
                match event {
                    CleanEvent::Phase(text) => page.clean_title.set_label(&text),
                    CleanEvent::Progress { category, freed, removed, current } => {
                        let delta = freed.saturating_sub(last_total);
                        last_total = freed;
                        let fraction = if total_planned > 0 { freed as f64 / total_planned as f64 } else { 1.0 };
                        page.clean_ring.set_values(fraction.min(1.0), 0.0, 260);
                        page.clean_ring.set_text(&format::percent(fraction), &format!("{} freed", format::size(freed)));
                        let elapsed = started.elapsed();
                        page.clean_area.push(elapsed.as_secs_f64(), freed as f64);
                        page.clean_path.set_label(&current);
                        page.clean_stats.set_label(&format!(
                            "{} removed · {}",
                            format::plural(removed, "item", "items"),
                            format::rate(freed, elapsed.as_millis() as u64)
                        ));
                        for row in page.clean_rows.borrow().iter() {
                            if row.id == category {
                                row.freed.set(row.freed.get() + delta);
                                let f = if row.planned > 0 { row.freed.get() as f64 / row.planned as f64 } else { 1.0 };
                                row.bar.set_fraction(f.min(1.0));
                                row.label.set_label(&format!(
                                    "{} of {}",
                                    format::size(row.freed.get()),
                                    format::size(row.planned)
                                ));
                            }
                        }
                    }
                    CleanEvent::Finished(report) => {
                        page.clean_area.push(started.elapsed().as_secs_f64(), report.freed as f64);
                        page.clean_area.set_live(false);
                        page.cleaning.set(false);
                        *page.clean_cancel.borrow_mut() = None;
                        page.show_summary(*report);
                        break;
                    }
                }
            }
            page.cleaning.set(false);
        });
    }

    fn show_summary(self: &Rc<Self>, report: CleanReport) {
        let Some(app) = self.app() else { return };
        if report.freed > 0 {
            app.record_cleanup(HistoryEntry {
                timestamp: walker::now(),
                freed: report.freed,
                files: report.removed,
                categories: report.per_category.clone(),
            });
        }
        widgets::clear_box(&self.summary);
        let mut index = 0u32;
        let mut next = || {
            index += 1;
            index
        };

        let hero = gtk::Box::new(gtk::Orientation::Vertical, 6);
        hero.set_halign(gtk::Align::Center);
        let icon_name = if report.freed > 0 { "object-select-symbolic" } else { "dialog-information-symbolic" };
        let icon = gtk::Image::from_icon_name(icon_name);
        icon.set_pixel_size(64);
        icon.add_css_class("summary-icon");
        hero.append(&icon);
        let headline = gtk::Label::new(Some("0 bytes"));
        headline.add_css_class("big-number");
        hero.append(&headline);
        anim::count_up(&headline, &self.tween, 0, report.freed, 1200, |v| format!("{} Freed", format::size(v)));
        let mut sub = format!(
            "{} removed in {}",
            format::plural(report.removed, "item", "items"),
            format::duration_ms(report.duration_ms)
        );
        if report.cancelled {
            sub.push_str(" · stopped early at your request");
        }
        let sub_label = gtk::Label::new(Some(&sub));
        sub_label.add_css_class("dim-label");
        hero.append(&sub_label);
        self.summary.append(&widgets::staggered(&hero, next()));

        if report.auth_denied {
            let group = adw::PreferencesGroup::new();
            let row = adw::ActionRow::builder()
                .title("System items were kept")
                .subtitle("Administrator permission was not granted, so files owned by the system were left untouched. You can try again at any time.")
                .use_markup(false)
                .build();
            row.add_prefix(&widgets::icon_bubble("system-lock-screen-symbolic", "warning"));
            group.add(&row);
            self.summary.append(&widgets::staggered(&group, next()));
        }

        let charts = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        charts.set_homogeneous(true);
        let before_card = widgets::card();
        widgets::card_header(&before_card, "Reclaimable Space", "Junk found by the scan, before and after cleaning");
        let columns = ColumnChart::new(210, "");
        let before = self.scan_before_clean.get();
        let after = before.saturating_sub(report.freed);
        columns.set_data(vec![
            Column {
                label: "Before".into(),
                value: before as f64,
                color: palette::reclaimable(),
                value_text: format::size(before),
                detail: "Found by the scan".into(),
            },
            Column {
                label: "After".into(),
                value: after as f64,
                color: palette::reclaimable(),
                value_text: format::size(after),
                detail: "Left behind on purpose or not selected".into(),
            },
        ]);
        before_card.append(&columns.area);
        charts.append(&before_card);

        let disk_card = widgets::card();
        widgets::card_header(&disk_card, "Disk Usage", "Your system disk before and after cleaning");
        let ring = RingGauge::new(170, 14.0);
        let before_used = report.disk_before.used_fraction();
        let after_used = report.disk_after.used_fraction();
        ring.set_values(before_used, 0.0, 0);
        ring.set_text(&format::percent(after_used), "used now");
        ring.set_tooltip(vec![
            "Disk usage".into(),
            format!("Before: {} used", format::percent(before_used)),
            format!("After: {} used", format::percent(after_used)),
        ]);
        disk_card.append(&ring.area);
        let ring_anim = ring.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(450), move || {
            ring_anim.set_values(after_used, 0.0, 1400);
        });
        let free_line = gtk::Label::new(Some(&format!(
            "Free space: {} → {}",
            format::size(report.disk_before.available),
            format::size(report.disk_after.available)
        )));
        free_line.add_css_class("numeric");
        free_line.set_margin_top(6);
        disk_card.append(&free_line);
        charts.append(&disk_card);
        self.summary.append(&widgets::staggered(&charts, next()));

        if !report.per_category.is_empty() {
            let breakdown = widgets::card();
            widgets::card_header(&breakdown, "Freed by Category", "Where the reclaimed space came from");
            let chart = HBarChart::new("");
            let mut items = report.per_category.clone();
            items.sort_by(|a, b| b.1.cmp(&a.1));
            chart.set_data(
                items
                    .iter()
                    .map(|(id, bytes)| Bar {
                        label: id.info().title.to_string(),
                        value: *bytes as f64,
                        color: palette::category(*id),
                        value_text: format::size(*bytes),
                        detail: format!("{} of the total", format::percent(*bytes as f64 / report.freed.max(1) as f64)),
                    })
                    .collect(),
            );
            breakdown.append(&chart.area);
            self.summary.append(&widgets::staggered(&breakdown, next()));
        }

        if !report.failures.is_empty() || report.skipped_in_use > 0 {
            let group = adw::PreferencesGroup::builder()
                .title("Kept for Safety")
                .description("These items were skipped or could not be removed. Nothing else on your system was affected.")
                .build();
            if report.skipped_in_use > 0 {
                let row = adw::ActionRow::builder()
                    .title(format!("{} in use by running apps", format::plural(report.skipped_in_use, "file was", "files were")))
                    .subtitle("They were left alone and will be considered again next time.")
                    .use_markup(false)
                    .build();
                row.add_prefix(&widgets::icon_bubble("changes-prevent-symbolic", "info"));
                group.add(&row);
            }
            if !report.failures.is_empty() {
                let expander = adw::ExpanderRow::builder()
                    .title(format!("{} not removed", format::plural(report.failures.len() as u64, "item was", "items were")))
                    .subtitle("Expand to see the reason for each one")
                    .use_markup(false)
                    .build();
                expander.add_prefix(&widgets::icon_bubble("dialog-information-symbolic", "neutral"));
                for failure in report.failures.iter().take(200) {
                    let row = adw::ActionRow::builder()
                        .title(failure.target.as_str())
                        .subtitle(failure.reason.as_str())
                        .use_markup(false)
                        .title_lines(1)
                        .build();
                    expander.add_row(&row);
                }
                group.add(&expander);
            }
            self.summary.append(&widgets::staggered(&group, next()));
        }

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        buttons.set_halign(gtk::Align::Center);
        buttons.set_margin_top(8);
        let done = widgets::pill_button("_Done", "object-select-symbolic", "suggested-action");
        let insights = widgets::pill_button("View _Insights", "x-office-document-symbolic", "");
        insights.set_action_name(Some("win.page"));
        insights.set_action_target_value(Some(&"insights".to_variant()));
        buttons.append(&done);
        buttons.append(&insights);
        let weak = Rc::downgrade(self);
        done.connect_clicked(move |_| {
            if let Some(page) = weak.upgrade() {
                if let Some(app) = page.app() {
                    let remaining = app.report.borrow().as_ref().map(|r| r.total_bytes()).unwrap_or(0);
                    page.root.set_visible_child_name(if remaining > 0 { "results" } else { "idle" });
                    app.show_page("overview");
                }
            }
        });
        self.summary.append(&widgets::staggered(&buttons, next()));

        self.root.set_visible_child_name("summary");
        if report.freed > 0 {
            app.toast(&format!("Done · {} freed", format::size(report.freed)));
        } else if report.auth_denied {
            app.toast("Nothing was removed because permission was not granted.");
        }
        app.refresh_all();
        self.quiet_rescan();
    }

    fn quiet_rescan(self: &Rc<Self>) {
        if !self.scanning.get() {
            self.begin_scan(true);
        }
    }
}
