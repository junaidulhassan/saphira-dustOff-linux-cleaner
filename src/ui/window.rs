use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};

use super::cleaner_page::CleanerPage;
use super::insights_page::InsightsPage;
use super::overview::OverviewPage;
use super::preferences;
use crate::engine::model::ScanReport;
use crate::engine::scanner::ScanOptions;
use crate::engine::store::{self, HistoryEntry, Settings};

pub struct AppState {
    pub window: adw::ApplicationWindow,
    pub toasts: adw::ToastOverlay,
    pub views: adw::ViewStack,
    pub settings: RefCell<Settings>,
    pub history: RefCell<Vec<HistoryEntry>>,
    pub report: RefCell<Option<Rc<ScanReport>>>,
    pub overview: OnceCell<Rc<OverviewPage>>,
    pub cleaner: OnceCell<Rc<CleanerPage>>,
    pub insights: OnceCell<Rc<InsightsPage>>,
}

impl AppState {
    pub fn toast(&self, text: &str) {
        let toast = adw::Toast::builder().title(text).timeout(4).build();
        self.toasts.add_toast(toast);
    }

    pub fn show_page(&self, name: &str) {
        self.views.set_visible_child_name(name);
    }

    pub fn refresh_all(&self) {
        if let Some(overview) = self.overview.get() {
            overview.refresh(self);
        }
        if let Some(insights) = self.insights.get() {
            insights.refresh(self);
        }
    }

    pub fn scan_options(&self) -> ScanOptions {
        let s = self.settings.borrow();
        ScanOptions {
            cache_age_days: s.cache_age_days as u64,
            temp_age_days: s.temp_age_days as u64,
            log_age_days: s.log_age_days as u64,
            include_packages: s.include_packages,
        }
    }

    pub fn start_scan(&self) {
        self.show_page("clean");
        if let Some(cleaner) = self.cleaner.get() {
            cleaner.start_scan();
        }
    }

    pub fn record_cleanup(&self, entry: HistoryEntry) {
        let mut history = self.history.borrow_mut();
        history.push(entry);
        store::save_history(&history);
    }
}

fn primary_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    let main = gio::Menu::new();
    main.append(Some("_Scan System"), Some("win.scan"));
    main.append(Some("_Preferences"), Some("win.preferences"));
    menu.append_section(None, &main);
    let help = gio::Menu::new();
    help.append(Some("_Keyboard Shortcuts"), Some("win.shortcuts"));
    help.append(Some("_About Saphira DustOff"), Some("win.about"));
    menu.append_section(None, &help);
    menu
}

fn show_about(window: &adw::ApplicationWindow) {
    let about = adw::AboutDialog::builder()
        .application_name("Saphira DustOff")
        .application_icon(super::APP_ID)
        .developer_name("Sphira Developers")
        .version(env!("CARGO_PKG_VERSION"))
        .comments("Intelligent, safe disk cleanup for Ubuntu. DustOff finds caches, logs, crash reports and leftovers that are safe to remove, and never touches your personal files or Trash.")
        .developers(["Junaid Ul Hassan", "Tashfeen Raza", "Ubaid Ur Rehman"])
        .designers(["Sphira Developers"])
        .copyright("© 2026 Sphira Developers")
        .license_type(gtk::License::Gpl30)
        .build();
    about.add_credit_section(Some("Coded by"), &["Junaid Ul Hassan", "Tashfeen Raza", "Ubaid Ur Rehman"]);
    about.present(Some(window));
}

fn show_shortcuts(window: &adw::ApplicationWindow) {
    let dialog = adw::Dialog::builder()
        .title("Keyboard Shortcuts")
        .content_width(420)
        .build();
    let page = adw::PreferencesPage::new();
    let groups: [(&str, &[(&str, &str)]); 2] = [
        (
            "General",
            &[
                ("Scan system", "<Ctrl>r"),
                ("Clean selected items", "<Ctrl>Return"),
                ("Preferences", "<Ctrl>comma"),
                ("Keyboard shortcuts", "<Ctrl>question"),
                ("Close window", "<Ctrl>w"),
                ("Quit", "<Ctrl>q"),
            ],
        ),
        (
            "Navigation",
            &[("Overview", "<Alt>1"), ("Clean Up", "<Alt>2"), ("Insights", "<Alt>3")],
        ),
    ];
    for (title, entries) in groups {
        let group = adw::PreferencesGroup::builder().title(title).build();
        for (name, accel) in entries {
            let row = adw::ActionRow::builder().title(*name).use_markup(false).build();
            let shortcut = gtk::ShortcutLabel::new(accel);
            shortcut.set_valign(gtk::Align::Center);
            row.add_suffix(&shortcut);
            group.add(&row);
        }
        page.add(&group);
    }
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(window));
}

