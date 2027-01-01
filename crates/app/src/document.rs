//! Ein Dokument ansehen und bearbeiten.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Align, Key, Layout, Popup, Rect, RichText, ScrollArea, TextEdit, Ui, vec2};
use paperless_api::{Client, with_query};
use serde_json::{Value, json};

use crate::bulk::{self, Email, ZoneOcr};
use crate::documents::{Selection, unescape};
use crate::fields::{self, Permissions, pick_many, pick_one};
use crate::filter::Rule;
use crate::i18n::{self, bytes, date, date_time, n, t, tf};
use crate::images::versioned;
use crate::offline;
use crate::pdf::Pdf;
use crate::shell::Route;
use crate::store::{Call, Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::{Cx, View, buttons, choice, hint, muted, section, title, waiting};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Details,
    Content,
    Metadata,
    Notes,
    History,
    Versions,
    Permissions,
    Duplicates,
}

/// Was rechts gezeigt wird.
enum Shown {
    Nothing,
    Loading,
    Pdf(Box<Pdf>),
    /// Kein PDF: Bild oder Text.
    Other(PathBuf),
    Failed(String),
}

pub struct Document {
    id: u64,
    tab: Tab,
    /// Gewählte ältere Version; leer = neueste.
    version: Option<u64>,
    /// Stand vom Server und Stand im Formular.
    base: Option<Arc<Value>>,
    edit: Value,
    shown: Shown,
    /// Datei, die `shown` zeigt.
    file: String,
    password: String,
    search: String,
    searching: bool,
    hits: (usize, usize),
    note: String,
    saving: bool,
    suggest_ai: bool,
}

/// Felder, die sich bearbeiten lassen.
const KEYS: [&str; 10] = [
    "title",
    "archive_serial_number",
    "created",
    "correspondent",
    "document_type",
    "storage_path",
    "tags",
    "custom_fields",
    "content",
    "owner",
];

pub fn download(cx: &mut Cx, doc: &Value, version: Option<u64>, original: bool) {
    let id = doc.number("id");
    let mut pairs = vec![];
    if original {
        pairs.push(("original", "true".to_owned()));
    }
    let path = versioned(with_query(&format!("documents/{id}/download/"), &pairs), version);
    let mime = if original || doc["archived_file_name"].is_null() {
        doc.text("mime_type")
    } else {
        "application/pdf"
    };
    let ending = doc.text("original_file_name").rsplit_once('.').map_or("", |e| e.1);
    let ending = if mime == "application/pdf" { "pdf" } else { ending };
    let name = doc.text("title").to_owned() + if ending.is_empty() { "" } else { "." } + ending;
    cx.backend.download("GET", path, None, &name);
}

