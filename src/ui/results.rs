use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use adw::prelude::*;

use super::charts::anim::{self, Tween};
use super::charts::donut::{DonutChart, Segment};
use super::charts::palette;
use super::widgets;
use crate::engine::cleaner::Job;
use crate::engine::format;
use crate::engine::model::{CategoryId, CategoryResult, Risk, ScanReport};

const VISIBLE_ITEMS: usize = 150;

struct CategoryModel {
    result: CategoryResult,
    selected: RefCell<Vec<bool>>,
    check: gtk::CheckButton,
    item_checks: RefCell<Vec<gtk::CheckButton>>,
    selected_label: gtk::Label,
    updating: Cell<bool>,
}

impl CategoryModel {
    fn sync_category_check(&self) {
        let selected = self.selected.borrow();
        let count = selected.iter().filter(|s| **s).count();
        self.updating.set(true);
        self.check.set_active(count > 0);
        self.check.set_inconsistent(count > 0 && count < selected.len());
        self.updating.set(false);
        let bytes: u64 = self
            .result
            .items
            .iter()
            .zip(selected.iter())
            .filter(|(_, s)| **s)
            .map(|(i, _)| i.bytes)
            .sum();
        self.selected_label.set_label(&if count == 0 {
            "Not selected".to_string()
        } else if count == selected.len() {
            format!("All {} selected", format::size(bytes))
        } else {
            format!("{} selected", format::size(bytes))
        });
    }

    fn apply(&self, values: &[bool]) {
        {
            let mut selected = self.selected.borrow_mut();
            for (slot, value) in selected.iter_mut().zip(values) {
                *slot = *value;
            }
        }
        self.updating.set(true);
        let selected = self.selected.borrow();
        for (check, value) in self.item_checks.borrow().iter().zip(selected.iter()) {
            check.set_active(*value);
        }
        drop(selected);
        self.updating.set(false);
        self.sync_category_check();
    }
}

pub struct Selection {
    pub bytes: u64,
    pub files: u64,
    pub items: u64,
    pub privileged: u64,
    pub categories: u64,
}

pub struct ResultsView {
    pub root: gtk::Box,
    donut: DonutChart,
    total_label: gtk::Label,
    total_caption: gtk::Label,
    legend: gtk::FlowBox,
    groups: gtk::Box,
    footer_title: gtk::Label,
    footer_sub: gtk::Label,
    pub clean_button: gtk::Button,
    pub rescan_button: gtk::Button,
    models: RefCell<Vec<Rc<CategoryModel>>>,
    total_bytes: Cell<u64>,
    tween: Tween,
}

impl ResultsView {
    pub fn new() -> Rc<Self> {
        let content = widgets::content_box(20);

        let summary = gtk::Box::new(gtk::Orientation::Horizontal, 32);
        summary.add_css_class("card");
        summary.add_css_class("dust-card");
        let donut = DonutChart::new(250);
        summary.append(&donut.area);
        let info = gtk::Box::new(gtk::Orientation::Vertical, 6);
        info.set_valign(gtk::Align::Center);
        info.set_hexpand(true);
        info.append(&widgets::label("RECLAIMABLE SPACE", &["caption-heading", "dim-label"]));
        let total_label = widgets::label("0 bytes", &["big-number"]);
        info.append(&total_label);
        let total_caption = widgets::label("", &["dim-label"]);
        info.append(&total_caption);
        let legend = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(2)
            .min_children_per_line(1)
            .column_spacing(18)
            .row_spacing(6)
            .homogeneous(true)
            .margin_top(10)
            .build();
        info.append(&legend);
        summary.append(&info);
        content.append(&summary);

        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let heading = widgets::label("Found Items", &["title-4"]);
        heading.set_hexpand(true);
        heading.set_valign(gtk::Align::Center);
        toolbar.append(&heading);
        let smart = gtk::Button::with_mnemonic("_Smart Select");
        smart.set_tooltip_text(Some("Select only the items DustOff is confident about"));
        smart.add_css_class("flat");
        let all = gtk::Button::with_mnemonic("Select _All");
        all.add_css_class("flat");
        let none = gtk::Button::with_mnemonic("Select _None");
        none.add_css_class("flat");
        for b in [&smart, &all, &none] {
            toolbar.append(b);
        }
        content.append(&toolbar);
        content.append(&widgets::label(
            "Items marked with a star are recommended. A lock means administrator permission is needed. Expand a category to fine-tune what is removed.",
            &["dim-label", "caption"],
        ));

        let groups = gtk::Box::new(gtk::Orientation::Vertical, 18);
        content.append(&groups);

        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        footer.add_css_class("footer-bar");
        let footer_text = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let footer_title = widgets::label("Nothing selected", &["heading", "numeric"]);
        let footer_sub = widgets::label("", &["caption", "dim-label"]);
        footer_text.append(&footer_title);
        footer_text.append(&footer_sub);
        footer_text.set_hexpand(true);
        footer_text.set_valign(gtk::Align::Center);
        footer.append(&footer_text);
        let clean_button = widgets::pill_button("_Clean Up", "edit-clear-all-symbolic", "destructive-action");
        clean_button.set_tooltip_text(Some("Remove the selected items (Ctrl+Enter)"));
        let rescan_button = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Scan Again (Ctrl+R)")
            .valign(gtk::Align::Center)
            .build();
        rescan_button.add_css_class("flat");
        rescan_button.add_css_class("circular");
        footer.append(&rescan_button);
        footer.append(&clean_button);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&widgets::page(&content, 1040));
        root.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        root.append(&footer);

