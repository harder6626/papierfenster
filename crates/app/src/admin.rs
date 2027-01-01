//! Papierkorb, Teilen-Links, Aufgaben, Protokolle, Server-Konfiguration und Systemstatus.

use std::collections::BTreeSet;
use std::time::Duration;

use eframe::egui::{self, RichText, ScrollArea, Ui};
use paperless_api::Client;
use serde_json::{Value, json};

use crate::config_fields::FIELDS;
use crate::document::web_url;
use crate::form::{Field, Input};
use crate::i18n::{bytes, count, date_time, n, number, t, tf};
use crate::manage::line;
use crate::shell::Route;
use crate::store::{Call, Json, query};
use crate::theme::{self, icon};
use crate::view::{Cx, View, choice, header, hint, muted, page, pager, section, waiting};

// ---- Papierkorb ----

#[derive(Default)]
pub struct Trash {
    page: u64,
    chosen: BTreeSet<u64>,
}

impl View for Trash {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.page = self.page.max(1);
        let path = format!("trash/?page={}&page_size=50", self.page);
        let list = cx.store.get_fresh(&path);
        let can = cx.session.can("delete_document");
        header(ui, cx, t("Trash"), |ui, cx| {
            let total = list.as_ref().map_or(0, |l| l.number("count"));
            if total == 0 {
                return;
            }
            let some = !self.chosen.is_empty();
            let (what, body) = if some {
                (self.chosen.len() as u64, json!({ "documents": self.chosen, "action": "empty" }))
            } else {
                (total, json!({ "action": "empty" }))
            };
            let text = if some { t("Delete selected") } else { t("Empty trash") };
            if can && theme::danger_button(ui, text).clicked() {
                let text = count(
                    what,
                    "{} document will be permanently deleted.",
                    "{} documents will be permanently deleted.",
                );
                let call = Call::post("trash/", body).refresh("trash/").refresh("statistics/");
                cx.confirm(t("Confirm delete"), text, t("Delete"), call.say(t("Deleted.")));
                self.chosen.clear();
            }
            if some && theme::primary_button(ui, t("Restore selected")).clicked() {
                restore(cx, self.chosen.iter().copied().collect());
                self.chosen.clear();
            }
        });
        let days = cx.session.setting("trash_delay").as_u64().unwrap_or(30);
        muted(ui, tf("Documents are deleted for good {} days after they were moved here.", &[&days]));
        ui.add_space(8.0);
        let Some(list) = list else { return waiting(ui, cx, &path) };
        if list.list("results").is_empty() {
            return hint(ui, t("The trash is empty."));
        }
        if pager(ui, &mut self.page, 50, list.number("count")) {
            self.chosen.clear();
        }
        page(ui, 900.0, |ui| {
            for doc in list.list("results") {
                let id = doc.number("id");
                line(
                    ui,
                    cx,
                    |ui, cx| {
                        if theme::icon_button(ui, icon::RESTORE, t("Restore")).clicked() {
                            restore(cx, vec![id]);
                        }
                    },
                    |ui, _| {
                        let mut on = self.chosen.contains(&id);
                        if ui.checkbox(&mut on, "").changed() {
                            if on {
                                self.chosen.insert(id)
                            } else {
                                self.chosen.remove(&id)
                            };
                        }
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(doc.text("title")).truncate());
                            muted(ui, tf("Deleted {}", &[&date_time(doc.text("deleted_at"))]));
                        });
                    },
                );
            }
        });
    }
}

fn restore(cx: &mut Cx, ids: Vec<u64>) {
    let call = Call::post("trash/", json!({ "documents": ids, "action": "restore" }));
    cx.call(call.refresh("trash/").refresh("documents/").refresh("statistics/").say(t("Restored.")));
}

// ---- Teilen-Links ----

#[derive(Default)]
pub struct ShareLinks {
    bundles: bool,
    page: u64,
}