impl Document {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            tab: Tab::Details,
            version: None,
            base: None,
            edit: Value::Null,
            shown: Shown::Nothing,
            file: String::new(),
            password: String::new(),
            search: String::new(),
            searching: false,
            hits: (0, 0),
            note: String::new(),
            saving: false,
            suggest_ai: false,
        }
    }

    fn changes(&self) -> Value {
        let mut out = json!({});
        let Some(base) = &self.base else { return out };
        for key in KEYS {
            if self.edit[key] != base[key] {
                out[key] = self.edit[key].clone();
            }
        }
        if self.edit["permissions"] != base["permissions"] {
            out["set_permissions"] = self.edit["permissions"].clone();
        }
        out
    }

    fn save(&mut self, cx: &mut Cx, next: Option<Route>) {
        let mut body = self.changes();
        if let Some(list) = body["custom_fields"].as_array_mut() {
            let all = cx.store.list(Kind::CustomField);
            for item in list {
                if let Some(field) = all.get(item.number("field")) {
                    item["value"] = fields::for_server(field, &item["value"]);
                }
            }
        }
        if body["custom_fields"].is_null() {
            body.as_object_mut().map(|o| o.remove("custom_fields"));
        }
        if cx.session.setting("document_editing.remove_inbox_tags").as_bool() == Some(true) {
            body["remove_inbox_tags"] = true.into();
        }
        self.saving = true;
        let id = self.id;
        let path = self.version_path(format!("documents/{id}/"));
        let call =
            Call::patch(path, body).say(t("Document saved.")).refresh("documents/").refresh("statistics/");
        cx.call(
            call.then(move |app, _| {
                app.with_document(id, |d| (d.saving, d.base) = (false, None));
                if let Some(next) = next {
                    app.go(next);
                }
            })
            .failed(move |app| app.with_document(id, |d| d.saving = false)),
        );
    }

    /// Inhalte gehören zu einer bestimmten Version.
    fn version_path(&self, path: String) -> String {
        versioned(path, self.version)
    }

    fn load_file(&mut self, cx: &mut Cx, doc: &Value) {
        let name = offline::file_name(doc, self.version);
        if self.file == name {
            return;
        }
        self.file.clone_from(&name);
        self.shown = Shown::Loading;
        let id = self.id;
        let done = move |app: &mut crate::App, result: Result<PathBuf, String>| {
            app.with_document(id, |d| {
                if d.file == name {
                    d.shown = match result {
                        Ok(path) => match Pdf::open(&path) {
                            Some(pdf) => Shown::Pdf(Box::new(pdf)),
                            None => Shown::Other(path),
                        },
                        Err(text) => Shown::Failed(text),
                    };
                }
            });
        };
        if let Some(path) = cx.backend.cache.file(&self.file) {
            return cx.run(move |app| done(app, Ok(path)));
        }
        if cx.backend.client().is_none() || !cx.backend.is_online() {
            let text = t("This document is not available offline.").to_owned();
            return cx.run(move |app| done(app, Err(text)));
        }
        let (cache, doc, version) = (cx.backend.cache.clone(), doc.clone(), self.version);
        cx.backend.fetch(
            move |c: Client| offline::fetch(c, cache, doc, version),
            move |app, result| done(app, result.map_err(|e| crate::backend::explain(&e))),
        );
    }

    fn top(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &Value, can_edit: bool) {
        let dirty = self.is_dirty();
        ui.horizontal(|ui| {
            ui.set_height(40.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(ui, icon::CLOSE, t("Close")).clicked() {
                    let id = self.id;
                    cx.run(move |app| app.close_document(id));
                }
                if cx.session.can("delete_document")
                    && cx.session.owns(doc)
                    && theme::icon_button(ui, icon::TRASH, t("Move to trash")).clicked()
                {
                    bulk::delete(cx, &Selection::one(self.id));
                }
                self.more(ui, cx, doc, can_edit);
                self.share(ui, cx, doc);
                let loaded = theme::icon_button(ui, icon::DOWNLOAD, t("Download"));
                if doc["archived_file_name"].is_null() {
                    if loaded.clicked() {
                        download(cx, doc, self.version, false);
                    }
                } else {
                    Popup::menu(&loaded).show(|ui| {
                        if ui.button(t("Archived file")).clicked() {
                            download(cx, doc, self.version, false);
                        }
                        if ui.button(t("Original file")).clicked() {
                            download(cx, doc, self.version, true);
                        }
                    });
                }
                if let Shown::Pdf(pdf) = &self.shown {
                    if theme::icon_button(ui, icon::PRINT, t("Print")).clicked() {
                        pdf.print();
                    }
                    if theme::icon_button(ui, icon::SEARCH, t("Search in document")).clicked() {
                        self.searching = !self.searching;
                    }
                }
                let pinned = cx.backend.cache.is_pinned(self.id);
                let (symbol, text) = if pinned {
                    (icon::PIN_ON, t("No longer keep offline"))
                } else {
                    (icon::PIN, t("Keep available offline"))
                };
                if theme::icon_button(ui, symbol, text).clicked() {
                    offline::pin(cx, doc, !pinned);
                }
                let list = cx.neighbors.clone();
                if let Some(at) = list.iter().position(|i| *i == self.id).filter(|_| list.len() > 1) {
                    for (symbol, text, to) in [
                        (icon::RIGHT, t("Next document"), list.get(at + 1)),
                        (icon::LEFT, t("Previous document"), at.checked_sub(1).and_then(|i| list.get(i))),
                    ] {
                        ui.add_enabled_ui(to.is_some(), |ui| {
                            if theme::icon_button(ui, symbol, text).clicked()
                                && let Some(id) = to
                            {
                                cx.go(Route::Document(*id));
                            }
                        });
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let text = if dirty {
                        format!("{} •", doc.text("title"))
                    } else {
                        doc.text("title").to_owned()
                    };
                    ui.add(egui::Label::new(RichText::new(text).font(theme::medium(20.0))).truncate());
                });
            });
        });
    }

    fn share(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &Value) {
        let links = cx.session.can("view_sharelink");
        let mail = cx.session.setting("email_enabled").as_bool() == Some(true);
        let button = theme::icon_button(ui, icon::SHARE, t("Send"));
        Popup::menu(&button).show(|ui| {
            if links && ui.button(t("Share links…")).clicked() {
                cx.open(Links { id: self.id, days: Some(7), archive: !doc["archived_file_name"].is_null() });
            }
            if mail && ui.button(t("Email…")).clicked() {
                cx.open(Email::new(vec![self.id], doc.text("title").to_owned()));
            }
            if ui.button(t("Copy link to document")).clicked() {
                let url = web_url(cx, &format!("documents/{}/details", self.id));
                cx.copy(ui, url);
            }
            if let Shown::Other(path) = &self.shown
                && ui.button(t("Open in default app")).clicked()
            {
                crate::mac::open(path);
            }
            if ui.button(t("Open in browser")).clicked() {
                crate::mac::open(web_url(cx, &format!("documents/{}/details", self.id)));
            }
        });
    }

    fn more(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &Value, can_edit: bool) {
        let button = theme::icon_button(ui, icon::MORE, t("Actions"));
        let is_pdf = doc.text("mime_type") == "application/pdf" || !doc["archived_file_name"].is_null();
        Popup::menu(&button).show(|ui| {
            ui.set_min_width(230.0);
            if ui.button(t("More like this")).clicked() {
                cx.go(Route::Documents(vec![Rule::new(21, &self.id.to_string())]));
            }
            if !can_edit {
                return;
            }
            if ui.button(t("Reprocess")).clicked() {
                bulk::reprocess(cx, &Selection::one(self.id));
            }
            if is_pdf && let Shown::Pdf(pdf) = &self.shown {
                if !pdf.is_locked()
                    && ui.button(t("PDF editor…")).clicked()
                    && let Some(path) = cx.backend.cache.file(&self.file)
                {
                    cx.open(crate::pdfedit::PdfEditor::new(self.id, path, pdf.pages()));
                }
                if ui.button(t("Remove password…")).clicked() {
                    let password = self.password.clone();
                    cx.open(RemovePassword { id: self.id, password, update: true });
                }
            }
            if cx.session.can("view_ocrtemplate") && ui.button(t("Run zone OCR")).clicked() {
                cx.open(ZoneOcr { id: self.id, template: None });
            }
            if ui.button(t("Upload new version…")).clicked() {
                let id = self.id;
                cx.run(move |app| upload_version(app, id));
            }
        });
    }

    fn details(&mut self, ui: &mut Ui, cx: &mut Cx, can_edit: bool) {
        let width = ui.available_width() - 6.0;
        let suggested =
            if can_edit && cx.backend.is_online() { self.suggestions(ui, cx) } else { Value::Null };
        ui.add_enabled_ui(can_edit && !self.saving, |ui| {
            ui.label(t("Title"));
            let mut text = self.edit.text("title").to_owned();
            if ui.add(TextEdit::singleline(&mut text).char_limit(128).desired_width(width)).changed() {
                self.edit["title"] = text.into();
            }
            if let Some(better) =
                suggested["title"].as_str().filter(|s| *s != self.edit.text("title") && !s.is_empty())
                && chip(ui, better)
            {
                self.edit["title"] = better.into();
            }
            ui.add_space(6.0);
            ui.label(t("Archive serial number"));
            ui.horizontal(|ui| {
                let mut text =
                    self.edit["archive_serial_number"].as_u64().map(|n| n.to_string()).unwrap_or_default();
                if ui.add(TextEdit::singleline(&mut text).desired_width(120.0)).changed() {
                    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
                    self.edit["archive_serial_number"] =
                        digits.parse::<u64>().map_or(Value::Null, Value::from);
                }
                if self.edit["archive_serial_number"].is_null() && ui.button(t("Next free number")).clicked()
                {
                    let id = self.id;
                    cx.backend.request(
                        |c: Client| async move { c.get("documents/next_asn/").await },
                        move |app, asn| {
                            app.with_document(id, |d| d.edit["archive_serial_number"] = asn);
                        },
                    );
                }
            });
            ui.add_space(6.0);
            ui.label(t("Date created"));
            let mut day = self.edit.text("created").chars().take(10).collect::<String>();
            if fields::date(ui, &mut day, width) && !day.is_empty() {
                self.edit["created"] = day.clone().into();
            }
            chips(ui, &suggested, "dates", |ui| {
                for other in suggested.list("dates").iter().filter_map(Value::as_str) {
                    if other != day && chip(ui, &date(other)) {
                        self.edit["created"] = other.into();
                    }
                }
            });
            ui.add_space(6.0);
            for (kind, key, plural, text) in [
                (Kind::Correspondent, "correspondent", "correspondents", n("Correspondent")),
                (Kind::DocumentType, "document_type", "document_types", n("Document type")),
                (Kind::StoragePath, "storage_path", "storage_paths", n("Storage path")),
            ] {
                if !cx.session.can(&format!("view_{}", kind.right())) {
                    continue;
                }
                let mut value = self.edit[key].as_u64();
                ui.horizontal(|ui| {
                    ui.label(t(text));
                    if let Some(id) = value {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let rule = match kind {
                                Kind::Correspondent => 3,
                                Kind::DocumentType => 4,
                                _ => 25,
                            };
                            if ui.link(t("Show documents")).clicked() {
                                cx.go(Route::Documents(vec![Rule::new(rule, &id.to_string())]));
                            }
                        });
                    }
                });
                if ui.push_id(key, |ui| pick_one(ui, cx, kind, &mut value, width)).inner {
                    self.edit[key] = json!(value);
                }
                chips(ui, &suggested, plural, |ui| {
                    let names = cx.store.list(kind);
                    for id in suggested.ids(plural) {
                        if value != Some(id) && chip(ui, &names.name(id)) {
                            self.edit[key] = id.into();
                        }
                    }
                });
                ui.add_space(6.0);
            }
            if cx.session.can("view_tag") {
                ui.label(t("Tags"));
                let mut tags = self.edit.ids("tags");
                if ui.push_id("tags", |ui| pick_many(ui, cx, Kind::Tag, &mut tags, width)).inner {
                    self.edit["tags"] = json!(tags);
                }
                chips(ui, &suggested, "tags", |ui| {
                    let names = cx.store.list(Kind::Tag);
                    for id in suggested.ids("tags") {
                        if !tags.contains(&id) && chip(ui, &names.name(id)) {
                            tags.push(id);
                            self.edit["tags"] = json!(tags);
                        }
                    }
                });
                ui.add_space(6.0);
            }
            if cx.session.can("view_customfield") {
                self.custom_fields(ui, cx, width);
            }
        });
        new_names(ui, cx, &suggested);
    }

    fn suggestions(&mut self, ui: &mut Ui, cx: &mut Cx) -> Value {
        let id = self.id;
        let ai = cx.session.ai();
        let source = cx.session.setting("document_editing.suggestion_source").as_str().unwrap_or("ai");
        let (ai_only, ai_never) = (source == "ai", source == "ml");
        let mut found = if ai && ai_only && self.suggest_ai {
            Value::Null
        } else {
            cx.store.get(&format!("documents/{id}/suggestions/")).map_or(Value::Null, |v| (*v).clone())
        };
        if !ai {
            return found;
        }
        let automatic = cx.session.setting("document_editing.auto_suggest").as_bool() != Some(false);
        if automatic && !ai_never && !self.suggest_ai {
            let tags = cx.store.list(Kind::Tag);
            self.suggest_ai = self
                .edit
                .ids("tags")
                .iter()
                .any(|id| tags.get(*id).is_some_and(|tag| tag.flag("is_inbox_tag")));
        }
        let path = format!("documents/{id}/ai_suggestions/");
        if self.suggest_ai {
            match cx.store.get(&path) {
                Some(ai) => merge(&mut found, &ai),
                None if cx.store.error(&path).is_some() => {
                    let text = cx.store.error(&path).unwrap_or_default().to_owned();
                    ui.colored_label(theme::of(ui).danger, text);
                }
                None => muted(ui, t("The AI is reading the document…")),
            }
        } else if theme::text_button(ui, icon::SPARKLE, t("AI suggestions")).clicked() {
            self.suggest_ai = true;
        }
        found
    }

    fn custom_fields(&mut self, ui: &mut Ui, cx: &mut Cx, width: f32) {
        let all = cx.store.list(Kind::CustomField);
        let mut gone = None;
        for (i, item) in self.edit["custom_fields"].as_array_mut().into_iter().flatten().enumerate() {
            let id = item.number("field");
            let Some(field) = all.get(id) else { continue };
            ui.push_id(("zusatz", id), |ui| {
                ui.horizontal(|ui| {
                    ui.label(label(field));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.link(t("Remove")).clicked() {
                            gone = Some(i);
                        }
                    });
                });
                let mut value = item["value"].clone();
                if fields::custom_value(ui, cx, field, &mut value, width) {
                    item["value"] = value;
                }
            });
            ui.add_space(6.0);
        }
        if let (Some(i), Some(list)) = (gone, self.edit["custom_fields"].as_array_mut()) {
            list.remove(i);
        }
        let used: Vec<u64> = self.edit.list("custom_fields").iter().map(|f| f.number("field")).collect();
        let button = theme::text_button(ui, icon::PLUS, t("Custom field"));
        Popup::menu(&button).show(|ui| {
            for field in all.items.iter().filter(|f| !used.contains(&f.number("id"))) {
                let text =
                    format!("{}  ·  {}", label(field), crate::filter::type_name(field.text("data_type")));
                if ui.button(text).clicked()
                    && let Some(list) = self.edit["custom_fields"].as_array_mut()
                {
                    let value = if field.text("data_type") == "boolean" { false.into() } else { Value::Null };
                    list.push(json!({ "field": field.number("id"), "value": value }));
                }
            }
            if cx.session.can("add_customfield") {
                ui.separator();
                if ui.button(t("Create new field…")).clicked() {
                    cx.go(Route::Manage(Kind::CustomField));
                }
            }
        });
    }

    fn metadata(&self, ui: &mut Ui, cx: &mut Cx, doc: &Value) {
        let path = self.version_path(format!("documents/{}/metadata/", self.id));
        let Some(meta) = cx.store.get(&path) else { return waiting(ui, cx, &path) };
        let line = |ui: &mut Ui, name: &str, value: String| {
            if !value.is_empty() {
                muted(ui, name);
                ui.add(egui::Label::new(value).wrap().selectable(true));
                ui.add_space(5.0);
            }
        };
        let size = |key: &str| meta[key].as_u64().map(bytes).unwrap_or_default();
        line(ui, t("Date modified"), date_time(doc.text("modified")));
        line(ui, t("Date added"), date_time(doc.text("added")));
        line(ui, t("Media filename"), meta.text("media_filename").into());
        line(ui, t("Original filename"), meta.text("original_filename").into());
        line(ui, t("Original checksum"), meta.text("original_checksum").into());
        line(ui, t("Original file size"), size("original_size"));
        line(ui, t("Original mime type"), meta.text("original_mime_type").into());
        line(ui, t("Archive checksum"), meta.text("archive_checksum").into());
        line(ui, t("Archive file size"), size("archive_size"));
        line(ui, t("Language"), meta.text("lang").into());
        for code in meta.list("barcodes") {
            line(ui, t("Barcode"), code["value"].as_str().unwrap_or_default().to_owned());
        }
        for (key, text) in [
            ("original_metadata", t("Original document metadata")),
            ("archive_metadata", t("Archived document metadata")),
        ] {
            if !meta.list(key).is_empty() {
                section(ui, text);
                for item in meta.list(key) {
                    line(
                        ui,
                        &format!("{}:{}", item.text("prefix"), item.text("key")),
                        item.text("value").into(),
                    );
                }
            }
        }
    }

    fn notes(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let path = format!("documents/{}/notes/", self.id);
        if cx.session.can("add_note") {
            let edit = TextEdit::multiline(&mut self.note).hint_text(t("Enter note")).desired_rows(3);
            ui.add(edit.desired_width(f32::INFINITY));
            let ready = !self.note.trim().is_empty();
            if ui.add_enabled_ui(ready, |ui| theme::primary_button(ui, t("Add note")).clicked()).inner {
                let id = self.id;
                let call =
                    Call::post(path.clone(), json!({ "note": self.note.trim() })).refresh("documents/");
                cx.call(call.then(move |app, _| app.with_document(id, |d| d.note.clear())));
            }
            ui.add_space(10.0);
        }
        let Some(notes) = cx.store.get(&path) else { return waiting(ui, cx, &path) };
        if notes.as_array().is_none_or(Vec::is_empty) {
            return muted(ui, t("No notes"));
        }
        for note in notes.as_array().into_iter().flatten() {
            theme::card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(note.text("note")).wrap().selectable(true));
                ui.horizontal(|ui| {
                    let user = &note["user"];
                    muted(ui, format!("{}  ·  {}", user.text("username"), date_time(note.text("created"))));
                    if cx.session.can("delete_note") {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::icon_button(ui, icon::TRASH, t("Delete note")).clicked() {
                                let call = Call::delete(format!("{path}?id={}", note.number("id")));
                                cx.confirm(
                                    t("Delete note?"),
                                    note.text("note"),
                                    t("Delete"),
                                    call.refresh("documents/"),
                                );
                            }
                        });
                    }
                });
            });
            ui.add_space(6.0);
        }
    }

    fn history(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let path = format!("documents/{}/history/", self.id);
        let Some(list) = cx.store.get(&path) else { return waiting(ui, cx, &path) };
        for entry in list.as_array().into_iter().flatten() {
            let who = entry["actor"]["username"].as_str().unwrap_or(t("System"));
            ui.label(RichText::new(who).font(theme::medium(13.5)));
            muted(ui, date_time(entry.text("timestamp")));
            for (key, change) in entry["changes"].as_object().into_iter().flatten() {
                let text = change_text(cx, key, change);
                ui.add(egui::Label::new(RichText::new(text).size(13.0)).wrap().selectable(true));
            }
            ui.separator();
        }
    }

    fn versions(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &Value, can_edit: bool) {
        let list = doc.list("versions");
        let newest =
            list.iter().max_by_key(|v| v["version_index"].as_u64().unwrap_or(0)).map(|v| v.number("id"));
        for version in list.iter().rev() {
            let id = version.number("id");
            let now = self.version.or(newest) == Some(id);
            theme::card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let number = version["version_index"].as_u64().unwrap_or(0) + 1;
                let mut text = tf("Version {}", &[&number]);
                if let Some(name) = version["version_label"].as_str() {
                    text += &format!(": {name}");
                }
                if newest == Some(id) {
                    text += &format!("  ({})", t("latest"));
                }
                if ui.radio(now, text).clicked() {
                    self.version = (newest != Some(id)).then_some(id);
                    self.base = None;
                }
                muted(ui, date_time(version.text("added")));
                if can_edit {
                    ui.horizontal(|ui| {
                        if ui.button(t("Rename…")).clicked() {
                            let text = version.text("version_label").to_owned();
                            cx.open(VersionName { document: self.id, version: id, text });
                        }
                        if !version.flag("is_root") && ui.button(t("Delete")).clicked() {
                            let call = Call::delete(format!("documents/{}/versions/{id}/", self.id));
                            self.version = None;
                            cx.confirm(
                                t("Delete this version?"),
                                t("This version will be deleted for good."),
                                t("Delete"),
                                call.refresh("documents/"),
                            );
                        }
                    });
                }
            });
            ui.add_space(6.0);
        }
        if can_edit && theme::text_button(ui, icon::UPLOAD, t("Upload new version…")).clicked() {
            let id = self.id;
            cx.run(move |app| upload_version(app, id));
        }
    }

    fn search_bar(&mut self, ui: &mut Ui) {
        let Shown::Pdf(pdf) = &mut self.shown else { return };
        ui.horizontal(|ui| {
            let edit = ui.add(TextEdit::singleline(&mut self.search).hint_text(t("Search in document")));
            if !self.searching {
                return;
            }
            if edit.changed() {
                self.hits = (pdf.find(&self.search), 1);
            }
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if theme::icon_button(ui, icon::LEFT, t("Previous")).clicked() {
                self.hits.1 = pdf.step(false);
            }
            if theme::icon_button(ui, icon::RIGHT, t("Next")).clicked() || enter {
                self.hits.1 = pdf.step(true);
                if enter {
                    edit.request_focus();
                }
            }
            if !self.search.is_empty() {
                ui.label(format!("{} / {}", self.hits.1.min(self.hits.0), self.hits.0));
            }
            if theme::icon_button(ui, icon::CLOSE, t("Close")).clicked() {
                self.searching = false;
                self.search.clear();
                pdf.find("");
            }
        });
    }

    fn preview(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &Value) {
        if self.searching {
            self.search_bar(ui);
        }
        let dark = ui.visuals().dark_mode;
        match &mut self.shown {
            Shown::Nothing | Shown::Loading => hint(ui, t("Loading...")),
            Shown::Failed(text) => {
                hint(ui, text);
                ui.vertical_centered(|ui| {
                    if ui.button(t("Try again")).clicked() {
                        self.file.clear();
                    }
                });
            }
            Shown::Pdf(pdf) if pdf.is_locked() => {
                pdf.hide();
                ui.vertical_centered(|ui| {
                    ui.add_space(80.0);
                    ui.label(t("This PDF is protected with a password."));
                    let edit = TextEdit::singleline(&mut self.password).password(true).desired_width(220.0);
                    let enter = ui.add(edit).lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if (ui.button(t("Unlock")).clicked() || enter) && !pdf.unlock(&self.password) {
                        cx.say(t("Wrong password."));
                    }
                });
            }
            Shown::Pdf(pdf) => {
                ui.horizontal(|ui| {
                    if theme::icon_button(ui, icon::LEFT, t("Previous page")).clicked() {
                        pdf.go_to(pdf.page().saturating_sub(1));
                    }
                    ui.label(tf("Page {} of {}", &[&pdf.page(), &pdf.pages()]));
                    if theme::icon_button(ui, icon::RIGHT, t("Next page")).clicked() {
                        pdf.go_to(pdf.page() + 1);
                    }
                    ui.separator();
                    for (text, step) in [("−", -1), (t("Fit"), 0), ("+", 1)] {
                        if ui.button(text).clicked() {
                            pdf.zoom(step);
                        }
                    }
                });
                let rect = ui.available_rect_before_wrap();
                if cx.covered {
                    // Fenster der App können nicht über der Mac-Ansicht liegen: solange ein Standbild zeigen.
                    pdf.hide();
                    if let Some(image) = cx.images.thumb(self.id, doc.text("modified")) {
                        crate::images::paint_fit(ui, &image, rect.shrink(8.0));
                    }
                } else {
                    pdf.place(ui.ctx(), rect, dark);
                }
                // Blättern in der Mac-Ansicht löst hier kein Neuzeichnen aus.
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
            Shown::Other(path) => {
                let rect = ui.available_rect_before_wrap();
                let mime = doc.text("mime_type");
                if mime.starts_with("image/") {
                    let path = versioned(format!("documents/{}/preview/", self.id), self.version);
                    match cx.images.remote(&path) {
                        Some(image) => {
                            crate::images::paint_fit(ui, &image, rect.shrink(8.0));
                        }
                        None => hint(ui, t("Loading...")),
                    }
                } else if mime.starts_with("text/") || mime == "message/rfc822" {
                    let text = ui.data(|d| d.get_temp::<Arc<String>>(ui.scope_id().with(&*path)));
                    let text = text.unwrap_or_else(|| {
                        let text = std::fs::read(&*path).unwrap_or_default();
                        let text = Arc::new(String::from_utf8_lossy(&text).chars().take(400_000).collect());
                        ui.data_mut(|d| d.insert_temp(ui.scope_id().with(&*path), Arc::clone(&text)));
                        text
                    });
                    ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(text.as_str()).monospace()).selectable(true));
                    });
                } else {
                    hint(ui, t("No preview available for this file type."));
                    ui.vertical_centered(|ui| {
                        if ui.button(t("Open in default app")).clicked() {
                            crate::mac::open(&*path);
                        }
                    });
                }
            }
        }
    }
}

