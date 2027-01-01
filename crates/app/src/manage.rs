//! Listen zum Verwalten: Tags, Korrespondenten, Typen, Speicherpfade, Zusatzfelder, Ansichten.

use std::collections::BTreeSet;

use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Sense, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use crate::documents;
use crate::fields::{DATA_TYPES, Permissions};
use crate::filter::{Rule, type_name};
use crate::form::{Edit, Field, Input, default_rights};
use crate::i18n::{count, n, number, t, tf};
use crate::shell::Route;
use crate::store::{Call, Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::{Cx, View, buttons, choice, header, hint, muted, page, title, toggle};

pub const ALGORITHMS: &[(i64, &str)] = &[
    (6, n("Auto: Learn matching automatically")),
    (1, n("Any: Document contains any of these words (space separated)")),
    (2, n("All: Document contains all of these words (space separated)")),
    (3, n("Exact: Document contains this string")),
    (4, n("Regular expression: Document matches this regular expression")),
    (5, n("Fuzzy: Document contains a word similar to this word")),
    (0, n("None: Disable matching")),
];

pub fn by_text(v: &Value) -> bool {
    matches!(v["matching_algorithm"].as_i64(), Some(1..=5))
}

const NAME: Field = Field::new("name", n("Name"), Input::Text);
const ALGORITHM: Field =
    Field::new("matching_algorithm", n("Matching algorithm"), Input::Numbers(ALGORITHMS));
const PATTERN: Field = Field::new("match", n("Matching pattern"), Input::Text).when(by_text);
const INSENSITIVE: Field = Field::new("is_insensitive", n("Case insensitive"), Input::Bool).when(by_text);

const SIMPLE: &[Field] = &[NAME, ALGORITHM, PATTERN, INSENSITIVE];
const TAG: &[Field] = &[
    NAME,
    Field::new("color", n("Color"), Input::Color),
    Field::new("parent", n("Parent"), Input::One(Kind::Tag)),
    Field::new("is_inbox_tag", n("Inbox tag"), Input::Bool)
        .hint(n("Inbox tags are automatically assigned to all consumed documents.")),
    ALGORITHM,
    PATTERN,
    INSENSITIVE,
];
const PATH: &[Field] = &[
    NAME,
    Field::new("path", n("Path"), Input::Lines(3))
        .hint(n("Example: {{ created_year }}/{{ correspondent }}/{{ title }}")),
    ALGORITHM,
    PATTERN,
    INSENSITIVE,
];

/// Einzahl und Mehrzahl einer Art.
pub fn names(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Tag => (n("Tag"), n("Tags")),
        Kind::Correspondent => (n("Correspondent"), n("Correspondents")),
        Kind::DocumentType => (n("Document type"), n("Document types")),
        Kind::StoragePath => (n("Storage path"), n("Storage paths")),
        Kind::CustomField => (n("Custom field"), n("Custom fields")),
        Kind::SavedView => (n("Saved view"), n("Saved views")),
        Kind::User => (n("User"), n("Users")),
        Kind::Group => (n("Group"), n("Groups")),
        Kind::Workflow => (n("Workflow"), n("Workflows")),
        Kind::MailAccount => (n("Mail account"), n("Mail accounts")),
        Kind::MailRule => (n("Mail rule"), n("Mail rules")),
        Kind::OcrTemplate => (n("OCR template"), n("OCR templates")),
    }
}

/// Öffnet das Formular für ein vorhandenes oder neues Objekt.
pub fn edit(cx: &mut Cx, kind: Kind, object: Option<&Value>) {
    let what = t(names(kind).0);
    let heading = object.map_or_else(|| tf("New: {}", &[&what]), |o| tf("Edit {}: {}", &[&what, &label(o)]));
    if kind == Kind::CustomField {
        let draft = object.cloned().unwrap_or_else(|| json!({ "name": "", "data_type": "string" }));
        return cx.open(CustomField { title: heading, draft });
    }
    let fields = match kind {
        Kind::Tag => TAG,
        Kind::StoragePath => PATH,
        _ => SIMPLE,
    };
    let new = json!({
        "name": "", "matching_algorithm": 6, "match": "", "is_insensitive": true,
        "color": "#a6cee3", "is_inbox_tag": false, "parent": null, "path": "",
    });
    let rights = match object {
        Some(o) if !cx.session.owns(o) => None,
        Some(o) => Some(Permissions::of(o)),
        None => Some(default_rights(cx)),
    };
    cx.open(Edit::new(heading, kind.path(), fields, object.cloned().unwrap_or(new), rights));
}

