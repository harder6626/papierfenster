//! Dokumentenliste als Tabelle oder Karten, auch für gespeicherte Ansichten.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, FontId, Popup, PopupCloseBehavior, Rect, RichText, ScrollArea, Sense, TextEdit,
    Ui, pos2, vec2,
};
use serde_json::{Map, Value, json};

use crate::bulk;
use crate::config::ListStyle;
use crate::fields::{self, Permissions};
use crate::filter::{self, Editor, Rule};
use crate::i18n::{self, n, number, t, tf};
use crate::images;
use crate::shell::{self, Route};
use crate::store::{Call, Json, Kind, label, query};
use crate::theme::{self, icon};
use crate::view::{Cx, View, buttons, choice, header, pager, title, waiting};

pub const FIELDS: [(&str, &str); 12] = [
    ("title", n("Title")),
    ("created", n("Created")),
    ("added", n("Added")),
    ("tag", n("Tags")),
    ("correspondent", n("Correspondent")),
    ("documenttype", n("Document type")),
    ("storagepath", n("Storage path")),
    ("note", n("Notes")),
    ("owner", n("Owner")),
    ("shared", n("Shared")),
    ("asn", n("ASN")),
    ("pagecount", n("Pages")),
];

pub const SORTS: [(&str, &str); 10] = [
    ("archive_serial_number", n("ASN")),
    ("correspondent__name", n("Correspondent")),
    ("title", n("Title")),
    ("document_type__name", n("Document type")),
    ("created", n("Created")),
    ("added", n("Added")),
    ("modified", n("Modified")),
    ("num_notes", n("Notes")),
    ("owner", n("Owner")),
    ("page_count", n("Pages")),
];

pub const MODES: [(&str, &str, char); 3] = [
    ("table", n("Table"), icon::TABLE),
    ("smallCards", n("Small cards"), icon::GRID),
    ("largeCards", n("Large cards"), icon::CARDS),
];

/// Ausgewählte Dokumente: einzelne, oder alle Treffer bis auf Ausnahmen.
#[derive(Clone, Default, PartialEq)]
pub struct Selection {
    pub all: bool,
    /// Gewählte, bei `all` die Ausnahmen.
    ids: BTreeSet<u64>,
    filters: Vec<(&'static str, String)>,
    total: u64,
}

impl Selection {
    pub fn one(id: u64) -> Self {
        Self { ids: [id].into(), ..Self::default() }
    }

    pub fn contains(&self, id: u64) -> bool {
        self.ids.contains(&id) != self.all
    }

    pub fn toggle(&mut self, id: u64) {
        if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
    }

    pub fn len(&self) -> u64 {
        if self.all { self.total.saturating_sub(self.ids.len() as u64) } else { self.ids.len() as u64 }
    }

    /// Nummern, falls nicht „alle“ gewählt ist.
    pub fn ids(&self) -> Option<Vec<u64>> {
        (!self.all).then(|| self.ids.iter().copied().collect())
    }

