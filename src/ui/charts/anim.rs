use std::cell::Cell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

pub fn enabled() -> bool {
    gtk::Settings::default()
        .map(|s| s.is_gtk_enable_animations())
        .unwrap_or(true)
}

pub fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[derive(Clone, Default)]
pub struct Tween {
    generation: Rc<Cell<u64>>,
}

impl Tween {
    pub fn run<W, F>(&self, widget: &W, duration_ms: u64, step: F)
    where
        W: IsA<gtk::Widget>,
        F: Fn(f64) + 'static,
    {
        let mine = self.generation.get().wrapping_add(1);
        self.generation.set(mine);
        if !enabled() || duration_ms == 0 {
            step(1.0);
            widget.queue_draw();
            return;
        }
        step(0.0);
        let generation = self.generation.clone();
        let start: Cell<Option<i64>> = Cell::new(None);
        let total = duration_ms as f64 * 1000.0;
        widget.add_tick_callback(move |w, clock| {
            if generation.get() != mine {
                return glib::ControlFlow::Break;
            }
            let now = clock.frame_time();
            let begin = match start.get() {
                Some(s) => s,
                None => {
                    start.set(Some(now));
                    now
                }
            };
            let t = ((now - begin) as f64 / total).clamp(0.0, 1.0);
            step(ease_out(t));
            w.queue_draw();
            if t >= 1.0 {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }
}

pub fn count_up<F>(label: &gtk::Label, tween: &Tween, from: u64, to: u64, duration_ms: u64, format: F)
where
    F: Fn(u64) -> String + 'static,
{
    let target = label.clone();
    tween.run(label, duration_ms, move |t| {
        let value = lerp(from as f64, to as f64, t).round() as u64;
        target.set_label(&format(value));
    });
}
