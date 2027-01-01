//! Menü oben am Bildschirm und Symbol in der Menüleiste.

use std::str::FromStr;
use std::sync::Arc;

use muda::accelerator::Accelerator;
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::backend::Backend;
use crate::i18n::{n, t, tf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Show,
    Settings,
    Logout,
    Licenses,
    Quit,
    Upload,
    OpenInbox,
    Uploads,
    Pause,
    Quick,
    Dashboard,
    Documents,
    Back,
    Reload,
    Find,
    Web,
}

const ALL: [(Command, &str, Option<&str>); 16] = [
    (Command::Show, n("Open Papierfenster"), None),
    (Command::Settings, n("Settings…"), Some("Cmd+Comma")),
    (Command::Logout, n("Log out…"), None),
    (Command::Licenses, n("Licenses"), None),
    (Command::Quit, n("Quit Papierfenster"), Some("Cmd+KeyQ")),
    (Command::Upload, n("Upload documents…"), Some("Cmd+KeyU")),
    (Command::OpenInbox, n("Open inbox folder"), Some("Shift+Cmd+KeyI")),
    (Command::Uploads, n("Show uploads"), None),
    (Command::Pause, n("Pause or resume uploads"), None),
    (Command::Quick, n("Quick search…"), None),
    (Command::Dashboard, n("Dashboard"), Some("Cmd+Digit1")),
    (Command::Documents, n("Documents"), Some("Cmd+Digit2")),
    (Command::Back, n("Back"), Some("Cmd+BracketLeft")),
    (Command::Reload, n("Reload"), Some("Cmd+KeyR")),
    (Command::Find, n("Search"), Some("Cmd+KeyF")),
    (Command::Web, n("Open in browser"), None),
];

fn item(command: Command, tray: bool) -> MenuItem {
    let (_, text, key) = ALL.iter().find(|c| c.0 == command).expect("jeder Befehl steht in der Liste");
    let key = key.filter(|_| !tray).and_then(|k| Accelerator::from_str(k).ok());
    MenuItem::with_id(format!("{command:?}"), t(text), true, key)
}

/// Baut das Menü auf. Der Rückgabewert muss am Leben bleiben.
pub fn install(backend: &Arc<Backend>) -> muda::Result<Menu> {
    let line = PredefinedMenuItem::separator;
    let i = |c| item(c, false);
    let about = tf("About {}", &[&"Papierfenster"]);
    let app = Submenu::with_items(
        "Papierfenster",
        true,
        &[
            &PredefinedMenuItem::about(Some(&about), None),
            &i(Command::Licenses),
            &line(),
            &i(Command::Settings),
            &i(Command::Logout),
            &line(),
            &PredefinedMenuItem::services(Some(t("Services"))),
            &line(),
            &PredefinedMenuItem::hide(Some(t("Hide Papierfenster"))),
            &PredefinedMenuItem::hide_others(Some(t("Hide others"))),
            &line(),
            &i(Command::Quit),
        ],
    )?;
    let file = Submenu::with_items(
        t("File"),
        true,
        &[&i(Command::Upload), &i(Command::OpenInbox), &i(Command::Uploads), &line(), &i(Command::Web)],
    )?;
    let edit = Submenu::with_items(
        t("Edit"),
        true,
        &[
            &PredefinedMenuItem::cut(Some(t("Cut"))),
            &PredefinedMenuItem::copy(Some(t("Copy"))),
            &PredefinedMenuItem::paste(Some(t("Paste"))),
            &PredefinedMenuItem::select_all(Some(t("Select all"))),
            &line(),
            &i(Command::Find),
            &i(Command::Quick),
        ],
    )?;
    let view = Submenu::with_items(
        t("View"),
        true,
        &[
            &i(Command::Dashboard),
            &i(Command::Documents),
            &line(),
            &i(Command::Back),
            &i(Command::Reload),
            &line(),
            &PredefinedMenuItem::fullscreen(Some(t("Full screen"))),
        ],
    )?;
    let window = Submenu::with_items(
        t("Window"),
        true,
        &[
            &PredefinedMenuItem::minimize(Some(t("Minimize"))),
            &PredefinedMenuItem::close_window(Some(t("Close"))),
        ],
    )?;
    let menu = Menu::with_items(&[&app, &file, &edit, &view, &window])?;
    menu.init_for_nsapp();
    let backend = backend.clone();
    let handler = move |event: MenuEvent| {
        if let Some((command, ..)) = ALL.iter().find(|c| *event.id() == format!("{:?}", c.0)) {
            backend.run(|app| app.command(*command));
        }
    };
    MenuEvent::set_event_handler(Some(Arc::new(handler)));
    Ok(menu)
}

/// Symbol in der Menüleiste mit eigenem Menü.
pub struct Tray {
    icon: TrayIcon,
    shown: (usize, usize, bool),
}

impl Tray {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let line = PredefinedMenuItem::separator;
        let i = |c| item(c, true);
        let menu = Menu::with_items(&[
            &i(Command::Show),
            &i(Command::Quick),
            &line(),
            &i(Command::OpenInbox),
            &i(Command::Upload),
            &i(Command::Uploads),
            &i(Command::Pause),
            &line(),
            &i(Command::Settings),
            &i(Command::Quit),
        ])?;
        let icon = TrayIconBuilder::new()
            .with_icon_templated(picture()?)
            .with_tooltip("Papierfenster")
            .with_menu(Box::new(menu))
            .build()?;
        Ok(Self { icon, shown: (0, 0, false) })
    }

    /// Zeigt neben dem Symbol, wie viel noch läuft oder fehlgeschlagen ist.
    pub fn update(&mut self, open: usize, failed: usize, paused: bool) {
        let now = (open, failed, paused);
        if self.shown == now {
            return;
        }
        self.shown = now;
        let title = match now {
            (_, 1.., _) => format!("⚠ {failed}"),
            (1.., _, true) => format!("⏸ {open}"),
            (1.., ..) => format!("↑ {open}"),
            _ => String::new(),
        };
        self.icon.set_title(Some(title));
    }
}

/// Ein Blatt Papier mit Fenster, gemalt in Schwarz; macOS färbt es passend zur Menüleiste.
fn picture() -> Result<Icon, tray_icon::BadIcon> {
    const W: usize = 36;
    const H: usize = 44;
    let mut data = vec![0; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let (x4, y4) = (x as i32, y as i32);
            let inside = |l: i32, t: i32, r: i32, b: i32| x4 >= l && x4 < r && y4 >= t && y4 < b;
            let corner = x4 - 22 > y4 - 4;
            let sheet = inside(3, 4, 33, 41) && !corner;
            let inner = inside(6, 7, 30, 38) && x4 - 19 <= y4 - 4;
            let lines = inside(10, 17, 26, 20) || inside(10, 23, 26, 26) || inside(10, 29, 20, 32);
            if sheet && (!inner || lines) {
                data[(y * W + x) * 4 + 3] = 255;
            }
        }
    }
    Icon::from_rgba(data, W as u32, H as u32)
}