    /// Anfrage mit dieser Auswahl.
    pub fn body(&self) -> Value {
        if self.all {
            let filters: Map<String, Value> =
                self.filters.iter().map(|(k, v)| ((*k).to_owned(), v.as_str().into())).collect();
            json!({ "all": true, "filters": filters, "excluded_documents": self.ids, "from_webui": true })
        } else {
            json!({ "documents": self.ids, "from_webui": true })
        }
    }
}

pub struct Documents {
    /// Gespeicherte Ansicht, die hier offen ist.
    saved: Option<u64>,
    /// Schon aus Ansicht oder Einstellungen übernommen.
    ready: bool,
    pub rules: Vec<Rule>,
    style: ListStyle,
    page_size: u64,
    page: u64,
    pub editor: Editor,
    pub selection: Selection,
    /// Zuletzt angeklickt, für die Auswahl mit Umschalttaste.
    anchor: Option<u64>,
    to_top: bool,
}

/// Abfrage der Treffer.
fn path(rules: &[Rule], sort: &str, reverse: bool, page: u64, size: u64) -> String {
    let mut pairs = vec![
        ("page", page.to_string()),
        ("page_size", size.to_string()),
        ("ordering", format!("{}{sort}", if reverse { "-" } else { "" })),
        ("truncate_content", "true".to_owned()),
        ("full_perms", "true".to_owned()),
    ];
    pairs.extend(filter::params(rules));
    query("documents/", &pairs)
}

/// Anzahl der Treffer einer gespeicherten Ansicht.
pub fn count(cx: &mut Cx, view: &Value) -> Option<u64> {
    let rules = filter::read(view.list("filter_rules"));
    let mut pairs = vec![("page_size", "1".to_owned()), ("fields", "id".to_owned())];
    pairs.extend(filter::params(&rules));
    cx.store.live(&query("documents/", &pairs), Duration::from_secs(120))?["count"].as_u64()
}

/// Dokumente einer gespeicherten Ansicht für die Übersicht.
pub fn preview(ui: &mut Ui, cx: &mut Cx, view: &Value) {
    let rules = filter::read(view.list("filter_rules"));
    let size = view["page_size"].as_u64().unwrap_or(10).min(50);
    let path = path(&rules, view.text("sort_field"), view.flag("sort_reverse"), 1, size);
    let Some(found) = cx.store.live(&path, Duration::from_secs(60)) else {
        return waiting(ui, cx, &path);
    };
    let docs = found.list("results");
    if docs.is_empty() {
        crate::view::muted(ui, t("No documents"));
        return;
    }
    let style = style_of(view, &["created", "title", "tag", "correspondent"], "table");
    let none = Selection::default();
    if style.mode == "table" {
        table_head(ui, cx, &mut style.clone(), false);
        for doc in docs {
            if table_row(ui, cx, doc, &style, &none, false).open {
                cx.go(Route::Document(doc.number("id")));
            }
        }
    } else {
        ui.horizontal_wrapped(|ui| {
            for doc in docs {
                if small_card(ui, cx, doc, &style, &none, 170.0).open {
                    cx.go(Route::Document(doc.number("id")));
                }
            }
        });
    }
}

fn style_of(view: &Value, fields: &[&str], mode: &str) -> ListStyle {
    let shown = view.list("display_fields");
    ListStyle {
        mode: view["display_mode"].as_str().filter(|m| !m.is_empty()).unwrap_or(mode).to_owned(),
        fields: if shown.is_empty() {
            fields.iter().map(|f| (*f).to_owned()).collect()
        } else {
            shown.iter().filter_map(|f| f.as_str().map(str::to_owned)).collect()
        },
        sort: Some(view.text("sort_field")).filter(|s| !s.is_empty()).unwrap_or("created").to_owned(),
        reverse: view.flag("sort_reverse"),
    }
}

/// Was in einer Zeile oder Karte passiert ist.
#[derive(Default)]
struct Clicked {
    open: bool,
    select: bool,
    add: Option<Rule>,
}

impl Documents {
    pub fn new(rules: Vec<Rule>, saved: Option<u64>) -> Self {
        Self {
            saved,
            ready: false,
            rules,
            style: ListStyle::default(),
            page_size: 50,
            page: 1,
            editor: Editor::default(),
            selection: Selection::default(),
            anchor: None,
            to_top: false,
        }
    }

    fn prepare(&mut self, cx: &mut Cx) -> bool {
        if self.ready {
            return true;
        }
        self.page_size = cx.session.page_size();
        self.style = cx.config.list.clone();
        if let Some(id) = self.saved {
            let list = cx.store.list(Kind::SavedView);
            let Some(view) = list.get(id) else { return false };
            self.load(view);
        } else if filter::is_fulltext(&self.rules) {
            (self.style.sort, self.style.reverse) = ("score".into(), true);
        }
        self.ready = true;
        true
    }

    fn load(&mut self, view: &Value) {
        self.rules = filter::read(view.list("filter_rules"));
        let default = ListStyle::default();
        let fields: Vec<&str> = default.fields.iter().map(String::as_str).collect();
        self.style = style_of(view, &fields, &default.mode);
        if let Some(size) = view["page_size"].as_u64().filter(|n| *n > 0) {
            self.page_size = size;
        }
    }

    /// Stand als gespeicherte Ansicht.
    fn save_body(&self) -> Value {
        json!({
            "filter_rules": filter::write(&self.rules),
            "sort_field": self.style.sort,
            "sort_reverse": self.style.reverse,
            "page_size": self.page_size,
            "display_mode": self.style.mode,
            "display_fields": self.style.fields,
        })
    }

    fn changed(&mut self) {
        self.page = 1;
        self.selection = Selection::default();
        self.to_top = true;
    }

    fn is_modified(&self, view: &Value) -> bool {
        let mut saved = Self::new(Vec::new(), None);
        saved.page_size = self.page_size;
        saved.load(view);
        saved.rules != self.rules || saved.style != self.style || saved.page_size != self.page_size
    }