pub fn delete(cx: &mut Cx, kind: Kind, object: &Value) {
    let call = Call::delete(format!("{}{}/", kind.path(), object.number("id")));
    let used = object.number("document_count");
    let text = if used > 0 {
        count(
            used,
            "It is removed from {} document. The document stays.",
            "It is removed from {} documents. The documents stay.",
        )
    } else {
        t("This cannot be undone.").to_owned()
    };
    cx.confirm(
        tf("Delete “{}”?", &[&label(object)]),
        text,
        t("Delete"),
        call.refresh(kind.path()).refresh("documents/").refresh("statistics/").say(t("Deleted.")),
    );
}

/// Filterregel, die alle Dokumente eines Objekts zeigt.
fn rule(kind: Kind, id: u64) -> Vec<Rule> {
    let number = match kind {
        Kind::Tag => 6,
        Kind::Correspondent => 3,
        Kind::DocumentType => 4,
        Kind::StoragePath => 25,
        _ => return vec![Rule::new(42, &json!(["AND", [[id, "exists", true]]]).to_string())],
    };
    vec![Rule::new(number, &id.to_string())]
}

pub struct Manage {
    kind: Kind,
    search: String,
    chosen: BTreeSet<u64>,
    by_count: bool,
}

impl Manage {
    pub fn new(kind: Kind) -> Self {
        Self { kind, search: String::new(), chosen: BTreeSet::new(), by_count: false }
    }

    fn bulk(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let can_rights = cx.session.can(&format!("change_{}", self.kind.right()));
        let can_delete = cx.session.can(&format!("delete_{}", self.kind.right()));
        ui.label(tf("{} selected", &[&self.chosen.len()]));
        let kind = self.kind.path().trim_end_matches('/');
        let chosen: Vec<u64> = self.chosen.iter().copied().collect();
        if can_rights && ui.button(t("Permissions…")).clicked() {
            cx.open(BulkRights {
                kind: self.kind,
                ids: chosen.clone(),
                rights: Permissions::default(),
                merge: true,
            });
        }
        if can_delete && theme::icon_button(ui, icon::TRASH, t("Delete")).clicked() {
            let body = json!({ "objects": chosen, "object_type": kind, "operation": "delete" });
            let call = Call::post("bulk_edit_objects/", body).refresh(self.kind.path()).refresh("documents/");
            let text = tf("{} objects will be deleted. The documents stay.", &[&chosen.len()]);
            cx.confirm(t("Delete selected?"), text, t("Delete"), call.say(t("Deleted.")));
            self.chosen.clear();
        }
        if ui.button(t("Clear selection")).clicked() {
            self.chosen.clear();
        }
    }
}