impl View for Document {
    fn hide(&mut self) {
        if let Shown::Pdf(pdf) = &self.shown {
            pdf.hide();
        }
    }

    fn is_dirty(&self) -> bool {
        self.base.is_some() && self.changes().as_object().is_some_and(|o| !o.is_empty())
            || !self.note.trim().is_empty()
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let path = self.version_path(offline::detail(self.id));
        let Some(doc) = cx.store.live(&path, Duration::from_secs(60)) else {
            self.hide();
            return waiting(ui, cx, &path);
        };
        let changed = self.base.as_ref().is_none_or(|b| !Arc::ptr_eq(b, &doc));
        let conflict =
            changed && self.base.is_some() && self.is_dirty() && self.base.as_deref() != Some(&*doc);
        if changed && !conflict && !self.saving {
            // Ungespeichertes behalten, wenn sich auf dem Server nichts geändert hat.
            if self.base.as_deref() != Some(&*doc) {
                self.edit = (*doc).clone();
            }
            self.base = Some(doc.clone());
        }
        let (id, name) = (self.id, doc.text("title").to_owned());
        cx.run(move |app| app.note_document(id, name));
        self.load_file(cx, &doc);
        let can_edit =
            cx.session.can("change_document") && cx.session.can_change(&doc) && cx.backend.is_online();
        self.top(ui, cx, &doc, can_edit);
        if conflict {
            ui.horizontal(|ui| {
                ui.colored_label(
                    theme::of(ui).warn,
                    t("The document was changed on the server in the meantime."),
                );
                if ui.button(t("Discard my changes and reload")).clicked() {
                    self.base = None;
                }
            });
        }
        let area = ui.available_rect_before_wrap();
        let side = (area.width() * 0.36).clamp(300.0, 430.0);
        let left = Rect::from_min_size(area.min, vec2(side, area.height()));
        let right = Rect::from_min_max(left.right_top() + vec2(12.0, 0.0), area.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            self.tabs(ui, cx, &doc);
            let bottom = if self.is_dirty() && can_edit { 48.0 } else { 0.0 };
            let height = ui.available_height() - bottom;
            ScrollArea::vertical()
                .id_salt(("seite", self.tab as u8))
                .max_height(height)
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.set_width(side - 14.0);
                    match self.tab {
                        Tab::Details => self.details(ui, cx, can_edit),
                        Tab::Content => {
                            let mut text = self.edit.text("content").to_owned();
                            let edit = TextEdit::multiline(&mut text).desired_rows(30).interactive(can_edit);
                            if ui.add(edit.desired_width(f32::INFINITY)).changed() {
                                self.edit["content"] = text.into();
                            }
                        }
                        Tab::Metadata => self.metadata(ui, cx, &doc),
                        Tab::Notes => self.notes(ui, cx),
                        Tab::History => self.history(ui, cx),
                        Tab::Versions => self.versions(ui, cx, &doc, can_edit),
                        Tab::Permissions => {
                            ui.add_enabled_ui(can_edit && cx.session.owns(&doc), |ui| {
                                let mut rights = Permissions::of(&self.edit);
                                if rights.show(ui, cx) {
                                    self.edit["owner"] = json!(rights.owner);
                                    self.edit["permissions"] = rights.json();
                                }
                            });
                        }
                        Tab::Duplicates => {
                            muted(ui, t("These documents have the same content:"));
                            for other in doc.list("duplicate_documents") {
                                if ui.link(other.text("title")).clicked() {
                                    cx.go(Route::Document(other.number("id")));
                                }
                            }
                        }
                    }
                });
            if bottom > 0.0 {
                self.save_bar(ui, cx);
            }
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| self.preview(ui, cx, &doc));
        let save = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::S);
        if can_edit && self.is_dirty() && !self.saving && ui.input_mut(|i| i.consume_shortcut(&save)) {
            self.save(cx, None);
        }
    }
}

