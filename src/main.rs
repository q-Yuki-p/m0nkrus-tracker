#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod magnet;
mod search;
use search::FilterTab;
mod backoff;
mod net;
mod source;
mod cookie;
mod loader;
mod coordinator;
mod instance;
mod model;

use std::path::{Path, PathBuf};
use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::thread;
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};

// hide console window on Windows in release
use eframe::egui;
use eframe::{App, NativeOptions, run_native};
use image::{GenericImageView, ImageFormat};
use reqwest::blocking::Client;
use scraper::{Html, Selector};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use version_compare::Version;
use source::Source;
use model::{AppVendor, LocalFoundApp, OnlineFoundApp};
use loader::{OnlineLoader, OnlineUpdate};
#[cfg(target_os = "windows")]
use winreg::RegKey;
#[cfg(target_os = "windows")]
use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, KEY_WOW64_32KEY,
    KEY_WOW64_64KEY,
};
#[cfg(target_os = "windows")]
use tauri_winrt_notification::{Duration as ToastDuration, Toast};

const DEFAULT_ADOBE_FOLDER: &str = r"C:\Program Files\Adobe";
const DEFAULT_AUTODESK_FOLDER: &str = r"C:\Program Files\Autodesk";
#[cfg(target_os = "windows")]
const APP_ICON_RESOURCE_ID: u16 = 1;
#[cfg(target_os = "windows")]
const RUN_VALUE_NAME: &str = "M0nkrusTracker";
#[cfg(target_os = "windows")]
const SETTINGS_KEY: &str = r"Software\M0nkrus Tracker";
#[cfg(target_os = "windows")]
const BACKGROUND_ENABLED_VALUE: &str = "BackgroundUpdatesEnabled";
#[cfg(target_os = "windows")]
const LAST_BACKGROUND_CHECK_VALUE: &str = "LastBackgroundCheck";
const DAILY_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
// Pages are ~150 KB and can take 6-12 s to download, so the overall timeout stays generous.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RETRIES: u32 = 2;
const RETRY_BASE_DELAY: Duration = Duration::from_secs(1);
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.0.0 Safari/537.36";
const TRAY_REFRESH_ID: &str = "refresh";
const TRAY_START_BOOT_ID: &str = "start_on_boot";
const TRAY_BACKGROUND_ID: &str = "background_updates";
const TRAY_EXIT_ID: &str = "exit";
const TRAY_RETRY_DELAY: Duration = Duration::from_secs(5);

/// Hiding the window is only safe when a tray icon exists to bring it back.
fn should_hide_to_tray(background_updates: bool, tray_ready: bool) -> bool {
    background_updates && tray_ready
}

fn cookie_status_text(saved: bool) -> &'static str {
    if saved {
        "A cookie is saved. Pasting a new one replaces it."
    } else {
        "No personal cookie saved."
    }
}

fn tray_retry_due(retry_at: Option<Instant>, now: Instant) -> bool {
    retry_at.is_none_or(|at| now >= at)
}

fn main() -> Result<(), eframe::Error> {
    // The guard must outlive the UI. If the lock cannot be taken for any reason other than
    // "already running", start anyway: a broken data directory must not stop the app.
    let _instance = match net::data_dir().map(|dir| instance::acquire(&dir)) {
        Some(Ok(guard)) => Some(guard),
        Some(Err(instance::AcquireError::AlreadyRunning)) => return Ok(()),
        Some(Err(instance::AcquireError::Io(error))) => {
            eprintln!("Could not take the single-instance lock: {error}");
            None
        }
        None => None,
    };
    create_ui()
}

fn create_ui() -> Result<(), eframe::Error> {
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size(egui::vec2(980.0, 680.0))
        .with_min_inner_size(egui::vec2(720.0, 460.0));
    let viewport = if let Some(icon) = egui_icon_from_ico() {
        viewport.with_icon(icon)
    } else {
        viewport
    };

    //egui
    let options = NativeOptions {
        viewport,
        ..Default::default()
    };
    let default_adobe = PathBuf::from(DEFAULT_ADOBE_FOLDER);
    let adobe_path = default_adobe.exists().then_some(default_adobe);
    let default_autodesk = PathBuf::from(DEFAULT_AUTODESK_FOLDER);
    let autodesk_path = default_autodesk.exists().then_some(default_autodesk);
    let start_on_boot = start_on_boot_enabled();
    let background_updates = background_updates_enabled();
    let (background_tx, background_rx) = mpsc::channel();
    let background_checker = BackgroundChecker::start(
        background_tx,
        adobe_path.clone(),
        autodesk_path.clone(),
        background_updates,
    );
    let app = MonkrusApp {
        local_app_list: None,
        online_app_list: None,
        adobe_path,
        autodesk_path,
        skip_local_scan: false,
        filter_tab: FilterTab::All,
        query: String::new(),
        status: None,
        online_error: None,
        tray: None,
        tray_retry_at: None,
        start_on_boot,
        background_updates,
        background_checker,
        background_rx,
        background_status: None,
        minimized_to_tray: false,
        exiting: false,
        source: selected_source(),
        loader: OnlineLoader::new(),
        online_started: false,
        online_list_age: None,
        online_status: None,
        cookie_window_open: false,
        cookie_saved: false,
        cookie_input: String::new(),
        cookie_message: None,
    };
    run_native(
        "M0nkrus Tracker",
        options,
        Box::new(|_cc| Ok(Box::new(app))),
    )
}

fn egui_icon_from_ico() -> Option<egui::IconData> {
    let image =
        image::load_from_memory_with_format(include_bytes!("../assets/icon.ico"), ImageFormat::Ico)
            .ok()?;
    let (width, height) = image.dimensions();
    let rgba = image.into_rgba8().into_raw();
    Some(egui::IconData {
        rgba,
        width,
        height,
    })
}

struct MonkrusApp {
    local_app_list: Option<Vec<LocalFoundApp>>,
    online_app_list: Option<Vec<OnlineFoundApp>>,
    adobe_path: Option<PathBuf>,
    autodesk_path: Option<PathBuf>,
    skip_local_scan: bool,
    filter_tab: FilterTab,
    query: String,
    status: Option<String>,
    online_error: Option<net::FetchError>,
    tray: Option<TrayState>,
    tray_retry_at: Option<Instant>,
    start_on_boot: bool,
    background_updates: bool,
    background_checker: BackgroundChecker,
    background_rx: Receiver<BackgroundMessage>,
    background_status: Option<String>,
    minimized_to_tray: bool,
    exiting: bool,
    source: Source,
    loader: OnlineLoader,
    online_started: bool,
    /// Age in seconds when the list on screen came from the cache; `None` for live data.
    online_list_age: Option<u64>,
    online_status: Option<String>,
    cookie_window_open: bool,
    cookie_saved: bool,
    cookie_input: String,
    cookie_message: Option<String>,
}
impl App for MonkrusApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        style_ui(ui.ctx());
        ui.ctx().request_repaint_after(Duration::from_millis(250));

        egui::Frame::central_panel(ui.style())
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| self.content_ui(ui, frame));
    }
}
impl MonkrusApp {
    fn content_ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.ensure_tray();
        self.handle_tray_events(ui.ctx());
        self.handle_tray_icon_events(ui.ctx());
        self.handle_background_messages();
        self.handle_minimize_to_tray(ui.ctx(), frame);
        self.drive_online_load();
        let ctx = ui.ctx().clone();
        self.cookie_window(&ctx);

        if self.adobe_path.is_none() && self.autodesk_path.is_none() && !self.skip_local_scan {
            self.file_dialog_update(ui);
            return;
        }

        if self.local_app_list.is_none() {
            if self.skip_local_scan {
                self.local_app_list = Some(Vec::new());
            } else {
                let local_apps = find_local_programs(
                    self.adobe_path.as_deref(),
                    self.autodesk_path.as_deref(),
                );
                if local_apps.is_empty() {
                    self.status = Some(
                        "No installed Adobe or Autodesk products were found under the selected folder(s)."
                            .to_owned(),
                    );
                    self.adobe_path = None;
                    self.autodesk_path = None;
                    self.background_checker.set_paths(None, None);
                } else {
                    self.local_app_list = Some(local_apps);
                    self.recompute_matches();
                }
                return;
            }
        }

