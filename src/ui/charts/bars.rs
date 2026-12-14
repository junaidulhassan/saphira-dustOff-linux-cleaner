use std::cell::RefCell;
use std::rc::Rc;

use gtk::pango;
use gtk::prelude::*;

use super::anim::{lerp, Tween};
use super::draw::{self, Align, Color};
use super::on_pointer;
use crate::engine::format;

#[derive(Clone, Debug)]
pub struct Bar {
    pub label: String,
    pub value: f64,
    pub color: Color,
    pub value_text: String,
    pub detail: String,
}

struct BarState {
    bars: Vec<Bar>,
    previous: Vec<f64>,
    progress: f64,
    pointer: Option<(f64, f64)>,
    empty_text: String,
}

const ROW: f64 = 34.0;

#[derive(Clone)]
pub struct HBarChart {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<BarState>>,
    tween: Tween,
}

impl HBarChart {
    pub fn new(empty_text: &str) -> Self {
        let area = gtk::DrawingArea::builder()
            .hexpand(true)
            .content_height(120)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        let state = Rc::new(RefCell::new(BarState {
            bars: Vec::new(),
            previous: Vec::new(),
            progress: 1.0,
            pointer: None,
            empty_text: empty_text.to_string(),
        }));
        let draw_state = state.clone();
        area.set_draw_func(move |area, cr, w, h| {
            let s = draw_state.borrow();
            let (w, h) = (w as f64, h as f64);
            let fg = draw::foreground(area);
            let dim = draw::secondary(area);
            if s.bars.is_empty() {
                draw::text(area, cr, &s.empty_text, w / 2.0, h / 2.0 - 8.0, 9.5, pango::Weight::Normal, dim, Align::Center);
                return;
            }
            let label_w = s
                .bars
                .iter()
                .map(|b| draw::measure(area, &b.label, 9.5, pango::Weight::Normal).0)
                .fold(0.0, f64::max)
                .min(w * 0.38)
                + 14.0;
            let value_w = s
                .bars
                .iter()
                .map(|b| draw::measure(area, &b.value_text, 9.5, pango::Weight::Bold).0)
                .fold(0.0, f64::max)
                + 12.0;
            let max = s.bars.iter().map(|b| b.value).fold(0.0, f64::max).max(1.0);
            let track_w = (w - label_w - value_w).max(20.0);
            let hover = s.pointer.map(|(_, y)| (y / ROW) as usize);
            for (i, bar) in s.bars.iter().enumerate() {
                let y = i as f64 * ROW;
                let bar_y = y + ROW / 2.0 - 6.0;
                let hovered = hover == Some(i);
                if hovered {
                    fg.alpha(0.05).apply(cr);
                    draw::rounded_rect(cr, 0.0, y + 2.0, w, ROW - 4.0, 6.0);
                    let _ = cr.fill();
                }
                let label = draw::layout(area, &bar.label, 9.5, if hovered { pango::Weight::Bold } else { pango::Weight::Normal });
                label.set_width(((label_w - 14.0) * pango::SCALE as f64) as i32);
                label.set_ellipsize(pango::EllipsizeMode::End);
                let (_, lh) = label.pixel_size();
                cr.move_to(6.0, y + (ROW - lh as f64) / 2.0);
                fg.apply(cr);
                pangocairo::functions::show_layout(cr, &label);
                fg.alpha(0.07).apply(cr);
                draw::rounded_rect(cr, label_w, bar_y, track_w, 12.0, 4.0);
                let _ = cr.fill();
                let from = s.previous.get(i).copied().unwrap_or(0.0);
                let value = lerp(from, bar.value, s.progress);
                let width = (value / max * track_w).max(if bar.value > 0.0 { 4.0 } else { 0.0 });
                bar.color.apply(cr);
                draw::rounded_rect(cr, label_w, bar_y, width, 12.0, 4.0);
                let _ = cr.fill();
                let (_, vh) = draw::measure(area, &bar.value_text, 9.5, pango::Weight::Bold);
                draw::text(area, cr, &bar.value_text, w - 4.0, y + (ROW - vh) / 2.0, 9.5, pango::Weight::Bold, fg, Align::End);
            }
            if let (Some(i), Some((px, py))) = (hover, s.pointer) {
                if let Some(bar) = s.bars.get(i) {
                    let lines = vec![bar.label.clone(), bar.value_text.clone(), bar.detail.clone()]
                        .into_iter()
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>();
                    draw::tooltip(area, cr, &lines, px, py, (w, h));
                }
            }
        });
        let pointer_state = state.clone();
        on_pointer(&area, move |p| pointer_state.borrow_mut().pointer = p);
        Self {
            area,
            state,
            tween: Tween::default(),
        }
    }