    fn head(&mut self, ui: &mut Ui, cx: &mut Cx, count: Option<u64>) {
        let list = cx.store.list(Kind::SavedView);
        let view = self.saved.and_then(|id| list.get(id));
        let name = view.map_or(t("Documents"), label);
        let text = match count {
            Some(count) => format!("{name}  ·  {}", number(count)),
            None => name.to_owned(),
        };
        let before = self.style.clone();
        header(ui, cx, &text, |ui, cx| {
            self.fields_menu(ui, cx);
            for (mode, text, symbol) in MODES.iter().rev() {
                let c = theme::of(ui);
                let color = if self.style.mode == *mode { c.primary } else { c.muted };
                if theme::icon_button_colored(ui, *symbol, t(text), color).clicked() {
                    (*mode).clone_into(&mut self.style.mode);
                }
            }
            let (symbol, text) = if self.style.reverse {
                (icon::SORT_DOWN, t("Descending"))
            } else {
                (icon::SORT_UP, t("Ascending"))
            };
            if theme::icon_button(ui, symbol, text).clicked() {
                self.style.reverse = !self.style.reverse;
            }
            self.sort_menu(ui, cx);
            self.view_menu(ui, cx, view);
        });
        if before != self.style {
            if (&before.sort, before.reverse) != (&self.style.sort, self.style.reverse) {
                self.changed();
            }
            if self.saved.is_none() && self.style.sort != "score" {
                let style = self.style.clone();
                cx.run(move |app| app.change(|c| c.list = style));
            }
        }
    }

    fn sort_menu(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let mut options: Vec<(String, String)> =
            SORTS.iter().map(|(s, text)| ((*s).to_owned(), t(text).to_owned())).collect();
        for field in &cx.store.list(Kind::CustomField).items {
            options.push((format!("custom_field_{}", field.number("id")), label(field).to_owned()));
        }
        if filter::is_fulltext(&self.rules) {
            options.insert(0, ("score".into(), t("Search score").to_owned()));
        }
        let options: Vec<(String, &str)> =
            options.iter().map(|(s, text)| (s.clone(), text.as_str())).collect();
        ui.scope(|ui| {
            ui.set_max_width(150.0);
            choice(ui, "sortierung", &mut self.style.sort, &options);
        });
    }