        let mut path_parts = Vec::new();
        if let Some(p) = &self.adobe_path {
            path_parts.push(format!("Adobe: {}", p.display()));
        }
        if let Some(p) = &self.autodesk_path {
            path_parts.push(format!("Autodesk: {}", p.display()));
        }
        let path_display = if path_parts.is_empty() {
            "Online only (no local folders selected)".to_owned()
        } else {
            path_parts.join("  |  ")
        };

        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.heading("M0nkrus Tracker");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if ui.button("Refresh").clicked() {
                    self.refresh();
                }
                if ui.button("Change folders").clicked() {
                    self.adobe_path = None;
                    self.autodesk_path = None;
                    self.skip_local_scan = false;
                    self.reset_scan();
                }
                let previous_source = self.source;
                let picker = egui::ComboBox::from_id_salt("online_source")
                    .selected_text(self.source.picker_label())
                    .show_ui(ui, |ui| {
                        for source in Source::ALL {
                            ui.selectable_value(&mut self.source, source, source.picker_label());
                        }
                    });
                if !self.source.is_encrypted() {
                    picker.response.on_hover_text(
                        "This tracker only serves plain HTTP: the list can be altered on the way. Check a release before trusting its magnet link.",
                    );
                }
                if self.source != previous_source {
                    self.on_source_changed();
                }
                if self.source.needs_cookie() && ui.button("Cookie").clicked() {
                    self.open_cookie_window();
                }
            });
        });
        ui.label(path_display);
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut self.start_on_boot, "Start on boot")
                .changed()
            {
                if let Err(error) = set_start_on_boot(self.start_on_boot) {
                    self.background_status =
                        Some(format!("Could not update startup setting: {error}"));
                    self.start_on_boot = start_on_boot_enabled();
                }
                if let Some(tray) = &self.tray {
                    tray.start_on_boot.set_checked(self.start_on_boot);
                }
            }
            if ui
                .checkbox(
                    &mut self.background_updates,
                    "Check for updates in background daily (System tray & Windows notification)",
                )
                .changed()
            {
                set_background_updates_enabled(self.background_updates);
                self.background_checker.set_enabled(self.background_updates);
                if let Some(tray) = &self.tray {
                    tray.background_updates.set_checked(self.background_updates);
                }
            }
        });
        if let Some(status) = self.online_status.clone() {
            ui.horizontal(|ui| {
                if self.loader.is_in_flight() {
                    ui.spinner();
                }
                ui.label(status);
            });
        }
        if let Some(status) = &self.background_status {
            ui.label(status);
        }
        ui.add_space(8.0);

        if let Some(error) = self.online_error.clone() {
            match online_error_dialog(ui, self.source, &error) {
                OnlineErrorAction::Retry => {
                    self.refresh_online();
                }
                OnlineErrorAction::PasteCookie => {
                    self.open_cookie_window();
                }
                OnlineErrorAction::ChangeFolder => {
                    self.adobe_path = None;
                    self.autodesk_path = None;
                    self.skip_local_scan = false;
                    self.reset_scan();
                }
                OnlineErrorAction::None => {}
            }
            return;
        }

        let Some(local_app_list) = self.local_app_list.as_ref() else {
            return;
        };
        let Some(online_app_list) = self.online_app_list.as_ref() else {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Loading from {}...", self.source.label()));
            });
            return;
        };

        let previous = self.filter_tab;
        let edited = ui.horizontal_wrapped(|ui| {
            ui.label("Filter:");
            ui.selectable_value(&mut self.filter_tab, FilterTab::All, "All");
            ui.selectable_value(&mut self.filter_tab, FilterTab::Adobe, "Adobe");
            ui.selectable_value(&mut self.filter_tab, FilterTab::Autodesk, "Autodesk");
            ui.add_space(10.0);
            search::field(ui, &mut self.query, !self.cookie_window_open)
        }).inner;
        ui.add_space(4.0);

        let mut open_error = None;
        let mut scroll = egui::ScrollArea::vertical();
        if edited || previous != self.filter_tab {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll.show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !local_app_list.is_empty() {
                section_header(ui, "Updates");
                let mut rows = local_app_list.iter().filter(|app| self.filter_tab.matches(
                    &self.query, app.vendor, &app.name, &app.version,
                    app.newest_online.as_ref().map(|v| v.version.as_str()),
                )).peekable();
                if rows.peek().is_none() {
                    ui.weak("No matching installed applications.");
                } else {
                    updates_header(ui);
                }
                for (index, local_app) in rows.enumerate() {
                    if let Some(error) = update_row(ui, local_app, index) {
                        open_error = Some(error);
                    }
                }
                ui.add_space(22.0);
            }

            section_header(ui, "Online found apps");
            let mut rows = online_app_list.iter().filter(|app| self.filter_tab.matches(
                &self.query, app.vendor, &app.name, &app.version, None,
            )).peekable();
            if rows.peek().is_none() {
                ui.weak("No matching online applications.");
            } else {
                online_apps_header(ui);
            }
            for (index, online_app) in rows.enumerate() {
                if let Some(error) = online_app_row(ui, online_app, index) {
                    open_error = Some(error);
                }
            }
        });
        if let Some(error) = open_error {
            self.online_status = Some(error);
        }
    }

    fn ensure_tray(&mut self) {
        if self.tray.is_some() || !tray_retry_due(self.tray_retry_at, Instant::now()) {
            return;
        }
        match TrayState::new(self.start_on_boot, self.background_updates) {
            Ok(tray) => {
                self.tray = Some(tray);
                self.tray_retry_at = None;
            }
            Err(error) => {
                self.tray_retry_at = Some(Instant::now() + TRAY_RETRY_DELAY);
                self.background_status = Some(format!("Could not create system tray: {error}"));
            }
        }
    }

    fn handle_tray_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let id = event.id().as_ref();
            match id {
                TRAY_REFRESH_ID => self.refresh(),
                TRAY_START_BOOT_ID => {
                    self.start_on_boot = !self.start_on_boot;
                    if let Err(error) = set_start_on_boot(self.start_on_boot) {
                        self.background_status =
                            Some(format!("Could not update startup setting: {error}"));
                        self.start_on_boot = start_on_boot_enabled();
                    }
                    if let Some(tray) = &self.tray {
                        tray.start_on_boot.set_checked(self.start_on_boot);
                    }
                }
                TRAY_BACKGROUND_ID => {
                    self.background_updates = !self.background_updates;
                    set_background_updates_enabled(self.background_updates);
                    self.background_checker.set_enabled(self.background_updates);
                    if let Some(tray) = &self.tray {
                        tray.background_updates.set_checked(self.background_updates);
                    }
                }
                TRAY_EXIT_ID => {
                    self.exiting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                _ => {}
            }
        }
    }

    fn handle_tray_icon_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                self.show_from_tray(ctx);
            }
        }
    }

    fn show_from_tray(&mut self, ctx: &egui::Context) {
        self.minimized_to_tray = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn handle_minimize_to_tray(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !should_hide_to_tray(self.background_updates, self.tray.is_some()) {
            return;
        }

        if !self.exiting && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_to_tray(ctx, frame);
            return;
        }

        let minimized = ctx.input(|input| input.viewport().minimized == Some(true));
        if minimized && !self.minimized_to_tray {
            self.hide_to_tray(ctx, frame);
        }
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.minimized_to_tray = true;
        if let Some(window) = frame.winit_window() {
            window.set_minimized(false);
            window.set_visible(false);
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }

    fn handle_background_messages(&mut self) {
        while let Ok(message) = self.background_rx.try_recv() {
            match message {
                BackgroundMessage::Checked { updates_found } => {
                    self.background_status = Some(if updates_found == 0 {
                        "Background check completed: no updates found.".to_owned()
                    } else {
                        format!("Background check completed: {updates_found} update(s) found.")
                    });
                }
                BackgroundMessage::Error(error) => {
                    self.background_status = Some(format!("Background check failed: {error}"));
                }
            }
        }
    }

    /// Rescans the local apps and refreshes the online list in the background; the list
    /// already on screen stays visible meanwhile.
    fn refresh(&mut self) {
        self.local_app_list = None;
        self.online_error = None;
        if !self.loader.is_in_flight() {
            self.begin_online_load();
        }
    }

    fn refresh_online(&mut self) {
        self.online_error = None;
        if !self.loader.is_in_flight() {
            self.begin_online_load();
        }
    }

    /// Reads the saved-cookie state once, not on every frame the window stays open.
    fn open_cookie_window(&mut self) {
        self.cookie_saved = cookie::load_cookie().is_some();
        self.cookie_window_open = true;
    }

    fn cookie_window(&mut self, ctx: &egui::Context) {
        if !self.cookie_window_open {
            return;
        }
        let mut open = true;
        let mut save = false;
        let mut reset = false;
        let mut cancel = false;
        egui::Window::new("uztracker.me cookie")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(
                    "Log in to uztracker.me in your browser, export the site's cookies (for example with a cookie-export extension) and paste the text here. Only the bb_data value is kept, and it is only ever sent to uztracker.me.",
                );
                ui.add_space(6.0);
                ui.label(cookie_status_text(self.cookie_saved));
                if self.cookie_saved {
                    reset = ui.button("Reset to default").clicked();
                } else {
                    ui.label("Shared login from R2. Paste a personal cookie to override it.");
                }
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::multiline(&mut self.cookie_input)
                        .desired_rows(6)
                        .desired_width(f32::INFINITY),
                );
                if let Some(message) = &self.cookie_message {
                    ui.colored_label(egui::Color32::from_rgb(210, 95, 55), message.as_str());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if reset {
            match cookie::reset_cookie() {
                Ok(()) => {
                    cancel = true;
                    self.online_error = None;
                    coordinator::for_source(Source::UzTracker).invalidate();
                    self.begin_online_load();
                }
                Err(error) => self.cookie_message = Some(error),
            }
        } else if save {
            match cookie::extract_bb_data(&self.cookie_input) {
                Some(value) => match cookie::save_cookie(&value) {
                    Ok(()) => {
                        self.cookie_window_open = false;
                        self.cookie_input.clear();
                        self.cookie_message = None;
                        self.online_error = None;
                        coordinator::for_source(Source::UzTracker).invalidate();
                        self.begin_online_load();
                        return;
                    }
                    Err(error) => self.cookie_message = Some(error),
                },
                None => {
                    self.cookie_message =
                        Some("No bb_data cookie value was found in the pasted text.".to_owned());
                }
            }
        }
        if cancel || !open {
            self.cookie_window_open = false;
            self.cookie_input.clear();
            self.cookie_message = None;
        }
    }

    fn on_source_changed(&mut self) {
        set_selected_source(self.source);
        self.online_app_list = None;
        self.online_list_age = None;
        self.online_error = None;
        self.online_status = None;
        // Drop matches that came from the previous source, then show the new source's
        // cache and refresh it in the background.
        self.recompute_matches();
        self.begin_online_load();
    }

    fn reset_scan(&mut self) {
        self.local_app_list = None;
        self.status = None;
        self.background_checker
            .set_paths(self.adobe_path.clone(), self.autodesk_path.clone());
        // A pending error dialog means there is no list: try again.
        if self.online_error.take().is_some() {
            self.begin_online_load();
        }
    }

    /// Shows the selected source's cache right away (when nothing is on screen yet) and
    /// starts a background fetch, so the window never waits for the network.
    fn begin_online_load(&mut self) {
        let source = self.source;
        if self.online_app_list.is_none()
            && let Some((age_secs, apps)) = net::load_cache(source) {
                self.set_online_list(apps, Some(age_secs));
            }
        self.online_status = Some(match self.online_list_age {
            Some(age_secs) => format!(
                "Showing cached data from {} - refreshing from {}...",
                net::format_age(age_secs),
                source.label()
            ),
            None if self.online_app_list.is_some() => {
                format!("Refreshing from {}...", source.label())
            }
            None => format!("Loading from {}...", source.label()),
        });
        self.loader
            .start(source, move || fetch_and_cache(source));
    }

    fn drive_online_load(&mut self) {
        if !self.online_started {
            self.online_started = true;
            self.begin_online_load();
        }
        let Some(outcome) = self.loader.poll() else {
            return;
        };
        let source = outcome.source;
        if matches!(&outcome.result, Err(net::FetchError::AuthExpired)) {
            self.open_cookie_window();
            self.cookie_message = Some("Login required. Paste a fresh cookie.".into());
        }
        match loader::plan_update(
            source,
            self.online_app_list.is_some(),
            self.online_list_age,
            outcome.result,
        ) {
            OnlineUpdate::Fresh(apps) => {
                self.set_online_list(apps, None);
                self.online_error = None;
                self.online_status = Some(format!("Updated from {}.", source.label()));
            }
            OnlineUpdate::KeepWithStatus(status) => {
                self.online_error = None;
                self.online_status = Some(status);
            }
            OnlineUpdate::Dialog(error) => {
                self.online_error = Some(error);
                self.online_status = None;
            }
        }
    }

    fn set_online_list(&mut self, apps: Vec<OnlineFoundApp>, age_secs: Option<u64>) {
        self.online_app_list = Some(apps);
        self.online_list_age = age_secs;
        self.recompute_matches();
    }

    /// Recomputes which installed apps have a newer online version.
    fn recompute_matches(&mut self) {
        if let Some(local_apps) = self.local_app_list.as_mut() {
            let online_apps = self.online_app_list.as_deref().unwrap_or(&[]);
            rematch(local_apps, online_apps);
        }
    }

    fn file_dialog_update(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.2).min(120.0));
            ui.heading("Installation folder location");
            if let Some(status) = &self.status {
                ui.add_space(8.0);
                ui.colored_label(egui::Color32::from_rgb(210, 95, 55), status);
            } else {
                ui.add_space(8.0);
                ui.colored_label(
                    egui::Color32::from_rgb(210, 95, 55),
                    format!(
                        "Neither {DEFAULT_ADOBE_FOLDER} nor {DEFAULT_AUTODESK_FOLDER} was found."
                    ),
                );
            }
            ui.label("Select the folder(s) containing your installed Adobe or Autodesk applications.");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Select Adobe folder").clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.adobe_path = Some(path);
                        self.reset_scan();
                    }
                if ui.button("Select Autodesk folder").clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.autodesk_path = Some(path);
                        self.reset_scan();
                    }
                if ui.button("Browse online only").clicked() {
                    self.skip_local_scan = true;
                    self.reset_scan();
                }
            });
        });
    }
}

#[derive(PartialEq, Eq)]
enum OnlineErrorAction {
    None,
    Retry,
    PasteCookie,
    ChangeFolder,
}

struct TrayState {
    _tray_icon: TrayIcon,
    start_on_boot: CheckMenuItem,
    background_updates: CheckMenuItem,
}