impl View for Manage {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let (one, many) = names(self.kind);
        let list = cx.store.list(self.kind);
        let bulkable =
            matches!(self.kind, Kind::Tag | Kind::Correspondent | Kind::DocumentType | Kind::StoragePath);
        header(ui, cx, &format!("{}  ·  {}", t(many), number(list.items.len() as u64)), |ui, cx| {
            if cx.session.can(&format!("add_{}", self.kind.right()))
                && theme::primary_button(ui, &tf("New: {}", &[&t(one)])).clicked()
            {
                edit(cx, self.kind, None);
            }
            ui.add(TextEdit::singleline(&mut self.search).hint_text(t("Search")).desired_width(200.0));
            if !self.chosen.is_empty() {
                self.bulk(ui, cx);
            }
        });
        if !cx.store.is_loaded(self.kind) {
            return hint(ui, t("Loading..."));
        }
        let wanted = self.search.trim().to_lowercase();
        let mut shown: Vec<&Value> =
            list.items.iter().filter(|i| label(i).to_lowercase().contains(&wanted)).collect();
        if self.by_count {
            shown.sort_by_key(|i| std::cmp::Reverse(i.number("document_count")));
        }
        if shown.is_empty() {
            return hint(ui, t("Nothing here yet."));
        }
        ui.checkbox(&mut self.by_count, t("Sort by number of documents"));
        ui.add_space(4.0);
        let c = theme::of(ui);
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, 38.0, shown.len(), |ui, rows| {
            for item in &shown[rows] {
                let id = item.number("id");
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width() - 12.0, 38.0), Sense::hover());
                if ui.rect_contains_pointer(rect) {
                    ui.painter().rect_filled(rect, 8.0, c.hover);
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 0.0))), |ui| {
                    ui.horizontal_centered(|ui| self.row(ui, cx, item, id, bulkable));
                });
            }
        });
    }
}

impl Manage {
    fn row(&mut self, ui: &mut Ui, cx: &mut Cx, item: &Value, id: u64, bulkable: bool) {
        let c = theme::of(ui);
        let changeable = cx.session.can_change(item);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let right = self.kind.right();
            if changeable
                && cx.session.can(&format!("delete_{right}"))
                && theme::icon_button(ui, icon::TRASH, t("Delete")).clicked()
            {
                delete(cx, self.kind, item);
            }
            if changeable
                && cx.session.can(&format!("change_{right}"))
                && theme::icon_button(ui, icon::PENCIL, t("Edit")).clicked()
            {
                edit(cx, self.kind, Some(item));
            }
            let docs = count(item.number("document_count"), "{} document", "{} documents");
            if ui.add_sized(vec2(130.0, 24.0), egui::Link::new(docs)).clicked() {
                cx.go(Route::Documents(rule(self.kind, id)));
            }
            let detail = match self.kind {
                Kind::CustomField => type_name(item.text("data_type")).to_owned(),
                Kind::StoragePath => item.text("path").to_owned(),
                _ => match item["matching_algorithm"].as_i64() {
                    Some(0) | None => String::new(),
                    Some(a) => {
                        let name = ALGORITHMS.iter().find(|x| x.0 == a).map_or("", |x| t(x.1));
                        let name = name.split(':').next().unwrap_or_default();
                        if a == 6 { name.to_owned() } else { format!("{name}: {}", item.text("match")) }
                    }
                },
            };
            let space = (ui.available_width() * 0.4).max(80.0);
            ui.allocate_ui_with_layout(vec2(space, 24.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(space);
                ui.add(egui::Label::new(RichText::new(detail).size(13.0).color(c.muted)).truncate());
            });
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if bulkable {
                    let mut on = self.chosen.contains(&id);
                    if ui.checkbox(&mut on, "").changed() {
                        if on {
                            self.chosen.insert(id)
                        } else {
                            self.chosen.remove(&id)
                        };
                    }
                }
                if self.kind == Kind::Tag {
                    ui.add_space(item.number("depth") as f32 * 20.0);
                    let (back, front) = (theme::hex(item.text("color")), theme::hex(item.text("text_color")));
                    theme::chip(ui, label(item), back, front);
                    if item.flag("is_inbox_tag") {
                        muted(ui, t("Inbox"));
                    }
                } else {
                    ui.add(egui::Label::new(label(item)).truncate());
                }
            });
        });
    }
}

struct BulkRights {
    kind: Kind,
    ids: Vec<u64>,
    rights: Permissions,
    merge: bool,
}

impl View for BulkRights {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Set permissions"));
        self.rights.show(ui, cx);
        ui.checkbox(&mut self.merge, t("Merge with existing permissions"));
        if buttons(ui, cx, t("Save"), true) {
            let body = json!({
                "objects": self.ids,
                "object_type": self.kind.path().trim_end_matches('/'),
                "operation": "set_permissions",
                "owner": self.rights.owner,
                "permissions": self.rights.json(),
                "merge": self.merge,
            });
            cx.submit(Call::post("bulk_edit_objects/", body).refresh(self.kind.path()).say(t("Saved.")));
        }
    }
}

