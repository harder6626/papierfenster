//! Papierfenster für Paperless – native Mac-App für Paperless-ngx.

mod admin;
mod autostart;
mod backend;
mod bulk;
mod chat;
mod config;
mod config_fields;
mod dashboard;
mod dates;
#[cfg(feature = "devtools")]
mod dev;
mod document;
mod documents;
mod fields;
mod filter;
mod form;
mod i18n;
mod images;
mod inbox;
mod login;
mod mac;
mod mail;
mod manage;
mod menu;
mod notify_user;
mod ocr;
mod offline;
mod pages;
mod pdf;
mod pdfedit;
mod people;
mod print;
mod quick;
mod session;
mod settings;
mod shell;
mod sidebar;
mod store;
mod theme;
mod uploads;
mod view;
mod workflows;

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Area, CentralPanel, Frame, Id, Margin, Order, Panel, ViewportCommand, vec2,
};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use paperless_api::Client;
use papierfenster_cache::Cache;
use serde_json::json;
use tokio::task::AbortHandle;

use backend::{Backend, Run};
use config::Config;
use i18n::{count, t, tf};
use images::Images;
use inbox::{Engine, Report, State, Target, Watched};
use login::Login;
use menu::{Command, Tray};
use quick::Finder;
use session::Session;
use shell::{Route, Side};
use sidebar::Sidebar;
use store::{Call, Store};
use theme::icon;
use view::{Cx, View, Window};

type Error = Box<dyn std::error::Error + Send + Sync>;

/// So viele Seiten bleiben für „Zurück“ und offene Dokumente im Speicher.
const KEEP: usize = 12;

struct Notice {
    text: String,
    since: Instant,
    /// Datei, die sich zeigen lässt.
    file: Option<PathBuf>,
}

pub struct App {
    pub config: Config,
    pub backend: Arc<Backend>,
    pub store: Store,
    pub images: Images,
    pub session: Arc<Session>,
    pub engine: Arc<Engine>,
    pub windows: Vec<Window>,
    /// Dokumente der zuletzt gezeigten Liste.
    pub neighbors: Arc<Vec<u64>>,
    window_count: u64,
    rx: mpsc::Receiver<Run>,
    login: Option<Login>,
    page: Route,
    view: Box<dyn View>,
    back: Vec<Route>,
    kept: Vec<(Route, Box<dyn View>)>,
    open: Vec<(u64, String)>,
    search: Finder,
    quick: Option<Finder>,
    notice: Option<Notice>,
    uploader: Option<AbortHandle>,
    menu: muda::Menu,
    tray: Option<Tray>,
    hotkeys: Option<GlobalHotKeyManager>,
    hotkey: Option<HotKey>,
    /// Nach dem ersten Bild verstecken, weil macOS die App selbst gestartet hat.
    start_hidden: bool,
    quitting: bool,
    #[cfg(feature = "devtools")]
    dev: dev::Script,
}

fn apply_theme(ctx: &egui::Context, dark: Option<bool>) {
    ctx.set_theme(match dark {
        Some(true) => egui::ThemePreference::Dark,
        Some(false) => egui::ThemePreference::Light,
        None => egui::ThemePreference::System,
    });
}