impl View for ShareLinks {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Share links"), |_, _| {});
        let before = self.bundles;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.bundles, false, t("Documents"));
            ui.selectable_value(&mut self.bundles, true, t("Bundles"));
        });
        if before != self.bundles {
            self.page = 1;
        }
        ui.add_space(6.0);
        self.page = self.page.max(1);
        let base = if self.bundles { "share_link_bundles/" } else { "share_links/" };
        let path = format!("{base}?page={}&page_size=50&ordering=-created", self.page);
        // Pakete packt der Server im Hintergrund.
        let list = cx.store.live(&path, Duration::from_secs(if self.bundles { 5 } else { 60 }));
        let Some(list) = list else { return waiting(ui, cx, &path) };
        if list.list("results").is_empty() {
            return hint(ui, t("No share links yet."));
        }
        pager(ui, &mut self.page, 50, list.number("count"));
        page(ui, 900.0, |ui| {
            for link in list.list("results") {
                line(ui, cx, |ui, cx| self.actions(ui, cx, base, link), |ui, cx| self.about(ui, cx, link));
            }
        });
    }
}

impl ShareLinks {
    fn actions(&self, ui: &mut Ui, cx: &mut Cx, base: &'static str, link: &Value) {
        let right = if self.bundles { "delete_sharelinkbundle" } else { "delete_sharelink" };
        let id = link.number("id");
        if cx.session.can(right) && theme::icon_button(ui, icon::TRASH, t("Delete")).clicked() {
            let call = Call::delete(format!("{base}{id}/")).refresh("share_link").refresh("documents/");
            cx.confirm(
                t("Delete link?"),
                t("The link then no longer works."),
                t("Delete"),
                call.say(t("Deleted.")),
            );
        }
        if link.text("status") == "failed" && theme::icon_button(ui, icon::REFRESH, t("Retry")).clicked() {
            cx.call(
                Call::post(format!("share_link_bundles/{id}/rebuild/"), json!({}))
                    .refresh("share_link_bundles/"),
            );
        }
        if theme::icon_button(ui, icon::COPY, t("Copy link")).clicked() {
            let url = web_url(cx, &format!("share/{}", link.text("slug")));
            cx.copy(ui, url);
        }
    }

    fn about(&self, ui: &mut Ui, cx: &mut Cx, link: &Value) {
        ui.vertical(|ui| {
            let mut parts = vec![tf("Created {}", &[&date_time(link.text("created"))])];
            if self.bundles {
                ui.label(count(link.number("document_count"), "{} document", "{} documents"));
                parts.push(
                    match link.text("status") {
                        "pending" => t("Pending"),
                        "processing" => t("Processing"),
                        "ready" => t("Ready"),
                        _ => t("Failed"),
                    }
                    .to_owned(),
                );
                if link.number("size_bytes") > 0 {
                    parts.push(bytes(link.number("size_bytes")));
                }
            } else if ui.add(egui::Link::new(link.text("document_title"))).clicked() {
                cx.go(Route::Document(link.number("document")));
            }
            let end = link.text("expiration");
            parts.push(if end.is_empty() {
                t("Never expires").to_owned()
            } else {
                tf("Expires {}", &[&date_time(end)])
            });
            parts.push(
                if link.text("file_version") == "original" { t("Original") } else { t("Archive version") }
                    .to_owned(),
            );
            muted(ui, parts.join("  ·  "));
        });
    }
}

// ---- Aufgaben ----

const TASK_TYPES: &[(&str, &str)] = &[
    ("consume_file", n("Consume File")),
    ("train_classifier", n("Train Classifier")),
    ("sanity_check", n("Sanity Check")),
    ("index_optimize", n("Index Optimize")),
    ("mail_fetch", n("Mail Fetch")),
    ("llm_index", n("LLM Index")),
    ("empty_trash", n("Empty Trash")),
    ("check_workflows", n("Check Workflows")),
    ("bulk_update", n("Bulk Update")),
    ("reprocess_document", n("Reprocess Document")),
    ("build_share_link", n("Build Share Link")),
    ("bulk_delete", n("Bulk Delete")),
    ("apply_ai_suggestions", n("Apply AI Suggestions")),
];

const SOURCES: &[(&str, &str)] = &[
    ("scheduled", n("Scheduled")),
    ("web_ui", n("Web UI")),
    ("api_upload", n("API Upload")),
    ("folder_consume", n("Folder Consume")),
    ("email_consume", n("Email Consume")),
    ("system", n("System")),
    ("manual", n("Manual")),
];