/// Zusatzfeld: je nach Art mit Auswahlmöglichkeiten oder Währung.
struct CustomField {
    title: String,
    draft: Value,
}

impl View for CustomField {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, &self.title);
        NAME.show(ui, cx, &mut self.draft);
        let is_new = self.draft["id"].is_null();
        let mut kind = self.draft.text("data_type").to_owned();
        ui.label(t("Data type"));
        ui.add_enabled_ui(is_new, |ui| {
            let options: Vec<(String, &str)> =
                DATA_TYPES.iter().map(|(k, text)| ((*k).to_owned(), t(text))).collect();
            if choice(ui, "art", &mut kind, &options) {
                self.draft["data_type"] = kind.clone().into();
                self.draft["extra_data"] = if kind == "select" {
                    json!({ "select_options": [{ "label": "" }] })
                } else {
                    Value::Null
                };
            }
        });
        muted(ui, t("Data type cannot be changed after a field is created"));
        ui.add_space(6.0);
        match kind.as_str() {
            "select" => {
                if !self.draft["extra_data"]["select_options"].is_array() {
                    self.draft["extra_data"] = json!({ "select_options": [] });
                }
                ui.label(t("Options"));
                let mut gone = None;
                let list = self.draft["extra_data"]["select_options"].as_array_mut();
                let list = list.expect("gerade angelegt");
                for (i, option) in list.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        let mut text = option.text("label").to_owned();
                        if ui.add(TextEdit::singleline(&mut text).desired_width(300.0)).changed() {
                            option["label"] = text.into();
                        }
                        if theme::icon_button(ui, icon::CLOSE, t("Remove")).clicked() {
                            gone = Some(i);
                        }
                    });
                }
                if let Some(i) = gone {
                    list.remove(i);
                }
                if theme::text_button(ui, icon::PLUS, t("Add option")).clicked() {
                    list.push(json!({ "label": "" }));
                }
                if !is_new {
                    muted(ui, t("Removing an option also removes it from all documents."));
                }
            }
            "monetary" => {
                let mut text = self.draft["extra_data"].text("default_currency").to_owned();
                if crate::view::field(ui, t("Default Currency"), &mut text) {
                    let code: String = text.trim().to_uppercase().chars().take(3).collect();
                    self.draft["extra_data"] = json!({ "default_currency": code });
                }
                muted(ui, t("3-character currency code"));
            }
            _ => {}
        }
        if buttons(ui, cx, t("Save"), !self.draft.text("name").trim().is_empty()) {
            let mut body = json!({
                "name": self.draft["name"],
                "data_type": kind,
                "extra_data": self.draft["extra_data"],
            });
            if let Some(list) = body["extra_data"]["select_options"].as_array_mut() {
                list.retain(|o| !o.text("label").trim().is_empty());
            }
            let call = match self.draft["id"].as_u64() {
                Some(id) => Call::patch(format!("custom_fields/{id}/"), body),
                None => Call::post("custom_fields/", body),
            };
            cx.submit(call.refresh("custom_fields/").refresh("documents/").say(t("Saved.")));
        }
    }
}

/// Gespeicherte Ansichten: Name, Rechte, wo sie erscheinen und in welcher Reihenfolge.
#[derive(Default)]
pub struct Views;

const VIEW: &[Field] = &[
    NAME,
    Field::new("page_size", n("Page size"), Input::Integer),
    Field::new(
        "display_mode",
        n("Display as"),
        Input::Words(&[
            ("table", n("Table")),
            ("smallCards", n("Small cards")),
            ("largeCards", n("Large cards")),
        ]),
    ),
];

