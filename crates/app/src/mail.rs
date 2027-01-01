//! E-Mail-Konten, Regeln und verarbeitete Mails.

use std::collections::BTreeSet;

use eframe::egui::{self, Ui};
use serde_json::{Value, json};

use crate::fields::Permissions;
use crate::form::{self, Edit, Field, Input, default_rights};
use crate::i18n::{date_time, n, t, tf};
use crate::manage::{edit_buttons, line};
use crate::store::{Call, Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::{Cx, View, buttons, header, muted, page, pager, section, title, toggle};

const ACCOUNT: &[Field] = &[
    Field::new("name", n("Name"), Input::Text),
    Field::new("imap_server", n("IMAP Server"), Input::Text),
    Field::new("imap_port", n("IMAP Port"), Input::Integer),
    Field::new(
        "imap_security",
        n("IMAP Security"),
        Input::Numbers(&[(1, n("No encryption")), (2, n("SSL")), (3, n("STARTTLS"))]),
    ),
    Field::new("username", n("Username"), Input::Text),
    Field::new("password", n("Password"), Input::Secret),
    Field::new("is_token", n("Password is token"), Input::Bool)
        .hint(n("Check if the password above is a token used for authentication")),
    Field::new("character_set", n("Character Set"), Input::Text),
];

const WILDCARDS: &str =
    n("Optional. Wildcards e.g. *.pdf or *invoice* allowed. Can be comma-separated list. Case insensitive.");

fn with_files(v: &Value) -> bool {
    v["consumption_scope"] != 2
}

const RULE: &[Field] = &[
    Field::new("name", n("Name"), Input::Text),
    Field::new("account", n("Account"), Input::One(Kind::MailAccount)),
    Field::new("enabled", n("Enabled"), Input::Bool),
    Field::new("order", n("Order"), Input::Integer),
    Field::new("stop_processing", n("Stop further processing"), Input::Bool)
        .hint(n("Stop processing further rules if this rule queues any document(s).")),
    Field::new("folder", n("Folder"), Input::Text).hint(n(
        "Subfolders must be separated by a delimiter, often a dot ('.') or slash ('/'), but it varies by mail server.",
    )),
    Field::new("maximum_age", n("Maximum age (days)"), Input::Integer),
    Field::new("filter_from", n("Filter from"), Input::Text),
    Field::new("filter_to", n("Filter to"), Input::Text),
    Field::new("filter_subject", n("Filter subject"), Input::Text),
    Field::new("filter_body", n("Filter body"), Input::Text),
    Field::new(
        "consumption_scope",
        n("Consumption scope"),
        Input::Numbers(&[
            (1, n("Only process attachments")),
            (2, n("Process message as .eml")),
            (3, n("Process message as .eml and attachments separately")),
        ]),
    ),
    Field::new(
        "attachment_type",
        n("Attachment type"),
        Input::Numbers(&[
            (1, n("Only process attachments")),
            (2, n("Process all files, including 'inline' attachments")),
        ]),
    )
    .when(with_files),
    Field::new(
        "pdf_layout",
        n("PDF layout"),
        Input::Numbers(&[
            (0, n("System default")),
            (1, n("Text, then HTML")),
            (2, n("HTML, then text")),
            (3, n("HTML only")),
            (4, n("Text only")),
        ]),
    )
    .when(|v| v["consumption_scope"] != 1),
    Field::new("filter_attachment_filename_include", n("Include only files matching"), Input::Text)
        .hint(WILDCARDS)
        .when(with_files),
    Field::new("filter_attachment_filename_exclude", n("Exclude files matching"), Input::Text)
        .hint(WILDCARDS)
        .when(with_files),
    Field::new(
        "action",
        n("Action"),
        Input::Numbers(&[
            (1, n("Delete")),
            (2, n("Move to specified folder")),
            (3, n("Mark as read, don't process read mails")),
            (4, n("Flag the mail, don't process flagged mails")),
            (5, n("Tag the mail with specified tag, don't process tagged mails")),
        ]),
    )
    .hint(n("Only performed if the mail is processed.")),
    Field::new("action_parameter", n("Action parameter"), Input::Text)
        .when(|v| matches!(v["action"].as_i64(), Some(2 | 5))),
    Field::new(
        "assign_title_from",
        n("Assign title from"),
        Input::Numbers(&[
            (1, n("Use subject as title")),
            (2, n("Use attachment filename as title")),
            (3, n("Do not assign title from this rule")),
        ]),
    ),
    Field::new("assign_owner_from_rule", n("Assign owner from rule"), Input::Bool),
    Field::new("assign_tags", n("Assign tags"), Input::Many(Kind::Tag)),
    Field::new("assign_document_type", n("Assign document type"), Input::One(Kind::DocumentType)),
    Field::new(
        "assign_correspondent_from",
        n("Assign correspondent from"),
        Input::Numbers(&[
            (1, n("Do not assign a correspondent")),
            (2, n("Use mail address")),
            (3, n("Use name (or mail address if not available)")),
            (4, n("Use correspondent selected below")),
        ]),
    ),
    Field::new("assign_correspondent", n("Assign correspondent"), Input::One(Kind::Correspondent))
        .when(|v| v["assign_correspondent_from"] == 4),
];

fn new_rule() -> Value {
    json!({
        "name": "", "account": null, "enabled": true, "order": 0, "stop_processing": false, "folder": "INBOX",
        "maximum_age": 30, "consumption_scope": 1, "attachment_type": 1, "pdf_layout": 0, "action": 3,
        "assign_title_from": 1, "assign_owner_from_rule": true, "assign_tags": [], "assign_correspondent_from": 1,
    })
}

pub struct Mail;

impl View for Mail {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Mail"), |_, _| {});
        page(ui, 900.0, |ui| {
            if cx.session.can("view_mailaccount") {
                accounts(ui, cx);
            }
            if cx.session.can("view_mailrule") {
                rules(ui, cx);
            }
        });
    }
}

