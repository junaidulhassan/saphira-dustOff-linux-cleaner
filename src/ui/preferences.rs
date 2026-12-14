use std::rc::Rc;

use adw::prelude::*;

use super::widgets;
use super::window::AppState;

fn spin_row(title: &str, subtitle: &str, value: u32, max: f64) -> adw::SpinRow {
    let row = adw::SpinRow::with_range(1.0, max, 1.0);
    row.set_title(title);
    row.set_subtitle(subtitle);
    row.set_value(value as f64);
    row
}

pub fn show(state: &Rc<AppState>) {
    let settings = state.settings.borrow().clone();
    let dialog = adw::PreferencesDialog::new();
    dialog.set_title("Preferences");
    let page = adw::PreferencesPage::builder()
        .title("General")
        .icon_name("preferences-system-symbolic")
        .build();

    let ages = adw::PreferencesGroup::builder()
        .title("Smart Cleaning")
        .description("How long a file must go unused before DustOff suggests removing it. Higher values are more cautious.")
        .build();
    let cache = spin_row("Cache files", "Days without use", settings.cache_age_days, 365.0);
    let temp = spin_row("Temporary files", "Days without use", settings.temp_age_days, 365.0);
    let logs = spin_row("Log archives", "Days since rotation", settings.log_age_days, 365.0);
    ages.add(&cache);
    ages.add(&temp);
    ages.add(&logs);
    page.add(&ages);

    let behaviour = adw::PreferencesGroup::builder().title("Selection").build();
    let smart = adw::SwitchRow::builder()
        .title("Pre-select recommended items")
        .subtitle("After a scan, only items DustOff is confident about are ticked")
        .active(settings.smart_select)
        .build();
    let packages = adw::SwitchRow::builder()
        .title("Look for unused packages")
        .subtitle("Find dependencies and old kernels that apt no longer needs. They are never pre-selected.")
        .active(settings.include_packages)
        .build();
    behaviour.add(&smart);
    behaviour.add(&packages);
    page.add(&behaviour);

    let protected = adw::PreferencesGroup::builder()
        .title("Always Protected")
        .description("These safeguards are built in and cannot be turned off.")
        .build();
    for (icon, title) in [
        ("folder-documents-symbolic", "Personal folders and app settings"),
        ("user-trash-symbolic", "Your Trash"),
        ("changes-prevent-symbolic", "Files opened by running apps"),
        ("text-x-generic-symbolic", "Active system logs"),
        ("computer-symbolic", "The running kernel and installed packages' files"),
    ] {
        let row = adw::ActionRow::builder().title(title).use_markup(false).build();
        row.add_prefix(&widgets::icon_bubble(icon, "good"));
        protected.add(&row);
    }
    page.add(&protected);
    dialog.add(&page);

    let save = {
        let state = state.clone();
        let (cache, temp, logs, smart, packages) = (cache.clone(), temp.clone(), logs.clone(), smart.clone(), packages.clone());
        move || {
            let mut s = state.settings.borrow_mut();
            s.cache_age_days = cache.value() as u32;
            s.temp_age_days = temp.value() as u32;
            s.log_age_days = logs.value() as u32;
            s.smart_select = smart.is_active();
            s.include_packages = packages.is_active();
            s.save();
        }
    };
    for row in [&cache, &temp, &logs] {
        let save = save.clone();
        row.connect_notify_local(Some("value"), move |_, _| save());
    }
    for row in [&smart, &packages] {
        let save = save.clone();
        row.connect_active_notify(move |_| save());
    }
    let toast_state = state.clone();
    let before = serde_json::to_string(&settings).unwrap_or_default();
    dialog.connect_closed(move |_| {
        let after = serde_json::to_string(&*toast_state.settings.borrow()).unwrap_or_default();
        if after != before {
            toast_state.toast("Preferences saved. They apply to your next scan.");
        }
    });
    dialog.present(Some(&state.window));
}