    fn fields_menu(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let button = theme::icon_button(ui, icon::CONFIG, t("Show"));
        Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.label(t("Page size"));
            let sizes = [10, 25, 50, 100, 250, 500].map(|n| (n, n.to_string()));
            let sizes: Vec<(u64, &str)> = sizes.iter().map(|(n, text)| (*n, text.as_str())).collect();
            if choice(ui, "seitenlaenge", &mut self.page_size, &sizes) {
                self.page = 1;
            }
            ui.separator();
            let custom = cx.store.list(Kind::CustomField);
            let own = custom.items.iter().map(|f| (format!("custom_field_{}", f.number("id")), label(f)));
            for (key, text) in FIELDS.iter().map(|(k, text)| ((*k).to_owned(), t(text))).chain(own) {
                let mut on = self.style.fields.contains(&key);
                if ui.checkbox(&mut on, text).changed() {
                    if on {
                        self.style.fields.push(key);
                    } else {
                        self.style.fields.retain(|f| *f != key);
                    }
                }
            }
        });
    }

    fn view_menu(&mut self, ui: &mut Ui, cx: &mut Cx, view: Option<&Value>) {
        let modified = view.is_some_and(|v| self.is_modified(v));
        let can_save = view.is_some_and(|v| cx.session.can("change_savedview") && cx.session.can_change(v));
        let c = theme::of(ui);
        let button = theme::button(
            ui,
            Some(icon::VIEWS),
            if modified { t("View changed") } else { t("Views") },
            if modified { c.primary } else { c.fg },
            None,
        );
        let mut reset = false;
        Popup::menu(&button).show(|ui| {
            ui.set_min_width(220.0);
            if let Some(view) = view.filter(|_| modified) {
                if can_save && ui.button(tf("Save “{}”", &[&label(view)])).clicked() {
                    let path = format!("saved_views/{}/", view.number("id"));
                    cx.call(
                        Call::patch(path, self.save_body()).say(t("View saved.")).refresh("saved_views/"),
                    );
                }
                reset = ui.button(t("Discard changes")).clicked();
                ui.separator();
            }
            if cx.session.can("add_savedview") && ui.button(t("Save as…")).clicked() {
                cx.open(SaveView {
                    body: self.save_body(),
                    name: String::new(),
                    dashboard: false,
                    sidebar: true,
                });
            }
            let list = cx.store.list(Kind::SavedView);
            if !list.items.is_empty() {
                ui.separator();
            }
            for view in &list.items {
                if ui.button(label(view)).clicked() {
                    cx.go(Route::SavedView(view.number("id")));
                }
            }
        });
        if reset && let Some(view) = view {
            self.load(view);
            self.changed();
        }
    }

    fn clicked(&mut self, ui: &Ui, cx: &mut Cx, docs: &[Value], id: u64, what: Clicked) {
        if let Some(rule) = what.add {
            if !self.rules.contains(&rule) {
                // Personen und Typen gibt es je Dokument nur einmal, also ersetzen.
                self.rules.retain(|r| r.kind != rule.kind || rule.kind == 6);
                self.rules.push(rule);
                self.changed();
            }
            return;
        }
        let keys = ui.input(|i| i.modifiers);
        if what.select || what.open && (keys.command || keys.shift || self.selection.len() > 0) {
            let position = |id| docs.iter().position(|d| d.number("id") == id);
            if keys.shift
                && let (Some(a), Some(b)) = (self.anchor.and_then(position), position(id))
            {
                for doc in &docs[a.min(b)..=a.max(b)] {
                    if !self.selection.contains(doc.number("id")) {
                        self.selection.toggle(doc.number("id"));
                    }
                }
            } else {
                self.selection.toggle(id);
            }
            self.anchor = Some(id);
        } else if what.open {
            let ids: Vec<u64> = docs.iter().map(|d| d.number("id")).collect();
            cx.run(move |app| {
                app.neighbors = Arc::new(ids);
                app.go(Route::Document(id));
            });
        }
    }

    fn rows(&mut self, ui: &mut Ui, cx: &mut Cx, docs: &[Value]) {
        let mut done: Option<(u64, Clicked)> = None;
        let mut area = ScrollArea::vertical().auto_shrink(false).id_salt("liste");
        if std::mem::take(&mut self.to_top) {
            area = area.vertical_scroll_offset(0.0);
        }
        let mut note = |id: u64, c: Clicked| {
            if c.open || c.select || c.add.is_some() {
                done = Some((id, c));
            }
        };
        match self.style.mode.as_str() {
            "table" => {
                let sort = (self.style.sort.clone(), self.style.reverse);
                table_head(ui, cx, &mut self.style, true);
                if sort != (self.style.sort.clone(), self.style.reverse) {
                    self.changed();
                }
                area.show_rows(ui, ROW, docs.len(), |ui, rows| {
                    for doc in &docs[rows] {
                        note(doc.number("id"), table_row(ui, cx, doc, &self.style, &self.selection, true));
                    }
                });
            }
            "largeCards" => {
                area.show_rows(ui, LARGE + 8.0, docs.len(), |ui, rows| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for doc in &docs[rows] {
                        note(doc.number("id"), large_card(ui, cx, doc, &self.style, &self.selection));
                    }
                });
            }
            _ => {
                let space = ui.available_width() - 14.0;
                let columns = ((space + GAP) / (186.0 + GAP)).floor().max(1.0);
                let width = (space + GAP) / columns - GAP;
                let columns = columns as usize;
                let height = small_height(width, &self.style) + GAP;
                area.show_rows(
                    ui,
                    height - ui.spacing().item_spacing.y,
                    docs.len().div_ceil(columns),
                    |ui, rows| {
                        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                        for row in rows {
                            ui.horizontal(|ui| {
                                for doc in docs.iter().skip(row * columns).take(columns) {
                                    let c = small_card(ui, cx, doc, &self.style, &self.selection, width);
                                    note(doc.number("id"), c);
                                }
                            });
                        }
                    },
                );
            }
        }
        if let Some((id, what)) = done {
            self.clicked(ui, cx, docs, id, what);
        }
    }
}

impl View for Documents {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if !self.prepare(cx) {
            return waiting(ui, cx, "saved_views/?page_size=100000&full_perms=true");
        }
        let path = path(&self.rules, &self.style.sort, self.style.reverse, self.page, self.page_size);
        let found = cx.store.live(&path, Duration::from_secs(60));
        let count = found.as_ref().and_then(|f| f["count"].as_u64());
        self.head(ui, cx, count);
        let was_fulltext = filter::is_fulltext(&self.rules);
        if self.editor.show(ui, cx, &mut self.rules) {
            self.changed();
            match (was_fulltext, filter::is_fulltext(&self.rules)) {
                (false, true) => (self.style.sort, self.style.reverse) = ("score".into(), true),
                (true, false) if self.style.sort == "score" => {
                    (self.style.sort, self.style.reverse) = ("created".into(), true);
                }
                _ => {}
            }
        }
        ui.add_space(6.0);
        let Some(found) = found else { return waiting(ui, cx, &path) };
        let docs = found.list("results");
        let total = count.unwrap_or(0);
        let whole: Selection =
            Selection { all: true, ids: BTreeSet::new(), filters: filter::params(&self.rules), total };
        ui.horizontal(|ui| {
            ui.set_min_height(36.0);
            let shown = docs.iter().filter(|d| self.selection.contains(d.number("id"))).count();
            let mut on = shown > 0 && shown == docs.len();
            if ui.checkbox(&mut on, "").on_hover_text(t("Select page")).changed() {
                if on {
                    docs.iter().map(|d| d.number("id")).for_each(|id| {
                        if !self.selection.contains(id) {
                            self.selection.toggle(id);
                        }
                    });
                } else {
                    self.selection = Selection::default();
                }
            }
            if self.selection.len() > 0 {
                let text = tf("{} selected", &[&number(self.selection.len())]);
                ui.label(RichText::new(text).font(theme::medium(14.0)));
                if !self.selection.all && self.selection.len() < total {
                    let text = tf("Select all {}", &[&number(total)]);
                    if ui.link(text).clicked() {
                        self.selection = whole;
                    }
                }
                if theme::icon_button(ui, icon::CLOSE, t("Clear selection")).clicked() {
                    self.selection = Selection::default();
                }
                bulk::bar(ui, cx, &self.selection);
            } else {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pager(ui, &mut self.page, self.page_size, total) {
                        self.to_top = true;
                    }
                });
            }
        });
        if docs.is_empty() {
            return crate::view::hint(ui, t("No documents"));
        }
        self.rows(ui, cx, docs);
    }
}