impl View for Views {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Saved views"), |_, _| {});
        muted(ui, t("New views are created in the document list: set filters, then “Views → Save as…”."));
        ui.add_space(8.0);
        let list = cx.store.list(Kind::SavedView);
        if list.items.is_empty() {
            return hint(ui, t("Nothing here yet."));
        }
        let side = cx.session.setting_ids("saved_views.sidebar_views_visible_ids");
        let dash = cx.session.setting_ids("saved_views.dashboard_views_visible_ids");
        let order = cx.session.setting_ids("saved_views.sidebar_views_sort_order");
        let mut views: Vec<&Value> = list.items.iter().collect();
        views.sort_by_key(|v| order.iter().position(|i| *i == v.number("id")).unwrap_or(usize::MAX));
        let ids: Vec<u64> = views.iter().map(|v| v.number("id")).collect();
        page(ui, 900.0, |ui| {
            for (at, view) in views.iter().enumerate() {
                let id = view.number("id");
                theme::card(ui).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if cx.session.can("delete_savedview")
                                && cx.session.can_change(view)
                                && theme::icon_button(ui, icon::TRASH, t("Delete")).clicked()
                            {
                                delete(cx, Kind::SavedView, view);
                            }
                            if cx.session.can("change_savedview")
                                && cx.session.can_change(view)
                                && theme::icon_button(ui, icon::PENCIL, t("Edit")).clicked()
                            {
                                let rights = cx.session.owns(view).then(|| Permissions::of(view));
                                let heading = tf("Edit {}: {}", &[&t("Saved view"), &label(view)]);
                                cx.open(Edit::new(heading, "saved_views/", VIEW, (*view).clone(), rights));
                            }
                            for (symbol, text, to) in [
                                (icon::DOWN, t("Move down"), at + 1),
                                (icon::UP, t("Move up"), at.wrapping_sub(1)),
                            ] {
                                ui.add_enabled_ui(to < ids.len(), |ui| {
                                    if theme::icon_button(ui, symbol, text).clicked() {
                                        let mut ids = ids.clone();
                                        ids.swap(at, to);
                                        cx.run(move |app| set_order(app, &ids));
                                    }
                                });
                            }
                            let (mut in_side, mut in_dash) = (side.contains(&id), dash.contains(&id));
                            let mut changed = toggle(ui, &mut in_side, t("Show in sidebar"));
                            ui.label(t("Sidebar"));
                            changed |= toggle(ui, &mut in_dash, t("Show on dashboard"));
                            ui.label(t("Dashboard"));
                            if changed {
                                cx.run(move |app| documents::set_visible(app, id, in_side, in_dash));
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                if ui.add(egui::Link::new(label(view))).clicked() {
                                    cx.go(Route::SavedView(id));
                                }
                            });
                        });
                    });
                });
                ui.add_space(6.0);
            }
        });
    }
}

fn set_order(app: &mut crate::App, ids: &[u64]) {
    let mut session = (*app.session).clone();
    for path in ["saved_views.sidebar_views_sort_order", "saved_views.dashboard_views_sort_order"] {
        session.set_setting(path, json!(ids));
    }
    app.session = std::sync::Arc::new(session);
    app.save_settings();
}

/// Zeile einer Verwaltungsliste: links der Inhalt, rechts die Knöpfe (von rechts nach links).
pub fn line<T>(
    ui: &mut Ui,
    data: &mut T,
    right: impl FnOnce(&mut Ui, &mut T),
    left: impl FnOnce(&mut Ui, &mut T),
) {
    theme::card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                right(ui, data);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| left(ui, data));
            });
        });
    });
    ui.add_space(6.0);
}

/// Bearbeiten und Löschen, so weit erlaubt; `true` = bearbeiten.
pub fn edit_buttons(ui: &mut Ui, cx: &mut Cx, kind: Kind, object: &Value) -> bool {
    let right = kind.right();
    if cx.session.can(&format!("delete_{right}"))
        && cx.session.owns(object)
        && theme::icon_button(ui, icon::TRASH, t("Delete")).clicked()
    {
        delete(cx, kind, object);
    }
    cx.session.can(&format!("change_{right}"))
        && cx.session.can_change(object)
        && theme::icon_button(ui, icon::PENCIL, t("Edit")).clicked()
}