impl App {
    fn new(cc: &eframe::CreationContext, config: Config) -> Result<Self, Error> {
        mac::attach(cc, &cc.egui_ctx);
        theme::install(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx, config.dark);
        let cache = Arc::new(Cache::open(&config::data_dir().join("Speicher"))?);
        cache.set_limit(u64::from(config.cache_gb) * 1_000_000_000);
        let (backend, rx) = Backend::new(cc.egui_ctx.clone(), cache.clone());
        backend.start_maintenance();
        let (b, ctx) = (backend.clone(), cc.egui_ctx.clone());
        let engine = Engine::new(
            cache,
            Box::new(move |report| b.run(move |app| app.report(report))),
            Box::new(move || ctx.request_repaint()),
        );
        let menu = menu::install(&backend)?;
        mac::offer_services();
        mac::stay_awake_in_background();
        notify_user::install(&backend);
        let tray = Tray::new().map_err(|e| eprintln!("Menüleiste: {e}")).ok();
        let hotkeys = GlobalHotKeyManager::new().map_err(|e| eprintln!("Tastenkürzel: {e}")).ok();
        let b = backend.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state() == HotKeyState::Pressed {
                b.run(App::toggle_quick);
            }
        }));
        let mut app = Self {
            store: Store::new(backend.clone()),
            images: Images::new(backend.clone()),
            session: Arc::default(),
            engine,
            windows: Vec::new(),
            neighbors: Arc::default(),
            window_count: 0,
            rx,
            login: None,
            page: Route::Dashboard,
            view: build(&Route::Dashboard),
            back: Vec::new(),
            kept: Vec::new(),
            open: Vec::new(),
            search: Finder::default(),
            quick: None,
            notice: None,
            uploader: None,
            menu,
            tray,
            hotkeys,
            hotkey: None,
            start_hidden: mac::started_at_login() && config.logged_in() && config.keep_running,
            quitting: false,
            backend,
            config,
            #[cfg(feature = "devtools")]
            dev: dev::Script::from_env(),
        };
        app.set_hotkey();
        if app.config.logged_in() {
            app.backend.restore(app.config.clone());
        } else {
            app.login = Some(Login::new(&app.config, None));
        }
        Ok(app)
    }

    // ---- Anmeldung ----

    /// Angemeldet: Daten laden, Inbox starten.
    pub fn ready(&mut self, client: Client, session: Option<Session>) {
        self.login = None;
        if let Some(session) = session {
            self.session = Arc::new(session);
        }
        self.backend.activate(client);
        self.start_uploads();
    }

    pub fn login_answer(&mut self, message: Option<String>) {
        if let Some(login) = &mut self.login {
            login.busy = false;
            login.needs_code |= message.is_none();
            login.message = message;
        }
    }

    /// Zurück zur Anmeldung, ohne etwas zu löschen, z. B. wenn der Zugang abgelaufen ist.
    pub fn logged_out(&mut self, message: String) {
        if self.login.is_some() {
            return;
        }
        self.stop();
        self.login = Some(Login::new(&self.config, Some(message)));
    }

    fn stop(&mut self) {
        self.backend.disconnect();
        if let Some(task) = self.uploader.take() {
            task.abort();
        }
        self.engine.stop();
        self.windows.clear();
        self.quick = None;
        self.view.hide();
    }

    /// Alles Gespeicherte des bisherigen Kontos löschen.
    pub fn forget_everything(&mut self) {
        self.view = build(&Route::Dashboard);
        self.page = Route::Dashboard;
        self.kept.clear();
        self.back.clear();
        self.open.clear();
        self.store.clear();
        self.images.clear();
        self.session = Arc::default();
        self.neighbors = Arc::default();
        if let Err(e) = self.backend.cache.clear() {
            eprintln!("{e}");
        }
    }

    pub fn log_out(&mut self) {
        self.stop();
        let config = self.config.clone();
        std::thread::spawn(move || config.delete_token());
        self.forget_everything();
        self.config.account.clear();
        self.config.save();
        self.login = Some(Login::new(&self.config, None));
    }

    /// Nach einem neuen API-Token mit diesem weiterarbeiten.
    pub fn use_token(&mut self, token: String) {
        let Some(client) = self.backend.client() else { return };
        match client.with_token(&token) {
            Ok(client) => {
                self.ready(client, None);
                let (config, backend) = (self.config.clone(), self.backend.clone());
                std::thread::spawn(move || {
                    let text = match config.store_token(&token) {
                        Ok(()) => t("New token created.").to_owned(),
                        Err(e) => tf("Keychain: {}", &[&e]),
                    };
                    backend.run(move |app| app.say(text));
                });
            }
            Err(e) => self.say(backend::explain(&e)),
        }
    }

    // ---- Seiten ----

    /// Ändert eine Ansicht, falls sie gerade offen ist.
    pub fn with_page<T: View>(&mut self, f: impl FnOnce(&mut T)) {
        if let Some(view) = (&mut *self.view as &mut dyn std::any::Any).downcast_mut::<T>() {
            f(view);
        }
    }

    pub fn go(&mut self, route: Route) {
        if route == self.page && !matches!(route, Route::Documents(_)) {
            return;
        }
        self.back.push(self.page.clone());
        if self.back.len() > 50 {
            self.back.remove(0);
        }
        self.show_page(route, false);
    }

    pub fn go_back(&mut self) {
        if let Some(route) = self.back.pop() {
            self.show_page(route, true);
        }
    }

    fn show_page(&mut self, route: Route, back: bool) {
        self.view.hide();
        self.store.expire();
        let at = self.kept.iter().position(|k| k.0 == route);
        let kept = at.map(|at| self.kept.remove(at).1);
        // Offene Dokumente behalten ihre Eingaben, andere Seiten beginnen neu, außer bei „Zurück“.
        let reuse = back || matches!(route, Route::Document(_));
        let view = kept.filter(|_| reuse).unwrap_or_else(|| build(&route));
        let old = std::mem::replace(&mut self.view, view);
        let page = std::mem::replace(&mut self.page, route);
        self.kept.retain(|k| k.0 != page);
        self.kept.push((page, old));
        while self.kept.len() > KEEP {
            let Some(at) = self.kept.iter().position(|k| !k.1.is_dirty()) else { break };
            self.kept.remove(at);
        }
        self.backend.ctx.request_repaint();
    }

    /// Trägt ein Dokument unter „Offene Dokumente“ ein.
    pub fn note_document(&mut self, id: u64, title: String) {
        match self.open.iter_mut().find(|o| o.0 == id) {
            Some(open) => open.1 = title,
            None => {
                self.open.push((id, title));
                if self.open.len() > 8 {
                    self.open.remove(0);
                }
            }
        }
    }

    pub fn close_document(&mut self, id: u64) {
        let route = Route::Document(id);
        let here = self.page == route;
        let dirty = if here {
            self.view.is_dirty()
        } else {
            self.kept.iter().any(|k| k.0 == route && k.1.is_dirty())
        };
        if dirty {
            return self.open_window(Box::new(Unsaved { id }));
        }
        self.drop_document(id);
    }

    fn drop_document(&mut self, id: u64) {
        let route = Route::Document(id);
        self.open.retain(|o| o.0 != id);
        self.back.retain(|r| *r != route);
        if self.page == route {
            let to = self.back.pop().unwrap_or(Route::Documents(Vec::new()));
            self.show_page(to, true);
        }
        self.kept.retain(|k| k.0 != route);
    }

    pub fn with_document(&mut self, id: u64, f: impl FnOnce(&mut document::Document)) {
        let route = Route::Document(id);
        let view = if self.page == route {
            Some(&mut self.view)
        } else {
            self.kept.iter_mut().find(|k| k.0 == route).map(|k| &mut k.1)
        };
        if let Some(view) = view
            && let Some(view) = (&mut **view as &mut dyn std::any::Any).downcast_mut::<document::Document>()
        {
            f(view);
        }
        if self.page != route {
            self.kept.iter_mut().filter(|k| k.0 == route).for_each(|k| k.1.hide());
        }
    }

    // ---- Fenster und Hinweise ----

    pub fn open_window(&mut self, view: Box<dyn View>) {
        self.window_count += 1;
        self.windows.push(Window { id: self.window_count, view, busy: false });
    }

    pub fn unlock_window(&mut self, id: Option<u64>) {
        if let Some(w) = self.windows.iter_mut().find(|w| Some(w.id) == id) {
            w.busy = false;
        }
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice { text: text.into(), since: Instant::now(), file: None });
    }

    pub fn saved(&mut self, file: PathBuf) {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.say(tf("Saved in Downloads: {}", &[&name]));
        if let Some(notice) = &mut self.notice {
            notice.file = Some(file);
        }
    }

    /// Zeichnet mit Zugriff auf die gemeinsamen Daten und erledigt danach, was angeklickt wurde.
    fn with_cx<R>(&mut self, f: impl FnOnce(&mut Parts, &mut Cx) -> R) -> R {
        let covered = !self.windows.is_empty();
        let mut cx = Cx {
            store: &mut self.store,
            images: &mut self.images,
            backend: &self.backend,
            session: &self.session,
            config: &self.config,
            engine: &self.engine,
            neighbors: &self.neighbors,
            covered,
            later: Vec::new(),
            window: None,
        };
        let mut parts = Parts {
            view: &mut self.view,
            windows: &mut self.windows,
            page: &self.page,
            open: &mut self.open,
            search: &mut self.search,
            quick: &mut self.quick,
            can_go_back: !self.back.is_empty(),
        };
        let out = f(&mut parts, &mut cx);
        let later = cx.later;
        for action in later {
            action(self);
        }
        out
    }

    // ---- Einstellungen ----

    pub fn change(&mut self, f: impl FnOnce(&mut Config)) {
        let before = self.config.clone();
        f(&mut self.config);
        self.config.save();
        apply_theme(&self.backend.ctx, self.config.dark);
        self.backend.cache.set_limit(u64::from(self.config.cache_gb) * 1_000_000_000);
        if before.language != self.config.language {
            i18n::set(&self.config.language);
            match menu::install(&self.backend) {
                Ok(menu) => self.menu = menu,
                Err(e) => eprintln!("{e}"),
            }
            self.tray = None;
            self.tray = Tray::new().ok();
            print::refresh();
        }
        if before.hotkey != self.config.hotkey {
            self.set_hotkey();
        }
        if before.inbox != self.config.inbox {
            if before.inbox.folder != self.config.inbox.folder
                && let Some(sidebar) = Sidebar::open()
                && sidebar.contains(&before.inbox.folder)
            {
                sidebar.remove(&before.inbox.folder);
                self.config.inbox.in_sidebar = false;
            }
            self.start_uploads();
        }
    }

    fn set_hotkey(&mut self) {
        let Some(manager) = &self.hotkeys else { return };
        if let Some(old) = self.hotkey.take() {
            let _ = manager.unregister(old);
        }
        if self.config.hotkey.is_empty() {
            return;
        }
        let result = self.config.hotkey.parse::<HotKey>().map_err(|e| e.to_string());
        match result.and_then(|key| manager.register(key).map(|()| key).map_err(|e| e.to_string())) {
            Ok(key) => self.hotkey = Some(key),
            Err(e) => {
                eprintln!("Tastenkürzel: {e}");
                self.say(t("The shortcut for the quick search is already taken."));
            }
        }
    }

    /// Speichert die Einstellungen der Weboberfläche auf dem Server.
    pub fn save_settings(&mut self) {
        let body = json!({ "settings": self.session.settings });
        let backend = self.backend.clone();
        self.store.call(Call::post("ui_settings/", body).then(move |_, _| backend.check_soon()));
    }

    // ---- Hochladen ----

    fn target(&self) -> Option<Target> {
        Some(Target { client: self.backend.client()?, account: self.config.owner() })
    }

    /// Startet Inbox und Übertragungen neu, auch nach geänderten Einstellungen.
    fn start_uploads(&mut self) {
        let Some(target) = self.target() else { return };
        if let Some(task) = self.uploader.take() {
            task.abort();
        }
        self.offer_printing();
        let inbox = self.config.inbox.on.then(|| self.prepare_inbox()).flatten();
        let printed = print::folder().map_err(|e| eprintln!("Gedrucktes: {e}")).ok();
        let folders = [(inbox, false), (printed, true)];
        let folders = folders.into_iter().filter_map(|(f, printed)| Some(Watched { folder: f?, printed }));
        self.uploader = Some(self.backend.spawn(self.engine.clone().work(target, folders.collect())));
    }

    /// Trägt die App beim ersten Mal ins PDF-Menü des Druckdialogs ein.
    fn offer_printing(&mut self) {
        if self.config.in_print_menu {
            return print::refresh();
        }
        if !print::available() {
            return;
        }
        if let Err(e) = print::set(true) {
            eprintln!("Druckmenü: {e}");
        }
        self.config.in_print_menu = true;
        self.config.save();
    }

    /// Dateien vom Finder oder aus dem Druckdialog.
    fn receive(&mut self, files: Vec<PathBuf>) {
        let (temporary, lasting): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| print::is_temporary(f));
        let kept = print::folder().and_then(|to| {
            // Auch nach einem Fehler noch die übrigen aufheben.
            let results: Vec<_> = temporary.iter().map(|f| print::keep(f, &to)).collect();
            results.into_iter().collect::<std::io::Result<()>>()
        });
        match kept {
            _ if temporary.is_empty() => {}
            Err(e) => {
                let text = e.to_string();
                notify_user::show(t("Upload failed"), &text, None);
                self.say(tf("The document could not be accepted: {}", &[&text]));
            }
            Ok(()) if self.login.is_some() => {
                self.say(t("The document is uploaded as soon as you are logged in."));
            }
            Ok(()) => self.say(count(
                temporary.len() as u64,
                "{} file is being uploaded.",
                "{} files are being uploaded.",
            )),
        }
        if !lasting.is_empty() {
            self.upload(lasting);
        }
    }

    /// Legt den Ordner an und trägt ihn beim ersten Mal in die Seitenleiste ein.
    fn prepare_inbox(&mut self) -> Option<PathBuf> {
        let folder = self.config.inbox.folder.clone();
        let real = std::fs::create_dir_all(&folder).and_then(|()| folder.canonicalize());
        let real = match real {
            Ok(real) => real,
            Err(e) => {
                self.say(tf("Inbox folder: {}", &[&e]));
                return None;
            }
        };
        if !self.config.inbox.in_sidebar && !cfg!(feature = "devtools") {
            let added = Sidebar::open().is_some_and(|s| s.add(&folder));
            self.config.inbox.in_sidebar = true;
            self.config.save();
            if !added {
                self.open_window(Box::new(SidebarHelp { folder: folder.clone() }));
            }
        }
        Some(real)
    }

    pub fn pick_files(&mut self) {
        let Some(files) = rfd::FileDialog::new().set_title(t("Upload documents…")).pick_files() else {
            return;
        };
        self.upload(files);
    }

    fn upload(&mut self, files: Vec<PathBuf>) {
        if self.login.is_some() {
            return self.say(t("Please log in first."));
        }
        let new = self.engine.add(files);
        if new > 0 {
            self.say(count(new as u64, "{} file is being uploaded.", "{} files are being uploaded."));
        }
    }

    pub fn retry(&mut self, only: Option<u64>) {
        if let Some(target) = self.target() {
            self.engine.retry(&target, only);
        }
    }

    /// Ergebnis der Übertragungen melden, sobald gerade nichts mehr läuft.
    fn report(&mut self, report: Report) {
        for start in ["documents/", "statistics/", "tags/", "tasks/"] {
            self.store.refresh(start);
        }
        let Report { done, failed } = report;
        if !failed.is_empty() {
            let text = match &failed[..] {
                [(name, reason)] => format!("{name}: {reason}"),
                all => count(
                    all.len() as u64,
                    "{} file could not be processed.",
                    "{} files could not be processed.",
                ),
            };
            self.say(text.clone());
            if self.config.notify_failed {
                notify_user::show(t("Upload failed"), &text, None);
            }
        }
        if !done.is_empty() {
            let text = match &done[..] {
                [(name, _)] => name.clone(),
                all => count(all.len() as u64, "{} document", "{} documents"),
            };
            if failed.is_empty() {
                self.say(tf("Done: {}", &[&text]));
            }
            if self.config.notify_done {
                let id = if let [(_, id)] = done[..] { id } else { None };
                notify_user::show(t("Ready in Paperless"), &text, id);
            }
        }
    }

    // ---- Befehle ----

    fn toggle_quick(&mut self) {
        if self.login.is_some() {
            return mac::show_window();
        }
        if self.quick.take().is_some() {
            mac::after_quick_search();
        } else {
            self.quick = Some(Finder::focused());
            mac::wake_for_quick_search();
        }
        self.backend.ctx.request_repaint();
    }

    pub fn command(&mut self, command: Command) {
        let visible =
            !matches!(command, Command::OpenInbox | Command::Pause | Command::Quit | Command::Quick);
        if visible {
            mac::show_window();
        }
        match command {
            Command::Quit => {
                self.quitting = true;
                self.config.save();
                mac::quit();
            }
            Command::Licenses => match licenses() {
                Some(file) => mac::open(file),
                None => self.say(t("The license texts are only included in the finished app.")),
            },
            Command::OpenInbox => match &self.config.inbox {
                inbox if inbox.on => mac::open(&inbox.folder),
                _ => {
                    mac::show_window();
                    self.say(t("The inbox folder is switched off."));
                }
            },
            _ if self.login.is_some() => {}
            Command::Show => {}
            Command::Settings => self.go(Route::Settings),
            Command::Logout => self.open_window(Box::new(LogOut)),
            Command::Upload => self.pick_files(),
            Command::Uploads => self.go(Route::Uploads),
            Command::Pause => self.engine.pause(!self.engine.is_paused()),
            Command::Quick => self.toggle_quick(),
            Command::Dashboard => self.go(Route::Dashboard),
            Command::Documents => self.go(Route::Documents(Vec::new())),
            Command::Back => self.go_back(),
            Command::Reload => {
                self.store.refresh("");
                self.backend.check_soon();
            }
            Command::Find => self.search.focus = true,
            Command::Web => {
                if let Some(client) = self.backend.client() {
                    mac::open(client.web_url(""));
                }
            }
        }
    }

    fn drop_files(&mut self, ctx: &egui::Context) {
        let (hover, files) = ctx.input(|i| {
            let files: Vec<PathBuf> = i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect();
            (!i.raw.hovered_files.is_empty(), files)
        });
        if !files.is_empty() {
            self.upload(files);
        }
        if hover {
            let painter = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("ablegen")));
            let area = ctx.content_rect();
            let white = egui::Color32::WHITE;
            painter.rect_filled(area, 0.0, egui::Color32::from_black_alpha(190));
            theme::paint_icon(&painter, area.center() - vec2(0.0, 40.0), icon::UPLOAD, 72.0, white);
            let at = area.center() + vec2(0.0, 24.0);
            painter.text(at, Align2::CENTER_CENTER, t("Release to upload"), theme::medium(20.0), white);
        }
    }

    fn show_notice(&mut self, ctx: &egui::Context) {
        let Some(notice) = &self.notice else { return };
        let life = Duration::from_secs(if notice.file.is_some() { 10 } else { 6 });
        let age = notice.since.elapsed();
        if age > life {
            self.notice = None;
            return;
        }
        ctx.request_repaint_after(life - age);
        let mut close = false;
        Area::new(Id::unique("hinweis"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
            .show(ctx, |ui| {
                let c = theme::colors(!ui.visuals().dark_mode);
                Frame::new().fill(c.bg).corner_radius(12).inner_margin(Margin::symmetric(16, 10)).show(
                    ui,
                    |ui| {
                        ui.set_max_width(560.0);
                        ui.horizontal(|ui| {
                            ui.colored_label(c.fg, &notice.text);
                            if let Some(file) = &notice.file {
                                for (text, reveal) in [(t("Open"), false), (t("Show in Finder"), true)] {
                                    if theme::button(ui, None, text, c.primary, None).clicked() {
                                        if reveal {
                                            mac::reveal(file)
                                        } else {
                                            mac::open(file)
                                        }
                                        close = true;
                                    }
                                }
                            }
                            close |= theme::icon_button_colored(ui, icon::CLOSE, t("Close"), c.fg).clicked();
                        });
                    },
                );
            });
        if close {
            self.notice = None;
        }
    }

    fn browse(&mut self, ui: &mut egui::Ui) {
        let c = theme::of(ui);
        self.with_cx(|app, cx| {
            let frame =
                Frame::new().fill(c.side).inner_margin(Margin { left: 10, right: 6, top: 10, bottom: 0 });
            Panel::left("seitenleiste").frame(frame).resizable(false).exact_size(shell::WIDTH).show(
                ui,
                |ui| {
                    shell::show(ui, cx, Side { page: app.page, open: app.open });
                },
            );
            let frame = Frame::new().fill(c.bg).inner_margin(Margin::symmetric(14, 6));
            Panel::top("kopf").frame(frame).exact_size(52.0).show(ui, |ui| {
                shell::top(ui, cx, app.can_go_back, app.search);
            });
            let frame =
                Frame::new().fill(c.bg).inner_margin(Margin { left: 18, right: 14, top: 10, bottom: 6 });
            CentralPanel::default().frame(frame).show(ui, |ui| app.view.show(ui, cx));
        });
    }
}

/// Teile der App, die beim Zeichnen gebraucht werden.
struct Parts<'a> {
    view: &'a mut Box<dyn View>,
    windows: &'a mut Vec<Window>,
    page: &'a Route,
    open: &'a mut Vec<(u64, String)>,
    search: &'a mut Finder,
    quick: &'a mut Option<Finder>,
    can_go_back: bool,
}