const SECTIONS: [(&str, &str, &[&str]); 4] = [
    ("all", n("All"), &[]),
    ("needs_attention", n("Needs attention"), &["failure", "revoked"]),
    ("in_progress", n("In progress"), &["pending", "started"]),
    ("completed", n("Recently completed"), &["success"]),
];

#[derive(Default)]
pub struct Tasks {
    section: usize,
    kind: String,
    source: String,
    name: String,
    page: u64,
    open: BTreeSet<u64>,
    chosen: BTreeSet<u64>,
}

fn named<'a>(list: &[(&str, &'static str)], key: &'a str) -> &'a str {
    list.iter().find(|x| x.0 == key).map_or(key, |x| t(x.1))
}

impl Tasks {
    fn path(&self) -> String {
        let mut pairs = vec![("acknowledged", "false".to_owned()), ("page_size", "50".into())];
        pairs.push(("page", self.page.to_string()));
        for status in SECTIONS[self.section].2 {
            pairs.push(("status", (*status).into()));
        }
        for (key, value) in
            [("task_type", &self.kind), ("trigger_source", &self.source), ("name", &self.name)]
        {
            if !value.trim().is_empty() {
                pairs.push((key, value.trim().to_owned()));
            }
        }
        query("tasks/", &pairs)
    }

    fn filters(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let before = (self.section, self.kind.clone(), self.source.clone(), self.name.clone());
        let counts = cx.store.live("tasks/status_counts/", Duration::from_secs(5)).unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            for (i, (key, text, _)) in SECTIONS.iter().enumerate() {
                let text = format!("{} ({})", t(text), number(counts.number(key)));
                ui.selectable_value(&mut self.section, i, text);
            }
        });
        ui.horizontal_wrapped(|ui| {
            let mut types = vec![(String::new(), t("All types"))];
            types.extend(TASK_TYPES.iter().map(|(k, text)| ((*k).to_owned(), t(text))));
            choice(ui, "art", &mut self.kind, &types);
            let mut sources = vec![(String::new(), t("All sources"))];
            sources.extend(SOURCES.iter().map(|(k, text)| ((*k).to_owned(), t(text))));
            choice(ui, "quelle", &mut self.source, &sources);
            ui.add(egui::TextEdit::singleline(&mut self.name).hint_text(t("Name")).desired_width(180.0));
        });
        if before != (self.section, self.kind.clone(), self.source.clone(), self.name.clone()) {
            self.page = 1;
            self.chosen.clear();
        }
    }

    fn task(&mut self, ui: &mut Ui, cx: &mut Cx, task: &Value) {
        let id = task.number("id");
        let c = theme::of(ui);
        let can = cx.session.can("change_paperlesstask");
        let data = &task["input_data"];
        let name = match data.text("filename") {
            "" => named(TASK_TYPES, task.text("task_type")).to_owned(),
            name => name.to_owned(),
        };
        line(
            ui,
            cx,
            |ui, cx| {
                if can && theme::icon_button(ui, icon::CHECK, t("Dismiss")).clicked() {
                    dismiss(cx, json!({ "tasks": [id] }));
                }
                if let Some(doc) = task.ids("related_document_ids").first()
                    && theme::icon_button(ui, icon::OPEN, t("Open Document")).clicked()
                {
                    cx.go(Route::Document(*doc));
                }
                let open = self.open.contains(&id);
                let symbol = if open { icon::UP } else { icon::DOWN };
                if theme::icon_button(ui, symbol, t("Details")).clicked() {
                    if open {
                        self.open.remove(&id)
                    } else {
                        self.open.insert(id)
                    };
                }
            },
            |ui, _| {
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
                let (symbol, color) = match task.text("status") {
                    "success" => (icon::CHECK_CIRCLE, c.primary),
                    "failure" | "revoked" => (icon::WARN, c.danger),
                    _ => (icon::REFRESH, c.muted),
                };
                let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                theme::paint_icon(ui.painter(), rect.center(), symbol, 18.0, color);
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(&name).truncate());
                    let text = format!(
                        "{}  ·  {}  ·  {}",
                        named(TASK_TYPES, task.text("task_type")),
                        named(SOURCES, task.text("trigger_source")),
                        date_time(task.text("date_created"))
                    );
                    muted(ui, text);
                    let error = task["result_data"].text("error_message");
                    if !error.is_empty() {
                        ui.add(egui::Label::new(RichText::new(error).size(13.0).color(c.danger)).wrap());
                    }
                });
            },
        );
        if self.open.contains(&id) {
            let mut details =
                json!({ "task_id": task["task_id"], "input": data, "result": task["result_data"] });
            details["duration_seconds"] = task["duration_seconds"].clone();
            let text = serde_json::to_string_pretty(&details).unwrap_or_default();
            ui.add(egui::Label::new(RichText::new(text).monospace().size(12.0)).wrap().selectable(true));
            ui.add_space(6.0);
        }
    }
}