const ROW: f32 = 34.0;
const LARGE: f32 = 176.0;
const GAP: f32 = 12.0;

/// Breite einer Spalte im Verhältnis zu den anderen.
fn weight(field: &str) -> f32 {
    match field {
        "title" => 3.2,
        "tag" => 2.0,
        "created" | "added" => 1.1,
        "asn" | "pagecount" | "note" | "shared" => 0.55,
        _ => 1.4,
    }
}

fn columns(style: &ListStyle, rect: Rect, select: bool) -> Vec<(&str, Rect)> {
    let left = rect.left() + if select { 34.0 } else { 8.0 };
    let all: f32 = style.fields.iter().map(|f| weight(f)).sum();
    let space = rect.right() - 8.0 - left;
    let mut x = left;
    style
        .fields
        .iter()
        .map(|f| {
            let width = space * weight(f) / all.max(0.1);
            let cell = Rect::from_min_max(pos2(x, rect.top()), pos2(x + width - 8.0, rect.bottom()));
            x += width;
            (f.as_str(), cell)
        })
        .collect()
}

pub fn field_name(cx: &mut Cx, field: &str) -> String {
    if let Some(id) = field.strip_prefix("custom_field_").and_then(|id| id.parse().ok()) {
        return cx.store.list(Kind::CustomField).name(id);
    }
    FIELDS.iter().find(|f| f.0 == field).map_or(field, |f| t(f.1)).to_owned()
}

fn sort_key(field: &str) -> Option<&str> {
    Some(match field {
        "title" | "created" | "added" | "owner" => field,
        "correspondent" => "correspondent__name",
        "documenttype" => "document_type__name",
        "asn" => "archive_serial_number",
        "pagecount" => "page_count",
        "note" => "num_notes",
        f if f.starts_with("custom_field_") => f,
        _ => return None,
    })
}

fn table_head(ui: &mut Ui, cx: &mut Cx, style: &mut ListStyle, select: bool) {
    let c = theme::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let mut sort = None;
    for (field, cell) in columns(style, rect, select) {
        let mut text = field_name(cx, field);
        let key = sort_key(field).filter(|_| select);
        if key == Some(style.sort.as_str()) {
            text += if style.reverse { "  ↓" } else { "  ↑" };
        }
        let painter = ui.painter().with_clip_rect(cell.intersect(ui.clip_rect()));
        painter.text(cell.left_center(), Align2::LEFT_CENTER, text, FontId::proportional(12.5), c.muted);
        if let Some(key) = key {
            let response = ui.interact(cell, ui.scope_id().with(("kopf", field)), Sense::click());
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                sort = Some(key.to_owned());
            }
        }
    }
    if let Some(key) = sort {
        style.reverse = if style.sort == key { !style.reverse } else { false };
        style.sort = key;
    }
    ui.painter().hline(rect.x_range(), rect.bottom(), (1.0, c.border));
}

