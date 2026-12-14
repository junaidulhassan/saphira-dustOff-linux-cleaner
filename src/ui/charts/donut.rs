use std::cell::RefCell;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::rc::Rc;

use gtk::pango;
use gtk::prelude::*;

use super::anim::Tween;
use super::draw::{self, Align, Color};
use super::on_pointer;

#[derive(Clone, Debug)]
pub struct Segment {
    pub label: String,
    pub value: f64,
    pub color: Color,
    pub detail: String,
}

struct DonutState {
    segments: Vec<Segment>,
    progress: f64,
    hover: Option<usize>,
    pointer: Option<(f64, f64)>,
    title: String,
    subtitle: String,
}

#[derive(Clone)]
pub struct DonutChart {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<DonutState>>,
    tween: Tween,
}

fn geometry(w: f64, h: f64) -> (f64, f64, f64, f64) {
    let outer = w.min(h) / 2.0 - 8.0;
    let thickness = outer * 0.24;
    (w / 2.0, h / 2.0, outer - thickness / 2.0, thickness)
}

impl DonutChart {
    pub fn new(size: i32) -> Self {
        let area = gtk::DrawingArea::builder()
            .content_width(size)
            .content_height(size)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        let state = Rc::new(RefCell::new(DonutState {
            segments: Vec::new(),
            progress: 0.0,
            hover: None,
            pointer: None,
            title: String::new(),
            subtitle: String::new(),
        }));
        let draw_state = state.clone();
        area.set_draw_func(move |area, cr, w, h| {
            let s = draw_state.borrow();
            let (cx, cy, mid, thickness) = geometry(w as f64, h as f64);
            let fg = draw::foreground(area);
            cr.set_line_width(thickness);
            fg.alpha(0.07).apply(cr);
            cr.arc(cx, cy, mid, 0.0, TAU);
            let _ = cr.stroke();
            let total: f64 = s.segments.iter().map(|x| x.value).sum();
            if total > 0.0 {
                let gap = if s.segments.len() > 1 { 2.0 / mid } else { 0.0 };
                let mut angle = -FRAC_PI_2;
                for (i, seg) in s.segments.iter().enumerate() {
                    let span = seg.value / total * TAU * s.progress;
                    let hovered = s.hover == Some(i);
                    let dim = s.hover.is_some() && !hovered;
                    if span > gap + 0.002 {
                        cr.set_line_width(if hovered { thickness + 8.0 } else { thickness });
                        seg.color.alpha(if dim { 0.4 } else { 1.0 }).apply(cr);
                        cr.arc(cx, cy, mid, angle + gap / 2.0, angle + span - gap / 2.0);
                        let _ = cr.stroke();
                    }
                    angle += span;
                }
            }
            let (title, subtitle) = match s.hover.and_then(|i| s.segments.get(i)) {
                Some(seg) => (seg.detail.clone(), seg.label.clone()),
                None => (s.title.clone(), s.subtitle.clone()),
            };
            let inner = mid - thickness / 2.0;
            let title_size = (inner * 0.26).clamp(11.0, 24.0);
            let (_, th) = draw::measure(area, &title, title_size, pango::Weight::Heavy);
            let (_, sh) = draw::measure(area, &subtitle, 9.0, pango::Weight::Normal);
            let top = cy - (th + sh) / 2.0;
            draw::text(area, cr, &title, cx, top, title_size, pango::Weight::Heavy, fg, Align::Center);
            let sub_layout = draw::layout(area, &subtitle, 9.0, pango::Weight::Normal);
            sub_layout.set_width(((inner * 1.6) * pango::SCALE as f64) as i32);
            sub_layout.set_ellipsize(pango::EllipsizeMode::End);
            sub_layout.set_alignment(pango::Alignment::Center);
            cr.move_to(cx - inner * 0.8, top + th);
            draw::secondary(area).apply(cr);
            pangocairo::functions::show_layout(cr, &sub_layout);
        });
        let pointer_state = state.clone();
        let pointer_area = area.clone();
        on_pointer(&area, move |p| {
            let mut s = pointer_state.borrow_mut();
            s.pointer = p;
            s.hover = None;
            let Some((px, py)) = p else { return };
            let (cx, cy, mid, thickness) = geometry(pointer_area.width() as f64, pointer_area.height() as f64);
            let (dx, dy) = (px - cx, py - cy);
            let dist = (dx * dx + dy * dy).sqrt();
            if (dist - mid).abs() > thickness / 2.0 + 6.0 {
                return;
            }
            let mut angle = dy.atan2(dx) + FRAC_PI_2;
            if angle < 0.0 {
                angle += TAU;
            }
            let total: f64 = s.segments.iter().map(|x| x.value).sum();
            if total <= 0.0 {
                return;
            }
            let mut acc = 0.0;
            for (i, seg) in s.segments.iter().enumerate() {
                acc += seg.value / total * TAU;
                if angle <= acc {
                    s.hover = Some(i);
                    break;
                }
            }
        });
        Self {
            area,
            state,
            tween: Tween::default(),
        }
    }

    pub fn set_data(&self, segments: Vec<Segment>, title: &str, subtitle: &str) {
        let summary = segments
            .iter()
            .map(|s| format!("{}: {}", s.label, s.detail))
            .collect::<Vec<_>>()
            .join(", ");
        {
            let mut s = self.state.borrow_mut();
            s.segments = segments;
            s.title = title.to_string();
            s.subtitle = subtitle.to_string();
            s.hover = None;
        }
        super::describe(&self.area, &format!("{title} {subtitle}. {summary}"));
        let state = self.state.clone();
        self.tween.run(&self.area, 900, move |t| state.borrow_mut().progress = t);
    }

    pub fn set_center(&self, title: &str, subtitle: &str) {
        let mut s = self.state.borrow_mut();
        s.title = title.to_string();
        s.subtitle = subtitle.to_string();
        drop(s);
        self.area.queue_draw();
    }
}
