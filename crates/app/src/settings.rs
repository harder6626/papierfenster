//! Einstellungen: dieser Mac und das eigene Konto auf dem Server.

use eframe::egui::{self, Event, Key, Modifiers, RichText, Slider, Ui};
use serde_json::{Value, json};

use crate::fields::Permissions;
use crate::i18n::{bytes, n, t, tf};
use crate::shell::Route;
use crate::sidebar::Sidebar;
use crate::theme;
use crate::view::{Cx, View, choice, header, muted, page, section, switch};
use crate::{App, autostart, print};

pub struct Settings {
    /// Wartet auf das neue Kürzel.
    recording: bool,
    in_sidebar: Option<bool>,
    at_login: bool,
    in_print_menu: bool,
    /// Größe der Offline-Dateien.
    used: u64,
    rights: Option<Permissions>,
}

impl Settings {
    pub fn new() -> Self {
        Self {
            recording: false,
            in_sidebar: None,
            at_login: autostart::is_on(),
            in_print_menu: print::is_on(),
            used: 0,
            rights: None,
        }
    }

    fn inbox(&mut self, ui: &mut Ui, cx: &mut Cx) {
        section(ui, t("Inbox folder"));
        let inbox = &cx.config.inbox;
        let mut on = inbox.on;
        let text = t("PDFs and pictures in this folder are uploaded and then moved to “Done”.");
        if switch(ui, &mut on, t("Use the inbox folder"), text) {
            cx.run(move |app| app.change(|c| c.inbox.on = on));
        }
        if !inbox.on {
            return;
        }
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(inbox.folder.to_string_lossy()).monospace()).truncate());
        });
        ui.horizontal(|ui| {
            if ui.button(t("Show in Finder")).clicked() {
                crate::mac::open(&inbox.folder);
            }
            if ui.button(t("Choose another folder…")).clicked() {
                cx.run(choose_folder);
            }
        });
        ui.add_space(6.0);
        let folder = inbox.folder.clone();
        let shown = *self
            .in_sidebar
            .get_or_insert_with(|| Sidebar::open().is_some_and(|sidebar| sidebar.contains(&folder)));
        let mut show = shown;
        if switch(ui, &mut show, t("Show in the Finder sidebar"), "") {
            let done = Sidebar::open().is_some_and(|sidebar| {
                if show {
                    sidebar.add(&folder)
                } else {
                    sidebar.remove(&folder);
                    true
                }
            });
            self.in_sidebar = None;
            if !done {
                let folder = folder.clone();
                cx.run(move |app| app.open_window(Box::new(crate::SidebarHelp { folder })));
            }
        }
    }

    fn mac(&mut self, ui: &mut Ui, cx: &mut Cx) {
        section(ui, t("This Mac"));
        let mut language = cx.config.language.clone();
        ui.horizontal(|ui| {
            ui.label(t("Language"));
            let options = [
                (String::new(), t("Same as the system")),
                ("de".to_owned(), "Deutsch"),
                ("en".to_owned(), "English"),
            ];
            if choice(ui, "sprache", &mut language, &options) {
                cx.run(move |app| app.change(|c| c.language = language));
            }
        });
        let mut dark = cx.config.dark;
        ui.horizontal(|ui| {
            ui.label(t("Appearance"));
            let options = [
                (None, t("Same as the system")),
                (Some(false), t("Light mode")),
                (Some(true), t("Dark mode")),
            ];
            if choice(ui, "aussehen", &mut dark, &options) {
                cx.run(move |app| app.change(|c| c.dark = dark));
            }
        });
        ui.add_space(6.0);
        self.hotkey(ui, cx);
        let mut on = cx.config.keep_running;
        let text = t("Files in the inbox are then uploaded even when the window is closed.");
        if switch(ui, &mut on, t("Keep running in the menu bar"), text) {
            cx.run(move |app| app.change(|c| c.keep_running = on));
        }
        ui.add_enabled_ui(autostart::available(), |ui| {
            let mut on = self.at_login;
            if switch(ui, &mut on, t("Open at login"), "") {
                match autostart::set(on) {
                    Ok(()) => self.at_login = on,
                    Err(e) => cx.say(e),
                }
            }
        });
        ui.add_enabled_ui(print::available(), |ui| {
            let mut on = self.in_print_menu;
            let text = t("In any app: Print → PDF → “Send to Papierfenster”");
            if switch(ui, &mut on, t("Show in the print dialog"), text) {
                match print::set(on) {
                    Ok(()) => self.in_print_menu = on,
                    Err(e) => cx.say(e.to_string()),
                }
            }
        });
        let mut done = cx.config.notify_done;
        if switch(ui, &mut done, t("Notify when a document is ready"), "") {
            cx.run(move |app| app.change(|c| c.notify_done = done));
        }
        let mut failed = cx.config.notify_failed;
        if switch(ui, &mut failed, t("Show notifications when document processing fails"), "") {
            cx.run(move |app| app.change(|c| c.notify_failed = failed));
        }
    }

    fn hotkey(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.horizontal(|ui| {
            ui.label(t("Shortcut for the quick search"));
            let now = show_hotkey(&cx.config.hotkey);
            let text = match (self.recording, now.is_empty()) {
                (true, _) => t("Press the new shortcut…"),
                (false, true) => t("Off"),
                (false, false) => &now,
            };
            if ui.button(text).clicked() {
                self.recording = !self.recording;
            }
            if !now.is_empty() && !self.recording && ui.button(t("Switch off")).clicked() {
                cx.run(|app| app.change(|c| c.hotkey.clear()));
            }
        });
        if self.recording {
            ui.ctx().request_repaint();
            let pressed = ui.input_mut(|i| {
                let mut found = None;
                i.events.retain(|e| match e {
                    Event::Key { key, pressed: true, modifiers, .. } => {
                        found = Some((*key, *modifiers));
                        false
                    }
                    _ => true,
                });
                found
            });
            match pressed {
                Some((Key::Escape, _)) => self.recording = false,
                Some((key, modifiers)) => {
                    if let Some(new) = hotkey(key, modifiers) {
                        self.recording = false;
                        cx.run(move |app| app.change(|c| c.hotkey = new));
                    }
                }
                None => {}
            }
            muted(ui, t("Together with ⌃, ⌥ or ⌘. Esc cancels."));
        }
        ui.add_space(6.0);
    }

    fn offline(&mut self, ui: &mut Ui, cx: &mut Cx) {
        section(ui, t("Offline documents"));
        let mut gb = cx.config.cache_gb;
        let slider = Slider::new(&mut gb, 0..=50).suffix(" GB");
        if ui.add(slider).changed() {
            cx.run(move |app| app.change(|c| c.cache_gb = gb));
        }
        let time = ui.input(|i| i.time);
        // Nicht bei jedem Bild nachzählen.
        if self.used == 0 || time.fract() < 0.02 {
            self.used = cx.backend.cache.size().max(1);
        }
        muted(
            ui,
            tf(
                "{} used. Recently opened documents stay readable without a connection.",
                &[&bytes(self.used)],
            ),
        );
        if ui.button(t("Show offline documents")).clicked() {
            cx.go(Route::Offline);
        }
    }

    fn account(&mut self, ui: &mut Ui, cx: &mut Cx) {
        section(ui, t("Account on the server"));
        muted(ui, t("These settings also apply in the web interface."));
        ui.add_space(4.0);
        if !cx.session.can("change_uisettings") {
            return muted(ui, t("You are not allowed to change these settings."));
        }
        let mut size = cx.session.page_size();
        ui.horizontal(|ui| {
            ui.label(t("Items per page"));
            let options = [10, 25, 50, 100].map(|n| (n, n.to_string()));
            let options: Vec<(u64, &str)> = options.iter().map(|o| (o.0, o.1.as_str())).collect();
            if choice(ui, "groesse", &mut size, &options) {
                set(cx, "documentListSize", size);
            }
        });
        if cx.session.ai() {
            let now = cx.session.setting("document_editing.suggestion_source").as_str().unwrap_or("ai");
            let mut source = now.to_owned();
            ui.horizontal(|ui| {
                ui.label(t("Suggestions default to"));
                let options = [
                    ("both".to_owned(), t("Both")),
                    ("ml".to_owned(), t("ML only")),
                    ("ai".to_owned(), t("AI only")),
                ];
                if choice(ui, "vorschlaege", &mut source, &options) {
                    set(cx, "document_editing.suggestion_source", source);
                }
            });
        }
        ui.add_space(4.0);
        for (path, default, text, more) in SWITCHES {
            let mut on = cx.session.setting(path).as_bool().unwrap_or(*default);
            if switch(ui, &mut on, t(text), if more.is_empty() { "" } else { t(more) }) {
                set(cx, path, on);
            }
        }
        section(ui, t("Default Permissions"));
        muted(ui, t("Used for new tags, correspondents and other objects created in the app or on the web."));
        let rights = self.rights.get_or_insert_with(|| crate::form::default_rights(cx));
        if rights.show(ui, cx) {
            let r = rights.clone();
            cx.run(move |app| {
                let mut session = (*app.session).clone();
                for (key, value) in [
                    ("default_owner", json!(r.owner)),
                    ("default_view_users", json!(r.view_users)),
                    ("default_view_groups", json!(r.view_groups)),
                    ("default_edit_users", json!(r.change_users)),
                    ("default_edit_groups", json!(r.change_groups)),
                ] {
                    session.set_setting(&format!("permissions.{key}"), value);
                }
                app.session = session.into();
                app.save_settings();
            });
        }
    }
}