/// Wert eines Felds als Text.
fn text(cx: &mut Cx, doc: &Value, field: &str) -> String {
    let named = |cx: &mut Cx, kind, key: &str| {
        doc[key].as_u64().map(|id| cx.store.list(kind).name(id)).unwrap_or_default()
    };
    match field {
        "title" => doc.text("title").to_owned(),
        "created" => i18n::date(doc.text("created")),
        "added" => crate::dates::local(doc.text("added")).map(|d| i18n::date(&d)).unwrap_or_default(),
        "correspondent" => named(cx, Kind::Correspondent, "correspondent"),
        "documenttype" => named(cx, Kind::DocumentType, "document_type"),
        "storagepath" => named(cx, Kind::StoragePath, "storage_path"),
        "owner" => named(cx, Kind::User, "owner"),
        "note" => Some(doc.list("notes").len()).filter(|n| *n > 0).map(|n| n.to_string()).unwrap_or_default(),
        "shared" => {
            let p = Permissions::of(doc);
            let owner = Permissions { owner: p.owner, ..Permissions::default() };
            if p == owner { String::new() } else { t("Yes").to_owned() }
        }
        "asn" => doc["archive_serial_number"].as_u64().map(|n| format!("#{n}")).unwrap_or_default(),
        "pagecount" => doc["page_count"].as_u64().map(|n| n.to_string()).unwrap_or_default(),
        field => {
            let id = field.strip_prefix("custom_field_").and_then(|id| id.parse::<u64>().ok());
            let value = doc.list("custom_fields").iter().find(|f| f["field"].as_u64() == id);
            let (Some(id), Some(value)) = (id, value) else { return String::new() };
            let list = cx.store.list(Kind::CustomField);
            list.get(id).map(|f| fields::custom_text(cx, f, &value["value"])).unwrap_or_default()
        }
    }
}

/// Malt Tags in eine Zeile; was nicht passt, wird als „+2“ angezeigt.
fn paint_tags(ui: &Ui, cx: &mut Cx, doc: &Value, rect: Rect) -> Option<Rule> {
    let all = cx.store.list(Kind::Tag);
    let tags = doc.ids("tags");
    let mut x = rect.left();
    let mut add = None;
    for (i, id) in tags.iter().enumerate() {
        let (back, front) = all.get(*id).map_or((theme::of(ui).field, theme::of(ui).fg), |tag| {
            (theme::hex(tag.text("color")), theme::hex(tag.text("text_color")))
        });
        let galley = ui.painter().layout_no_wrap(all.name(*id), FontId::proportional(11.5), front);
        let width = galley.size().x + 12.0;
        let rest = tags.len() - i;
        if x + width > rect.right() - if rest > 1 { 24.0 } else { 0.0 } && i > 0 {
            let at = pos2(x + 2.0, rect.center().y);
            let color = theme::of(ui).muted;
            ui.painter().text(at, Align2::LEFT_CENTER, format!("+{rest}"), FontId::proportional(11.5), color);
            break;
        }
        let chip = Rect::from_min_size(pos2(x, rect.center().y - 9.0), vec2(width.min(rect.width()), 18.0));
        ui.painter().rect_filled(chip, 6.0, back);
        let at = pos2(x + 6.0, rect.center().y - galley.size().y / 2.0);
        ui.painter().with_clip_rect(chip.intersect(ui.clip_rect())).galley(at, galley, front);
        let response = ui.interact(chip, ui.scope_id().with(("tag", doc.number("id"), *id)), Sense::click());
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            add = Some(Rule::new(6, &id.to_string()));
        }
        x += width + 4.0;
    }
    add
}

/// Kästchen zum Auswählen; `true` = angeklickt.
fn checkbox(ui: &Ui, rect: Rect, id: u64, on: bool) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(("wahl", id)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, t("Select")));
    let c = theme::of(ui);
    let (symbol, color) = if on { (icon::BOX_ON, c.primary) } else { (icon::BOX, c.muted) };
    theme::paint_icon(ui.painter(), rect.center(), symbol, 18.0, color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn menu(response: &egui::Response, cx: &mut Cx, doc: &Value) {
    let id = doc.number("id");
    response.context_menu(|ui| {
        if ui.button(t("Open")).clicked() {
            cx.go(Route::Document(id));
        }
        if ui.button(t("Download")).clicked() {
            crate::document::download(cx, doc, None, false);
        }
        if ui.button(t("Show similar documents")).clicked() {
            cx.go(Route::Documents(vec![Rule::new(21, &id.to_string())]));
        }
        let pinned = cx.backend.cache.is_pinned(id);
        let text = if pinned { t("No longer keep offline") } else { t("Keep available offline") };
        if ui.button(text).clicked() {
            crate::offline::pin(cx, doc, !pinned);
        }
        ui.separator();
        if cx.session.can("delete_document") && ui.button(t("Move to trash")).clicked() {
            bulk::delete(cx, &Selection::one(id));
        }
    });
}

fn table_row(
    ui: &mut Ui,
    cx: &mut Cx,
    doc: &Value,
    style: &ListStyle,
    chosen: &Selection,
    select: bool,
) -> Clicked {
    let c = theme::of(ui);
    let id = doc.number("id");
    let space = vec2(ui.available_width(), ROW - if select { ui.spacing().item_spacing.y } else { 0.0 });
    let (rect, response) = ui.allocate_exact_size(space, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, doc.text("title")));
    let on = select && chosen.contains(id);
    if on || response.hovered() {
        ui.painter().rect_filled(rect, 6.0, if on { c.chosen } else { c.hover });
    }
    let mut out = Clicked { open: response.clicked(), ..Clicked::default() };
    if select {
        let at = Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(26.0, 26.0));
        out.select = checkbox(ui, at, id, on);
    }
    for (field, cell) in columns(style, rect, select) {
        if field == "tag" {
            out.add = out.add.or(paint_tags(ui, cx, doc, cell));
        } else {
            shell::paint_text(ui, &text(cx, doc, field), cell, c.fg);
        }
    }
    menu(&response, cx, doc);
    out
}