impl TrayState {
    fn new(start_on_boot: bool, background_updates: bool) -> Result<Self, String> {
        let menu = Menu::new();
        let refresh = MenuItem::with_id(TRAY_REFRESH_ID, "Refresh", true, None);
        let start_on_boot_item = CheckMenuItem::with_id(
            TRAY_START_BOOT_ID,
            "Start on boot",
            true,
            start_on_boot,
            None,
        );
        let background_updates_item = CheckMenuItem::with_id(
            TRAY_BACKGROUND_ID,
            "Run background checks",
            true,
            background_updates,
            None,
        );
        let exit = MenuItem::with_id(TRAY_EXIT_ID, "Exit", true, None);

        menu.append_items(&[
            &refresh,
            &PredefinedMenuItem::separator(),
            &start_on_boot_item,
            &background_updates_item,
            &PredefinedMenuItem::separator(),
            &exit,
        ])
        .map_err(|error| format!("Could not build tray menu: {error}"))?;

        let icon = tray_icon_from_resource().or_else(|_| tray_icon_rgba())?;
        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_menu_on_right_click(true)
            .with_tooltip("M0nkrus Tracker")
            .with_icon(icon)
            .build()
            .map_err(|error| format!("Could not build tray icon: {error}"))?;

        Ok(Self {
            _tray_icon: tray_icon,
            start_on_boot: start_on_boot_item,
            background_updates: background_updates_item,
        })
    }
}

#[cfg(target_os = "windows")]
fn tray_icon_from_resource() -> Result<Icon, String> {
    Icon::from_resource(APP_ICON_RESOURCE_ID, Some((16, 16)))
        .map_err(|error| format!("Could not load embedded tray icon resource: {error}"))
}

#[cfg(not(target_os = "windows"))]
fn tray_icon_from_resource() -> Result<Icon, String> {
    Err("from_resource is windows only".to_string())
}

const TRAY_ICON_SIZE: u32 = 32;

/// Decodes the bundled `assets/icon.ico` into RGBA pixels sized for the tray.
/// Independent of Windows resources, so it works for cross-compiled builds too.
fn tray_icon_pixels() -> Result<(Vec<u8>, u32, u32), String> {
    let image =
        image::load_from_memory_with_format(include_bytes!("../assets/icon.ico"), ImageFormat::Ico)
            .map_err(|error| format!("Could not decode bundled icon.ico: {error}"))?;
    let image = image.resize_exact(
        TRAY_ICON_SIZE,
        TRAY_ICON_SIZE,
        image::imageops::FilterType::Lanczos3,
    );
    let (width, height) = image.dimensions();
    Ok((image.into_rgba8().into_raw(), width, height))
}

fn tray_icon_rgba() -> Result<Icon, String> {
    let (rgba, width, height) = tray_icon_pixels()?;
    Icon::from_rgba(rgba, width, height)
        .map_err(|error| format!("Could not create tray icon image: {error}"))
}

enum BackgroundMessage {
    Checked { updates_found: usize },
    Error(String),
}

struct BackgroundChecker {
    enabled: Arc<AtomicBool>,
    paths: Arc<Mutex<(Option<PathBuf>, Option<PathBuf>)>>,
}

impl BackgroundChecker {
    fn start(
        sender: Sender<BackgroundMessage>,
        adobe_path: Option<PathBuf>,
        autodesk_path: Option<PathBuf>,
        enabled: bool,
    ) -> Self {
        let checker = Self {
            enabled: Arc::new(AtomicBool::new(enabled)),
            paths: Arc::new(Mutex::new((adobe_path, autodesk_path))),
        };

        let thread_enabled = Arc::clone(&checker.enabled);
        let thread_paths = Arc::clone(&checker.paths);
        thread::spawn(move || {
            let mut gate = backoff::RetryGate::default();
            loop {
                if thread_enabled.load(Ordering::Relaxed)
                    && gate.is_ready(Instant::now())
                    && daily_check_due()
                {
                    let paths = thread_paths.lock().ok().map(|p| p.clone());
                    if let Some((adobe, autodesk)) = paths
                        && (adobe.is_some() || autodesk.is_some())
                    {
                        match check_for_updates(adobe.as_deref(), autodesk.as_deref()) {
                            Ok(updates_found) => {
                                gate.record_success();
                                save_last_background_check(now_epoch_secs());
                                if updates_found > 0 {
                                    send_update_notification(updates_found);
                                }
                                let _ = sender.send(BackgroundMessage::Checked { updates_found });
                            }
                            Err(error) => {
                                gate.record_failure(Instant::now());
                                let _ = sender.send(BackgroundMessage::Error(error));
                            }
                        }
                    }
                }

                thread::sleep(Duration::from_secs(60));
            }
        });

        checker
    }

    fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    fn set_paths(&self, adobe: Option<PathBuf>, autodesk: Option<PathBuf>) {
        if let Ok(mut current_paths) = self.paths.lock() {
            *current_paths = (adobe, autodesk);
        }
    }
}

fn online_error_dialog(
    ui: &mut egui::Ui,
    source: Source,
    error: &net::FetchError,
) -> OnlineErrorAction {
    let mut action = OnlineErrorAction::None;
    let needs_cookie = matches!(error, net::FetchError::AuthExpired);

    egui::Window::new("Network error")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ui.ctx(), |ui| {
            ui.set_width(520.0);
            ui.heading("Could not fetch online app list");
            ui.add_space(6.0);
            match error {
                net::FetchError::AuthExpired => {
                    ui.label(format!(
                        "{} needs your login cookie, and it is missing or has expired. Paste a fresh bb_data cookie to continue.",
                        source.label()
                    ));
                }
                net::FetchError::Failed(message) => {
                    ui.label(format!(
                        "{} may be temporarily unavailable. The local scan was kept, so you can retry the network request.",
                        source.label()
                    ));
                    ui.add_space(8.0);
                    ui.colored_label(egui::Color32::from_rgb(210, 95, 55), message.as_str());
                }
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if needs_cookie {
                    if ui.button("Paste cookie").clicked() {
                        action = OnlineErrorAction::PasteCookie;
                    }
                } else if ui.button("Retry").clicked() {
                    action = OnlineErrorAction::Retry;
                }
                if ui.button("Change folder").clicked() {
                    action = OnlineErrorAction::ChangeFolder;
                }
            });
        });

    action
}

fn style_ui(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.interact_size = egui::vec2(84.0, 34.0);
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(24.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(15.0, egui::FontFamily::Proportional),
    );
    style.visuals.widgets.inactive.corner_radius = 4.into();
    style.visuals.widgets.hovered.corner_radius = 4.into();
    style.visuals.widgets.active.corner_radius = 4.into();
    ctx.set_global_style(style);
}

fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    ui.heading(title);
    ui.add_space(4.0);
}

fn updates_header(ui: &mut egui::Ui) {
    table_row(ui, 34.0, true, |ui, widths| {
        table_label(ui, widths[0], egui::RichText::new("Application").strong());
        table_label(ui, widths[1], egui::RichText::new("Installed").strong());
        table_label(ui, widths[2], egui::RichText::new("Newest").strong());
        table_label(ui, widths[3], egui::RichText::new("Magnet").strong());
    });
}

fn update_row(ui: &mut egui::Ui, local_app: &LocalFoundApp, index: usize) -> Option<String> {
    let mut open_error = None;
    table_row(ui, 42.0, index.is_multiple_of(2), |ui, widths| {
        table_label(ui, widths[0], egui::RichText::new(&local_app.name));
        table_label(ui, widths[1], egui::RichText::new(&local_app.version));
        if let Some(newest_online) = &local_app.newest_online {
            table_label(
                ui,
                widths[2],
                egui::RichText::new(&newest_online.version)
                    .color(egui::Color32::from_rgb(205, 70, 55))
                    .strong(),
            );
            open_error = action_buttons(ui, widths[3], &newest_online.magnet);
        } else {
            let (text, color) = if local_app.listed_online {
                ("Up to date", egui::Color32::from_rgb(60, 135, 85))
            } else {
                ("Not listed", ui.visuals().weak_text_color())
            };
            table_label(ui, widths[2], egui::RichText::new(text).color(color).strong());
            table_label(ui, widths[3], egui::RichText::new("-"));
        }
    });
    open_error
}

fn online_apps_header(ui: &mut egui::Ui) {
    table_row(ui, 34.0, false, |ui, widths| {
        table_label(ui, widths[0], egui::RichText::new("Application").strong());
        table_label(ui, widths[1], egui::RichText::new("Version").strong());
        table_label(
            ui,
            widths[2] + widths[3],
            egui::RichText::new("Magnet").strong(),
        );
    });
}

fn online_app_row(ui: &mut egui::Ui, online_app: &OnlineFoundApp, index: usize) -> Option<String> {
    let mut open_error = None;
    table_row(ui, 42.0, index.is_multiple_of(2), |ui, widths| {
        table_label(ui, widths[0], egui::RichText::new(&online_app.name));
        table_label(ui, widths[1], egui::RichText::new(&online_app.version));
        open_error = action_buttons(ui, widths[2] + widths[3], &online_app.magnet);
    });
    open_error
}

fn table_row(
    ui: &mut egui::Ui,
    height: f32,
    striped: bool,
    add_contents: impl FnOnce(&mut egui::Ui, [f32; 4]),
) {
    let width = ui.available_width();
    let usable_width = (width - ui.spacing().item_spacing.x * 3.0).max(0.0);
    let app_width = (usable_width * 0.28).clamp(180.0, 300.0);
    let installed_width = 105.0;
    let newest_width = 105.0;
    let magnet_width = (usable_width - app_width - installed_width - newest_width).max(240.0);
    let widths = [app_width, installed_width, newest_width, magnet_width];
    let frame = if striped {
        egui::Frame::new().fill(ui.visuals().faint_bg_color)
    } else {
        egui::Frame::new()
    };

    frame.show(ui, |ui| {
        ui.set_width(width);
        ui.allocate_ui_with_layout(
            egui::vec2(width, height),
            egui::Layout::left_to_right(egui::Align::Min),
            |ui| add_contents(ui, widths),
        );
    });
}

fn table_label(ui: &mut egui::Ui, width: f32, text: egui::RichText) {
    ui.add_sized([width, 26.0], egui::Label::new(text).truncate());
}

fn action_buttons(ui: &mut egui::Ui, width: f32, magnet: &str) -> Option<String> {
    let mut open_error = None;
    ui.allocate_ui_with_layout(
        egui::vec2(width, 34.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let button_width = ui.spacing().interact_size.x * 2.0 + ui.spacing().item_spacing.x;
            let url_width = (width - button_width - ui.spacing().item_spacing.x).max(80.0);
            search::magnet_label(ui, url_width, magnet);
            if ui
                .add_sized(
                    [ui.spacing().interact_size.x, 34.0],
                    egui::Button::new("Open"),
                )
                .on_hover_text("Open with your default magnet handler")
                .clicked()
            {
                open_error = magnet::open_magnet(magnet).err();
            }
            if ui
                .add_sized(
                    [ui.spacing().interact_size.x, 34.0],
                    egui::Button::new("Copy"),
                )
                .on_hover_text("Copy magnet link")
                .clicked()
            {
                ui.ctx().copy_text(magnet.to_owned());
            }
        },
    );
    open_error
}

fn check_for_updates(adobe_path: Option<&Path>, autodesk_path: Option<&Path>) -> Result<usize, String> {
    let mut local_apps = find_local_programs(adobe_path, autodesk_path);
    if local_apps.is_empty() {
        return Err("No installed Adobe or Autodesk products were found.".to_owned());
    }

    let source = selected_source();
    let online_apps =
        fetch_and_cache(source).map_err(|error| error.to_string())?;
    compare_versions(&mut local_apps, &online_apps);
    Ok(local_apps
        .iter()
        .filter(|local_app| local_app.newest_online.is_some())
        .count())
}

