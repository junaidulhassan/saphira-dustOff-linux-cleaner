use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;

use super::charts::bars::{Bar, Column, ColumnChart, HBarChart, Part, StackBar};
use super::charts::palette;
use super::widgets;
use super::window::AppState;
use crate::engine::insights::{self, Tone};
use crate::engine::model::Item;
use crate::engine::{disk, format, walker};

pub struct InsightsPage {
    pub root: gtk::ScrolledWindow,
    composition: StackBar,
    legend: gtk::FlowBox,
    disk_caption: gtk::Label,
    categories: HBarChart,
    categories_caption: gtk::Label,
    history: ColumnChart,
    history_caption: gtk::Label,
    insights: gtk::ListBox,
    largest: gtk::ListBox,
    content: gtk::Box,
}

impl InsightsPage {
    pub fn new(state: &Rc<AppState>) -> Rc<Self> {
        let content = widgets::content_box(20);

        let disk_card = widgets::card();
        widgets::card_header(&disk_card, "Disk Composition", "How your system disk is used right now");
        let disk_caption = widgets::label("", &["numeric"]);
        disk_card.append(&disk_caption);
        let composition = StackBar::new();
        composition.area.set_margin_top(8);
        disk_card.append(&composition.area);
        let legend = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(4)
            .min_children_per_line(2)
            .column_spacing(18)
            .row_spacing(6)
            .homogeneous(true)
            .build();
        disk_card.append(&legend);
        content.append(&disk_card);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        row.set_homogeneous(true);
        let cat_card = widgets::card();
        widgets::card_header(&cat_card, "Reclaimable by Category", "From your latest scan");
        let categories = HBarChart::new("Run a scan to see where space can be recovered");
        cat_card.append(&categories.area);
        let categories_caption = widgets::label("", &["caption", "dim-label"]);
        categories_caption.set_margin_top(6);
        cat_card.append(&categories_caption);
        row.append(&cat_card);
        let history_card = widgets::card();
        widgets::card_header(&history_card, "Cleanup History", "Space reclaimed in each cleanup");
        let history = ColumnChart::new(220, "Your cleanups will appear here");
        history_card.append(&history.area);
        let history_caption = widgets::label("", &["caption", "dim-label"]);
        history_caption.set_margin_top(6);
        history_card.append(&history_caption);
        row.append(&history_card);
        content.append(&row);

        content.append(&widgets::label("Smart Insights", &["title-4"]));
        let insights = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        insights.add_css_class("boxed-list");
        content.append(&insights);

        content.append(&widgets::label("Largest Items", &["title-4"]));
        let largest = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        largest.add_css_class("boxed-list");
        content.append(&largest);

        let _ = state;
        Rc::new(Self {
            root: widgets::page(&content, 1040),
            composition,
            legend,
            disk_caption,
            categories,
            categories_caption,
            history,
            history_caption,
            insights,
            largest,
            content,
        })
    }