/// Zeilen unter dem Titel einer kleinen Karte.
fn small_lines(style: &ListStyle) -> Vec<&str> {
    style
        .fields
        .iter()
        .map(String::as_str)
        .filter(|f| !matches!(*f, "title" | "tag" | "correspondent"))
        .collect()
}

fn small_height(width: f32, style: &ListStyle) -> f32 {
    width * 0.82 + 58.0 + small_lines(style).len() as f32 * 17.0
}

fn small_card(
    ui: &mut Ui,
    cx: &mut Cx,
    doc: &Value,
    style: &ListStyle,
    chosen: &Selection,
    width: f32,
) -> Clicked {
    let c = theme::of(ui);
    let id = doc.number("id");
    let (rect, response) = ui.allocate_exact_size(vec2(width, small_height(width, style)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, doc.text("title")));
    let on = chosen.contains(id);
    let border =
        if on { (2.0, c.primary) } else { (1.0, if response.hovered() { c.muted } else { c.border }) };
    ui.painter().rect(rect, 10.0, if on { c.chosen } else { c.card }, border, egui::StrokeKind::Inside);
    let top = Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(width - 2.0, width * 0.82));
    let image = cx.images.thumb(id, doc.text("modified"));
    images::paint_top(ui, image.as_ref(), top, 9);
    if ui.visuals().dark_mode {
        ui.painter().rect_filled(top, 9.0, Color32::from_black_alpha(36));
    }
    let mut out = Clicked { open: response.clicked(), ..Clicked::default() };
    if response.hovered() || on || ui.rect_contains_pointer(rect) {
        let at = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(28.0, 28.0));
        ui.painter().rect_filled(at, 7.0, c.bg.gamma_multiply(0.9));
        out.select = checkbox(ui, at, id, on);
    }
    if style.fields.iter().any(|f| f == "tag") {
        let tags =
            Rect::from_min_max(top.left_bottom() + vec2(6.0, -26.0), top.right_bottom() - vec2(6.0, 4.0));
        out.add = paint_tags(ui, cx, doc, tags);
    }
    let mut y = top.bottom() + 6.0;
    let mut line = |ui: &Ui, text: &str, color| {
        let at = Rect::from_min_size(pos2(rect.left() + 10.0, y), vec2(width - 20.0, 18.0));
        shell::paint_text(ui, text, at, color);
        y += 17.0;
    };
    line(ui, &text(cx, doc, "correspondent"), c.primary);
    line(ui, doc.text("title"), c.fg);
    y += 5.0;
    let mut line = |ui: &Ui, text: &str| {
        let at = Rect::from_min_size(pos2(rect.left() + 10.0, y), vec2(width - 20.0, 16.0));
        shell::paint_text(ui, text, at, c.muted);
        y += 17.0;
    };
    for field in small_lines(style) {
        let value = text(cx, doc, field);
        let prefix = match field {
            "created" | "documenttype" | "storagepath" | "asn" => String::new(),
            field => format!("{}: ", field_name(cx, field)),
        };
        line(ui, &if value.is_empty() { String::new() } else { format!("{prefix}{value}") });
    }
    menu(&response, cx, doc);
    out
}

/// Fundstelle der Volltextsuche ohne HTML.
fn highlight(doc: &Value) -> String {
    let hit = &doc["__search_hit__"];
    let text = [hit.text("highlights"), hit.text("note_highlights")];
    let text = text.into_iter().find(|t| !t.is_empty()).unwrap_or(doc.text("content"));
    let mut out = String::new();
    let mut inside = false;
    for c in text.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            c if !inside => out.push(if c.is_whitespace() { ' ' } else { c }),
            _ => {}
        }
    }
    unescape(&out)
}

pub fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