#[cfg(target_os = "windows")]
fn send_update_notification(updates_found: usize) {
    let _ = Toast::new(Toast::POWERSHELL_APP_ID)
        .title("M0nkrus updates found")
        .text1(&format!("{updates_found} installed app(s) have updates."))
        .text2("Open M0nkrus Tracker for magnet links.")
        .duration(ToastDuration::Short)
        .show();
}

#[cfg(not(target_os = "windows"))]
fn send_update_notification(_updates_found: usize) {}

#[cfg(target_os = "windows")]
const SOURCE_VALUE: &str = "Source";

/// The tracker the user picked last time (default: uztracker.me).
#[cfg(target_os = "windows")]
fn selected_source() -> Source {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(SETTINGS_KEY, KEY_READ)
        .ok()
        .and_then(|key| key.get_value::<String, _>(SOURCE_VALUE).ok())
        .and_then(|id| Source::from_id(&id))
        .unwrap_or_default()
}

#[cfg(target_os = "windows")]
fn set_selected_source(source: Source) {
    if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(SETTINGS_KEY) {
        let _ = key.set_value(SOURCE_VALUE, &source.id().to_owned());
    }
}

#[cfg(not(target_os = "windows"))]
fn selected_source() -> Source {
    Source::default()
}

#[cfg(not(target_os = "windows"))]
fn set_selected_source(_source: Source) {}

fn daily_check_due() -> bool {
    let Some(last_check) = last_background_check() else {
        return true;
    };
    now_epoch_secs().saturating_sub(last_check) >= DAILY_CHECK_INTERVAL_SECS
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(target_os = "windows")]
fn settings_key() -> Option<RegKey> {
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(SETTINGS_KEY)
        .ok()
        .map(|(key, _)| key)
}

#[cfg(target_os = "windows")]
fn background_updates_enabled() -> bool {
    settings_key()
        .and_then(|key| key.get_value::<u32, _>(BACKGROUND_ENABLED_VALUE).ok())
        .is_some_and(|enabled| enabled != 0)
}

#[cfg(not(target_os = "windows"))]
fn background_updates_enabled() -> bool {
    false
}

#[cfg(target_os = "windows")]
fn set_background_updates_enabled(enabled: bool) {
    if let Some(key) = settings_key() {
        let _ = key.set_value(BACKGROUND_ENABLED_VALUE, &(enabled as u32));
    }
}

#[cfg(not(target_os = "windows"))]
fn set_background_updates_enabled(_enabled: bool) {}

#[cfg(target_os = "windows")]
fn last_background_check() -> Option<u64> {
    settings_key()
        .and_then(|key| key.get_value::<String, _>(LAST_BACKGROUND_CHECK_VALUE).ok())
        .and_then(|value| value.parse().ok())
}

#[cfg(not(target_os = "windows"))]
fn last_background_check() -> Option<u64> {
    None
}

#[cfg(target_os = "windows")]
fn save_last_background_check(timestamp: u64) {
    if let Some(key) = settings_key() {
        let _ = key.set_value(LAST_BACKGROUND_CHECK_VALUE, &timestamp.to_string());
    }
}

#[cfg(not(target_os = "windows"))]
fn save_last_background_check(_timestamp: u64) {}

#[cfg(target_os = "windows")]
fn start_on_boot_enabled() -> bool {
    startup_key(KEY_READ)
        .and_then(|key| key.get_value::<String, _>(RUN_VALUE_NAME))
        .is_ok()
}

#[cfg(not(target_os = "windows"))]
fn start_on_boot_enabled() -> bool {
    false
}

#[cfg(target_os = "windows")]
fn set_start_on_boot(enabled: bool) -> Result<(), String> {
    let key = startup_key(KEY_READ | KEY_SET_VALUE)
        .map_err(|error| format!("Could not open startup registry key: {error}"))?;
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|error| format!("Could not read current executable path: {error}"))?;
        key.set_value(RUN_VALUE_NAME, &format!("\"{}\"", exe.display()))
            .map_err(|error| format!("Could not write startup registry value: {error}"))?;
    } else {
        match key.delete_value(RUN_VALUE_NAME) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("Could not remove startup registry value: {error}"));
            }
        }
    }

    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn set_start_on_boot(_enabled: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
fn startup_key(flags: u32) -> std::io::Result<RegKey> {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Run", flags)
}

/// True when `online` is a newer version than `local`. A version without any digit
/// (empty, `"abc"`) is unknown, and an unknown version is never "outdated".
fn is_newer(online: &str, local: &str) -> bool {
    let has_digit = |text: &str| text.bytes().any(|byte| byte.is_ascii_digit());
    if !has_digit(online) || !has_digit(local) {
        return false;
    }
    matches!(
        (Version::from(local), Version::from(online)),
        (Some(local), Some(online)) if local < online
    )
}

fn names_match(local: &LocalFoundApp, online: &OnlineFoundApp) -> bool {
    local.vendor == online.vendor
        && match local.vendor {
            AppVendor::Autodesk => online.name.eq_ignore_ascii_case(&local.name),
            AppVendor::Adobe => {
                normalize_local_app_name(&online.name).eq_ignore_ascii_case(&local.name)
            }
        }
}

fn compare_versions(installed_apps: &mut [LocalFoundApp], online_apps: &[OnlineFoundApp]) {
    for local_app in installed_apps.iter_mut() {
        for online_app in online_apps {
            if !names_match(local_app, online_app) {
                continue;
            }
            local_app.listed_online = true;
            if !is_newer(&online_app.version, &local_app.version) {
                continue;
            }
            let is_better = local_app
                .newest_online
                .as_ref()
                .is_none_or(|current| is_newer(&online_app.version, &current.version));
            if is_better {
                local_app.newest_online = Some(online_app.clone());
            }
        }
    }
}

pub fn detect_vendor(text: &str) -> Option<AppVendor> {
    const AUTODESK_WORDS: [&str; 8] = [
        "autodesk",
        "autocad",
        "3ds max",
        "revit",
        "maya",
        "inventor",
        "navisworks",
        "civil 3d",
    ];
    let lower = text.to_ascii_lowercase();
    if contains_word(&lower, "adobe") {
        Some(AppVendor::Adobe)
    } else if AUTODESK_WORDS.iter().any(|word| contains_word(&lower, word)) {
        Some(AppVendor::Autodesk)
    } else {
        None
    }
}

/// True when `needle` occurs in `lower` as a whole word, not inside a longer word.
fn contains_word(lower: &str, needle: &str) -> bool {
    lower.match_indices(needle).any(|(start, _)| {
        let before = lower[..start].chars().next_back();
        let after = lower[start + needle.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

pub fn is_ignored_helper_component(display_name: &str) -> bool {
    let lower = display_name.to_ascii_lowercase();
    const IGNORED: &[&str] = &[
        "genuine service",
        "identity manager",
        "licensing service",
        "adsklicensing",
        "adodis",
        "on-demand install",
        "material library",
        "single sign on",
        "single sign-on",
        "desktop connector",
        "interoperability",
        "save to web",
        "featured apps",
        "language pack",
        "open in desktop",
        "activity insights",
        "autodesk access",
        "creative cloud",
        "update service",
        "app manager",
        "network license manager",
        "mcp server",
        "advanced modeling tools",
        "usd for ",
        "autodesk cer",
    ];
    IGNORED.iter().any(|pattern| lower.contains(pattern))
}

pub fn find_year_version_token(title: &str) -> Option<(usize, &str)> {
    let bytes = title.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if start < i {
            let token = &title[start..i];
            if is_year_version_token(token) {
                return Some((start, token));
            }
        }
    }
    None
}

pub fn is_year_version_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() >= 4
        && bytes.starts_with(b"20")
        && bytes[..4].iter().all(|b| b.is_ascii_digit())
        && (bytes.len() == 4 || bytes[4] == b'.')
        && bytes.iter().all(|b| b.is_ascii_digit() || *b == b'.')
        && !token.ends_with('.')
}

pub fn parse_online_title(title: &str) -> Option<(String, String)> {
    let title = title.trim();
    let vendor = detect_vendor(title)?;

    match vendor {
        AppVendor::Adobe => {
            let adobe_start = title.find("Adobe")?;
            let title = &title[adobe_start..];

            if let Some(version_start) = title.find("(v") {
                let version_end = title[version_start + 2..]
                    .find(')')
                    .map(|end| version_start + 2 + end)
                    .unwrap_or(title.len());
                let version = title[version_start + 2..version_end].trim().to_owned();
                let name = title[..version_start].trim().to_owned();
                return Some((name, version));
            }

            for token in title.split_whitespace() {
                if token.len() > 1
                    && token.starts_with('v')
                    && token[1..]
                        .chars()
                        .next()
                        .is_some_and(|first| first.is_ascii_digit())
                {
                    let version = token[1..]
                        .trim_matches(|c: char| !c.is_ascii_digit() && c != '.')
                        .to_owned();
                    // `token` is a sub-slice of `title`, so its offset is the pointer difference.
                    let name_end = token.as_ptr() as usize - title.as_ptr() as usize;
                    let name = title[..name_end].trim().to_owned();
                    return Some((name, version));
                }
            }

            None
        }
        AppVendor::Autodesk => {
            if let Some(version_start) = title.find("(v") {
                let version_end = title[version_start + 2..]
                    .find(')')
                    .map(|end| version_start + 2 + end)
                    .unwrap_or(title.len());
                let version = title[version_start + 2..version_end].trim().to_owned();
                let name = title[..version_start].trim().to_owned();
                return Some((name, version));
            }

            if let Some((start, token)) = find_year_version_token(title) {
                let name = title[..start].trim().to_owned();
                let version = token.to_owned();
                return Some((name, version));
            }

            None
        }
    }
}

pub fn resolve_local_version(vendor: AppVendor, display_name: &str, display_version: &str) -> String {
    match vendor {
        AppVendor::Adobe => display_version.to_owned(),
        AppVendor::Autodesk => {
            let trimmed = display_version.trim();
            if is_year_version_token(trimmed) {
                return trimmed.to_owned();
            }
            if let Some((_, token)) = find_year_version_token(display_name) {
                return token.to_owned();
            }
            trimmed.to_owned()
        }
    }
}

pub fn is_version_word(word: &str) -> bool {
    let trimmed = word.trim_start_matches('v');
    if trimmed.is_empty() {
        return false;
    }
    trimmed.chars().next().is_some_and(|c| c.is_ascii_digit())
        && trimmed.chars().all(|c| c.is_ascii_digit() || c == '.')
}

pub fn normalize_local_app_name(display_name: &str) -> String {
    let words: Vec<&str> = display_name.split_whitespace().collect();
    let version_word_index = words
        .iter()
        .position(|word| is_version_word(word))
        .unwrap_or(words.len());
    let mut name = words[..version_word_index].join(" ");
    if let Some(parenthetical_start) = name.find(" (") {
        name.truncate(parenthetical_start);
    }
    let mut name = name.trim().to_owned();
    if name.contains("Inventor Professional") {
        name = name.replace("Inventor Professional", "Inventor Pro");
    }
    if !name.starts_with("Autodesk") {
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("autocad")
            || lower.starts_with("revit")
            || lower.starts_with("3ds max")
            || lower.starts_with("maya")
            || lower.starts_with("inventor")
            || lower.starts_with("civil 3d")
            || lower.starts_with("navisworks")
        {
            name = format!("Autodesk {name}");
        }
    }
    name
}

fn build_client(source: Source, pinned_ip: Option<std::net::IpAddr>) -> Result<Client, String> {
    let mut builder = Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT);
    if let Some(ip) = pinned_ip {
        // Port 0 means "default port for the scheme" (80 for http).
        builder = builder.resolve(source.host(), std::net::SocketAddr::new(ip, 0));
    }
    builder
        .build()
        .map_err(|error| format!("Failed creating HTTP client: {error}"))
}

/// Fetches the live tracker data. System DNS first (with retries); for sources that use
/// it, a failure falls back to resolving the host over DNS-over-HTTPS and connecting to
/// the resolved IP directly. A cookie source without a cookie fails without any request.
fn find_online_programs(
    source: Source,
    cookie: Option<&str>,
) -> Result<Vec<OnlineFoundApp>, net::FetchError> {
    let cookie = if source.needs_cookie() { cookie } else { None };
    if source.needs_cookie() && cookie.is_none() {
        return Err(net::FetchError::AuthExpired);
    }

    let first_error = match build_client(source, None)
        .map_err(net::FetchError::Failed)
        .and_then(|client| scrape_tracker(&client, source, cookie, MAX_RETRIES))
    {
        Ok(apps) => return Ok(apps),
        Err(error) => error,
    };
    if first_error == net::FetchError::AuthExpired || !source.uses_doh() {
        return Err(first_error);
    }
    println!("Direct fetch failed ({first_error}); trying DNS-over-HTTPS");

    let addresses = net::resolve_via_doh(source.host()).map_err(|doh_error| {
        net::FetchError::Failed(format!(
            "{first_error} (DNS-over-HTTPS fallback failed: {doh_error})"
        ))
    })?;

    let mut last_error = String::new();
    for ip in addresses.into_iter().take(2) {
        match build_client(source, Some(ip))
            .map_err(net::FetchError::Failed)
            .and_then(|client| scrape_tracker(&client, source, cookie, 0))
        {
            Ok(apps) => return Ok(apps),
            Err(error) => last_error = error.to_string(),
        }
    }
    Err(net::FetchError::Failed(format!(
        "{first_error} (fetch via DNS-over-HTTPS addresses failed: {last_error})"
    )))
}

/// Worker-thread entry point: fetch, and keep the source's cache fresh on success.
fn fetch_and_cache(source: Source) -> Result<Vec<OnlineFoundApp>, net::FetchError> {
    coordinator::for_source(source).run(
        || cookie::with_login(source, |cookie| find_online_programs(source, cookie)),
        |apps| net::save_cache(source, apps),
    )
}

/// Forgets earlier matches and compares again, so a replaced online list cannot leave a
/// stale "newest version" behind.
fn rematch(installed_apps: &mut [LocalFoundApp], online_apps: &[OnlineFoundApp]) {
    for local_app in installed_apps.iter_mut() {
        local_app.newest_online = None;
        local_app.listed_online = false;
    }
    compare_versions(installed_apps, online_apps);
}

static ROW_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("tr.hl-tr").expect("valid CSS selector"));
static TITLE_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("a.tLink").expect("valid CSS selector"));
static MAGNET_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(r#"a[href^="magnet:?"]"#).expect("valid CSS selector"));
static NUMBER_SELECTOR: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("u").expect("valid CSS selector"));

