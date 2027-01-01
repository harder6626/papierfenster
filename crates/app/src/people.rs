//! Benutzer, Gruppen und das eigene Profil.

use eframe::egui::{self, Grid, Ui, vec2};
use paperless_api::Client;
use serde_json::{Value, json};

use crate::form::{self, Field, Input};
use crate::i18n::{count, n, t, tf};
use crate::manage::{edit_buttons, line};
use crate::store::{Call, Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::{Cx, View, buttons, field, header, muted, page, secret, section, title, waiting};

const TYPES: &[(&str, &str)] = &[
    ("document", n("Documents")),
    ("tag", n("Tags")),
    ("correspondent", n("Correspondents")),
    ("documenttype", n("Document types")),
    ("storagepath", n("Storage paths")),
    ("savedview", n("Saved views")),
    ("paperlesstask", n("File tasks")),
    ("applicationconfiguration", n("Configuration")),
    ("uisettings", n("Settings")),
    ("logentry", n("History")),
    ("note", n("Notes")),
    ("mailaccount", n("Mail accounts")),
    ("mailrule", n("Mail rules")),
    ("processedmail", n("Processed mail")),
    ("user", n("Users")),
    ("group", n("Groups")),
    ("sharelink", n("Share links")),
    ("sharelinkbundle", n("Share link bundles")),
    ("customfield", n("Custom fields")),
    ("workflow", n("Workflows")),
    ("ocrtemplate", n("OCR templates")),
    ("global_statistics", n("Global statistics")),
    ("system_monitoring", n("System monitoring")),
];

const ACTIONS: [(&str, &str); 4] =
    [("add", n("Add")), ("change", n("Change")), ("delete", n("Delete")), ("view", n("View"))];

/// Diese beiden gibt es nur zum Ansehen.
fn exists(kind: &str, action: &str) -> bool {
    !matches!(kind, "global_statistics" | "system_monitoring") || action == "view"
}

/// Tabelle mit Rechten; geerbte aus Gruppen sind fest angekreuzt.
fn rights(ui: &mut Ui, list: &mut Value, inherited: &[Value]) {
    if !list.is_array() {
        *list = json!([]);
    }
    let list = list.as_array_mut().expect("gerade angelegt");
    let from_group = |name: &str| {
        inherited.iter().filter_map(Value::as_str).any(|p| p.rsplit('.').next().unwrap_or(p) == name)
    };
    Grid::new("rechte").num_columns(6).striped(true).spacing(vec2(14.0, 4.0)).show(ui, |ui| {
        ui.label("");
        ui.label(t("All"));
        ACTIONS.iter().for_each(|a| {
            ui.label(t(a.1));
        });
        ui.end_row();
        for (kind, text) in TYPES {
            ui.label(t(text));
            let names: Vec<String> =
                ACTIONS.iter().filter(|a| exists(kind, a.0)).map(|a| format!("{}_{kind}", a.0)).collect();
            let has = |list: &[Value], n: &str| list.iter().any(|v| v == n);
            let mut all = names.iter().all(|n| has(list, n) || from_group(n));
            if ui.checkbox(&mut all, "").changed() {
                list.retain(|v| !names.iter().any(|n| v == n.as_str()));
                if all {
                    list.extend(names.iter().map(|n| Value::from(n.as_str())));
                }
            }
            for (action, _) in ACTIONS {
                if !exists(kind, action) {
                    ui.label("");
                    continue;
                }
                let name = format!("{action}_{kind}");
                let fixed = from_group(&name);
                let mut on = fixed || has(list, &name);
                let response = ui.add_enabled(!fixed, egui::Checkbox::without_text(&mut on));
                if fixed {
                    response.on_disabled_hover_text(t("Inherited from group"));
                } else if response.changed() {
                    if on { list.push(name.into()) } else { list.retain(|v| *v != name) }
                }
            }
            ui.end_row();
        }
    });
}

const USER: &[Field] = &[
    Field::new("username", n("Username"), Input::Text),
    Field::new("email", n("Email"), Input::Text),
    Field::new("password", n("Password"), Input::Secret),
    Field::new("first_name", n("First name"), Input::Text),
    Field::new("last_name", n("Last name"), Input::Text),
    Field::new("is_active", n("Active"), Input::Bool),
    Field::new("is_staff", n("Admin"), Input::Bool).hint(n("Access system status, logs, Django backend")),
    Field::new("is_superuser", n("Superuser"), Input::Bool)
        .hint(n("Grants all permissions and can view all objects")),
    Field::new("groups", n("Groups"), Input::Many(Kind::Group)),
];

pub struct People;

impl View for People {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Users & groups"), |_, _| {});
        page(ui, 900.0, |ui| {
            if cx.session.can("view_user") {
                list(ui, cx, Kind::User, t("Users"), t("Add User"));
            }
            if cx.session.can("view_group") {
                list(ui, cx, Kind::Group, t("Groups"), t("Add Group"));
            }
        });
    }
}

