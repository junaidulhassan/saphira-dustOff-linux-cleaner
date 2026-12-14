use std::f64::consts::TAU;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;

use super::charts::draw::Color;

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let label = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    for class in classes {
        label.add_css_class(class);
    }
    label
}

pub fn card() -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
    card.add_css_class("card");
    card.add_css_class("dust-card");
    card
}

pub fn card_header(card: &gtk::Box, title: &str, subtitle: &str) {
    card.append(&label(title, &["heading"]));
    if !subtitle.is_empty() {
        let sub = label(subtitle, &["dim-label", "caption"]);
        sub.set_margin_bottom(8);
        card.append(&sub);
    }
}

pub struct StatCard {
    pub root: gtk::Box,
    pub value: gtk::Label,
    pub caption: gtk::Label,
}

pub fn stat_card(icon: &str, title: &str) -> StatCard {
    let root = card();
    root.set_hexpand(true);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let image = gtk::Image::from_icon_name(icon);
    image.add_css_class("stat-icon");
    head.append(&image);
    head.append(&label(title, &["caption-heading", "dim-label"]));
    root.append(&head);
    let value = label("—", &["stat-value"]);
    value.set_margin_top(6);
    let caption = label("", &["caption", "dim-label"]);
    root.append(&value);
    root.append(&caption);
    StatCard { root, value, caption }
}

pub fn badge(text: &str, class: &str) -> gtk::Label {
    let badge = gtk::Label::new(Some(text));
    badge.add_css_class("badge");
    badge.add_css_class(class);
    badge.set_valign(gtk::Align::Center);
    badge
}

pub fn color_dot<F>(color: F) -> gtk::DrawingArea
where
    F: Fn() -> Color + 'static,
{
    let dot = gtk::DrawingArea::builder()
        .content_width(12)
        .content_height(12)
        .valign(gtk::Align::Center)
        .build();
    dot.set_draw_func(move |_, cr, w, h| {
        color().apply(cr);
        cr.arc(w as f64 / 2.0, h as f64 / 2.0, 5.0, 0.0, TAU);
        let _ = cr.fill();
    });
    dot
}

pub fn legend_item<F>(color: F, name: &str, value: &str) -> gtk::Box
where
    F: Fn() -> Color + 'static,
{
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.append(&color_dot(color));
    let name_label = gtk::Label::builder().label(name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    row.append(&name_label);
    let value_label = gtk::Label::new(Some(value));
    value_label.add_css_class("dim-label");
    value_label.add_css_class("numeric");
    row.append(&value_label);
    row
}

pub fn clear_box(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

pub fn page(child: &impl IsA<gtk::Widget>, max_width: i32) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::builder()
        .maximum_size(max_width)
        .tightening_threshold(max_width - 120)
        .child(child)
        .build();
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&clamp)
        .build()
}

pub fn content_box(spacing: i32) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, spacing);
    content.set_margin_top(28);
    content.set_margin_bottom(32);
    content.set_margin_start(18);
    content.set_margin_end(18);
    content
}

pub fn staggered(child: &impl IsA<gtk::Widget>, index: u32) -> gtk::Revealer {
    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::Crossfade)
        .transition_duration(450)
        .child(child)
        .reveal_child(false)
        .build();
    let target = revealer.clone();
    glib::timeout_add_local_once(Duration::from_millis(60 + 80 * index as u64), move || {
        target.set_reveal_child(true);
    });
    revealer
}

pub fn pill_button(text: &str, icon: &str, class: &str) -> gtk::Button {
    let content = adw::ButtonContent::builder().label(text).icon_name(icon).use_underline(true).build();
    let button = gtk::Button::builder().child(&content).build();
    button.add_css_class("pill");
    if !class.is_empty() {
        button.add_css_class(class);
    }
    button
}

pub fn icon_bubble(icon: &str, tone: &str) -> gtk::CenterBox {
    let bubble = gtk::CenterBox::new();
    bubble.add_css_class("icon-bubble");
    bubble.add_css_class(tone);
    bubble.set_valign(gtk::Align::Center);
    bubble.set_halign(gtk::Align::Center);
    bubble.set_hexpand(false);
    bubble.set_size_request(34, 34);
    let image = gtk::Image::from_icon_name(icon);
    image.set_halign(gtk::Align::Center);
    image.set_valign(gtk::Align::Center);
    bubble.set_center_widget(Some(&image));
    bubble
}