        let view = Rc::new(Self {
            root,
            donut,
            total_label,
            total_caption,
            legend,
            groups,
            footer_title,
            footer_sub,
            clean_button,
            rescan_button,
            models: RefCell::new(Vec::new()),
            total_bytes: Cell::new(0),
            tween: Tween::default(),
        });
        let weak = Rc::downgrade(&view);
        smart.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.select_with(|_, recommended| recommended);
            }
        });
        let weak = Rc::downgrade(&view);
        all.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.select_with(|_, _| true);
            }
        });
        let weak = Rc::downgrade(&view);
        none.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.select_with(|_, _| false);
            }
        });
        view
    }

    fn select_with<F: Fn(CategoryId, bool) -> bool>(&self, rule: F) {
        for model in self.models.borrow().iter() {
            let values: Vec<bool> = model.result.items.iter().map(|i| rule(model.result.id, i.recommended)).collect();
            model.apply(&values);
        }
        self.update_footer();
    }

    pub fn set_report(self: &Rc<Self>, report: &ScanReport, smart: bool) {
        let total = report.total_bytes();
        let previous = self.total_bytes.replace(total);
        anim::count_up(&self.total_label, &self.tween, if previous == total { 0 } else { previous.min(total) }, total, 1000, format::size);
        let active = report.non_empty().count();
        self.total_caption.set_label(&format!(
            "{} across {} · {} examined in {}",
            format::plural(report.total_files(), "file", "files"),
            format::plural(active as u64, "category", "categories"),
            format::plural(report.examined, "file", "files"),
            format::duration_ms(report.duration_ms)
        ));

        let mut segments: Vec<Segment> = Vec::new();
        let mut other_bytes = 0u64;
        let mut other_names = Vec::new();
        let mut sorted: Vec<&CategoryResult> = report.non_empty().collect();
        sorted.sort_by(|a, b| b.bytes().cmp(&a.bytes()));
        for category in &sorted {
            if palette::category_slot(category.id).is_some() {
                segments.push(Segment {
                    label: category.id.info().title.to_string(),
                    value: category.bytes() as f64,
                    color: palette::category(category.id),
                    detail: format::size(category.bytes()),
                });
            } else {
                other_bytes += category.bytes();
                other_names.push(category.id.info().title);
            }
        }
        if other_bytes > 0 {
            segments.push(Segment {
                label: "Other".into(),
                value: other_bytes as f64,
                color: palette::other(),
                detail: format::size(other_bytes),
            });
        }
        self.donut.set_data(segments.clone(), &format::size(total), "can be freed");

        while let Some(child) = self.legend.first_child() {
            self.legend.remove(&child);
        }
        for category in &sorted {
            if let Some(slot) = palette::category_slot(category.id) {
                let item = widgets::legend_item(move || palette::slot(slot), category.id.info().title, &format::size(category.bytes()));
                self.legend.insert(&item, -1);
            }
        }
        if other_bytes > 0 {
            let item = widgets::legend_item(palette::other, "Other", &format::size(other_bytes));
            item.set_tooltip_text(Some(&other_names.join(", ")));
            self.legend.insert(&item, -1);
        }

        widgets::clear_box(&self.groups);
        let mut models = Vec::new();
        let group = adw::PreferencesGroup::new();
        let mut ordered: Vec<&CategoryResult> = sorted.clone();
        ordered.sort_by_key(|c| (c.id.info().risk == Risk::Review, std::cmp::Reverse(c.bytes())));
        for (index, category) in ordered.into_iter().enumerate() {
            let model = self.build_category(category, smart, &group);
            models.push(model);
            let _ = index;
        }
        self.groups.append(&group);

        let empty: Vec<CategoryId> = CategoryId::ALL
            .iter()
            .copied()
            .filter(|id| report.category(*id).map(|c| c.items.is_empty()).unwrap_or(false))
            .collect();
        if !empty.is_empty() {
            let clean_group = adw::PreferencesGroup::new();
            let expander = adw::ExpanderRow::builder()
                .title(format!("Already clean ({})", empty.len()))
                .subtitle("Nothing worth removing was found here")
                .use_markup(false)
                .build();
            expander.add_prefix(&widgets::icon_bubble("object-select-symbolic", "good"));
            for id in empty {
                let info = id.info();
                let row = adw::ActionRow::builder().title(info.title).subtitle(info.description).use_markup(false).build();
                row.add_prefix(&gtk::Image::from_icon_name(info.icon));
                expander.add_row(&row);
            }
            clean_group.add(&expander);
            self.groups.append(&clean_group);
        }
        *self.models.borrow_mut() = models;
        self.update_footer();
    }

    fn build_category(self: &Rc<Self>, category: &CategoryResult, smart: bool, group: &adw::PreferencesGroup) -> Rc<CategoryModel> {
        let info = category.id.info();
        let expander = adw::ExpanderRow::builder()
            .title(info.title)
            .subtitle(info.description)
            .use_markup(false)
            .build();
        let check = gtk::CheckButton::builder()
            .valign(gtk::Align::Center)
            .tooltip_text(format!("Select all of {}", info.title))
            .build();
        check.update_property(&[gtk::accessible::Property::Label(&format!("Select {}", info.title))]);
        expander.add_prefix(&check);
        let icon = gtk::Image::from_icon_name(info.icon);
        expander.add_prefix(&icon);
        let suffix = gtk::Box::new(gtk::Orientation::Vertical, 2);
        suffix.set_valign(gtk::Align::Center);
        let size = gtk::Label::new(Some(&format::size(category.bytes())));
        size.add_css_class("heading");
        size.add_css_class("numeric");
        size.set_xalign(1.0);
        let selected_label = gtk::Label::new(None);
        selected_label.add_css_class("caption");
        selected_label.add_css_class("dim-label");
        selected_label.set_xalign(1.0);
        suffix.append(&size);
        suffix.append(&selected_label);
        expander.add_suffix(&widgets::badge(info.risk.label(), info.risk.css()));
        expander.add_suffix(&suffix);

        if let Some(note) = &category.note {
            let row = adw::ActionRow::builder().title(note.as_str()).use_markup(false).build();
            row.add_css_class("note-row");
            row.add_prefix(&gtk::Image::from_icon_name("dialog-information-symbolic"));
            expander.add_row(&row);
        }

        let initial: Vec<bool> = category.items.iter().map(|i| if smart { i.recommended } else { true }).collect();
        let model = Rc::new(CategoryModel {
            result: category.clone(),
            selected: RefCell::new(initial),
            check: check.clone(),
            item_checks: RefCell::new(Vec::new()),
            selected_label,
            updating: Cell::new(false),
        });

        let mut checks = Vec::new();
        for (index, item) in category.items.iter().enumerate().take(VISIBLE_ITEMS) {
            let item_check = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
            item_check.set_active(model.selected.borrow()[index]);
            let mut subtitle = item.reason.clone();
            if item.files > 1 {
                subtitle.push_str(&format!(" · {}", format::plural(item.files, "file", "files")));
            }
            let row = adw::ActionRow::builder()
                .title(item.title.as_str())
                .subtitle(subtitle)
                .use_markup(false)
                .activatable_widget(&item_check)
                .subtitle_lines(2)
                .build();
            row.add_prefix(&item_check);
            if item.recommended {
                let star = gtk::Image::from_icon_name("starred-symbolic");
                star.add_css_class("smart-pick");
                star.set_tooltip_text(Some(&format!("Recommended · {}% confidence", item.confidence)));
                row.add_suffix(&star);
            }
            if item.privileged {
                let lock = gtk::Image::from_icon_name("system-lock-screen-symbolic");
                lock.add_css_class("lock-icon");
                lock.set_tooltip_text(Some("Needs administrator permission"));
                row.add_suffix(&lock);
            }
            let size = gtk::Label::new(Some(&if item.bytes == 0 && item.files == 0 {
                "Settings only".to_string()
            } else {
                format::size(item.bytes)
            }));
            size.add_css_class("dim-label");
            size.add_css_class("numeric");
            row.add_suffix(&size);
            let weak_model: Weak<CategoryModel> = Rc::downgrade(&model);
            let weak_view = Rc::downgrade(self);
            item_check.connect_toggled(move |c| {
                let (Some(model), Some(view)) = (weak_model.upgrade(), weak_view.upgrade()) else { return };
                if model.updating.get() {
                    return;
                }
                model.selected.borrow_mut()[index] = c.is_active();
                model.sync_category_check();
                view.update_footer();
            });
            expander.add_row(&row);
            checks.push(item_check);
        }
        if category.items.len() > VISIBLE_ITEMS {
            let hidden = &category.items[VISIBLE_ITEMS..];
            let bytes: u64 = hidden.iter().map(|i| i.bytes).sum();
            let row = adw::ActionRow::builder()
                .title(format!("{} more items", format::count(hidden.len() as u64)))
                .subtitle(format!("{} · follow the category selection", format::size(bytes)))
                .use_markup(false)
                .build();
            expander.add_row(&row);
        }
        *model.item_checks.borrow_mut() = checks;
        model.sync_category_check();

        let weak_model = Rc::downgrade(&model);
        let weak_view = Rc::downgrade(self);
        check.connect_toggled(move |c| {
            let (Some(model), Some(view)) = (weak_model.upgrade(), weak_view.upgrade()) else { return };
            if model.updating.get() {
                return;
            }
            let value = c.is_active();
            let values = vec![value; model.result.items.len()];
            model.apply(&values);
            view.update_footer();
        });
        group.add(&expander);
        model
    }

    pub fn selection(&self) -> Selection {
        let mut s = Selection {
            bytes: 0,
            files: 0,
            items: 0,
            privileged: 0,
            categories: 0,
        };
        for model in self.models.borrow().iter() {
            let selected = model.selected.borrow();
            let mut any = false;
            for (item, chosen) in model.result.items.iter().zip(selected.iter()) {
                if *chosen {
                    any = true;
                    s.bytes += item.bytes;
                    s.files += item.files;
                    s.items += 1;
                    if item.privileged {
                        s.privileged += 1;
                    }
                }
            }
            if any {
                s.categories += 1;
            }
        }
        s
    }

    pub fn selected_jobs(&self) -> Vec<Job> {
        let mut jobs = Vec::new();
        for model in self.models.borrow().iter() {
            let selected = model.selected.borrow();
            for (item, chosen) in model.result.items.iter().zip(selected.iter()) {
                if *chosen {
                    jobs.push(Job {
                        category: model.result.id,
                        item: item.clone(),
                    });
                }
            }
        }
        jobs
    }

    fn update_footer(&self) {
        let s = self.selection();
        if s.items == 0 {
            self.footer_title.set_label("Nothing selected");
            self.footer_sub.set_label("Tick the items you want to remove");
        } else {
            self.footer_title.set_label(&format!("{} selected", format::size(s.bytes)));
            let permission = if s.privileged > 0 {
                "your password will be requested for system items"
            } else {
                "no password needed"
            };
            self.footer_sub.set_label(&format!(
                "{} in {} · {}",
                format::plural(s.items, "item", "items"),
                format::plural(s.categories, "category", "categories"),
                permission
            ));
        }
        self.clean_button.set_sensitive(s.items > 0);
        self.donut.set_center(
            &format::size(self.total_bytes.get()),
            &if s.items > 0 {
                format!("{} selected", format::size(s.bytes))
            } else {
                "can be freed".to_string()
            },
        );
    }
}
