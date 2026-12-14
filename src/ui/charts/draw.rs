use gtk::prelude::*;
use gtk::{cairo, pango};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Color {
    pub const fn hex(v: u32) -> Self {
        Self {
            r: ((v >> 16) & 0xff) as f64 / 255.0,
            g: ((v >> 8) & 0xff) as f64 / 255.0,
            b: (v & 0xff) as f64 / 255.0,
            a: 1.0,
        }
    }

    pub fn alpha(self, a: f64) -> Self {
        Self { a: self.a * a, ..self }
    }

    pub fn apply(self, cr: &cairo::Context) {
        cr.set_source_rgba(self.r, self.g, self.b, self.a);
    }
}

pub fn foreground(widget: &impl IsA<gtk::Widget>) -> Color {
    let c = widget.as_ref().color();
    Color {
        r: c.red() as f64,
        g: c.green() as f64,
        b: c.blue() as f64,
        a: c.alpha() as f64,
    }
}

pub fn secondary(widget: &impl IsA<gtk::Widget>) -> Color {
    foreground(widget).alpha(0.62)
}

pub fn surface() -> Color {
    if adw::StyleManager::default().is_dark() {
        Color::hex(0x2e2e32)
    } else {
        Color::hex(0xffffff)
    }
}

pub fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
    cr.close_path();
}

pub fn top_rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h).max(0.0);
    cr.new_sub_path();
    cr.move_to(x, y + h);
    cr.line_to(x, y + r);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.line_to(x + w, y + h);
    cr.close_path();
}

#[derive(Clone, Copy)]
pub enum Align {
    Start,
    Center,
    End,
}

pub fn layout(widget: &impl IsA<gtk::Widget>, text: &str, size: f64, weight: pango::Weight) -> pango::Layout {
    let widget = widget.as_ref();
    let layout = widget.create_pango_layout(Some(text));
    let mut font = widget
        .pango_context()
        .font_description()
        .unwrap_or_else(pango::FontDescription::new);
    font.set_size((size * pango::SCALE as f64) as i32);
    font.set_weight(weight);
    layout.set_font_description(Some(&font));
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrFontFeatures::new("tnum 1"));
    layout.set_attributes(Some(&attrs));
    layout
}

pub fn measure(widget: &impl IsA<gtk::Widget>, text: &str, size: f64, weight: pango::Weight) -> (f64, f64) {
    let (w, h) = layout(widget, text, size, weight).pixel_size();
    (w as f64, h as f64)
}

#[allow(clippy::too_many_arguments)]
pub fn text(
    widget: &impl IsA<gtk::Widget>,
    cr: &cairo::Context,
    text: &str,
    x: f64,
    y: f64,
    size: f64,
    weight: pango::Weight,
    color: Color,
    align: Align,
) -> (f64, f64) {
    let layout = layout(widget, text, size, weight);
    let (w, h) = layout.pixel_size();
    let (w, h) = (w as f64, h as f64);
    let dx = match align {
        Align::Start => 0.0,
        Align::Center => w / 2.0,
        Align::End => w,
    };
    cr.move_to(x - dx, y);
    color.apply(cr);
    pangocairo::functions::show_layout(cr, &layout);
    (w, h)
}

pub fn tooltip(widget: &impl IsA<gtk::Widget>, cr: &cairo::Context, lines: &[String], x: f64, y: f64, bounds: (f64, f64)) {
    if lines.is_empty() {
        return;
    }
    let pad = 8.0;
    let sizes: Vec<(f64, f64)> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| measure(widget, l, 9.0, if i == 0 { pango::Weight::Bold } else { pango::Weight::Normal }))
        .collect();
    let w = sizes.iter().map(|s| s.0).fold(0.0, f64::max) + pad * 2.0;
    let h = sizes.iter().map(|s| s.1).sum::<f64>() + pad * 2.0 + 2.0 * (lines.len() as f64 - 1.0);
    let mut bx = x + 14.0;
    let mut by = y - h - 8.0;
    if bx + w > bounds.0 - 2.0 {
        bx = x - w - 14.0;
    }
    if by < 2.0 {
        by = y + 14.0;
    }
    bx = bx.max(2.0);
    by = by.min(bounds.1 - h - 2.0).max(2.0);
    let dark = adw::StyleManager::default().is_dark();
    let (bg, fg) = if dark {
        (Color::hex(0x3a3a3f), Color::hex(0xefefef))
    } else {
        (Color::hex(0x242428), Color::hex(0xffffff))
    };
    cr.save().ok();
    bg.alpha(0.96).apply(cr);
    rounded_rect(cr, bx, by, w, h, 8.0);
    let _ = cr.fill();
    let mut ty = by + pad;
    for (i, line) in lines.iter().enumerate() {
        let weight = if i == 0 { pango::Weight::Bold } else { pango::Weight::Normal };
        let color = if i == 0 { fg } else { fg.alpha(0.78) };
        let (_, lh) = text(widget, cr, line, bx + pad, ty, 9.0, weight, color, Align::Start);
        ty += lh + 2.0;
    }
    cr.restore().ok();
}
