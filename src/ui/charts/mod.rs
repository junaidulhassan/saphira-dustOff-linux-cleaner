pub mod anim;
pub mod area;
pub mod bars;
pub mod donut;
pub mod draw;
pub mod palette;
pub mod ring;

use gtk::prelude::*;

pub fn on_pointer<F>(area: &gtk::DrawingArea, handler: F)
where
    F: Fn(Option<(f64, f64)>) + Clone + 'static,
{
    let motion = gtk::EventControllerMotion::new();
    let enter = handler.clone();
    let area_enter = area.clone();
    motion.connect_enter(move |_, x, y| {
        enter(Some((x, y)));
        area_enter.queue_draw();
    });
    let moved = handler.clone();
    let area_move = area.clone();
    motion.connect_motion(move |_, x, y| {
        moved(Some((x, y)));
        area_move.queue_draw();
    });
    let area_leave = area.clone();
    motion.connect_leave(move |_| {
        handler(None);
        area_leave.queue_draw();
    });
    area.add_controller(motion);
}

pub fn describe(area: &gtk::DrawingArea, text: &str) {
    area.update_property(&[gtk::accessible::Property::Label(text)]);
}