    pub fn set_data(&self, bars: Vec<Bar>) {
        let rows = bars.len().max(2) as f64;
        self.area.set_content_height((rows * ROW) as i32 + 4);
        let summary = bars.iter().map(|b| format!("{} {}", b.label, b.value_text)).collect::<Vec<_>>().join(", ");
        super::describe(&self.area, &summary);
        {
            let mut s = self.state.borrow_mut();
            let previous: Vec<f64> = bars
                .iter()
                .map(|b| s.bars.iter().find(|o| o.label == b.label).map(|o| o.value).unwrap_or(0.0))
                .collect();
            s.previous = previous;
            s.bars = bars;
        }
        let state = self.state.clone();
        self.tween.run(&self.area, 850, move |t| state.borrow_mut().progress = t);
    }
}

#[derive(Clone, Debug)]
pub struct Column {
    pub label: String,
    pub value: f64,
    pub color: Color,
    pub value_text: String,
    pub detail: String,
}

struct ColumnState {
    columns: Vec<Column>,
    progress: f64,
    pointer: Option<(f64, f64)>,
    empty_text: String,
    direct_labels: bool,
}

#[derive(Clone)]
pub struct ColumnChart {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<ColumnState>>,
    tween: Tween,
}

impl ColumnChart {
    pub fn new(height: i32, empty_text: &str) -> Self {
        let area = gtk::DrawingArea::builder()
            .hexpand(true)
            .content_height(height)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        let state = Rc::new(RefCell::new(ColumnState {
            columns: Vec::new(),
            progress: 1.0,
            pointer: None,
            empty_text: empty_text.to_string(),
            direct_labels: true,
        }));
        let draw_state = state.clone();
        area.set_draw_func(move |area, cr, w, h| {
            let s = draw_state.borrow();
            let (w, h) = (w as f64, h as f64);
            let fg = draw::foreground(area);
            let dim = draw::secondary(area);
            if s.columns.is_empty() {
                draw::text(area, cr, &s.empty_text, w / 2.0, h / 2.0 - 8.0, 9.5, pango::Weight::Normal, dim, Align::Center);
                return;
            }
            let max = s.columns.iter().map(|c| c.value).fold(0.0, f64::max).max(1.0);
            let axis_w = draw::measure(area, &format::size(max as u64), 8.0, pango::Weight::Normal).0 + 10.0;
            let (top, bottom) = (26.0, 22.0);
            let plot_h = (h - top - bottom).max(10.0);
            let plot_w = (w - axis_w).max(10.0);
            for i in 0..=2 {
                let frac = i as f64 / 2.0;
                let y = top + plot_h * (1.0 - frac);
                fg.alpha(if i == 0 { 0.18 } else { 0.07 }).apply(cr);
                cr.set_line_width(1.0);
                cr.move_to(axis_w, y.round() + 0.5);
                cr.line_to(w, y.round() + 0.5);
                let _ = cr.stroke();
                if i > 0 {
                    draw::text(area, cr, &format::size((max * frac) as u64), axis_w - 6.0, y - 7.0, 8.0, pango::Weight::Normal, dim, Align::End);
                }
            }
            let n = s.columns.len() as f64;
            let slot = plot_w / n;
            let col_w = (slot * 0.56).min(56.0).max(4.0);
            let hover = s
                .pointer
                .filter(|(x, _)| *x >= axis_w)
                .map(|(x, _)| ((x - axis_w) / slot) as usize);
            let label_every = ((n * 64.0) / plot_w).ceil().max(1.0) as usize;
            for (i, col) in s.columns.iter().enumerate() {
                let x = axis_w + slot * i as f64 + (slot - col_w) / 2.0;
                let ch = (col.value / max * plot_h * s.progress).max(if col.value > 0.0 { 2.0 } else { 0.0 });
                let hovered = hover == Some(i);
                let dimmed = hover.is_some() && !hovered;
                col.color.alpha(if dimmed { 0.45 } else { 1.0 }).apply(cr);
                draw::top_rounded_rect(cr, x, top + plot_h - ch, col_w, ch, 4.0);
                let _ = cr.fill();
                if s.direct_labels && s.progress > 0.6 {
                    draw::text(
                        area,
                        cr,
                        &col.value_text,
                        x + col_w / 2.0,
                        top + plot_h - ch - 18.0,
                        8.5,
                        pango::Weight::Bold,
                        fg.alpha((s.progress - 0.6) / 0.4),
                        Align::Center,
                    );
                }
                if i % label_every == 0 || hovered {
                    draw::text(area, cr, &col.label, x + col_w / 2.0, top + plot_h + 5.0, 8.0, pango::Weight::Normal, dim, Align::Center);
                }
            }
            if let (Some(i), Some((px, py))) = (hover, s.pointer) {
                if let Some(col) = s.columns.get(i) {
                    let lines = vec![col.label.clone(), col.value_text.clone(), col.detail.clone()]
                        .into_iter()
                        .filter(|l| !l.is_empty())
                        .collect::<Vec<_>>();
                    draw::tooltip(area, cr, &lines, px, py, (w, h));
                }
            }
        });
        let pointer_state = state.clone();
        on_pointer(&area, move |p| pointer_state.borrow_mut().pointer = p);
        Self {
            area,
            state,
            tween: Tween::default(),
        }
    }