fn dismiss(cx: &mut Cx, body: Value) {
    cx.call(Call::post("tasks/acknowledge/", body).refresh("tasks/"));
}

impl View for Tasks {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.page = self.page.max(1);
        header(ui, cx, t("File tasks"), |ui, cx| {
            if cx.session.can("change_paperlesstask") {
                if !self.chosen.is_empty() && theme::primary_button(ui, t("Dismiss selected")).clicked() {
                    dismiss(cx, json!({ "tasks": self.chosen }));
                    self.chosen.clear();
                }
                if ui.button(t("Dismiss all")).clicked() {
                    let call = Call::post("tasks/acknowledge/", json!({ "all": true })).refresh("tasks/");
                    let text = t("Only the list is cleared. Documents and running tasks are not affected.");
                    cx.confirm(t("Confirm Dismiss All"), text, t("Dismiss"), call);
                }
            }
        });
        self.filters(ui, cx);
        ui.add_space(6.0);
        let path = self.path();
        let Some(list) = cx.store.live(&path, Duration::from_secs(5)) else {
            return waiting(ui, cx, &path);
        };
        if list.list("results").is_empty() {
            return hint(ui, t("No tasks"));
        }
        pager(ui, &mut self.page, 50, list.number("count"));
        page(ui, 960.0, |ui| {
            for task in list.list("results") {
                self.task(ui, cx, task);
            }
        });
    }
}

// ---- Protokolle ----

pub struct Logs {
    name: String,
    lines: u64,
    follow: bool,
    search: String,
}

impl Default for Logs {
    fn default() -> Self {
        Self { name: String::new(), lines: 1000, follow: true, search: String::new() }
    }
}

impl View for Logs {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Logs"), |_, _| {});
        let Some(names) = cx.store.get("logs/") else { return waiting(ui, cx, "logs/") };
        let names: Vec<&str> = names.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if self.name.is_empty() {
            self.name = names.first().map(|n| (*n).to_owned()).unwrap_or_default();
        }
        if self.name.is_empty() {
            return hint(ui, t("Nothing here yet."));
        }
        ui.horizontal_wrapped(|ui| {
            for name in names {
                ui.selectable_value(&mut self.name, name.to_owned(), name);
            }
            let options = [1000, 5000, 20000].map(|n| (n, number(n)));
            let options: Vec<(u64, &str)> = options.iter().map(|(n, text)| (*n, text.as_str())).collect();
            ui.label(t("Lines"));
            choice(ui, "zeilen", &mut self.lines, &options);
            ui.checkbox(&mut self.follow, t("Auto refresh"));
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(t("Search")).desired_width(200.0));
        });
        ui.add_space(6.0);
        let path = format!("logs/{}/?limit={}", self.name, self.lines);
        let every = Duration::from_secs(if self.follow { 5 } else { 3600 });
        let Some(log) = cx.store.live(&path, every) else { return waiting(ui, cx, &path) };
        let wanted = self.search.to_lowercase();
        let lines: Vec<&str> = log
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|l| wanted.is_empty() || l.to_lowercase().contains(&wanted))
            .collect();
        let c = theme::of(ui);
        ScrollArea::both().auto_shrink(false).stick_to_bottom(true).show_rows(
            ui,
            16.0,
            lines.len(),
            |ui, rows| {
                for l in &lines[rows] {
                    let color = if l.contains("[ERROR]") || l.contains("[CRITICAL]") {
                        c.danger
                    } else if l.contains("[WARNING]") {
                        c.warn
                    } else {
                        c.fg
                    };
                    let text = RichText::new(*l).monospace().size(12.0).color(color);
                    ui.add(egui::Label::new(text).extend());
                }
            },
        );
    }
}

// ---- Server-Konfiguration ----