/// Extracts the Adobe/Autodesk entries from one listing page. rutracker.ru and
/// uztracker.me both use TorrentPier markup.
/// None means no recognizable listing. A valid page can have zero matching apps.
fn parse_tracker_page(html: &str) -> Option<Vec<OnlineFoundApp>> {
    let mut recognized = false;
    let mut missing_links = false;
    let mut online_apps = Vec::new();
    let document = Html::parse_document(html);
    for row in document.select(&ROW_SELECTOR) {
        let Some(title) = row.select(&TITLE_SELECTOR).next() else {
            continue;
        };

        let title_text = title
            .text()
            .collect::<Vec<_>>()
            .join(" ")
            .replace('\u{a0}', " ");
        let title_text = title_text.split_whitespace().collect::<Vec<_>>().join(" ");
        if title_text.is_empty() {
            continue;
        }
        recognized = true;
        let Some(vendor) = detect_vendor(&title_text) else {
            continue;
        };

        let Some((name, version)) = parse_online_title(&title_text) else {
            continue;
        };
        let Some(magnet) = row
            .select(&MAGNET_SELECTOR)
            .next()
            .and_then(|element| element.value().attr("href"))
        else {
            missing_links = true;
            continue;
        };

        let posted_at = row
            .select(&NUMBER_SELECTOR)
            .last()
            .and_then(|el| el.text().collect::<String>().trim().parse::<u64>().ok())
            .unwrap_or(0);
        online_apps.push(OnlineFoundApp {
            vendor,
            name,
            magnet: magnet.to_owned(),
            version,
            posted_at,
        });
    }
    (recognized && (!missing_links || !online_apps.is_empty())).then_some(online_apps)
}

// ponytail: scrapes first 3 tracker pages (150 items); upgrade to dynamic pagination if needed
const PAGE_OFFSETS: [u32; 3] = [0, 50, 100];

/// Collects every listing page. One failed page fails the whole scrape, so a partial
/// list can never replace a complete cache.
fn scrape_pages(
    mut fetch_page: impl FnMut(u32) -> Result<String, net::FetchError>,
) -> Result<Vec<OnlineFoundApp>, net::FetchError> {
    let mut online_apps = Vec::new();
    for (index, offset) in PAGE_OFFSETS.into_iter().enumerate() {
        let html = fetch_page(offset).map_err(|error| match error {
            net::FetchError::AuthExpired => net::FetchError::AuthExpired,
            net::FetchError::Failed(message) => net::FetchError::Failed(format!(
                "Failed downloading tracker page {}: {message}",
                index + 1
            )),
        })?;
        let page = parse_tracker_page(&html).ok_or_else(|| net::FetchError::Failed(
            format!("Unrecognized tracker page {}. Keeping the previous list.", index + 1)
        ))?;
        online_apps.extend(page);
    }
    if online_apps.is_empty() {
        return Err(net::FetchError::Failed(
            "The tracker page loaded, but no Adobe or Autodesk magnet entries were found.".to_owned(),
        ));
    }

    sort_and_dedup_online_apps(&mut online_apps);
    Ok(online_apps)
}

fn scrape_tracker(
    client: &Client,
    source: Source,
    cookie: Option<&str>,
    max_retries: u32,
) -> Result<Vec<OnlineFoundApp>, net::FetchError> {
    println!("Looking for online apps");
    scrape_pages(|offset| {
        net::fetch_text(client, &source.page_url(offset), cookie, max_retries, RETRY_BASE_DELAY)
    })
}

pub fn sort_and_dedup_online_apps(online_apps: &mut Vec<OnlineFoundApp>) {
    online_apps.sort_by(|left, right| {
        right
            .posted_at
            .cmp(&left.posted_at)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| {
                Version::from(&right.version)
                    .partial_cmp(&Version::from(&left.version))
                    .unwrap_or_else(|| right.version.cmp(&left.version))
            })
    });
    let mut seen = std::collections::HashSet::new();
    online_apps.retain(|app| seen.insert((app.name.clone(), app.version.clone())));
}

#[cfg(target_os = "windows")]
fn find_local_programs(adobe_path: Option<&Path>, autodesk_path: Option<&Path>) -> Vec<LocalFoundApp> {
    let mut apps = Vec::new();

    for root in uninstall_roots() {
        collect_local_programs_from_registry(&root, adobe_path, autodesk_path, &mut apps);
    }

    dedup_local_apps(&mut apps);
    apply_upi2_versions(&mut apps, &read_upi2_entries());
    apps
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn dedup_local_apps(apps: &mut Vec<LocalFoundApp>) {
    apps.sort_by(|left, right| left.name.cmp(&right.name));
    apps.dedup_by(|left, right| left.name == right.name && left.version == right.version);
}

#[cfg(not(target_os = "windows"))]
fn find_local_programs(_adobe_path: Option<&Path>, _autodesk_path: Option<&Path>) -> Vec<LocalFoundApp> {
    Vec::new()
}

#[cfg(target_os = "windows")]
fn uninstall_roots() -> Vec<RegKey> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let uninstall_key = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

    [
        hklm.open_subkey_with_flags(uninstall_key, KEY_READ | KEY_WOW64_64KEY),
        hklm.open_subkey_with_flags(uninstall_key, KEY_READ | KEY_WOW64_32KEY),
        hkcu.open_subkey_with_flags(uninstall_key, KEY_READ | KEY_WOW64_64KEY),
        hkcu.open_subkey_with_flags(uninstall_key, KEY_READ | KEY_WOW64_32KEY),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(target_os = "windows")]
fn collect_local_programs_from_registry(
    uninstall_root: &RegKey,
    adobe_path: Option<&Path>,
    autodesk_path: Option<&Path>,
    apps: &mut Vec<LocalFoundApp>,
) {
    for subkey_name in uninstall_root.enum_keys().flatten() {
        let Ok(app_key) = uninstall_root.open_subkey_with_flags(subkey_name, KEY_READ) else {
            continue;
        };

        let Ok(display_name): Result<String, _> = app_key.get_value("DisplayName") else {
            continue;
        };
        let raw_version: String = app_key.get_value("DisplayVersion").unwrap_or_default();
        let Some(app) = local_app_from_registry(&display_name, &raw_version) else {
            continue;
        };
        let vendor = app.vendor;

        let target_folder = match vendor {
            AppVendor::Adobe => adobe_path,
            AppVendor::Autodesk => autodesk_path,
        };

        if let Ok(install_location) = app_key.get_value::<String, _>("InstallLocation") {
            let install_path = PathBuf::from(&install_location);
            if !install_path.as_os_str().is_empty()
                && let Some(folder) = target_folder
                && !is_path_inside(&install_path, folder)
            {
                continue;
            }
        }

        println!(
            "App: [{:?}] {}, Version: {}",
            app.vendor, app.name, app.version
        );
        apps.push(app);
    }
}

/// Turns one Uninstall registry entry (DisplayName + DisplayVersion) into a
/// tracked app, or `None` when it is not a tracked product.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn local_app_from_registry(display_name: &str, display_version: &str) -> Option<LocalFoundApp> {
    if is_ignored_helper_component(display_name) {
        return None;
    }
    let vendor = detect_vendor(display_name)?;
    Some(LocalFoundApp {
        vendor,
        version: resolve_local_version(vendor, display_name, display_version),
        name: normalize_local_app_name(display_name),
        newest_online: None,
        listed_online: false,
    })
}

#[cfg(target_os = "windows")]
fn is_path_inside(path: &Path, parent: &Path) -> bool {
    let Ok(path) = path.canonicalize() else {
        return false;
    };
    let Ok(parent) = parent.canonicalize() else {
        return false;
    };
    path.starts_with(parent)
}

/// One product record from `HKLM\SOFTWARE\Autodesk\UPI2\*` (ODIS installer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upi2Entry {
    pub product_name: String,
    pub release: String,
    pub product_line: String,
    pub build_number: String,
    pub product_code: String,
}

const UPI2_PRODUCTS: &[&str] = &[
    "AutoCAD",
    "3ds Max",
    "Revit",
    "Maya",
    "Inventor",
    "Navisworks",
    "Civil 3D",
];