pub fn build(app: &adw::Application) {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Saphira DustOff")
        .icon_name(super::APP_ID)
        .default_width(1120)
        .default_height(820)
        .width_request(760)
        .height_request(560)
        .build();
    let views = adw::ViewStack::builder().vexpand(true).build();
    let switcher = adw::ViewSwitcher::builder()
        .stack(&views)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();
    let header = adw::HeaderBar::builder().title_widget(&switcher).build();
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&primary_menu())
        .primary(true)
        .tooltip_text("Main Menu")
        .build();
    header.pack_end(&menu_button);
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&views));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&toasts));
    window.set_content(Some(&toolbar));

    let state = Rc::new(AppState {
        window: window.clone(),
        toasts,
        views: views.clone(),
        settings: RefCell::new(Settings::load()),
        history: RefCell::new(store::load_history()),
        report: RefCell::new(None),
        overview: OnceCell::new(),
        cleaner: OnceCell::new(),
        insights: OnceCell::new(),
    });

    let overview = OverviewPage::new(&state);
    views.add_titled_with_icon(&overview.root, Some("overview"), "Overview", "computer-symbolic");
    let cleaner = CleanerPage::new(&state);
    views.add_titled_with_icon(&cleaner.root, Some("clean"), "Clean Up", "edit-clear-all-symbolic");
    let insights = InsightsPage::new(&state);
    views.add_titled_with_icon(&insights.root, Some("insights"), "Insights", "x-office-document-symbolic");
    let _ = state.overview.set(overview);
    let _ = state.cleaner.set(cleaner);
    let _ = state.insights.set(insights);

    let scan = gio::SimpleAction::new("scan", None);
    let scan_state = Rc::downgrade(&state);
    scan.connect_activate(move |_, _| {
        if let Some(state) = scan_state.upgrade() {
            state.start_scan();
        }
    });
    window.add_action(&scan);

    let clean = gio::SimpleAction::new("clean", None);
    let clean_state = Rc::downgrade(&state);
    clean.connect_activate(move |_, _| {
        if let Some(state) = clean_state.upgrade() {
            if let Some(cleaner) = state.cleaner.get() {
                state.show_page("clean");
                cleaner.request_clean();
            }
        }
    });
    window.add_action(&clean);

    let prefs = gio::SimpleAction::new("preferences", None);
    let prefs_state = Rc::downgrade(&state);
    prefs.connect_activate(move |_, _| {
        if let Some(state) = prefs_state.upgrade() {
            preferences::show(&state);
        }
    });
    window.add_action(&prefs);

    let about = gio::SimpleAction::new("about", None);
    let about_window = window.clone();
    about.connect_activate(move |_, _| show_about(&about_window));
    window.add_action(&about);

    let shortcuts = gio::SimpleAction::new("shortcuts", None);
    let shortcuts_window = window.clone();
    shortcuts.connect_activate(move |_, _| show_shortcuts(&shortcuts_window));
    window.add_action(&shortcuts);

    let page = gio::SimpleAction::new("page", Some(glib::VariantTy::STRING));
    let page_state = Rc::downgrade(&state);
    page.connect_activate(move |_, param| {
        if let (Some(state), Some(name)) = (page_state.upgrade(), param.and_then(|p| p.str())) {
            state.show_page(name);
        }
    });
    window.add_action(&page);

    let close_state = state.clone();
    window.connect_close_request(move |_| {
        if close_state.cleaner.get().map(|c| c.is_cleaning()).unwrap_or(false) {
            close_state.toast("Cleaning is in progress. Press Stop first, or wait for it to finish.");
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });

    let style_window = window.clone();
    adw::StyleManager::default().connect_dark_notify(move |_| style_window.queue_draw());

    state.refresh_all();
    window.present();
}