    pub fn refresh(&self, state: &AppState) {
        let disk = disk::root();
        let report = state.report.borrow().clone();
        let junk = report.as_ref().map(|r| r.total_bytes()).unwrap_or(0).min(disk.used);
        let trash = report.as_ref().map(|r| r.trash_bytes).unwrap_or(0).min(disk.used - junk);
        let system = disk.used - junk - trash;
        self.disk_caption.set_label(&format!(
            "{} used of {} · {} free",
            format::size(disk.used),
            format::size(disk.used + disk.available),
            format::size(disk.available)
        ));
        let parts = vec![
            Part { label: "System & apps".into(), value: system as f64, color: palette::used() },
            Part { label: "Reclaimable junk".into(), value: junk as f64, color: palette::reclaimable() },
            Part { label: "Trash (kept)".into(), value: trash as f64, color: palette::trash() },
        ];
        self.composition.set_data(
            parts
                .into_iter()
                .chain(std::iter::once(Part {
                    label: "Free space".into(),
                    value: disk.available as f64,
                    color: palette::other().alpha(0.0),
                }))
                .collect(),
        );
        while let Some(child) = self.legend.first_child() {
            self.legend.remove(&child);
        }
        self.legend.insert(&widgets::legend_item(palette::used, "System & apps", &format::size(system)), -1);
        self.legend.insert(&widgets::legend_item(palette::reclaimable, "Reclaimable", &if report.is_some() { format::size(junk) } else { "Scan needed".into() }), -1);
        self.legend.insert(&widgets::legend_item(palette::trash, "Trash", &if report.is_some() { format::size(trash) } else { "—".into() }), -1);
        self.legend.insert(&widgets::legend_item(|| palette::other().alpha(0.35), "Free", &format::size(disk.available)), -1);

        match &report {
            Some(r) => {
                let mut cats: Vec<_> = r.non_empty().collect();
                cats.sort_by(|a, b| b.bytes().cmp(&a.bytes()));
                let total = r.total_bytes().max(1);
                self.categories.set_data(
                    cats.iter()
                        .map(|c| Bar {
                            label: c.id.info().title.to_string(),
                            value: c.bytes() as f64,
                            color: palette::category(c.id),
                            value_text: format::size(c.bytes()),
                            detail: format!(
                                "{} · {}",
                                format::percent(c.bytes() as f64 / total as f64),
                                format::plural(c.items.len() as u64, "item", "items")
                            ),
                        })
                        .collect(),
                );
                self.categories_caption.set_label(&format!(
                    "Scanned {} · {}",
                    format::relative(r.finished_at, walker::now()),
                    format::plural(r.examined, "file examined", "files examined")
                ));
            }
            None => {
                self.categories.set_data(Vec::new());
                self.categories_caption.set_label("");
            }
        }

        let history = state.history.borrow();
        let recent: Vec<_> = history.iter().rev().take(12).rev().collect();
        self.history.set_data(
            recent
                .iter()
                .map(|h| Column {
                    label: glib::DateTime::from_unix_local(h.timestamp)
                        .ok()
                        .and_then(|d| d.format("%b %-e").ok())
                        .map(|s| s.to_string())
                        .unwrap_or_default(),
                    value: h.freed as f64,
                    color: palette::used(),
                    value_text: format::size(h.freed),
                    detail: format!(
                        "{} · {}",
                        format::plural(h.files, "item", "items"),
                        format::relative(h.timestamp, walker::now())
                    ),
                })
                .collect(),
        );
        let total: u64 = history.iter().map(|h| h.freed).sum();
        self.history_caption.set_label(&if history.is_empty() {
            String::new()
        } else {
            format!(
                "{} reclaimed across {}",
                format::size(total),
                format::plural(history.len() as u64, "cleanup", "cleanups")
            )
        });

        self.insights.remove_all();
        match &report {
            Some(r) => {
                for (i, insight) in insights::generate(r, &history).into_iter().enumerate() {
                    let row = adw::ActionRow::builder()
                        .title(insight.title.as_str())
                        .subtitle(insight.body.as_str())
                        .use_markup(false)
                        .subtitle_lines(0)
                        .build();
                    let tone = match insight.tone {
                        Tone::Good => "good",
                        Tone::Info => "info",
                        Tone::Warning => "warning",
                    };
                    row.add_prefix(&widgets::icon_bubble(insight.icon, tone));
                    let revealer = widgets::staggered(&row, i as u32);
                    self.insights.append(&revealer);
                }
            }
            None => {
                let row = adw::ActionRow::builder()
                    .title("Run a scan to unlock insights")
                    .subtitle("DustOff will explain where your space goes and what is safe to remove.")
                    .use_markup(false)
                    .build();
                row.add_prefix(&widgets::icon_bubble("system-search-symbolic", "info"));
                let button = gtk::Button::builder()
                    .label("Scan Now")
                    .valign(gtk::Align::Center)
                    .action_name("win.scan")
                    .build();
                button.add_css_class("suggested-action");
                row.add_suffix(&button);
                self.insights.append(&row);
            }
        }

        self.largest.remove_all();
        let mut items: Vec<(&str, &Item)> = report
            .as_ref()
            .map(|r| {
                r.categories
                    .iter()
                    .flat_map(|c| c.items.iter().map(move |i| (c.id.info().title, i)))
                    .collect()
            })
            .unwrap_or_default();
        items.sort_by(|a, b| b.1.bytes.cmp(&a.1.bytes));
        for (category, item) in items.iter().take(8) {
            let row = adw::ActionRow::builder()
                .title(item.title.as_str())
                .subtitle(format!("{category} · {}", item.reason))
                .use_markup(false)
                .build();
            let size = gtk::Label::new(Some(&format::size(item.bytes)));
            size.add_css_class("heading");
            size.add_css_class("numeric");
            row.add_suffix(&size);
            self.largest.append(&row);
        }
        self.largest.set_visible(!items.is_empty());
        if let Some(label) = self.largest.prev_sibling() {
            label.set_visible(!items.is_empty());
        }
        let _ = &self.content;
    }
}