impl Document {
    fn tabs(&mut self, ui: &mut Ui, cx: &mut Cx, doc: &Value) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().button_padding = vec2(8.0, 4.0);
            let notes = doc.list("notes").len();
            for (show, tab, text, count) in [
                (true, Tab::Details, t("Details"), 0),
                (true, Tab::Content, t("Content"), 0),
                (true, Tab::Metadata, t("Metadata"), 0),
                (cx.session.notes() && cx.session.can("view_note"), Tab::Notes, t("Notes"), notes),
                (
                    cx.session.setting("auditlog_enabled").as_bool() == Some(true)
                        && cx.session.can("view_logentry")
                        && cx.session.owns(doc),
                    Tab::History,
                    t("History"),
                    0,
                ),
                (true, Tab::Versions, t("Versions"), doc.list("versions").len().saturating_sub(1)),
                (cx.session.owns(doc), Tab::Permissions, t("Permissions"), 0),
                (
                    !doc.list("duplicate_documents").is_empty(),
                    Tab::Duplicates,
                    t("Duplicates"),
                    doc.list("duplicate_documents").len(),
                ),
            ] {
                let text = if count > 0 { format!("{text} {count}") } else { text.to_owned() };
                if show && ui.selectable_label(self.tab == tab, text).clicked() {
                    self.tab = tab;
                }
            }
        });
        ui.add_space(6.0);
    }

    fn save_bar(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.add_space(6.0);
        ui.add_enabled_ui(!self.saving, |ui| {
            ui.horizontal(|ui| {
                if !self.changes().as_object().is_some_and(|o| !o.is_empty()) {
                    return;
                }
                if theme::primary_button(ui, t("Save")).clicked() {
                    self.save(cx, None);
                }
                let list = cx.neighbors.clone();
                let at = list.iter().position(|i| *i == self.id);
                if let Some(next) = at.and_then(|at| list.get(at + 1))
                    && ui.button(t("Save & next")).clicked()
                {
                    self.save(cx, Some(Route::Document(*next)));
                }
                if ui.button(t("Discard")).clicked() {
                    self.base = None;
                }
            });
        });
    }
}