fn list(ui: &mut Ui, cx: &mut Cx, kind: Kind, heading: &str, add: &str) {
    section(ui, heading);
    if cx.session.can(&format!("add_{}", kind.right())) && theme::text_button(ui, icon::PLUS, add).clicked() {
        let draft = match kind {
            Kind::User => json!({ "username": "", "is_active": true, "groups": [], "user_permissions": [] }),
            _ => json!({ "name": "", "permissions": [] }),
        };
        cx.open(Editor { kind, draft });
    }
    let groups = cx.store.list(Kind::Group);
    let items = cx.store.list(kind);
    for o in &items.items {
        line(
            ui,
            cx,
            |ui, cx| {
                if edit_buttons(ui, cx, kind, o) {
                    cx.open(Editor { kind, draft: o.clone() });
                }
            },
            |ui, _| {
                ui.vertical(|ui| {
                    ui.label(label(o));
                    let text = if kind == Kind::User {
                        let mut parts = vec![format!("{} {}", o.text("first_name"), o.text("last_name"))];
                        parts.extend(o.ids("groups").iter().map(|id| groups.name(*id)));
                        for (key, text) in [("is_superuser", t("Superuser")), ("is_mfa_enabled", "2FA")] {
                            if o.flag(key) {
                                parts.push(text.to_owned());
                            }
                        }
                        if !o.flag("is_active") {
                            parts.push(t("Inactive").to_owned());
                        }
                        parts.retain(|p| !p.trim().is_empty());
                        parts.join("  ·  ")
                    } else {
                        count(o.list("permissions").len() as u64, "{} permission", "{} permissions")
                    };
                    if !text.is_empty() {
                        muted(ui, text.trim());
                    }
                });
            },
        );
    }
    if items.items.is_empty() {
        muted(ui, t("Nothing here yet."));
    }
}

struct Editor {
    kind: Kind,
    draft: Value,
}

impl View for Editor {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let id = self.draft["id"].as_u64();
        let user = self.kind == Kind::User;
        title(
            ui,
            match (user, id) {
                (true, None) => t("Create new user account"),
                (true, _) => t("Edit user account"),
                (false, None) => t("Create new user group"),
                (false, _) => t("Edit user group"),
            },
        );
        let mut body;
        if user {
            form::show(ui, cx, USER, &mut self.draft);
            if let Some(id) = id
                && self.draft.flag("is_mfa_enabled")
                && ui.button(t("Disable two-factor authentication")).clicked()
            {
                let call = Call::post(format!("users/{id}/deactivate_totp/"), json!({}));
                cx.submit(call.refresh("users/").say(t("Two-factor authentication disabled.")));
            }
            section(ui, t("Permissions"));
            if self.draft.flag("is_superuser") {
                muted(ui, t("Superusers have all permissions."));
            } else {
                let inherited = self.draft.list("inherited_permissions").to_vec();
                rights(ui, &mut self.draft["user_permissions"], &inherited);
            }
            body = form::body(USER, &self.draft);
            body["user_permissions"] = self.draft["user_permissions"].clone();
            // Sternchen stehen für das unveränderte Passwort.
            let password = self.draft.text("password");
            if password.is_empty() || password.chars().all(|c| c == '*') {
                body.as_object_mut().into_iter().for_each(|b| {
                    b.remove("password");
                });
            }
        } else {
            let mut name = self.draft.text("name").to_owned();
            if field(ui, t("Name"), &mut name) {
                self.draft["name"] = name.into();
            }
            section(ui, t("Permissions"));
            rights(ui, &mut self.draft["permissions"], &[]);
            body = json!({ "name": self.draft["name"], "permissions": self.draft["permissions"] });
        }
        if buttons(ui, cx, t("Save"), !label(&self.draft).trim().is_empty()) {
            let path = self.kind.path();
            let call = match id {
                Some(id) => Call::patch(format!("{path}{id}/"), body),
                None => Call::post(path, body),
            };
            // Eigene Rechte können sich geändert haben.
            let backend = cx.backend.clone();
            let call = call.refresh("users/").refresh("groups/").say(t("Saved."));
            cx.submit(call.then(move |_, _| backend.check_soon()));
        }
    }

    fn width(&self) -> f32 {
        620.0
    }
}