fn accounts(ui: &mut Ui, cx: &mut Cx) {
    section(ui, t("Mail accounts"));
    let add = cx.session.can("add_mailaccount");
    ui.horizontal_wrapped(|ui| {
        if add && theme::text_button(ui, icon::PLUS, t("Add Account")).clicked() {
            cx.open(Account::new(cx, None));
        }
        // Google und Microsoft lassen die Anmeldung nur im Browser zu.
        for (key, text) in [
            ("gmail_oauth_url", t("Connect Gmail Account")),
            ("outlook_oauth_url", t("Connect Outlook Account")),
        ] {
            let url = cx.session.setting(key).as_str().unwrap_or_default();
            if add && url.starts_with("http") && theme::text_button(ui, icon::OPEN, text).clicked() {
                crate::mac::open(url);
            }
        }
    });
    let list = cx.store.list(Kind::MailAccount);
    if list.items.is_empty() {
        muted(ui, t("No mail accounts defined."));
    }
    for a in &list.items {
        line(
            ui,
            cx,
            |ui, cx| {
                if edit_buttons(ui, cx, Kind::MailAccount, a) {
                    cx.open(Account::new(cx, Some(a)));
                }
                if cx.session.can("change_mailaccount")
                    && cx.session.owns(a)
                    && theme::icon_button(ui, icon::REFRESH, t("Process Mail")).clicked()
                {
                    let call = Call::post(format!("mail_accounts/{}/process/", a.number("id")), Value::Null);
                    cx.call(call.refresh("tasks/").say(t("Mail is being fetched.")));
                }
            },
            |ui, _| {
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(label(a)).truncate());
                    muted(ui, format!("{}  ·  {}", a.text("username"), a.text("imap_server")));
                });
            },
        );
    }
}

fn rules(ui: &mut Ui, cx: &mut Cx) {
    section(ui, t("Mail rules"));
    if cx.session.can("add_mailrule") && theme::text_button(ui, icon::PLUS, t("Add Rule")).clicked() {
        open_rule(cx, None);
    }
    let accounts = cx.store.list(Kind::MailAccount);
    let list = cx.store.list(Kind::MailRule);
    if list.items.is_empty() {
        muted(ui, t("No mail rules defined."));
    }
    let mut items: Vec<&Value> = list.items.iter().collect();
    items.sort_by_key(|r| r["order"].as_i64());
    for r in items {
        line(
            ui,
            cx,
            |ui, cx| {
                if edit_buttons(ui, cx, Kind::MailRule, r) {
                    open_rule(cx, Some(r));
                }
                if cx.session.can("add_mailrule") && theme::icon_button(ui, icon::COPY, t("Copy")).clicked() {
                    let mut new = r.clone();
                    new["id"] = Value::Null;
                    new["name"] = tf("{} (copy)", &[&label(r)]).into();
                    open_rule(cx, Some(&new));
                }
                if cx.session.can("view_processedmail")
                    && theme::icon_button(ui, icon::HISTORY, t("View Processed Mail")).clicked()
                {
                    cx.open(Processed {
                        rule: r.number("id"),
                        name: label(r).to_owned(),
                        page: 1,
                        chosen: BTreeSet::new(),
                    });
                }
                let mut on = r.flag("enabled");
                let can = cx.session.can("change_mailrule") && cx.session.can_change(r);
                if ui.add_enabled_ui(can, |ui| toggle(ui, &mut on, t("Enabled"))).inner {
                    let path = format!("mail_rules/{}/", r.number("id"));
                    cx.call(Call::patch(path, json!({ "enabled": on })).refresh("mail_rules/"));
                }
            },
            |ui, _| {
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(label(r)).truncate());
                    muted(ui, format!("{}  ·  {}", accounts.name(r.number("account")), r.text("folder")));
                });
            },
        );
    }
}

fn rights(cx: &Cx, object: Option<&Value>) -> Option<Permissions> {
    match object {
        Some(o) if !o["id"].is_null() => cx.session.owns(o).then(|| Permissions::of(o)),
        _ => Some(default_rights(cx)),
    }
}

