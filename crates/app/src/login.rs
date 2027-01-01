//! Anmelde-Ansicht.

use eframe::egui::{Align, Button, Key, Layout, RichText, TextEdit, Ui, vec2};

use crate::config::Config;
use crate::i18n::t;
use crate::theme::{self, icon};

#[derive(Default)]
pub struct Login {
    server: String,
    user: String,
    /// Passwort oder API-Token.
    secret: String,
    code: String,
    use_token: bool,
    /// Der Server verlangt einen Zwei-Faktor-Code.
    pub needs_code: bool,
    pub busy: bool,
    pub message: Option<String>,
}

pub struct Submit {
    pub config: Config,
    pub secret: String,
    pub code: Option<String>,
    pub is_token: bool,
}

impl Login {
    pub fn new(config: &Config, message: Option<String>) -> Self {
        Self { server: config.server.clone(), user: config.account.clone(), message, ..Self::default() }
    }

    pub fn show(&mut self, ui: &mut Ui, config: &Config) -> Option<Submit> {
        let mut submit = false;
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            ui.add_space((ui.available_height() * 0.5 - 220.0).max(20.0));
            ui.set_max_width(340.0);
            ui.label(RichText::new("Papierfenster").font(theme::medium(30.0)));
            ui.add_space(4.0);
            ui.label(t("Connect to your Paperless-ngx server"));
            ui.add_space(20.0);
            ui.add_enabled_ui(!self.busy, |ui| {
                if self.needs_code {
                    ui.label(t("Enter the code from your authenticator app or a recovery code."));
                    ui.add_space(8.0);
                    field(ui, t("Code"), &mut self.code, "123456", false);
                } else {
                    field(ui, t("Server"), &mut self.server, t("https://paperless.example.com"), false);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.selectable_label(!self.use_token, t("User name and password")).clicked() {
                            self.use_token = false;
                        }
                        if ui.selectable_label(self.use_token, t("API token")).clicked() {
                            self.use_token = true;
                        }
                    });
                    ui.add_space(8.0);
                    if !self.use_token {
                        field(ui, t("Username"), &mut self.user, "", false);
                    }
                    let label = if self.use_token { t("API token") } else { t("Password") };
                    field(ui, label, &mut self.secret, "", true);
                }
                ui.add_space(14.0);
                let ready = if self.needs_code {
                    !self.code.trim().is_empty()
                } else {
                    !self.server.trim().is_empty()
                        && !self.secret.is_empty()
                        && (self.use_token || !self.user.trim().is_empty())
                };
                let text = if self.busy { t("Connecting...") } else { t("Log in") };
                let button = ui.add_enabled(ready, Button::new(text).min_size(vec2(340.0, 34.0)));
                submit = button.clicked() || (ready && ui.input(|i| i.key_pressed(Key::Enter)));
                if self.needs_code && ui.link(t("Back")).clicked() {
                    self.needs_code = false;
                    self.code.clear();
                }
            });
            ui.add_space(12.0);
            if let Some(message) = &self.message {
                ui.colored_label(theme::of(ui).danger, message);
                // Nie von selbst auf http wechseln: Das Passwort ginge unverschlüsselt hinaus.
                if !self.server.contains("://") {
                    ui.label(t(
                        "The app tried https. If your server has no encryption, type http:// in front.",
                    ));
                }
            }
            if self.server.trim().starts_with("http://") {
                let text = t("This connection is not encrypted. Use it only in your own network.");
                ui.colored_label(theme::of(ui).warn, text);
            }
            ui.add_space(8.0);
            let text = t("Only an access token is stored, in the macOS keychain. Your password is not.");
            ui.label(RichText::new(text).small().weak());
        });
        if !submit {
            return None;
        }
        self.busy = true;
        self.message = None;
        let config = Config {
            server: paperless_api::normalize_url(&self.server)
                .map_or_else(|_| self.server.clone(), |u| u.to_string()),
            account: self.user.trim().to_owned(),
            ..config.clone()
        };
        Some(Submit {
            config,
            secret: self.secret.clone(),
            code: self.needs_code.then(|| self.code.trim().to_owned()),
            is_token: self.use_token,
        })
    }
}

/// Textfeld mit Einfügen-Knopf, damit Zugangsdaten aus einem Passwortmanager leicht hineinkommen.
fn field(ui: &mut Ui, label: &str, value: &mut String, hint: &str, password: bool) {
    ui.with_layout(Layout::top_down(Align::Min), |ui| {
        let name = ui.label(RichText::new(label).small());
        ui.horizontal(|ui| {
            let edit = TextEdit::singleline(value).id_salt(label).hint_text(hint).password(password);
            let edit = ui.add(edit.desired_width(ui.available_width() - 42.0).margin(vec2(8.0, 6.0)));
            let edit = edit.labelled_by(name.id);
            let mut paste = theme::icon_button(ui, icon::PASTE, t("Paste")).clicked();
            edit.context_menu(|ui| paste |= ui.button(t("Paste")).clicked());
            if paste {
                value.clear();
                edit.request_focus();
                crate::mac::paste();
            }
        });
    });
}