#[derive(Default)]
pub struct Profile {
    draft: Option<Value>,
    password: String,
    repeat: String,
    code: String,
    codes: Vec<String>,
    setup: bool,
}

impl Profile {
    fn save(&mut self, cx: &mut Cx, draft: &Value) {
        let mut body = json!({
            "email": draft["email"], "first_name": draft["first_name"], "last_name": draft["last_name"],
        });
        let new_password = !self.password.is_empty();
        if new_password {
            body["password"] = self.password.clone().into();
        }
        self.password.clear();
        self.repeat.clear();
        self.draft = None;
        let backend = cx.backend.clone();
        let call = Call::patch("profile/", body).refresh("profile/").say(t("Profile updated successfully"));
        cx.call(call.then(move |_, _| backend.check_soon()));
    }

    fn token(ui: &mut Ui, cx: &mut Cx, profile: &Value) {
        section(ui, t("API Auth Token"));
        muted(ui, t("The app itself also uses this token. A new one logs out all other apps that use it."));
        ui.horizontal(|ui| {
            if theme::text_button(ui, icon::COPY, t("Copy token")).clicked() {
                cx.copy(ui, profile.text("auth_token"));
            }
            if theme::text_button(ui, icon::REFRESH, t("Regenerate auth token")).clicked() {
                let call = Call::post("profile/generate_auth_token/", json!({})).refresh("profile/").then(
                    |app, value| {
                        if let Some(token) = value.as_str() {
                            app.use_token(token.to_owned());
                        }
                    },
                );
                let text = t("Warning: changing the token cannot be undone");
                cx.confirm(t("Regenerate token?"), text, t("Regenerate"), call);
            }
        });
    }

    fn two_factor(&mut self, ui: &mut Ui, cx: &mut Cx, profile: &Value) {
        section(ui, t("Two-factor Authentication"));
        if !self.codes.is_empty() {
            let c = theme::of(ui);
            ui.colored_label(c.warn, t("Recovery codes will not be shown again, make sure to save them."));
            let text = self.codes.join("\n");
            ui.monospace(&text);
            if theme::text_button(ui, icon::COPY, t("Copy codes")).clicked() {
                cx.copy(ui, text);
            }
            return;
        }
        if profile.flag("is_mfa_enabled") {
            ui.label(t("Two-factor authentication is on."));
            if ui.button(t("Disable Two-factor Authentication")).clicked() {
                let call = Call::delete("profile/totp/")
                    .refresh("profile/")
                    .say(t("Two-factor authentication disabled."));
                cx.confirm(
                    t("Disable Two-factor Authentication"),
                    t("Logging in then only needs the password."),
                    t("Disable"),
                    call,
                );
            }
            return;
        }
        if !self.setup {
            if ui.button(t("Set up…")).clicked() {
                self.setup = true;
                cx.store.refresh("profile/totp/");
            }
            return;
        }
        let Some(totp) = cx.store.get_fresh("profile/totp/") else {
            return muted(ui, t("Loading..."));
        };
        ui.label(t("Scan the QR code with your authenticator app and then enter the code below"));
        qr(ui, totp.text("url"));
        ui.horizontal(|ui| {
            ui.label(t("Authenticator secret"));
            ui.monospace(totp.text("secret"));
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.code).hint_text(t("Code")).desired_width(120.0));
            if theme::primary_button(ui, t("Enable")).clicked() {
                let body = json!({ "secret": totp["secret"], "code": self.code.trim() });
                self.code.clear();
                cx.call(Call::post("profile/totp/", body).refresh("profile/?").then(|app, v| {
                    if !v.flag("success") {
                        return app.say(t("The code is not correct."));
                    }
                    app.store.refresh("profile/");
                    let codes: Vec<String> = v
                        .list("recovery_codes")
                        .iter()
                        .filter_map(|c| c.as_str().map(str::to_owned))
                        .collect();
                    app.with_page::<Profile>(|p| {
                        p.codes = codes;
                        p.setup = false;
                    });
                }));
            }
        });
    }

    fn social(ui: &mut Ui, cx: &mut Cx, profile: &Value) {
        let accounts = profile.list("social_accounts");
        let providers = cx.store.get("profile/social_account_providers/").unwrap_or_default();
        let providers = providers.as_array().cloned().unwrap_or_default();
        if accounts.is_empty() && providers.is_empty() {
            return;
        }
        section(ui, t("Connected social accounts"));
        for a in accounts {
            ui.horizontal(|ui| {
                ui.label(format!("{} ({})", a.text("name"), a.text("provider")));
                if ui.button(t("Disconnect")).clicked() {
                    let call = Call::post("profile/disconnect_social_account/", json!({ "id": a["id"] }));
                    let text = t("Warning: disconnecting social accounts cannot be undone");
                    cx.confirm(t("Disconnect?"), text, t("Disconnect"), call.refresh("profile/"));
                }
            });
        }
        // Anmelden bei fremden Diensten geht nur im Browser.
        for p in &providers {
            if theme::text_button(ui, icon::OPEN, &tf("Connect {}", &[&p.text("name")])).clicked() {
                let url = p.text("login_url").to_owned();
                if url.starts_with("http") {
                    crate::mac::open(url);
                } else if let Some(client) = cx.backend.client() {
                    let client: Client = client;
                    crate::mac::open(client.web_url(url.trim_start_matches('/')));
                }
            }
        }
    }
}

