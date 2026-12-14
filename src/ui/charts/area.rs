use std::cell::RefCell;
use std::f64::consts::TAU;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{cairo, glib, pango};

use super::draw::{self, Align};
use super::{on_pointer, palette};
use crate::engine::format;

struct AreaState {
    points: Vec<(f64, f64)>,
    y_max: f64,
    live: bool,
    pulse: f64,
    last_frame: Option<i64>,
    pointer: Option<(f64, f64)>,
}

#[derive(Clone)]
pub struct LiveAreaChart {
    pub area: gtk::DrawingArea,
    state: Rc<RefCell<AreaState>>,
}

const PAD_L: f64 = 6.0;
const PAD_R: f64 = 12.0;
const PAD_T: f64 = 22.0;
const PAD_B: f64 = 20.0;

impl LiveAreaChart {
    pub fn new(height: i32) -> Self {
        let area = gtk::DrawingArea::builder()
            .hexpand(true)
            .content_height(height)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        let state = Rc::new(RefCell::new(AreaState {
            points: Vec::new(),
            y_max: 1.0,
            live: false,
            pulse: 0.0,
            last_frame: None,
            pointer: None,
        }));
        let draw_state = state.clone();
        area.set_draw_func(move |area, cr, w, h| {
            let s = draw_state.borrow();
            let (w, h) = (w as f64, h as f64);
            let fg = draw::foreground(area);
            let dim = draw::secondary(area);
            let color = palette::used();
            let plot_w = (w - PAD_L - PAD_R).max(10.0);
            let plot_h = (h - PAD_T - PAD_B).max(10.0);
            for i in 0..=2 {
                let y = PAD_T + plot_h * (i as f64 / 2.0);
                fg.alpha(if i == 2 { 0.18 } else { 0.07 }).apply(cr);
                cr.set_line_width(1.0);
                cr.move_to(PAD_L, y.round() + 0.5);
                cr.line_to(w - PAD_R, y.round() + 0.5);
                let _ = cr.stroke();
            }
            draw::text(area, cr, &format::size(s.y_max as u64), PAD_L, 2.0, 8.0, pango::Weight::Normal, dim, Align::Start);
            let t_max = s.points.last().map(|p| p.0).unwrap_or(0.0).max(3.0);
            draw::text(area, cr, "0 s", PAD_L, h - PAD_B + 4.0, 8.0, pango::Weight::Normal, dim, Align::Start);
            draw::text(area, cr, &format!("{t_max:.1} s"), w - PAD_R, h - PAD_B + 4.0, 8.0, pango::Weight::Normal, dim, Align::End);
            if s.points.len() < 2 {
                return;
            }
            let map = |p: &(f64, f64)| -> (f64, f64) {
                (
                    PAD_L + p.0 / t_max * plot_w,
                    PAD_T + plot_h - (p.1 / s.y_max).min(1.0) * plot_h,
                )
            };
            let pts: Vec<(f64, f64)> = s.points.iter().map(map).collect();
            let trace = |cr: &cairo::Context| {
                cr.move_to(pts[0].0, pts[0].1);
                for win in pts.windows(2) {
                    let (a, b) = (win[0], win[1]);
                    let mx = (a.0 + b.0) / 2.0;
                    cr.curve_to(mx, a.1, mx, b.1, b.0, b.1);
                }
            };
            trace(cr);
            let last = *pts.last().unwrap();
            cr.line_to(last.0, PAD_T + plot_h);
            cr.line_to(pts[0].0, PAD_T + plot_h);
            cr.close_path();
            let gradient = cairo::LinearGradient::new(0.0, PAD_T, 0.0, PAD_T + plot_h);
            gradient.add_color_stop_rgba(0.0, color.r, color.g, color.b, 0.32);
            gradient.add_color_stop_rgba(1.0, color.r, color.g, color.b, 0.02);
            let _ = cr.set_source(&gradient);
            let _ = cr.fill();
            trace(cr);
            color.apply(cr);
            cr.set_line_width(2.0);
            cr.set_line_join(cairo::LineJoin::Round);
            let _ = cr.stroke();
            if s.live {
                let halo = 6.0 + 6.0 * (0.5 + 0.5 * (s.pulse * TAU).sin());
                color.alpha(0.18).apply(cr);
                cr.arc(last.0, last.1, halo, 0.0, TAU);
                let _ = cr.fill();
            }
            draw::surface().apply(cr);
            cr.arc(last.0, last.1, 6.0, 0.0, TAU);
            let _ = cr.fill();
            color.apply(cr);
            cr.arc(last.0, last.1, 4.0, 0.0, TAU);
            let _ = cr.fill();
            if let Some((px, py)) = s.pointer {
                if px >= PAD_L && px <= w - PAD_R {
                    let nearest = pts
                        .iter()
                        .enumerate()
                        .min_by(|a, b| (a.1 .0 - px).abs().total_cmp(&(b.1 .0 - px).abs()))
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    let (nx, ny) = pts[nearest];
                    fg.alpha(0.3).apply(cr);
                    cr.set_line_width(1.0);
                    cr.move_to(nx.round() + 0.5, PAD_T);
                    cr.line_to(nx.round() + 0.5, PAD_T + plot_h);
                    let _ = cr.stroke();
                    draw::surface().apply(cr);
                    cr.arc(nx, ny, 6.0, 0.0, TAU);
                    let _ = cr.fill();
                    color.apply(cr);
                    cr.arc(nx, ny, 4.0, 0.0, TAU);
                    let _ = cr.fill();
                    let p = s.points[nearest];
                    let lines = vec![format!("{} freed", format::size(p.1 as u64)), format!("after {:.1} s", p.0)];
                    draw::tooltip(area, cr, &lines, px, py, (w, h));
                }
            }
        });
        let pointer_state = state.clone();
        on_pointer(&area, move |p| pointer_state.borrow_mut().pointer = p);
        super::describe(&area, "Space freed over time");
        Self { area, state }
    }