#[derive(Default)]
pub struct ServerConfig {
    section: usize,
    draft: Option<Value>,
}

const SECTIONS_CONFIG: [&str; 4] =
    [n("General Settings"), n("OCR Settings"), n("Barcode Settings"), n("AI Settings")];

impl ServerConfig {
    fn save(&mut self, cx: &mut Cx, id: u64, old: &Value, draft: &Value) {
        let mut body = json!({});
        for (_, _, f) in FIELDS {
            if draft[f.key] != old[f.key] && !matches!(f.input, Input::File) {
                body[f.key] = f.clean(&draft[f.key]);
            }
        }
        let backend = cx.backend.clone();
        let call = Call::patch(format!("config/{id}/"), body).refresh("config/").say(t("Saved."));
        cx.call(call.then(move |app, _| {
            app.with_page::<Self>(|p| p.draft = None);
            backend.check_soon();
        }));
    }

    fn logo(ui: &mut Ui, cx: &mut Cx, id: u64, config: &Value) {
        ui.label(t("Application Logo"));
        ui.horizontal(|ui| {
            if !config.text("app_logo").is_empty() {
                ui.label(config.text("app_logo").rsplit('/').next().unwrap_or_default());
                if theme::icon_button(ui, icon::TRASH, t("Remove")).clicked() {
                    let call = Call::patch(format!("config/{id}/"), json!({ "app_logo": null }));
                    cx.call(call.refresh("config/").say(t("Saved.")));
                }
            }
            if ui.button(t("Choose image…")).clicked() {
                cx.run(move |app| {
                    let pictures = ["png", "jpg", "jpeg", "gif", "webp", "svg"];
                    let dialog = rfd::FileDialog::new().add_filter(t("Images"), &pictures);
                    let Some(file) = dialog.pick_file() else { return };
                    app.backend.clone().request(
                        move |c: Client| async move {
                            c.send_file("PATCH", &format!("config/{id}/"), "app_logo", &file, &[]).await
                        },
                        |app, _| {
                            app.store.refresh("config/");
                            app.say(t("Saved."));
                        },
                    );
                });
            }
        });
        muted(ui, t("Shown on the login page of the web interface."));
    }
}

impl View for ServerConfig {
    fn is_dirty(&self) -> bool {
        self.draft.is_some()
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Configuration"), |_, _| {});
        let Some(all) = cx.store.get("config/") else { return waiting(ui, cx, "config/") };
        let Some(config) = all.get(0) else { return hint(ui, t("Nothing here yet.")) };
        let id = config.number("id");
        muted(
            ui,
            t(
                "These settings apply to the whole server. Empty fields use the value from the server's own configuration.",
            ),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (i, text) in SECTIONS_CONFIG.iter().enumerate() {
                ui.selectable_value(&mut self.section, i, t(text));
            }
        });
        ui.add_space(6.0);
        let mut draft = self.draft.clone().unwrap_or_else(|| config.clone());
        let can = cx.session.can("change_applicationconfiguration");
        if let Some(changed) = &self.draft {
            let changed = changed.clone();
            ui.horizontal(|ui| {
                if theme::primary_button(ui, t("Save")).clicked() {
                    self.save(cx, id, config, &changed);
                }
                if ui.button(t("Discard")).clicked() {
                    self.draft = None;
                    draft = config.clone();
                }
            });
            ui.add_space(6.0);
        }
        let fixed = config.list("externally_configured_variables");
        let before = draft.clone();
        page(ui, 620.0, |ui| {
            for (_, variable, f) in FIELDS.iter().filter(|f| f.0 == SECTIONS_CONFIG[self.section]) {
                if matches!(f.input, Input::File) {
                    if can {
                        Self::logo(ui, cx, id, config);
                    }
                    continue;
                }
                let f: &Field = f;
                ui.add_enabled_ui(can, |ui| f.show(ui, cx, &mut draft));
                if fixed.iter().any(|v| v == variable) {
                    muted(ui, tf("Also set on the server by {}.", &[variable]));
                }
            }
        });
        if draft != before {
            self.draft = Some(draft);
        }
    }
}

// ---- Systemstatus ----

pub struct Status;