/// Malt den QR-Code; der Server liefert ihn sonst nur als SVG.
fn qr(ui: &mut Ui, text: &str) {
    let Ok(code) = qrcode::QrCode::new(text) else { return };
    let (width, cells) = (code.width(), code.to_colors());
    let (rect, _) = ui.allocate_exact_size(vec2(190.0, 190.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 6.0, egui::Color32::WHITE);
    let cell = (rect.width() - 20.0) / width as f32;
    for (i, color) in cells.iter().enumerate() {
        if *color == qrcode::Color::Dark {
            let at = rect.min + vec2(10.0 + (i % width) as f32 * cell, 10.0 + (i / width) as f32 * cell);
            let dot = egui::Rect::from_min_size(at, vec2(cell + 0.3, cell + 0.3));
            ui.painter().rect_filled(dot, 0.0, egui::Color32::BLACK);
        }
    }
}

impl View for Profile {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let name = cx.session.user.text("username").to_owned();
        header(ui, cx, &tf("Profile: {}", &[&name]), |ui, cx| {
            if theme::text_button(ui, icon::LOGOUT, t("Log out…")).clicked() {
                cx.run(|app| app.command(crate::menu::Command::Logout));
            }
        });
        let Some(profile) = cx.store.get("profile/") else { return waiting(ui, cx, "profile/") };
        page(ui, 520.0, |ui| {
            let mut draft = self.draft.clone().unwrap_or_else(|| (*profile).clone());
            for (key, text) in
                [("email", t("Email")), ("first_name", t("First name")), ("last_name", t("Last name"))]
            {
                let mut value = draft.text(key).to_owned();
                if field(ui, text, &mut value) {
                    draft[key] = value.into();
                    self.draft = Some(draft.clone());
                }
            }
            if profile.flag("has_usable_password") {
                secret(ui, t("New password"), &mut self.password);
                if !self.password.is_empty() {
                    secret(ui, t("Confirm Password"), &mut self.repeat);
                    if self.repeat != self.password {
                        ui.colored_label(theme::of(ui).danger, t("Passwords must match"));
                    }
                }
            }
            let ready = (self.draft.is_some() || !self.password.is_empty())
                && (self.password.is_empty() || self.password == self.repeat);
            if ui.add_enabled_ui(ready, |ui| theme::primary_button(ui, t("Save")).clicked()).inner {
                self.save(cx, &draft);
            }
            ui.add_space(10.0);
            Self::token(ui, cx, &profile);
            ui.add_space(10.0);
            self.two_factor(ui, cx, &profile);
            ui.add_space(10.0);
            Self::social(ui, cx, &profile);
        });
    }
}