fn build(route: &Route) -> Box<dyn View> {
    match route {
        Route::Dashboard => Box::new(dashboard::Dashboard),
        Route::Documents(rules) => Box::new(documents::Documents::new(rules.clone(), None)),
        Route::SavedView(id) => Box::new(documents::Documents::new(Vec::new(), Some(*id))),
        Route::Document(id) => Box::new(document::Document::new(*id)),
        Route::Uploads => Box::new(uploads::Uploads),
        Route::Offline => Box::new(offline::Offline),
        other => pages::build(other),
    }
}

impl eframe::App for App {
    /// Läuft auch, wenn das Fenster versteckt ist.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(feature = "devtools")]
        if self.dev.busy() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        while let Ok(run) = self.rx.try_recv() {
            run(self);
        }
        let files = mac::take_files();
        if !files.is_empty() {
            self.receive(files);
        }
        if let Some(tray) = &mut self.tray {
            let items = self.engine.items();
            let open = items.iter().filter(|i| i.state.is_open()).count();
            let failed = items.iter().filter(|i| matches!(i.state, State::Failed(_))).count();
            tray.update(open, failed, self.engine.is_paused());
        }
        if ctx.input(|i| i.viewport().close_requested())
            && self.config.keep_running
            && self.tray.is_some()
            && !self.quitting
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.config.save();
            mac::hide_window();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if std::mem::take(&mut self.start_hidden) {
            mac::hide_window();
        }
        #[cfg(feature = "devtools")]
        if let Some(page) = self.dev.page.take() {
            pages::open_by_name(self, &page);
        }
        if let Some(login) = &mut self.login {
            let submit = CentralPanel::default().show(ui, |ui| login.show(ui, &self.config)).inner;
            if let Some(s) = submit {
                self.backend.login(s.config, s.secret, s.code, s.is_token);
            }
        } else {
            self.browse(ui);
            self.with_cx(|app, cx| {
                if let Some(window) = app.windows.last_mut()
                    && window.show(&ctx, cx)
                {
                    let id = window.id;
                    cx.run(move |app| app.windows.retain(|w| w.id != id));
                }
                if let Some(quick) = app.quick
                    && quick.window(&ctx, cx)
                {
                    cx.run(|app| {
                        app.quick = None;
                        mac::after_quick_search();
                    });
                }
            });
            self.drop_files(&ctx);
        }
        self.show_notice(&ctx);
        self.images.end_frame();
        #[cfg(feature = "devtools")]
        if self.dev.busy() {
            ctx.request_repaint();
        }
    }

    #[cfg(feature = "devtools")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.dev.inject(ctx, input);
        if std::mem::take(&mut self.dev.quick) {
            self.toggle_quick();
        }
    }

    fn on_exit(&mut self) {
        self.config.save();
        if let Err(e) = self.backend.cache.maintain() {
            eprintln!("{e}");
        }
    }
}