fn large_card(ui: &mut Ui, cx: &mut Cx, doc: &Value, style: &ListStyle, chosen: &Selection) -> Clicked {
    let c = theme::of(ui);
    let id = doc.number("id");
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width() - 14.0, LARGE), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, doc.text("title")));
    let on = chosen.contains(id);
    let border =
        if on { (2.0, c.primary) } else { (1.0, if response.hovered() { c.muted } else { c.border }) };
    ui.painter().rect(rect, 10.0, if on { c.chosen } else { c.card }, border, egui::StrokeKind::Inside);
    let side = Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(150.0, LARGE - 2.0));
    let image = cx.images.thumb(id, doc.text("modified"));
    images::paint_top(ui, image.as_ref(), side, 9);
    let mut out = Clicked { open: response.clicked(), ..Clicked::default() };
    let at = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(28.0, 28.0));
    ui.painter().rect_filled(at, 7.0, c.bg.gamma_multiply(0.9));
    out.select = checkbox(ui, at, id, on);
    let left = side.right() + 16.0;
    let line = |y: f32, h: f32| {
        Rect::from_min_max(pos2(left, rect.top() + y), pos2(rect.right() - 14.0, rect.top() + y + h))
    };
    let from = text(cx, doc, "correspondent");
    let heading =
        if from.is_empty() { doc.text("title").to_owned() } else { format!("{from}: {}", doc.text("title")) };
    let galley = ui.painter().layout_job({
        let mut job = egui::text::LayoutJob::simple_singleline(heading, theme::medium(16.0), c.fg);
        job.wrap = egui::text::TextWrapping::truncate_at_width(line(0.0, 0.0).width());
        job
    });
    ui.painter().galley(line(12.0, 20.0).min, galley, c.fg);
    if style.fields.iter().any(|f| f == "tag") {
        out.add = paint_tags(ui, cx, doc, line(36.0, 22.0));
    }
    let mut job = egui::text::LayoutJob::simple(
        highlight(doc),
        FontId::proportional(13.0),
        c.muted,
        line(0.0, 0.0).width(),
    );
    job.wrap.max_rows = 4;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(line(64.0, 0.0).min, galley, c.muted);
    let details: Vec<String> = style
        .fields
        .iter()
        .filter(|f| !matches!(f.as_str(), "title" | "tag" | "correspondent"))
        .filter_map(|f| {
            let value = text(cx, doc, f);
            (!value.is_empty()).then(|| match f.as_str() {
                "created" | "documenttype" | "storagepath" | "asn" => value,
                f => format!("{}: {value}", field_name(cx, f)),
            })
        })
        .collect();
    shell::paint_text(ui, &details.join("   ·   "), line(LARGE - 28.0, 18.0), c.muted);
    menu(&response, cx, doc);
    out
}

/// Fenster „Speichern unter“.
struct SaveView {
    body: Value,
    name: String,
    dashboard: bool,
    sidebar: bool,
}

impl View for SaveView {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Save current view"));
        ui.label(t("Name"));
        ui.add(TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY));
        ui.checkbox(&mut self.sidebar, t("Show in sidebar"));
        ui.checkbox(&mut self.dashboard, t("Show on dashboard"));
        if buttons(ui, cx, t("Save"), !self.name.trim().is_empty()) {
            self.body["name"] = self.name.trim().into();
            let (dashboard, sidebar) = (self.dashboard, self.sidebar);
            let call = Call::post("saved_views/", self.body.clone());
            cx.submit(call.say(t("View saved.")).refresh("saved_views/").then(move |app, made| {
                let id = made.number("id");
                set_visible(app, id, sidebar, dashboard);
                app.go(Route::SavedView(id));
            }));
        }
    }
}

/// Zeigt oder versteckt eine Ansicht in Seitenleiste und Übersicht.
pub fn set_visible(app: &mut crate::App, id: u64, sidebar: bool, dashboard: bool) {
    let mut session = (*app.session).clone();
    for (path, on) in [
        ("saved_views.sidebar_views_visible_ids", sidebar),
        ("saved_views.dashboard_views_visible_ids", dashboard),
    ] {
        let mut ids = session.setting_ids(path);
        ids.retain(|i| *i != id);
        if on {
            ids.push(id);
        }
        session.set_setting(path, json!(ids));
    }
    app.session = Arc::new(session);
    app.save_settings();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_counts_and_exceptions() {
        let mut s = Selection::default();
        s.toggle(3);
        assert!(s.contains(3) && s.len() == 1);
        assert_eq!(s.body()["documents"], json!([3]));
        let mut all = Selection {
            all: true,
            total: 10,
            filters: vec![("is_tagged", "1".into())],
            ..Selection::default()
        };
        all.toggle(3);
        assert!(!all.contains(3) && all.contains(4) && all.len() == 9 && all.ids().is_none());
        assert_eq!(all.body()["excluded_documents"], json!([3]));
        assert_eq!(all.body()["filters"]["is_tagged"], "1");
    }

    #[test]
    fn highlights_lose_their_markup() {
        let doc =
            json!({"__search_hit__": {"highlights": "Ihr <span class=\"match\">Strom</span> &amp; Gas"}});
        assert_eq!(highlight(&doc), "Ihr Strom & Gas");
    }
}