/// Zeile mit Vorschlägen; ohne Vorschläge bleibt kein Abstand.
fn chips(ui: &mut Ui, suggested: &Value, key: &str, add: impl FnOnce(&mut Ui)) {
    if !suggested.list(key).is_empty() {
        ui.horizontal_wrapped(add);
    }
}

/// Vorschlag zum Anklicken.
fn chip(ui: &mut Ui, text: &str) -> bool {
    let c = theme::of(ui);
    theme::chip(ui, &format!("+ {text}"), c.active, c.primary).clicked()
}

/// Vorschläge der KI zu den gewöhnlichen dazunehmen.
fn merge(found: &mut Value, more: &Value) {
    if found.is_null() {
        *found = json!({});
    }
    for (key, value) in more.as_object().into_iter().flatten() {
        let Some(new) = value.as_array() else {
            found[key] = value.clone();
            continue;
        };
        if !found[key].is_array() {
            found[key] = json!([]);
        }
        if let Some(list) = found[key].as_array_mut() {
            for item in new {
                if !list.contains(item) {
                    list.push(item.clone());
                }
            }
        }
    }
}

/// Namen, die es auf dem Server noch nicht gibt, lassen sich direkt anlegen.
fn new_names(ui: &mut Ui, cx: &mut Cx, suggested: &Value) {
    for (key, kind, text) in [
        ("suggested_tags", Kind::Tag, n("Suggested new tags")),
        ("suggested_correspondents", Kind::Correspondent, n("Suggested new correspondents")),
        ("suggested_document_types", Kind::DocumentType, n("Suggested new document types")),
    ] {
        let known = cx.store.list(kind);
        let names: Vec<&str> = suggested
            .list(key)
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| known.by_name(s).is_none())
            .collect();
        if names.is_empty() || !cx.session.can(&format!("add_{}", kind.right())) {
            continue;
        }
        muted(ui, t(text));
        ui.horizontal_wrapped(|ui| {
            for name in names {
                if chip(ui, name) {
                    let body = json!({ "name": name, "matching_algorithm": 6, "match": "" });
                    cx.call(Call::post(kind.path(), body).refresh(kind.path()).say(t("Created.")));
                }
            }
        });
    }
}