/// Nachfrage vor dem Schließen eines geänderten Dokuments.
struct Unsaved {
    id: u64,
}

impl View for Unsaved {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        view::title(ui, t("Discard changes?"));
        ui.label(t("The document has unsaved changes."));
        ui.add_space(14.0);
        let id = self.id;
        ui.horizontal(|ui| {
            if theme::danger_button(ui, t("Discard")).clicked() {
                cx.run(move |app| app.drop_document(id));
                cx.close();
            }
            if ui.button(t("Cancel")).clicked() {
                cx.close();
            }
        });
    }
}

struct LogOut;

impl View for LogOut {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        view::title(ui, t("Log out?"));
        ui.label(t(
            "Access and all offline documents are removed from this Mac. Files in the inbox folder stay.",
        ));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if theme::danger_button(ui, t("Log out")).clicked() {
                cx.run(App::log_out);
            }
            if ui.button(t("Cancel")).clicked() {
                cx.close();
            }
        });
    }
}

/// Anleitung, falls macOS das Eintragen in die Seitenleiste nicht mehr zulässt.
struct SidebarHelp {
    folder: PathBuf,
}

impl View for SidebarHelp {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        view::title(ui, t("Add the inbox to the Finder sidebar"));
        ui.label(t("Show the folder in the Finder and press ⌃⌘T. It then appears in the sidebar."));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if theme::primary_button(ui, t("Show in Finder")).clicked() {
                mac::reveal(&self.folder);
                cx.close();
            }
            if ui.button(t("Close")).clicked() {
                cx.close();
            }
        });
    }
}

/// Lizenztexte aller Bausteine, liegen in der fertigen App.
fn licenses() -> Option<PathBuf> {
    let file = std::env::current_exe().ok()?.parent()?.join("../Resources/Lizenzen.txt");
    Path::new(&file).canonicalize().ok()
}

fn main() -> Result<(), Error> {
    let config = Config::load();
    i18n::set(&config.language);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Papierfenster")
            // Leer = Symbol der App behalten, sonst setzt eframe sein eigenes ins Dock.
            .with_icon(egui::IconData::default())
            .with_inner_size([1320.0, 860.0])
            .with_min_inner_size([860.0, 520.0]),
        ..Default::default()
    };
    let events = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event().build()?;
    mac::extend_delegate();
    let start = Box::new(move |cc: &eframe::CreationContext| {
        Ok(Box::new(App::new(cc, config)?) as Box<dyn eframe::App>)
    });
    let mut app = eframe::create_native("Papierfenster", options, start, &events);
    events.run_app(&mut app)?;
    Ok(())
}