fn open_rule(cx: &mut Cx, rule: Option<&Value>) {
    let is_new = rule.is_none_or(|r| r["id"].is_null());
    let heading = if is_new { t("Create new mail rule") } else { t("Edit mail rule") };
    let rights = rights(cx, rule);
    cx.open(Edit::new(heading, "mail_rules/", RULE, rule.cloned().unwrap_or_else(new_rule), rights));
}

/// Konto mit Knopf zum Testen der Verbindung.
struct Account {
    draft: Value,
    rights: Option<Permissions>,
    /// Zuletzt getestete Angaben.
    tested: Option<Value>,
}

impl Account {
    fn new(cx: &Cx, account: Option<&Value>) -> Self {
        let new = json!({
            "name": "", "imap_server": "", "imap_port": 993, "imap_security": 2, "username": "",
            "password": "", "is_token": false, "character_set": "UTF-8",
        });
        Self { draft: account.cloned().unwrap_or(new), rights: rights(cx, account), tested: None }
    }
}

impl View for Account {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let id = self.draft["id"].as_u64();
        title(ui, if id.is_none() { t("Create new mail account") } else { t("Edit mail account") });
        form::show(ui, cx, ACCOUNT, &mut self.draft);
        if let Some(rights) = &mut self.rights {
            ui.collapsing(t("Permissions"), |ui| rights.show(ui, cx));
        }
        let mut body = form::body(ACCOUNT, &self.draft);
        if let Some(rights) = &self.rights {
            rights.write(&mut body);
        }
        ui.horizontal(|ui| {
            if ui.button(t("Test")).clicked() {
                let mut test = form::body(ACCOUNT, &self.draft);
                // Mit der Nummer nimmt der Server das gespeicherte Passwort, wenn es nicht geändert wurde.
                if let Some(id) = id {
                    test["id"] = id.into();
                }
                test["account_type"] = self.draft.get("account_type").cloned().unwrap_or(1.into());
                cx.store.refresh("mail_accounts/test/");
                self.tested = Some(test);
            }
            if let Some(test) = &self.tested {
                let key = format!("post:mail_accounts/test/ {test}");
                let ok = cx.store.post("mail_accounts/test/", test).is_some_and(|v| v.flag("success"));
                let c = theme::of(ui);
                if cx.store.is_loading(&key) {
                    ui.spinner();
                } else if ok {
                    ui.colored_label(c.primary, t("Successfully connected to the mail server"));
                } else if let Some(text) = cx.store.error(&key) {
                    ui.colored_label(
                        c.danger,
                        format!("{} {text}", t("Unable to connect to the mail server")),
                    );
                }
            }
        });
        if buttons(ui, cx, t("Save"), !self.draft.text("name").trim().is_empty()) {
            let call = match id {
                Some(id) => Call::patch(format!("mail_accounts/{id}/"), body),
                None => Call::post("mail_accounts/", body),
            };
            cx.submit(call.refresh("mail_accounts/").say(t("Saved.")));
        }
    }

    fn width(&self) -> f32 {
        500.0
    }
}

struct Processed {
    rule: u64,
    name: String,
    page: u64,
    chosen: BTreeSet<u64>,
}

impl View for Processed {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, &tf("Processed Mail for {}", &[&self.name]));
        let path =
            format!("processed_mail/?rule={}&page={}&page_size=50&ordering=-processed", self.rule, self.page);
        let list = cx.store.get(&path).unwrap_or_default();
        if list.list("results").is_empty() {
            let text = if cx.store.is_loading(&path) {
                t("Loading...")
            } else {
                t("No processed email messages found.")
            };
            muted(ui, text);
        }
        let can = cx.session.can("delete_processedmail");
        for m in list.list("results") {
            let id = m.number("id");
            ui.horizontal(|ui| {
                if can {
                    let mut on = self.chosen.contains(&id);
                    if ui.checkbox(&mut on, "").changed() {
                        if on {
                            self.chosen.insert(id)
                        } else {
                            self.chosen.remove(&id)
                        };
                    }
                }
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(m.text("subject")).truncate());
                    let text = format!(
                        "{}  ·  {}  ·  {}",
                        date_time(m.text("received")),
                        m.text("folder"),
                        m.text("status")
                    );
                    muted(ui, text);
                    if !m.text("error").is_empty() {
                        ui.colored_label(theme::of(ui).danger, m.text("error"));
                    }
                });
            });
            ui.separator();
        }
        if pager(ui, &mut self.page, 50, list.number("count")) {
            self.chosen.clear();
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if !self.chosen.is_empty() && theme::danger_button(ui, t("Delete selected")).clicked() {
                let call = Call::post("processed_mail/bulk_delete/", json!({ "mail_ids": self.chosen }));
                cx.call(call.refresh("processed_mail/").say(t("Deleted.")));
                self.chosen.clear();
            }
            if ui.button(t("Close")).clicked() {
                cx.close();
            }
        });
        if can {
            muted(ui, t("Deleted entries are processed again the next time the mail is fetched."));
        }
    }

    fn width(&self) -> f32 {
        620.0
    }
}