/// True for main products such as "AutoCAD 2027" / "Autodesk 3ds Max 2027";
/// false for add-ons ("... VBA Enabler", language packs, ...).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn is_main_product_name(product_name: &str) -> bool {
    let name = product_name.trim();
    let name = name.strip_prefix("Autodesk ").unwrap_or(name);
    UPI2_PRODUCTS.iter().any(|product| {
        name.strip_prefix(product)
            .and_then(|rest| rest.strip_prefix(' '))
            .is_some_and(|year| year.len() == 4 && year.starts_with("20") && year.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Commercial version incl. update level, e.g. "2027.1.1" or "2027.2".
///
/// AutoCAD family (`ACD`) encodes the update in the 4th group of the ProductCode
/// GUID ("0102" -> update 1, hotfix 02 - 1 = 1); other products carry it in the
/// 2nd and 3rd numbers of BuildNumber.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn upi2_commercial_version(entry: &Upi2Entry) -> String {
    let release = entry.release.as_str();
    if entry.product_line.eq_ignore_ascii_case("ACD") {
        let code = entry.product_code.trim_matches(|c| c == '{' || c == '}');
        let group = code.split('-').nth(3).unwrap_or("");
        if group.len() == 4 && group.bytes().all(|b| b.is_ascii_digit()) {
            let major: u32 = group[..2].parse().unwrap_or(0);
            let minor: u32 = group[2..].parse().unwrap_or(0);
            if major > 0 && minor > 1 {
                return format!("{release}.{major}.{}", minor - 1);
            }
            if major > 0 {
                return format!("{release}.{major}");
            }
        }
        return release.to_owned();
    }

    let mut parts = entry.build_number.split('.');
    let minor: u32 = parts.nth(1).and_then(|p| p.parse().ok()).unwrap_or(0);
    let patch: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    if minor > 0 && patch > 0 {
        format!("{release}.{minor}.{patch}")
    } else if minor > 0 {
        format!("{release}.{minor}")
    } else {
        release.to_owned()
    }
}

fn build_number_key(build_number: &str) -> Vec<u64> {
    build_number
        .split('.')
        .map(|part| part.trim().parse().unwrap_or(0))
        .collect()
}

/// Keeps one entry per (product line, release, name): the one with the highest
/// numeric BuildNumber (so 26.0.156.0 beats 26.0.60.0).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn latest_upi2_entries(entries: Vec<Upi2Entry>) -> Vec<Upi2Entry> {
    let mut latest: Vec<Upi2Entry> = Vec::new();
    for entry in entries {
        let existing = latest.iter_mut().find(|kept| {
            kept.product_line == entry.product_line
                && kept.release == entry.release
                && kept.product_name == entry.product_name
        });
        match existing {
            Some(kept) => {
                if build_number_key(&entry.build_number) > build_number_key(&kept.build_number) {
                    *kept = entry;
                }
            }
            None => latest.push(entry),
        }
    }
    latest
}

/// Replaces the bare year version of tracked Autodesk apps with the commercial
/// version from UPI2 when a matching entry exists.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn apply_upi2_versions(apps: &mut [LocalFoundApp], entries: &[Upi2Entry]) {
    for app in apps.iter_mut().filter(|app| app.vendor == AppVendor::Autodesk) {
        let matching = entries.iter().find(|entry| {
            app.version == entry.release
                && normalize_local_app_name(&entry.product_name).eq_ignore_ascii_case(&app.name)
        });
        if let Some(entry) = matching {
            app.version = upi2_commercial_version(entry);
        }
    }
}

#[cfg(target_os = "windows")]
fn read_upi2_entries() -> Vec<Upi2Entry> {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    // Always the 64-bit view: a 32-bit build would otherwise be redirected to WOW6432Node.
    let Ok(upi2) = hklm.open_subkey_with_flags(r"SOFTWARE\Autodesk\UPI2", KEY_READ | KEY_WOW64_64KEY) else {
        return Vec::new();
    };

    let mut entries = Vec::new();
    for subkey_name in upi2.enum_keys().flatten() {
        let Ok(key) = upi2.open_subkey_with_flags(subkey_name, KEY_READ) else {
            continue;
        };
        let read = |name: &str| key.get_value::<String, _>(name).unwrap_or_default();
        let entry = Upi2Entry {
            product_name: read("ProductName"),
            release: read("RELEASE"),
            product_line: read("PRODUCTLINE"),
            build_number: read("BuildNumber"),
            product_code: read("ProductCode"),
        };
        let release_is_year = entry.release.len() == 4
            && entry.release.starts_with("20")
            && entry.release.bytes().all(|b| b.is_ascii_digit());
        if release_is_year && is_main_product_name(&entry.product_name) {
            entries.push(entry);
        }
    }
    latest_upi2_entries(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parses_adobe_title_with_parens() {
        let (name, ver) = parse_online_title("Adobe Photoshop 2026 (v27.11) Multilingual").unwrap();
        assert_eq!(name, "Adobe Photoshop 2026");
        assert_eq!(ver, "27.11");
    }

    #[test]
    fn test_parses_adobe_title_without_parens() {
        let (name, ver) = parse_online_title("Adobe Lightroom Classic v15.6 Multilingual").unwrap();
        assert_eq!(name, "Adobe Lightroom Classic");
        assert_eq!(ver, "15.6");
    }

    #[test]
    fn test_parses_autodesk_title_with_dot_update() {
        let (name, ver) = parse_online_title("Autodesk AutoCAD 2027.1 RUS-ENG").unwrap();
        assert_eq!(name, "Autodesk AutoCAD");
        assert_eq!(ver, "2027.1");
    }

    #[test]
    fn test_parses_autodesk_title_base_year() {
        let (name, ver) = parse_online_title("Autodesk AutoCAD LT 2027 RUS-ENG").unwrap();
        assert_eq!(name, "Autodesk AutoCAD LT");
        assert_eq!(ver, "2027");
    }

    #[test]
    fn test_parses_autodesk_title_multilingual() {
        let (name, ver) = parse_online_title("Autodesk Revit 2027.3 Multilingual").unwrap();
        assert_eq!(name, "Autodesk Revit");
        assert_eq!(ver, "2027.3");
    }

    #[test]
    fn test_parses_autodesk_addon_title() {
        let (name, ver) = parse_online_title("Map 3D (.0.1) Addon for Autodesk AutoCAD 2027 RUS-ENG").unwrap();
        assert_eq!(name, "Map 3D (.0.1) Addon for Autodesk AutoCAD");
        assert_eq!(ver, "2027");
    }

    #[test]
    fn test_ignores_non_target_title() {
        assert!(parse_online_title("Windows 11 (v26H2) RUS-ENG -16in1- HWID-act (AIO)").is_none());
    }

    #[test]
    fn test_normalizes_autodesk_local_app_name() {
        assert_eq!(normalize_local_app_name("Autodesk AutoCAD 2024 - English"), "Autodesk AutoCAD");
        assert_eq!(normalize_local_app_name("AutoCAD 2024 - English"), "Autodesk AutoCAD");
        assert_eq!(normalize_local_app_name("Autodesk Inventor Professional 2024"), "Autodesk Inventor Pro");
        assert_eq!(normalize_local_app_name("Autodesk Revit 2025"), "Autodesk Revit");
        assert_eq!(normalize_local_app_name("Autodesk 3ds Max 2024"), "Autodesk 3ds Max");
    }

    #[test]
    fn test_is_ignored_helper_component() {
        assert!(is_ignored_helper_component("Autodesk Genuine Service"));
        assert!(is_ignored_helper_component("Autodesk Identity Manager"));
        assert!(is_ignored_helper_component("Autodesk Material Library 2024"));
        assert!(is_ignored_helper_component("Autodesk AutoCAD 2024 Language Pack - English"));
        assert!(is_ignored_helper_component("Adobe Genuine Service"));
        assert!(!is_ignored_helper_component("Autodesk AutoCAD 2024"));
        assert!(!is_ignored_helper_component("Adobe Photoshop 2024"));
    }

    #[test]
    fn test_tray_icon_decodes_from_bundled_ico() {
        let (rgba, width, height) = tray_icon_pixels().expect("bundled icon.ico must decode");
        assert_eq!((width, height), (TRAY_ICON_SIZE, TRAY_ICON_SIZE));
        assert_eq!(rgba.len(), (width * height * 4) as usize);
        // The old fallback was a flat white square with a red X; a real icon has
        // many more distinct colours than that.
        let distinct: std::collections::HashSet<[u8; 4]> =
            rgba.as_chunks::<4>().0.iter().map(|p| [p[0], p[1], p[2], p[3]]).collect();
        assert!(distinct.len() > 8, "icon looks like a flat placeholder");
        assert!(Icon::from_rgba(rgba, width, height).is_ok());
    }

    fn upi2(name: &str, release: &str, line: &str, build: &str, code: &str) -> Upi2Entry {
        Upi2Entry {
            product_name: name.to_owned(),
            release: release.to_owned(),
            product_line: line.to_owned(),
            build_number: build.to_owned(),
            product_code: code.to_owned(),
        }
    }

    const ACAD_BASE: &str = "{28B89EEF-A101-0000-0000-CF3F3A09B77D}";
    const ACAD_U1: &str = "{28B89EEF-A101-0000-0101-CF3F3A09B77D}";
    const ACAD_U1_1: &str = "{28B89EEF-A101-0000-0102-CF3F3A09B77D}";
    const MAX_CODE: &str = "{870B12F5-27A4-4B8A-93F1-935F81CEB6EF}";

    #[test]
    fn test_is_main_product_name() {
        assert!(is_main_product_name("AutoCAD 2027"));
        assert!(is_main_product_name("Autodesk 3ds Max 2027"));
        assert!(is_main_product_name("Autodesk Civil 3D 2026"));
        assert!(!is_main_product_name("AutoCAD 2027 VBA Enabler"));
        assert!(!is_main_product_name("Autodesk Material Library 2027"));
        assert!(!is_main_product_name("AutoCAD 27"));
    }

    #[test]
    fn test_autocad_commercial_version_from_product_code() {
        let v = |code: &str| upi2_commercial_version(&upi2("AutoCAD 2027", "2027", "ACD", "26.0.156.0", code));
        assert_eq!(v(ACAD_BASE), "2027");
        assert_eq!(v("{28B89EEF-A101-0000-0001-CF3F3A09B77D}"), "2027");
        assert_eq!(v(ACAD_U1), "2027.1");
        assert_eq!(v(ACAD_U1_1), "2027.1.1");
    }

    #[test]
    fn test_autocad_ignores_malformed_product_code() {
        let entry = upi2("AutoCAD 2027", "2027", "ACD", "26.0.60.0", "not-a-guid");
        assert_eq!(upi2_commercial_version(&entry), "2027");
    }

    #[test]
    fn test_3dsmax_commercial_version_from_build_number() {
        let v = |build: &str| upi2_commercial_version(&upi2("Autodesk 3ds Max 2027", "2027", "3DSMAX", build, MAX_CODE));
        assert_eq!(v("29.0.0.20000"), "2027");
        assert_eq!(v("29.2.0.20588"), "2027.2");
        assert_eq!(v("29.2.1.20700"), "2027.2.1");
    }

    #[test]
    fn test_latest_upi2_entry_compares_build_numbers_numerically() {
        let old = upi2("AutoCAD 2027", "2027", "ACD", "26.0.60.0", ACAD_BASE);
        let new = upi2("AutoCAD 2027", "2027", "ACD", "26.0.156.0", ACAD_U1_1);
        let max = upi2("Autodesk 3ds Max 2027", "2027", "3DSMAX", "29.2.0.20588", MAX_CODE);
        let mut kept = latest_upi2_entries(vec![new.clone(), old, max.clone()]);
        kept.sort_by(|a, b| a.product_name.cmp(&b.product_name));
        assert_eq!(kept, vec![new, max]);
    }

    fn local(vendor: AppVendor, name: &str, version: &str) -> LocalFoundApp {
        LocalFoundApp {
            vendor,
            version: version.to_owned(),
            name: name.to_owned(),
            newest_online: None,
            listed_online: false,
        }
    }

    #[test]
    fn test_apply_upi2_versions_sets_commercial_versions() {
        let entries = vec![
            upi2("AutoCAD 2027", "2027", "ACD", "26.0.156.0", ACAD_U1_1),
            upi2("Autodesk 3ds Max 2027", "2027", "3DSMAX", "29.2.0.20588", MAX_CODE),
        ];
        let mut apps = vec![
            local(AppVendor::Autodesk, "Autodesk AutoCAD", "2027"),
            local(AppVendor::Autodesk, "Autodesk 3ds Max", "2027"),
            local(AppVendor::Autodesk, "Autodesk Maya", "2027"),
            local(AppVendor::Adobe, "Adobe Photoshop", "25.5.0"),
        ];
        apply_upi2_versions(&mut apps, &entries);
        let versions: Vec<&str> = apps.iter().map(|a| a.version.as_str()).collect();
        assert_eq!(versions, ["2027.1.1", "2027.2", "2027", "25.5.0"]);
    }

    #[test]
    fn test_upi2_version_is_not_flagged_outdated_against_same_online_release() {
        let entries = vec![upi2("Autodesk 3ds Max 2027", "2027", "3DSMAX", "29.2.0.20588", MAX_CODE)];
        let mut apps = vec![local(AppVendor::Autodesk, "Autodesk 3ds Max", "2027")];
        apply_upi2_versions(&mut apps, &entries);
        let online = vec![OnlineFoundApp {
            vendor: AppVendor::Autodesk,
            version: "2027.2".to_owned(),
            name: "Autodesk 3ds Max".to_owned(),
            magnet: "magnet:?xt=urn:btih:test".to_owned(),
            posted_at: 1,
        }];
        compare_versions(&mut apps, &online);
        assert!(apps[0].newest_online.is_none());
    }

    #[test]
    fn test_real_autodesk_registry_yields_only_products() {
        // Uninstall entries captured from a real machine with AutoCAD 2027 and 3ds Max 2027.
        let entries = [
            ("AutoCAD 2027 - English", "26.0.60.0"),
            ("AutoCAD 2027 VBA Enabler", "26.0.60.0"),
            ("AutoCAD Open in Desktop", "1.0.30.0"),
            ("Autodesk 3ds Max 2027", "29.2.0.20588"),
            ("Autodesk 3ds Max 2027", "29.2.0.20588"),
            ("Autodesk Advanced Modeling Tools for 3ds Max 2027", "1.14.0.23"),
            ("Autodesk App Manager", "3.7.0"),
            ("Autodesk AutoCAD 2027 - English", "26.0.60.0"),
            ("Autodesk AutoCAD MCP Server", "26.0.460.2523"),
            ("Autodesk CER", "7.2.5.982"),
            ("Autodesk Genuine Service", "7.7.1.42"),
            ("Autodesk Interoperability Engine Manager", "1.4.0.10"),
            ("Autodesk Network License Manager", "11.19.9.0"),
            ("Autodesk USD for 3ds Max 2027", "0.16.2.25"),
        ];
        let mut apps: Vec<LocalFoundApp> = entries
            .iter()
            .filter_map(|(name, version)| local_app_from_registry(name, version))
            .collect();
        dedup_local_apps(&mut apps);
        let rows: Vec<(String, String)> = apps
            .iter()
            .map(|app| (app.name.clone(), app.version.clone()))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("Autodesk 3ds Max".to_owned(), "2027".to_owned()),
                ("Autodesk AutoCAD".to_owned(), "2027".to_owned()),
            ]
        );
    }

    #[test]
    fn test_resolve_local_version() {
        assert_eq!(resolve_local_version(AppVendor::Adobe, "Adobe Photoshop 2024", "25.5.0"), "25.5.0");
        assert_eq!(resolve_local_version(AppVendor::Autodesk, "Autodesk AutoCAD 2024 - English", "24.3.61.0"), "2024");
        assert_eq!(resolve_local_version(AppVendor::Autodesk, "Autodesk AutoCAD 2024.1 Update", "24.3.155.0"), "2024.1");
        assert_eq!(resolve_local_version(AppVendor::Autodesk, "Autodesk Maya 2024", "2024.2.0"), "2024.2.0");
    }

    #[test]
    fn test_compare_versions_autodesk_isolation() {
        let mut local_apps = vec![
            LocalFoundApp {
                vendor: AppVendor::Autodesk,
                name: "Autodesk AutoCAD".to_string(),
                version: "2024".to_string(),
                newest_online: None,
                listed_online: false,
            },
        ];

        let online_apps = vec![
            OnlineFoundApp {
                vendor: AppVendor::Autodesk,
                name: "Autodesk AutoCAD LT".to_string(),
                version: "2027.2".to_string(),
                magnet: "magnet:?lt".to_string(),
                posted_at: 100,
            },
            OnlineFoundApp {
                vendor: AppVendor::Autodesk,
                name: "Autodesk AutoCAD".to_string(),
                version: "2027.1".to_string(),
                magnet: "magnet:?acad".to_string(),
                posted_at: 200,
            },
        ];

        compare_versions(&mut local_apps, &online_apps);
        assert_eq!(local_apps[0].newest_online.as_ref().unwrap().version, "2027.1");
        assert_eq!(local_apps[0].newest_online.as_ref().unwrap().magnet, "magnet:?acad");
    }

    #[test]
    fn test_rematch_clears_matches_left_by_a_replaced_list() {
        let mut apps = vec![local(AppVendor::Autodesk, "Autodesk AutoCAD", "2027")];
        let newer = OnlineFoundApp {
            vendor: AppVendor::Autodesk,
            version: "2027.1".to_owned(),
            name: "Autodesk AutoCAD".to_owned(),
            magnet: "magnet:?acad".to_owned(),
            posted_at: 1,
        };
        rematch(&mut apps, std::slice::from_ref(&newer));
        assert!(apps[0].newest_online.is_some());

        // The list is replaced by one without that update: the old match must go away.
        rematch(&mut apps, &[]);
        assert!(apps[0].newest_online.is_none());
    }

    #[test]
    fn test_sorts_online_apps_newest_posted_first() {
        let mut apps = vec![
            OnlineFoundApp {
                vendor: AppVendor::Adobe,
                name: "Adobe Acrobat 2026".to_string(),
                version: "26.3.22075".to_string(),
                magnet: "magnet:?1".to_string(),
                posted_at: 1793783522,
            },
            OnlineFoundApp {
                vendor: AppVendor::Autodesk,
                name: "Autodesk Inventor Pro".to_string(),
                version: "2027.2".to_string(),
                magnet: "magnet:?2".to_string(),
                posted_at: 1793862643,
            },
            OnlineFoundApp {
                vendor: AppVendor::Autodesk,
                name: "Autodesk Revit".to_string(),
                version: "2027.3".to_string(),
                magnet: "magnet:?3".to_string(),
                posted_at: 1793800000,
            },
        ];

        sort_and_dedup_online_apps(&mut apps);

        assert_eq!(apps[0].name, "Autodesk Inventor Pro");
        assert_eq!(apps[1].name, "Autodesk Revit");
        assert_eq!(apps[2].name, "Adobe Acrobat 2026");
    }

    // Markup copied from uztracker.me (TorrentPier); the announce key is fake.
    const UZTRACKER_PAGE: &str = r#"<table>