impl View for Status {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("System status"), |ui, cx| {
            if theme::icon_button(ui, icon::REFRESH, t("Reload")).clicked() {
                cx.store.refresh("status/");
            }
        });
        let status = cx.store.live("status/", Duration::from_secs(30));
        page(ui, 760.0, |ui| {
            let Some(s) = status else { return waiting(ui, cx, "status/") };
            let (db, tasks, disk) = (&s["database"], &s["tasks"], &s["storage"]);
            section(ui, t("Environment"));
            row(ui, t("Paperless-ngx version"), s.text("pngx_version"));
            let new = cx.store.get("remote_version/").unwrap_or_default();
            if new.flag("update_available") {
                row(ui, t("Update available"), new.text("version"));
            }
            row(ui, t("Install type"), s.text("install_type"));
            row(ui, t("Server OS"), s.text("server_os"));
            let free = tf("{} of {} free", &[&bytes(disk.number("available")), &bytes(disk.number("total"))]);
            row(ui, t("Media storage"), &free);
            section(ui, t("Database"));
            row(ui, t("Type"), db.text("type"));
            state(ui, t("Status"), db.text("status"), "", db.text("error"));
            let open = db["migration_status"].list("unapplied_migrations").len();
            let text = if open == 0 { t("Up to date").to_owned() } else { tf("{} pending", &[&open]) };
            row(ui, t("Migration status"), &text);
            section(ui, t("Tasks Queue"));
            state(ui, t("Redis status"), tasks.text("redis_status"), "", tasks.text("redis_error"));
            state(ui, t("Celery status"), tasks.text("celery_status"), "", tasks.text("celery_error"));
            let sum = &tasks["summary"];
            let text = tf(
                "{} in {} days, {} failed",
                &[
                    &number(sum.number("total_count")),
                    &sum.number("days"),
                    &number(sum.number("failure_count")),
                ],
            );
            row(ui, t("File tasks"), &text);
            section(ui, t("Health"));
            for (key, text, at, run) in [
                ("index", t("Search index"), "index_last_modified", "index_optimize"),
                ("classifier", t("Classifier"), "classifier_last_trained", "train_classifier"),
                ("sanity_check", t("Sanity Checker"), "sanity_check_last_run", "sanity_check"),
                ("llmindex", t("AI index"), "llmindex_last_modified", "llm_index"),
            ] {
                let status = tasks.text(&format!("{key}_status"));
                ui.horizontal(|ui| {
                    let when = tasks.text(at);
                    let when = if when.is_empty() { String::new() } else { date_time(when) };
                    state(ui, text, status, &when, tasks.text(&format!("{key}_error")));
                    if cx.session.is_admin() && status != "DISABLED" && ui.button(t("Run Task")).clicked() {
                        let call = Call::post("tasks/run/", json!({ "task_type": run }));
                        cx.call(call.refresh("tasks/").say(t("Task started.")));
                    }
                });
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if theme::text_button(ui, icon::COPY, t("Copy")).clicked() {
                    cx.copy(ui, serde_json::to_string_pretty(&*s).unwrap_or_default());
                }
                // Gibt es nur als Webseite des Servers.
                if theme::text_button(ui, icon::OPEN, t("Open Django Admin")).clicked() {
                    crate::mac::open(web_url(cx, "admin/"));
                }
            });
        });
    }
}

fn row(ui: &mut Ui, name: &str, value: &str) {
    ui.horizontal(|ui| {
        name_cell(ui, name);
        ui.add(egui::Label::new(value).wrap());
    });
}

fn state(ui: &mut Ui, name: &str, status: &str, more: &str, error: &str) {
    let c = theme::of(ui);
    let (text, color) = match status {
        "OK" => (t("OK"), c.primary),
        "WARNING" => (t("Warning"), c.warn),
        "DISABLED" => (t("Disabled"), c.muted),
        _ => (t("Error"), c.danger),
    };
    ui.horizontal(|ui| {
        name_cell(ui, name);
        ui.colored_label(color, text);
        if !more.is_empty() {
            muted(ui, more);
        }
        if !error.is_empty() {
            ui.add(egui::Label::new(RichText::new(error).color(c.danger)).wrap());
        }
    });
}

fn name_cell(ui: &mut Ui, name: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(200.0, 20.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(200.0);
            ui.label(RichText::new(name).weak());
        },
    );
}