/// (Einstellung, Vorgabe, Text, Erklärung)
const SWITCHES: &[(&str, bool, &str, &str)] = &[
    (
        "document_editing.auto_suggest",
        true,
        n("Automatically request suggestions for inbox documents"),
        n("If un-checked, suggestions must be requested via the Suggest button."),
    ),
    ("document_editing.remove_inbox_tags", false, n("Automatically remove inbox tag(s) on save"), ""),
    (
        "search.db_only",
        false,
        n("Do not include advanced search results"),
        n("Only for the search box at the top."),
    ),
    ("saved_views.sidebar_views_show_count", true, n("Show document counts in sidebar saved views"), ""),
    ("notes_enabled", true, n("Enable notes"), ""),
];

fn set(cx: &mut Cx, path: &'static str, value: impl Into<Value>) {
    let value = value.into();
    cx.run(move |app| {
        let mut session = (*app.session).clone();
        session.set_setting(path, value);
        app.session = session.into();
        app.save_settings();
    });
}

fn choose_folder(app: &mut App) {
    let Some(folder) = rfd::FileDialog::new().set_title(t("Choose another folder…")).pick_folder() else {
        return;
    };
    // Alles in diesem Ordner würde hochgeladen und verschoben. Bei vollen Ordnern erst fragen.
    let files = std::fs::read_dir(&folder).map_or(0, |list| {
        list.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count()
    });
    if files == 0 {
        app.change(|c| c.inbox.folder = folder);
    } else {
        app.open_window(Box::new(FullFolder { folder, files }));
    }
}