    pub fn set_data(&self, columns: Vec<Column>) {
        let summary = columns.iter().map(|c| format!("{} {}", c.label, c.value_text)).collect::<Vec<_>>().join(", ");
        super::describe(&self.area, &summary);
        {
            let mut s = self.state.borrow_mut();
            s.direct_labels = columns.len() <= 6;
            s.columns = columns;
        }
        let state = self.state.clone();
        self.tween.run(&self.area, 900, move |t| state.borrow_mut().progress = t);
    }
}

#[derive(Clone, Debug)]
pub struct Part {
    pub label: String,
    pub value: f64,
    pub color: Color,
}

struct StackState {
    parts: Vec<Part>,
    progress: f64,
    pointer: Option<(f64, f64)>,
}

#[derive(Clone)]
pub struct StackBar {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<StackState>>,
    tween: Tween,
}

impl StackBar {
    pub fn new() -> Self {
        let area = gtk::DrawingArea::builder()
            .hexpand(true)
            .content_height(64)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        let state = Rc::new(RefCell::new(StackState {
            parts: Vec::new(),
            progress: 1.0,
            pointer: None,
        }));
        let draw_state = state.clone();
        area.set_draw_func(move |area, cr, w, h| {
            let s = draw_state.borrow();
            let (w, h) = (w as f64, h as f64);
            let fg = draw::foreground(area);
            let bar_h = 26.0;
            let y = 6.0;
            fg.alpha(0.07).apply(cr);
            draw::rounded_rect(cr, 0.0, y, w, bar_h, 6.0);
            let _ = cr.fill();
            let total: f64 = s.parts.iter().map(|p| p.value).sum();
            if total <= 0.0 {
                return;
            }
            cr.save().ok();
            draw::rounded_rect(cr, 0.0, y, w, bar_h, 6.0);
            cr.clip();
            let mut x = 0.0;
            let mut hovered: Option<usize> = None;
            for (i, part) in s.parts.iter().enumerate() {
                let pw = part.value / total * w * s.progress;
                if let Some((px, py)) = s.pointer {
                    if px >= x && px < x + pw && py >= y - 4.0 && py <= y + bar_h + 4.0 {
                        hovered = Some(i);
                    }
                }
                if pw > 0.5 {
                    part.color.apply(cr);
                    cr.rectangle(x, y, (pw - 2.0).max(1.0), bar_h);
                    let _ = cr.fill();
                }
                x += pw;
            }
            cr.restore().ok();
            let mut x = 0.0;
            for part in s.parts.iter() {
                let pw = part.value / total * w;
                let pct = part.value / total;
                let label = format::percent(pct);
                let (lw, _) = draw::measure(area, &label, 8.5, pango::Weight::Bold);
                if pw > lw + 10.0 && s.progress > 0.95 {
                    draw::text(area, cr, &label, x + 6.0, y + bar_h + 6.0, 8.5, pango::Weight::Bold, draw::secondary(area), Align::Start);
                }
                x += pw;
            }
            if let (Some(i), Some((px, py))) = (hovered, s.pointer) {
                let part = &s.parts[i];
                let lines = vec![
                    part.label.clone(),
                    format!("{} · {}", format::size(part.value as u64), format::percent(part.value / total)),
                ];
                draw::tooltip(area, cr, &lines, px, py, (w, h));
            }
        });
        let pointer_state = state.clone();
        on_pointer(&area, move |p| pointer_state.borrow_mut().pointer = p);
        Self {
            area,
            state,
            tween: Tween::default(),
        }
    }

    pub fn set_data(&self, parts: Vec<Part>) {
        let summary = parts
            .iter()
            .map(|p| format!("{} {}", p.label, format::size(p.value as u64)))
            .collect::<Vec<_>>()
            .join(", ");
        super::describe(&self.area, &summary);
        self.state.borrow_mut().parts = parts;
        let state = self.state.clone();
        self.tween.run(&self.area, 1000, move |t| state.borrow_mut().progress = t);
    }
}
