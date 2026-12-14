use std::cell::RefCell;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{glib, pango};

use super::anim::{lerp, Tween};
use super::draw::{self, Align};
use super::{on_pointer, palette};

struct RingState {
    value: f64,
    secondary: f64,
    title: String,
    subtitle: String,
    tooltip: Vec<String>,
    pointer: Option<(f64, f64)>,
    thickness: f64,
}

#[derive(Clone)]
pub struct RingGauge {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<RingState>>,
    tween: Tween,
}

impl RingGauge {
    pub fn new(size: i32, thickness: f64) -> Self {
        let area = gtk::DrawingArea::builder()
            .content_width(size)
            .content_height(size)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        let state = Rc::new(RefCell::new(RingState {
            value: 0.0,
            secondary: 0.0,
            title: String::new(),
            subtitle: String::new(),
            tooltip: Vec::new(),
            pointer: None,
            thickness,
        }));
        let draw_state = state.clone();
        area.set_draw_func(move |area, cr, w, h| {
            let s = draw_state.borrow();
            let (w, h) = (w as f64, h as f64);
            let (cx, cy) = (w / 2.0, h / 2.0);
            let radius = w.min(h) / 2.0 - s.thickness / 2.0 - 2.0;
            let fg = draw::foreground(area);
            cr.set_line_width(s.thickness);
            fg.alpha(0.09).apply(cr);
            cr.arc(cx, cy, radius, 0.0, TAU);
            let _ = cr.stroke();
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            let start = -FRAC_PI_2;
            let value = s.value.clamp(0.0, 1.0);
            let secondary = s.secondary.clamp(0.0, value);
            let gap = if secondary > 0.0 { (s.thickness + 2.0) / radius } else { 0.0 };
            let primary_end = start + TAU * (value - secondary);
            if value - secondary > 0.001 {
                palette::used().apply(cr);
                cr.arc(cx, cy, radius, start, primary_end.max(start + 0.0001));
                let _ = cr.stroke();
            }
            if secondary > 0.0005 {
                let from = (primary_end + gap).min(start + TAU * value);
                palette::reclaimable().apply(cr);
                cr.arc(cx, cy, radius, from, (start + TAU * value).max(from + 0.0001));
                let _ = cr.stroke();
            }
            let title_size = (radius * 0.3).clamp(12.0, 40.0);
            let (_, th) = draw::measure(area, &s.title, title_size, pango::Weight::Heavy);
            let (_, sh) = draw::measure(area, &s.subtitle, (radius * 0.1).clamp(8.0, 11.0), pango::Weight::Normal);
            let top = cy - (th + sh) / 2.0;
            draw::text(area, cr, &s.title, cx, top, title_size, pango::Weight::Heavy, fg, Align::Center);
            draw::text(
                area,
                cr,
                &s.subtitle,
                cx,
                top + th,
                (radius * 0.1).clamp(8.0, 11.0),
                pango::Weight::Normal,
                draw::secondary(area),
                Align::Center,
            );
            if let Some((px, py)) = s.pointer {
                let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                if (d - radius).abs() <= s.thickness && !s.tooltip.is_empty() {
                    draw::tooltip(area, cr, &s.tooltip, px, py, (w, h));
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

    pub fn set_text(&self, title: &str, subtitle: &str) {
        {
            let mut s = self.state.borrow_mut();
            s.title = title.to_string();
            s.subtitle = subtitle.to_string();
        }
        super::describe(&self.area, &format!("{title} {subtitle}"));
        self.area.queue_draw();
    }

    pub fn set_tooltip(&self, lines: Vec<String>) {
        self.state.borrow_mut().tooltip = lines;
    }

    pub fn set_values(&self, value: f64, secondary: f64, duration_ms: u64) {
        let (from_v, from_s) = {
            let s = self.state.borrow();
            (s.value, s.secondary)
        };
        let state = self.state.clone();
        self.tween.run(&self.area, duration_ms, move |t| {
            let mut s = state.borrow_mut();
            s.value = lerp(from_v, value, t);
            s.secondary = lerp(from_s, secondary, t);
        });
    }

    pub fn reset(&self) {
        let mut s = self.state.borrow_mut();
        s.value = 0.0;
        s.secondary = 0.0;
    }
}

struct RadarState {
    running: bool,
    angle: f64,
    last_frame: Option<i64>,
    progress: f64,
    shown_progress: f64,
    headline: String,
    caption: String,
    detail: String,
}

#[derive(Clone)]
pub struct ScanRadar {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<RadarState>>,
}

impl ScanRadar {
    pub fn new(size: i32) -> Self {
        let area = gtk::DrawingArea::builder()
            .content_width(size)
            .content_height(size)
            .halign(gtk::Align::Center)
            .accessible_role(gtk::AccessibleRole::ProgressBar)
            .build();
        let state = Rc::new(RefCell::new(RadarState {
            running: false,
            angle: 0.0,
            last_frame: None,
            progress: 0.0,
            shown_progress: 0.0,
            headline: String::new(),
            caption: String::new(),
            detail: String::new(),
        }));
        let draw_state = state.clone();
        area.set_draw_func(move |area, cr, w, h| {
            let s = draw_state.borrow();
            let (w, h) = (w as f64, h as f64);
            let (cx, cy) = (w / 2.0, h / 2.0);
            let outer = w.min(h) / 2.0 - 6.0;
            let fg = draw::foreground(area);
            let accent = palette::used();
            for i in 1..=3 {
                let r = outer * (0.42 + 0.17 * i as f64);
                cr.set_line_width(1.0);
                fg.alpha(0.07).apply(cr);
                cr.arc(cx, cy, r, 0.0, TAU);
                let _ = cr.stroke();
            }
            if s.running {
                let sweep = PI * 0.55;
                let steps = 36;
                for i in 0..steps {
                    let t = i as f64 / steps as f64;
                    let a0 = s.angle - sweep * (1.0 - t);
                    let a1 = s.angle - sweep * (1.0 - t - 1.0 / steps as f64);
                    accent.alpha(0.22 * t * t).apply(cr);
                    cr.move_to(cx, cy);
                    cr.arc(cx, cy, outer - 10.0, a0, a1);
                    cr.close_path();
                    let _ = cr.fill();
                }
                accent.alpha(0.55).apply(cr);
                cr.set_line_width(2.0);
                cr.move_to(cx, cy);
                cr.line_to(cx + (outer - 10.0) * s.angle.cos(), cy + (outer - 10.0) * s.angle.sin());
                let _ = cr.stroke();
            }
            cr.set_line_width(6.0);
            fg.alpha(0.08).apply(cr);
            cr.arc(cx, cy, outer, 0.0, TAU);
            let _ = cr.stroke();
            if s.shown_progress > 0.001 {
                cr.set_line_cap(gtk::cairo::LineCap::Round);
                accent.apply(cr);
                cr.arc(cx, cy, outer, -FRAC_PI_2, -FRAC_PI_2 + TAU * s.shown_progress.min(1.0));
                let _ = cr.stroke();
            }
            let disc = outer * 0.5;
            draw::surface().alpha(0.92).apply(cr);
            cr.arc(cx, cy, disc, 0.0, TAU);
            let _ = cr.fill();
            let (_, hh) = draw::measure(area, &s.headline, 19.0, pango::Weight::Heavy);
            let (_, ch) = draw::measure(area, &s.caption, 9.0, pango::Weight::Normal);
            let top = cy - (hh + ch) / 2.0;
            draw::text(area, cr, &s.headline, cx, top, 19.0, pango::Weight::Heavy, fg, Align::Center);
            draw::text(area, cr, &s.caption, cx, top + hh, 9.0, pango::Weight::Normal, draw::secondary(area), Align::Center);
            if !s.detail.is_empty() {
                draw::text(area, cr, &s.detail, cx, cy + disc + 10.0, 8.5, pango::Weight::Normal, draw::secondary(area), Align::Center);
            }
        });
        Self { area, state }
    }

    pub fn start(&self) {
        {
            let mut s = self.state.borrow_mut();
            if s.running {
                return;
            }
            s.running = true;
            s.progress = 0.0;
            s.shown_progress = 0.0;
            s.last_frame = None;
        }
        let state = self.state.clone();
        let animate = super::anim::enabled();
        self.area.add_tick_callback(move |area, clock| {
            let mut s = state.borrow_mut();
            if !s.running {
                return glib::ControlFlow::Break;
            }
            let now = clock.frame_time();
            let dt = s.last_frame.map(|l| (now - l) as f64 / 1_000_000.0).unwrap_or(0.0);
            s.last_frame = Some(now);
            if animate {
                s.angle = (s.angle + dt * TAU * 0.55) % TAU;
                s.shown_progress += (s.progress - s.shown_progress) * (dt * 6.0).min(1.0);
            } else {
                s.shown_progress = s.progress;
            }
            area.queue_draw();
            glib::ControlFlow::Continue
        });
    }

    pub fn stop(&self) {
        let mut s = self.state.borrow_mut();
        s.running = false;
        s.shown_progress = s.progress;
        drop(s);
        self.area.queue_draw();
    }

    pub fn update(&self, progress: f64, headline: &str, caption: &str, detail: &str) {
        let mut s = self.state.borrow_mut();
        s.progress = progress;
        s.headline = headline.to_string();
        s.caption = caption.to_string();
        s.detail = detail.to_string();
        drop(s);
        super::describe(&self.area, &format!("Scanning, {headline} {caption}"));
        self.area.queue_draw();
    }
}