    pub fn reset(&self) {
        let mut s = self.state.borrow_mut();
        s.points.clear();
        s.points.push((0.0, 0.0));
        s.y_max = 1_000_000.0;
        drop(s);
        self.area.queue_draw();
    }

    pub fn push(&self, seconds: f64, value: f64) {
        let mut s = self.state.borrow_mut();
        if let Some(last) = s.points.last() {
            if seconds - last.0 < 0.05 {
                s.points.pop();
            }
        }
        s.points.push((seconds, value));
        if s.points.len() > 600 {
            let thinned: Vec<(f64, f64)> = s.points.iter().step_by(2).copied().collect();
            s.points = thinned;
        }
        if !s.live {
            s.y_max = s.y_max.max(value * 1.15);
            drop(s);
            self.area.queue_draw();
        }
    }

    pub fn set_live(&self, live: bool) {
        let was = {
            let mut s = self.state.borrow_mut();
            let was = s.live;
            s.live = live;
            s.last_frame = None;
            was
        };
        if live && !was {
            let state = self.state.clone();
            let animate = super::anim::enabled();
            self.area.add_tick_callback(move |area, clock| {
                let mut s = state.borrow_mut();
                if !s.live {
                    return glib::ControlFlow::Break;
                }
                let now = clock.frame_time();
                let dt = s.last_frame.map(|l| (now - l) as f64 / 1_000_000.0).unwrap_or(0.0);
                s.last_frame = Some(now);
                let target = s.points.iter().map(|p| p.1).fold(1_000_000.0, f64::max) * 1.15;
                if animate {
                    s.y_max += (target - s.y_max) * (dt * 5.0).min(1.0);
                    s.pulse = (s.pulse + dt * 0.9) % 1.0;
                } else {
                    s.y_max = target;
                }
                area.queue_draw();
                glib::ControlFlow::Continue
            });
        }
        self.area.queue_draw();
    }
}
