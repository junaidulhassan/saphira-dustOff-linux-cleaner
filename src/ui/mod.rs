pub mod charts;
mod cleaner_page;
mod insights_page;
mod overview;
mod preferences;
mod results;
mod widgets;
mod window;

pub use window::build;

pub const APP_ID: &str = "com.sphiradevelopers.DustOff";

pub fn logo() -> gtk::gdk::Texture {
    let bytes = gtk::glib::Bytes::from_static(include_bytes!(
        "../../data/icons/hicolor/256x256/apps/com.sphiradevelopers.DustOff.png"
    ));
    gtk::gdk::Texture::from_bytes(&bytes).expect("bundled logo is a valid PNG")
}

pub fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}
