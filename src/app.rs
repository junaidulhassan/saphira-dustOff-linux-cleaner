use adw::prelude::*;
use gtk::{gio, glib};

use crate::ui;

pub fn run() -> glib::ExitCode {
    let app = adw::Application::builder()
        .application_id(ui::APP_ID)
        .build();
    app.connect_startup(|app| {
        ui::load_css();
        gtk::Window::set_default_icon_name(ui::APP_ID);
        let quit = gio::ActionEntry::builder("quit")
            .activate(|app: &adw::Application, _, _| app.quit())
            .build();
        app.add_action_entries([quit]);
        app.set_accels_for_action("app.quit", &["<Ctrl>q"]);
        app.set_accels_for_action("win.scan", &["<Ctrl>r", "F5"]);
        app.set_accels_for_action("win.clean", &["<Ctrl>Return"]);
        app.set_accels_for_action("win.preferences", &["<Ctrl>comma"]);
        app.set_accels_for_action("win.shortcuts", &["<Ctrl>question", "F1"]);
        app.set_accels_for_action("win.page('overview')", &["<Alt>1"]);
        app.set_accels_for_action("win.page('clean')", &["<Alt>2"]);
        app.set_accels_for_action("win.page('insights')", &["<Alt>3"]);
        app.set_accels_for_action("window.close", &["<Ctrl>w"]);
    });
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        ui::build(app);
    });
    app.run_with_args(&Vec::<String>::new())
}