<tr class="tCenter hl-tr" id="tor_74509">
<td class="row4 med tLeft"><a class="genmed tLink"  href="/threads/adobe-photoshop-2026-v27-11-1-multilingual.74509"><b>Adobe Photoshop 2026 (v27.11.1) Multilingual</b></a></td>
<td class="row1"><span title="Модератор Софта" class="colorMod">m0nkrus</span></td>
<td class="row4 small nowrap"><u>6093313775</u>
<a class="small tr-dl" title="Download" href="/dl/74509">5.7&nbsp;GB</a> <a title="Magnet-link" href="magnet:?xt=urn:btih:2adb2170863b33859fb449cce2b48c293b59f79b&xl=6093313775&tr=https%3A%2F%2Fuztracker.me%2Fbt%2Fannounce.php%3Fuk%3DTESTKEY&dn=Adobe+Photoshop+2026+%28v27.11.1%29+Multilingual"><img src="/assets/images/magnet.png" /></a></td>
<td class="row4 small nowrap" title="Added"><u>1796360889</u><p>Yesterday 12:08</p></td>
</tr>
<tr class="tCenter hl-tr" id="tor_74663">
<td class="row4 med tLeft"><a class="genmed tLink"  href="/threads/autodesk-autocad-2027-1-1-rus-eng.74663"><b>Autodesk AutoCAD 2027.1.1 RUS-ENG</b></a></td>
<td class="row4 small nowrap"><u>3000000000</u>
<a title="Magnet-link" href="magnet:?xt=urn:btih:1111111111111111111111111111111111111111&dn=AutoCAD"></a></td>
<td class="row4 small nowrap" title="Added"><u>1796000000</u></td>
</tr>
<tr class="tCenter hl-tr" id="tor_74369">
<td class="row4 med tLeft"><a class="genmed tLink"  href="/threads/windows-11.74369"><b>Windows 11 (v26H2) RUS-ENG -16in1- HWID-act (AIO)</b></a></td>
<td class="row4 small nowrap"><u>5000000000</u>
<a title="Magnet-link" href="magnet:?xt=urn:btih:2222222222222222222222222222222222222222&dn=Win"></a></td>
<td class="row4 small nowrap" title="Added"><u>1795000000</u></td>
</tr>
</table>"#;

    #[test]
    fn test_parse_tracker_page_reads_uztracker_markup() {
        let apps = parse_tracker_page(UZTRACKER_PAGE).unwrap();
        assert_eq!(apps.len(), 2, "Windows row must be skipped");

        assert_eq!(apps[0].vendor, AppVendor::Adobe);
        assert_eq!(apps[0].name, "Adobe Photoshop 2026");
        assert_eq!(apps[0].version, "27.11.1");
        assert_eq!(apps[0].posted_at, 1796360889);
        assert!(apps[0].magnet.starts_with("magnet:?"));
        assert!(apps[0].magnet.contains("urn:btih:2adb2170863b33859fb449cce2b48c293b59f79b"));

        assert_eq!(apps[1].vendor, AppVendor::Autodesk);
        assert_eq!(apps[1].name, "Autodesk AutoCAD");
        assert_eq!(apps[1].version, "2027.1.1");
        assert_eq!(apps[1].posted_at, 1796000000);
    }

    #[test]
    fn test_parse_tracker_page_without_rows_is_unrecognized() {
        assert!(parse_tracker_page("<html><body>nothing here</body></html>").is_none());
        assert!(parse_tracker_page("").is_none());
    }

    #[test]
    fn test_cookie_source_without_a_cookie_asks_for_login_without_any_request() {
        assert!(matches!(
            find_online_programs(Source::UzTracker, None),
            Err(net::FetchError::AuthExpired)
        ));
    }

    #[test]
    #[ignore = "requires live network access to RuTracker and DoH"]
    fn test_live_doh_pinned_fetch() {
        let addresses = net::resolve_via_doh(Source::RuTracker.host()).expect("DoH should resolve rutracker.ru");
        assert!(!addresses.is_empty());
        let client = build_client(Source::RuTracker, Some(addresses[0])).expect("client");
        let apps = scrape_tracker(&client, Source::RuTracker, None, 0).expect("fetch via DoH-pinned IP");
        assert!(!apps.is_empty());
    }

    #[test]
    #[ignore = "requires live network access to RuTracker"]
    fn test_live_find_online_programs() {
        let apps = find_online_programs(Source::RuTracker, None).expect("should fetch online apps from RuTracker");
        assert!(!apps.is_empty());
        let has_adobe = apps.iter().any(|a| a.vendor == AppVendor::Adobe);
        let has_autodesk = apps.iter().any(|a| a.vendor == AppVendor::Autodesk);
        println!("Scraped {} total apps: {} Adobe, {} Autodesk",
            apps.len(),
            apps.iter().filter(|a| a.vendor == AppVendor::Adobe).count(),
            apps.iter().filter(|a| a.vendor == AppVendor::Autodesk).count()
        );
        assert!(has_adobe, "should contain Adobe apps");
        assert!(has_autodesk, "should contain Autodesk apps");
        assert!(apps.windows(2).all(|w| w[0].posted_at >= w[1].posted_at), "should be sorted newest posted first");
        for app in apps.iter().filter(|a| a.vendor == AppVendor::Autodesk).take(10) {
            println!("Autodesk top: [{}] {} {} (ts={})", app.posted_at, app.name, app.version, app.posted_at);
        }
    }

    #[test]
    #[ignore = "requires network access to uztracker.me and the UZTRACKER_COOKIE environment variable"]
    fn test_live_uztracker_with_cookie() {
        let raw = std::env::var("UZTRACKER_COOKIE").expect("set UZTRACKER_COOKIE to the cookie text");
        let cookie = cookie::extract_bb_data(&raw).expect("UZTRACKER_COOKIE has no bb_data value");
        let apps = find_online_programs(Source::UzTracker, Some(&cookie)).expect("should fetch from uztracker.me");
        assert!(apps.iter().any(|a| a.vendor == AppVendor::Adobe), "should contain Adobe apps");
        assert!(apps.iter().any(|a| a.vendor == AppVendor::Autodesk), "should contain Autodesk apps");
        assert!(apps.len() > 50, "expected entries from several pages, got {}", apps.len());
        assert!(apps.windows(2).all(|w| w[0].posted_at >= w[1].posted_at), "should be sorted newest posted first");
    }

    #[test]
    #[ignore = "requires network access to uztracker.me"]
    fn test_live_uztracker_with_a_bogus_cookie_is_auth_expired() {
        assert!(matches!(
            find_online_programs(Source::UzTracker, Some("invalidvalue")),
            Err(net::FetchError::AuthExpired)
        ));
    }

    #[test]
    fn scrape_pages_merges_all_pages_and_removes_duplicates() {
        let apps = scrape_pages(|_| Ok(UZTRACKER_PAGE.to_owned())).expect("pages");
        assert_eq!(apps.len(), 2);
    }

    #[test]
    fn scrape_pages_requests_every_page_offset_in_order() {
        let mut seen = Vec::new();
        scrape_pages(|offset| {
            seen.push(offset);
            Ok(UZTRACKER_PAGE.to_owned())
        })
        .expect("pages");
        assert_eq!(seen, vec![0, 50, 100]);
    }

    #[test]
    fn scrape_pages_fails_instead_of_returning_a_partial_list() {
        let result = scrape_pages(|offset| {
            if offset == 50 {
                Err(net::FetchError::Failed("timeout".to_owned()))
            } else {
                Ok(UZTRACKER_PAGE.to_owned())
            }
        });
        assert_eq!(
            result.unwrap_err(),
            net::FetchError::Failed("Failed downloading tracker page 2: timeout".to_owned())
        );
    }

    #[test]
    fn scrape_pages_reports_the_first_page_by_number() {
        let result = scrape_pages(|_| Err(net::FetchError::Failed("boom".to_owned())));
        assert_eq!(
            result.unwrap_err(),
            net::FetchError::Failed("Failed downloading tracker page 1: boom".to_owned())
        );
    }

    #[test]
    fn scrape_pages_passes_auth_expired_through_from_any_page() {
        let result = scrape_pages(|offset| {
            if offset == 100 { Err(net::FetchError::AuthExpired) } else { Ok(UZTRACKER_PAGE.to_owned()) }
        });
        assert_eq!(result.unwrap_err(), net::FetchError::AuthExpired);
    }

    #[test]
    fn scrape_pages_rejects_pages_without_any_entries() {
        let result = scrape_pages(|_| Ok(
            r#"<table><tr class="hl-tr"><td><a class="tLink">Linux</a></td></tr></table>"#.to_owned()
        ));
        assert!(matches!(
            result,
            Err(net::FetchError::Failed(ref message)) if message.contains("no Adobe or Autodesk")
        ));
    }

    #[test]
    fn the_window_only_hides_to_tray_when_a_tray_icon_exists() {
        assert!(should_hide_to_tray(true, true));
        assert!(!should_hide_to_tray(true, false));
        assert!(!should_hide_to_tray(false, true));
        assert!(!should_hide_to_tray(false, false));
    }

    #[test]
    fn tray_creation_is_retried_at_most_every_few_seconds() {
        let now = Instant::now();
        assert!(tray_retry_due(None, now));
        assert!(!tray_retry_due(Some(now + Duration::from_secs(5)), now));
        assert!(tray_retry_due(Some(now), now));
    }

    #[test]
    fn is_newer_compares_dotted_versions() {
        assert!(is_newer("25.6.0", "25.5.0"));
        assert!(is_newer("2027.1", "2027"));
        assert!(is_newer("2027.1.1", "2027.1"));
        assert!(!is_newer("25.5.0", "25.5.0"));
        assert!(!is_newer("25.4", "25.5.0"));
    }

    #[test]
    fn is_newer_never_flags_unknown_local_versions() {
        for local in ["", "   ", "abc", "unknown"] {
            assert!(!is_newer("25.5.0", local), "{local:?}");
        }
    }

    #[test]
    fn is_newer_ignores_unknown_online_versions() {
        assert!(!is_newer("", "25.5.0"));
        assert!(!is_newer("beta", "25.5.0"));
    }

    #[test]
    fn an_installed_app_with_an_empty_version_is_not_reported_outdated() {
        let mut apps = vec![local(AppVendor::Adobe, "Adobe Photoshop", "")];
        let online = vec![OnlineFoundApp {
            vendor: AppVendor::Adobe,
            version: "99.0".to_owned(),
            name: "Adobe Photoshop 2026".to_owned(),
            magnet: "magnet:?xt=urn:btih:ABC".to_owned(),
            posted_at: 1,
        }];
        compare_versions(&mut apps, &online);
        assert!(apps[0].newest_online.is_none());
    }

    #[test]
    fn adobe_names_must_match_exactly_after_dropping_the_year() {
        let online = |name: &str, version: &str| OnlineFoundApp {
            vendor: AppVendor::Adobe,
            version: version.to_owned(),
            name: name.to_owned(),
            magnet: format!("magnet:?{}", name.replace(' ', "+")),
            posted_at: 1,
        };
        let mut apps = vec![local(AppVendor::Adobe, "Adobe Photoshop", "25.5.0")];

        let other_products = vec![
            online("Adobe Photoshop Elements 2026", "99.0"),
            online("Adobe Photoshop Elements", "99.0"),
        ];
        compare_versions(&mut apps, &other_products);
        assert!(apps[0].newest_online.is_none());

        let same_product = vec![online("Adobe Photoshop 2026", "27.11")];
        compare_versions(&mut apps, &same_product);
        assert_eq!(apps[0].newest_online.as_ref().expect("match").version, "27.11");
    }

    #[test]
    fn a_matching_online_entry_marks_the_app_as_listed_even_when_it_is_not_newer() {
        let mut apps = vec![local(AppVendor::Autodesk, "Autodesk AutoCAD", "2027.1")];
        let online = vec![OnlineFoundApp {
            vendor: AppVendor::Autodesk,
            version: "2027.1".to_owned(),
            name: "Autodesk AutoCAD".to_owned(),
            magnet: "magnet:?acad".to_owned(),
            posted_at: 1,
        }];
        compare_versions(&mut apps, &online);
        assert!(apps[0].listed_online);
        assert!(apps[0].newest_online.is_none());
    }

    #[test]
    fn an_app_without_any_online_entry_is_not_listed() {
        let mut apps = vec![local(AppVendor::Adobe, "Adobe Illustrator", "29.0")];
        compare_versions(&mut apps, &[]);
        assert!(!apps[0].listed_online);
    }

    #[test]
    fn rematch_clears_the_listed_flag_of_a_replaced_list() {
        let mut apps = vec![local(AppVendor::Autodesk, "Autodesk AutoCAD", "2027")];
        let online = vec![OnlineFoundApp {
            vendor: AppVendor::Autodesk,
            version: "2027".to_owned(),
            name: "Autodesk AutoCAD".to_owned(),
            magnet: "magnet:?acad".to_owned(),
            posted_at: 1,
        }];
        rematch(&mut apps, &online);
        assert!(apps[0].listed_online);
        rematch(&mut apps, &[]);
        assert!(!apps[0].listed_online);
    }

    #[test]
    fn detect_vendor_matches_whole_words_only() {
        assert_eq!(detect_vendor("Adobe Photoshop 2026"), Some(AppVendor::Adobe));
        assert_eq!(detect_vendor("Autodesk Maya 2027"), Some(AppVendor::Autodesk));
        assert_eq!(detect_vendor("AutoCAD 2027 - English"), Some(AppVendor::Autodesk));
        assert_eq!(detect_vendor("Autodesk 3ds Max 2027"), Some(AppVendor::Autodesk));
        assert_eq!(detect_vendor("Autodesk Civil 3D 2026"), Some(AppVendor::Autodesk));
        assert_eq!(detect_vendor("Inventory Manager"), None);
        assert_eq!(detect_vendor("Mayan Calendar"), None);
        assert_eq!(detect_vendor("Revital Tools"), None);
        assert_eq!(detect_vendor("Windows 11 (v26H2) RUS-ENG"), None);
    }

    #[test]
    fn test_adobe_title_version_token_is_located_by_position() {
        let (name, ver) = parse_online_title("Adobe Dev2.0 Tool v2.0 Multilingual").unwrap();
        assert_eq!(name, "Adobe Dev2.0 Tool");
        assert_eq!(ver, "2.0");
    }

    #[test]
    fn tracker_selectors_are_valid() {
        for selector in [&ROW_SELECTOR, &TITLE_SELECTOR, &MAGNET_SELECTOR, &NUMBER_SELECTOR] {
            LazyLock::force(selector);
        }
    }

    #[test]
    fn cookie_status_text_tells_whether_a_cookie_is_saved() {
        assert_eq!(cookie_status_text(true), "A cookie is saved. Pasting a new one replaces it.");
        assert_eq!(cookie_status_text(false), "No personal cookie saved.");
    }
    #[test]
    fn rejects_unrecognized_page_but_allows_unrelated_products() {
        let collect = |middle: &str| scrape_pages(|offset| Ok(
            if offset == 50 { middle } else { UZTRACKER_PAGE }.to_owned()
        ));
        assert!(matches!(collect("<html>unavailable</html>"),
            Err(net::FetchError::Failed(message)) if message.contains("page 2")
        ));
        assert!(collect(&UZTRACKER_PAGE.replace("magnet:?", "broken:?")).is_err());
        assert!(collect(r#"<table><tr class="hl-tr"><td><a class="tLink">Linux</a></td></tr></table>"#).is_ok());
    }

}