fn change_text(cx: &mut Cx, key: &str, change: &Value) -> String {
    if change.is_array() {
        let kind = match key {
            "correspondent" => Some(Kind::Correspondent),
            "document_type" => Some(Kind::DocumentType),
            "storage_path" => Some(Kind::StoragePath),
            "owner" => Some(Kind::User),
            _ => None,
        };
        let mut show = |v: &Value| {
            let text = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
            if text == "None" || text == "null" {
                return "–".to_owned();
            }
            let text = match (kind, text.parse::<u64>()) {
                (Some(kind), Ok(id)) => cx.store.list(kind).name(id),
                _ => text,
            };
            let short: String = text.chars().take(200).collect();
            if short.len() < text.len() { short + "…" } else { short }
        };
        let (from, to) = (show(&change[0]), show(&change[1]));
        return format!("{}: {from} → {to}", t(field_title(key)));
    }
    if change.text("type") == "custom_field" {
        return format!("{}: {}", change.text("field"), change.text("value"));
    }
    let names: Vec<String> = change
        .list("objects")
        .iter()
        .map(|o| o.as_str().map_or_else(|| o.to_string(), str::to_owned))
        .collect();
    let sign = if change.text("operation") == "delete" { "−" } else { "+" };
    format!("{}: {sign} {}", t(field_title(key)), unescape(&names.join(", ")))
}