/// Warnung vor einem Ordner, in dem schon etwas liegt.
struct FullFolder {
    folder: std::path::PathBuf,
    files: usize,
}

impl View for FullFolder {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        crate::view::title(ui, t("This folder is not empty"));
        let name = self.folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        ui.label(tf(
            "“{}” contains {} items. All documents in it and its subfolders will be uploaded and moved to “Done”.",
            &[&name, &self.files],
        ));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if theme::danger_button(ui, t("Use this folder")).clicked() {
                let folder = self.folder.clone();
                cx.run(move |app| app.change(|c| c.inbox.folder = folder));
                cx.close();
            }
            if ui.button(t("Cancel")).clicked() {
                cx.close();
            }
        });
    }
}

/// Gedrückte Tasten in der Schreibweise von `global-hotkey`.
fn hotkey(key: Key, m: Modifiers) -> Option<String> {
    let name = key.name();
    let function = name.len() > 1 && name.starts_with('F') && name[1..].parse::<u8>().is_ok();
    let code = match name.as_bytes() {
        [c] if c.is_ascii_uppercase() => format!("Key{name}"),
        [c] if c.is_ascii_digit() => format!("Digit{name}"),
        _ if function || name == "Space" => name.to_owned(),
        _ => return None,
    };
    // Ohne Zusatztaste ließe sich der Buchstabe in keiner App mehr tippen.
    if !(m.ctrl || m.alt || m.mac_cmd || function) {
        return None;
    }
    let mut parts = Vec::new();
    for (on, text) in [(m.ctrl, "Control"), (m.alt, "Alt"), (m.shift, "Shift"), (m.mac_cmd, "Super")] {
        if on {
            parts.push(text.to_owned());
        }
    }
    parts.push(code);
    Some(parts.join("+"))
}

/// `Control+Alt+KeyP` → `⌃⌥P`
fn show_hotkey(text: &str) -> String {
    text.split('+')
        .map(|part| match part {
            "Control" => "⌃",
            "Alt" => "⌥",
            "Shift" => "⇧",
            "Super" => "⌘",
            "Space" => t("Space"),
            other => other.strip_prefix("Key").or_else(|| other.strip_prefix("Digit")).unwrap_or(other),
        })
        .collect()
}

impl View for Settings {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Settings"), |_, _| {});
        page(ui, 620.0, |ui| {
            self.inbox(ui, cx);
            ui.add_space(12.0);
            self.mac(ui, cx);
            ui.add_space(12.0);
            self.offline(ui, cx);
            ui.add_space(12.0);
            self.account(ui, cx);
            ui.add_space(16.0);
            let version =
                tf("Papierfenster {}, server {}", &[&env!("CARGO_PKG_VERSION"), &cx.session.version]);
            muted(ui, version);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_need_a_modifier() {
        let m = Modifiers { ctrl: true, alt: true, ..Modifiers::NONE };
        assert_eq!(hotkey(Key::P, m).as_deref(), Some("Control+Alt+KeyP"));
        assert_eq!(show_hotkey("Control+Alt+KeyP"), "⌃⌥P");
        assert_eq!(hotkey(Key::P, Modifiers::SHIFT), None);
        assert_eq!(hotkey(Key::F5, Modifiers::NONE).as_deref(), Some("F5"));
        for text in ["Control+Alt+KeyP", "Super+Shift+Digit1", "F5", "Alt+Space"] {
            assert!(text.parse::<global_hotkey::hotkey::HotKey>().is_ok(), "{text}");
        }
    }
}