fn field_title(key: &str) -> &str {
    match key {
        "title" => n("Title"),
        "content" => n("Content"),
        "created" => n("Created"),
        "correspondent" => n("Correspondent"),
        "document_type" => n("Document type"),
        "storage_path" => n("Storage path"),
        "archive_serial_number" => n("ASN"),
        "owner" => n("Owner"),
        "tags" => n("Tags"),
        key => key,
    }
}

pub fn web_url(cx: &Cx, path: &str) -> String {
    cx.backend.client().map(|c| c.web_url(path)).unwrap_or_default()
}

fn upload_version(app: &mut crate::App, id: u64) {
    let Some(file) = rfd::FileDialog::new().set_title(t("Upload new version…")).pick_file() else { return };
    app.say(t("Uploading…"));
    app.backend.clone().request(
        move |c: Client| async move {
            let path = format!("documents/{id}/update_version/");
            c.send_file("POST", &path, "document", &file, &[]).await
        },
        |app, _| {
            app.say(t("Uploaded. The server is processing the new version."));
            app.store.refresh("documents/");
            app.store.refresh("tasks/");
        },
    );
}

/// Teilen-Links eines Dokuments.
struct Links {
    id: u64,
    days: Option<u64>,
    archive: bool,
}

impl View for Links {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Share links"));
        let path = format!("documents/{}/share_links/", self.id);
        let links = cx.store.get(&path).unwrap_or_default();
        for link in links.as_array().into_iter().flatten() {
            let url = web_url(cx, &format!("share/{}", link.text("slug")));
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::icon_button(ui, icon::TRASH, t("Delete")).clicked() {
                        let call = Call::delete(format!("share_links/{}/", link.number("id")));
                        cx.call(call.refresh("documents/").refresh("share_links/"));
                    }
                    if theme::icon_button(ui, icon::COPY, t("Copy")).clicked() {
                        cx.copy(ui, url.clone());
                    }
                    let until = match link["expiration"].as_str() {
                        Some(end) => tf("until {}", &[&i18n::date(end)]),
                        None => t("no expiry").to_owned(),
                    };
                    ui.label(until);
                    ui.add(egui::Label::new(&url).truncate());
                });
            });
        }
        if cx.session.can("add_sharelink") {
            section(ui, t("New link"));
            muted(ui, t("Anyone with the link can download the document without logging in."));
            choice(ui, "ablauf", &mut self.days, &bulk::EXPIRY.map(|(d, text)| (d, t(text))));
            ui.checkbox(&mut self.archive, t("Share archive version"));
            if theme::primary_button(ui, t("Create link")).clicked() {
                let end = self.days.map(|d| crate::dates::utc(crate::dates::now() + d as i64 * 86_400));
                let body = json!({
                    "document": self.id,
                    "expiration": end,
                    "file_version": if self.archive { "archive" } else { "original" },
                });
                cx.call(Call::post("share_links/", body).refresh("documents/").refresh("share_links/"));
            }
        }
        ui.add_space(8.0);
        if ui.button(t("Close")).clicked() {
            cx.close();
        }
    }

    fn width(&self) -> f32 {
        560.0
    }
}

struct VersionName {
    document: u64,
    version: u64,
    text: String,
}

impl View for VersionName {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Version label"));
        ui.add(TextEdit::singleline(&mut self.text).char_limit(64).desired_width(f32::INFINITY));
        if buttons(ui, cx, t("Save"), true) {
            let path = format!("documents/{}/versions/{}/", self.document, self.version);
            cx.submit(Call::patch(path, json!({ "version_label": self.text.trim() })).refresh("documents/"));
        }
    }
}

struct RemovePassword {
    id: u64,
    password: String,
    update: bool,
}

impl View for RemovePassword {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Remove password"));
        crate::view::secret(ui, t("Password"), &mut self.password);
        ui.radio_value(&mut self.update, true, t("Add as a new version of this document"));
        ui.radio_value(&mut self.update, false, t("Create a new document"));
        if buttons(ui, cx, t("Remove password"), !self.password.is_empty()) {
            let body = json!({
                "documents": [self.id],
                "password": self.password,
                "update_document": self.update,
                "from_webui": true,
            });
            let call = Call::post("documents/remove_password/", body).refresh("documents/").refresh("tasks/");
            cx.submit(call.say(t("The server is working on it.")));
        }
    }
}
