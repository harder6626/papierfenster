//! Aktionen für mehrere Dokumente auf einmal.

use eframe::egui::{self, Popup, PopupCloseBehavior, RichText, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use crate::documents::Selection;
use crate::fields::{self, Permissions, pick_changes, pick_one};
use crate::i18n::{n, number, t, tf};
use crate::store::{Call, Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::{Cx, View, buttons, choice, muted, title};

/// Die Auswahl zusammen mit weiteren Angaben.
fn body(selection: &Selection, more: &Value) -> Value {
    let mut body = selection.body();
    for (key, value) in more.as_object().into_iter().flatten() {
        body[key] = value.clone();
    }
    body
}

fn edit(selection: &Selection, method: &str, parameters: &Value) -> Call {
    let body = body(selection, &json!({ "method": method, "parameters": parameters }));
    Call::post("documents/bulk_edit/", body).refresh("documents/").refresh("statistics/").refresh("tags/")
}

fn action(selection: &Selection, path: &str, more: &Value) -> Call {
    Call::post(format!("documents/{path}/"), body(selection, more)).refresh("documents/").refresh("tasks/")
}

pub fn delete(cx: &mut Cx, selection: &Selection) {
    let days = cx.session.setting("trash_delay").as_u64().unwrap_or(30);
    let count = number(selection.len());
    let call = action(selection, "delete", &json!({}))
        .say(t("Moved to trash."))
        .refresh("trash/")
        .refresh("statistics/");
    let ids = selection.ids().unwrap_or_default();
    let call = call.then(move |app, _| ids.iter().for_each(|id| app.close_document(*id)));
    cx.confirm(
        t("Move to trash?"),
        tf("{} documents will be moved to the trash and deleted for good after {} days.", &[&count, &days]),
        t("Move to trash"),
        call,
    );
}

/// Leiste über der Liste, solange etwas ausgewählt ist.
pub fn bar(ui: &mut Ui, cx: &mut Cx, selection: &Selection) {
    let can_edit = cx.session.can("change_document");
    if can_edit {
        for (kind, symbol, text) in [
            (Kind::Tag, icon::TAG, n("Tags")),
            (Kind::Correspondent, icon::PERSON, n("Correspondent")),
            (Kind::DocumentType, icon::TYPE, n("Document type")),
            (Kind::StoragePath, icon::FOLDER, n("Storage path")),
            (Kind::CustomField, icon::FIELDS, n("Custom fields")),
        ] {
            if cx.session.can(&format!("view_{}", kind.right())) {
                assign(ui, cx, selection, kind, symbol, text);
            }
        }
        if theme::icon_button(ui, icon::LOCK, t("Permissions")).clicked() {
            cx.open(Rights { selection: selection.clone(), rights: Permissions::default(), merge: true });
        }
        actions(ui, cx, selection);
    }
    send(ui, cx, selection);
    if cx.session.can("delete_document") && theme::icon_button(ui, icon::TRASH, t("Move to trash")).clicked()
    {
        delete(cx, selection);
    }
}

/// Zuweisen mit Übersicht, was die Auswahl schon hat.
fn assign(ui: &mut Ui, cx: &mut Cx, selection: &Selection, kind: Kind, symbol: char, name: &'static str) {
    let button = theme::icon_button(ui, symbol, t(name));
    let id = button.id.with("zuweisen");
    let popup = button.id.with("liste");
    if !Popup::is_id_open(ui.ctx(), popup) && !button.clicked() {
        return;
    }
    let (mut add, mut remove): (Vec<u64>, Vec<u64>) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let many = matches!(kind, Kind::Tag | Kind::CustomField);
    let mut apply = false;
    let mut clear = false;
    let counts = cx.store.post("documents/selection_data/", &selection.body()).unwrap_or_default();
    let key = match kind {
        Kind::Tag => "selected_tags",
        Kind::Correspondent => "selected_correspondents",
        Kind::DocumentType => "selected_document_types",
        Kind::StoragePath => "selected_storage_paths",
        _ => "selected_custom_fields",
    };
    let all = cx.store.list(kind);
    let used: Vec<String> = counts
        .list(key)
        .iter()
        .filter(|c| c.number("document_count") > 0)
        .map(|c| format!("{} ({})", all.name(c.number("id")), c.number("document_count")))
        .collect();
    let changed = pick_changes(ui, cx, kind, &button, &mut add, &mut remove, |ui, _| {
        if !used.is_empty() {
            muted(ui, tf("In the selection: {}", &[&used.join(", ")]));
        }
        if many {
            muted(ui, t("Click once to add, twice to remove."));
            apply = ui
                .add_enabled_ui(!add_is_empty(ui, id), |ui| theme::primary_button(ui, t("Apply")).clicked())
                .inner;
        } else {
            clear = ui.button(t("Remove assignment")).clicked();
        }
    });
    let call = if many && apply {
        let what = if kind == Kind::Tag {
            ("modify_tags", json!({ "add_tags": add, "remove_tags": remove }))
        } else {
            ("modify_custom_fields", json!({ "add_custom_fields": add, "remove_custom_fields": remove }))
        };
        Some(edit(selection, what.0, &what.1))
    } else if !many && (changed || clear) {
        let (method, key) = match kind {
            Kind::Correspondent => ("set_correspondent", "correspondent"),
            Kind::DocumentType => ("set_document_type", "document_type"),
            _ => ("set_storage_path", "storage_path"),
        };
        let value = if clear { None } else { add.first().copied() };
        Some(edit(selection, method, &json!({ key: value })))
    } else {
        None
    };
    if let Some(call) = call {
        let call = call.say(tf("{} documents changed.", &[&number(selection.len())]));
        cx.call(call);
        (add, remove) = (Vec::new(), Vec::new());
        Popup::close_id(ui.ctx(), popup);
    }
    ui.data_mut(|d| d.insert_temp(id, (add, remove)));
}

fn add_is_empty(ui: &Ui, id: egui::Id) -> bool {
    let (add, remove): (Vec<u64>, Vec<u64>) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    add.is_empty() && remove.is_empty()
}

fn actions(ui: &mut Ui, cx: &mut Cx, selection: &Selection) {
    let button = theme::icon_button(ui, icon::MORE, t("Actions"));
    let ids = selection.ids();
    Popup::menu(&button).show(|ui| {
        ui.set_min_width(230.0);
        if ui.button(t("Reprocess")).clicked() {
            reprocess(cx, selection);
        }
        if ui.button(t("Rotate…")).clicked() {
            cx.open(Rotate { selection: selection.clone(), degrees: 90 });
        }
        if let Some(ids) = ids.filter(|ids| ids.len() > 1) {
            if ui.button(t("Merge…")).clicked() {
                cx.open(Merge::new(ids.clone(), false));
            }
            if ui.button(t("Merge as versions…")).clicked() {
                cx.open(Merge::new(ids, true));
            }
        }
        if cx.session.can("view_workflow") {
            let flows = cx.store.list(Kind::Workflow);
            ui.menu_button(t("Run workflow"), |ui| {
                // Nur von Hand auslösbare Abläufe (Auslöser 5).
                let manual = |w: &&Value| w.list("triggers").iter().any(|x| x.number("type") == 5);
                let found: Vec<&Value> = flows.items.iter().filter(manual).collect();
                if found.is_empty() {
                    muted(ui, t("No workflow with a manual trigger"));
                }
                for flow in found {
                    if ui.button(label(flow)).clicked() {
                        let call = edit(selection, "run_workflow", &json!({ "workflow": flow.number("id") }));
                        cx.call(call.say(t("Workflow started.")));
                    }
                }
            });
        }
        if cx.session.can("view_ocrtemplate") {
            let templates = cx.store.list(Kind::OcrTemplate);
            ui.menu_button(t("Run zone OCR"), |ui| {
                if templates.items.is_empty() {
                    muted(ui, t("No OCR templates"));
                }
                for template in &templates.items {
                    if ui.button(label(template)).clicked() {
                        let more = json!({ "template": template.number("id") });
                        cx.call(action(selection, "run_zone_ocr", &more).say(t("Zone OCR started.")));
                    }
                }
            });
        }
    });
}

pub fn reprocess(cx: &mut Cx, selection: &Selection) {
    cx.confirm(
        t("Reprocess?"),
        tf(
            "The text of {} documents will be read again. Archive files are created anew.",
            &[&selection.len()],
        ),
        t("Reprocess"),
        action(selection, "reprocess", &json!({})).say(t("The server is working on it.")),
    );
}

fn send(ui: &mut Ui, cx: &mut Cx, selection: &Selection) {
    let button = theme::icon_button(ui, icon::DOWNLOAD, t("Download and send"));
    let id = button.id.with("laden");
    Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(260.0);
        let (mut content, mut format): (String, bool) =
            ui.data(|d| d.get_temp(id)).unwrap_or(("archive".into(), false));
        for (value, text) in
            [("archive", t("Archived files")), ("originals", t("Original files")), ("both", t("Both"))]
        {
            ui.radio_value(&mut content, value.to_owned(), text);
        }
        ui.checkbox(&mut format, t("Use formatted filename"));
        if theme::primary_button(ui, t("Download as ZIP")).clicked() {
            let body = body(selection, &json!({ "content": content, "follow_formatting": format }));
            let path = "documents/bulk_download/".to_owned();
            cx.backend.download("POST", path, Some(body), &format!("{}.zip", t("Documents")));
            cx.say(t("Download started…"));
            ui.close();
        }
        ui.data_mut(|d| d.insert_temp(id, (content, format)));
        let Some(ids) = selection.ids() else { return };
        ui.separator();
        if cx.session.setting("email_enabled").as_bool() == Some(true) && ui.button(t("Email…")).clicked() {
            cx.open(Email::new(ids.clone(), String::new()));
            ui.close();
        }
        if cx.session.can("add_sharelinkbundle") && ui.button(t("Create share link bundle…")).clicked() {
            cx.open(Bundle { ids, days: Some(7), archive: true });
            ui.close();
        }
    });
}

struct Rights {
    selection: Selection,
    rights: Permissions,
    merge: bool,
}

impl View for Rights {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Set permissions"));
        self.rights.show(ui, cx);
        ui.checkbox(&mut self.merge, t("Merge with existing permissions"));
        muted(
            ui,
            if self.merge {
                t("Existing owner, user and group permissions will be merged with these settings.")
            } else {
                t("Any and all existing owner, user and group permissions will be replaced.")
            },
        );
        if buttons(ui, cx, t("Save"), true) {
            let mut parameters = json!({ "merge": self.merge });
            self.rights.write(&mut parameters);
            let text = tf("{} documents changed.", &[&number(self.selection.len())]);
            cx.submit(edit(&self.selection, "set_permissions", &parameters).say(text));
        }
    }
}

struct Rotate {
    selection: Selection,
    degrees: i64,
}

impl View for Rotate {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Rotate pages"));
        muted(ui, t("A new version of each document is created."));
        ui.horizontal(|ui| {
            for degrees in [90, 180, 270] {
                ui.selectable_value(&mut self.degrees, degrees, format!("{degrees}°"));
            }
        });
        if let Some(id) = self.selection.ids().and_then(|ids| ids.first().copied())
            && let Some(image) = cx.images.thumb(id, "drehen")
        {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 300.0), egui::Sense::hover());
            let size = image.resolution_vec2();
            let turned = if self.degrees == 180 { size } else { vec2(size.y, size.x) };
            let scale = (rect.width() / turned.x).min(rect.height() / turned.y);
            egui::Image::new((image.id(), size * scale))
                .rotate((self.degrees as f32).to_radians(), vec2(0.5, 0.5))
                .paint_at(ui, egui::Rect::from_center_size(rect.center(), size * scale));
        }
        if buttons(ui, cx, t("Rotate"), true) {
            let more = json!({ "degrees": self.degrees });
            cx.submit(action(&self.selection, "rotate", &more).say(t("The server is working on it.")));
        }
    }
}

/// Zusammenfügen zu einem Dokument, oder als Versionen eines Dokuments.
struct Merge {
    ids: Vec<u64>,
    versions: bool,
    /// Von hier kommen die Angaben; bei Versionen das Hauptdokument.
    main: Option<u64>,
    delete: bool,
    fallback: bool,
    text: String,
}

impl Merge {
    fn new(ids: Vec<u64>, versions: bool) -> Self {
        let main = versions.then(|| ids[0]);
        Self { ids, versions, main, delete: false, fallback: false, text: String::new() }
    }
}

impl View for Merge {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, if self.versions { t("Merge as versions") } else { t("Merge documents") });
        let names = fields::titles(cx, &self.ids);
        if !self.versions {
            muted(ui, t("Drag to change the order."));
        }
        let mut moved = None;
        for (i, id) in self.ids.iter().enumerate() {
            let name = names.get(id).cloned().unwrap_or_else(|| format!("#{id}"));
            let c = theme::of(ui);
            let row = ui.dnd_drag_source(egui::Id::unique(("zusammen", *id)), i, |ui| {
                egui::Frame::new().fill(c.field).corner_radius(8).inner_margin(8).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(format!("{}.  {name}", i + 1)).truncate());
                });
            });
            if let Some(from) = row.response.dnd_release_payload::<usize>() {
                moved = Some((*from, i));
            }
        }
        if let Some((from, to)) = moved {
            let id = self.ids.remove(from);
            self.ids.insert(to, id);
        }
        ui.add_space(8.0);
        let mut options = if self.versions { vec![] } else { vec![(None, t("Regenerate all metadata"))] };
        options.extend(self.ids.iter().map(|id| (Some(*id), names.get(id).map_or("…", String::as_str))));
        ui.label(if self.versions { t("Root document") } else { t("Use metadata from") });
        choice(ui, "haupt", &mut self.main, &options);
        if self.versions {
            // Bei mehr als zwei Dokumenten lässt der Server keine Bezeichnung zu.
            if self.ids.len() == 2 {
                ui.label(t("Version label"));
                ui.add(TextEdit::singleline(&mut self.text).desired_width(f32::INFINITY));
            }
        } else {
            ui.checkbox(
                &mut self.fallback,
                t("Attempt to include archive version in merge for non-PDF files"),
            );
            if cx.session.can("delete_document") {
                ui.checkbox(&mut self.delete, t("Delete original documents after successful merge"));
            }
        }
        if buttons(ui, cx, t("Merge"), true) {
            let (path, mut body) = if self.versions {
                ("documents/merge_as_versions/", json!({ "root_document_id": self.main }))
            } else {
                let body = json!({ "delete_originals": self.delete, "archive_fallback": self.fallback });
                ("documents/merge/", body)
            };
            body["documents"] = json!(self.ids);
            body["from_webui"] = true.into();
            if self.versions && self.ids.len() == 2 && !self.text.trim().is_empty() {
                body["version_label"] = self.text.trim().into();
            }
            if let (Some(id), false) = (self.main, self.versions) {
                body["metadata_document_id"] = id.into();
            }
            let call = Call::post(path, body).say(t("The server is working on it."));
            cx.submit(call.refresh("documents/").refresh("tasks/"));
        }
    }
}

/// Dokumente über den Server per E-Mail verschicken.
pub struct Email {
    ids: Vec<u64>,
    to: String,
    subject: String,
    message: String,
    archive: bool,
}

impl Email {
    pub fn new(ids: Vec<u64>, subject: String) -> Self {
        Self { ids, to: String::new(), subject, message: String::new(), archive: true }
    }
}

impl View for Email {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Email documents"));
        crate::view::field(ui, t("Email address(es), separated by commas"), &mut self.to);
        crate::view::field(ui, t("Subject"), &mut self.subject);
        ui.label(t("Message"));
        ui.add(TextEdit::multiline(&mut self.message).desired_rows(4).desired_width(f32::INFINITY));
        ui.checkbox(&mut self.archive, t("Use archive version"));
        let ready =
            self.to.contains('@') && !self.subject.trim().is_empty() && !self.message.trim().is_empty();
        if !ready {
            muted(ui, t("Address, subject and message are required."));
        }
        if buttons(ui, cx, t("Send email"), ready) {
            let body = json!({
                "documents": self.ids,
                "addresses": self.to.trim(),
                "subject": self.subject.trim(),
                "message": self.message,
                "use_archive_version": self.archive,
            });
            cx.submit(Call::post("documents/email/", body).say(t("Email sent")));
        }
    }
}

/// Ein Link für mehrere Dokumente als ZIP.
struct Bundle {
    ids: Vec<u64>,
    days: Option<u64>,
    archive: bool,
}

pub const EXPIRY: [(Option<u64>, &str); 4] =
    [(Some(1), n("1 day")), (Some(7), n("7 days")), (Some(30), n("30 days")), (None, n("Never"))];

impl View for Bundle {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Create share link bundle"));
        muted(ui, tf("Anyone with the link can download these {} documents.", &[&self.ids.len()]));
        ui.add_space(6.0);
        ui.label(t("Expires"));
        choice(ui, "ablauf", &mut self.days, &EXPIRY.map(|(d, text)| (d, t(text))));
        ui.checkbox(&mut self.archive, t("Share archive version"));
        if buttons(ui, cx, t("Create link"), true) {
            let body = json!({
                "document_ids": self.ids,
                "expiration_days": self.days,
                "file_version": if self.archive { "archive" } else { "original" },
            });
            let call = Call::post("share_link_bundles/", body).refresh("share_link_bundles/");
            cx.submit(call.say(t("Bundle created.")).then(|app, _| app.go(crate::shell::Route::ShareLinks)));
        }
    }
}

/// Ablauf- oder Vorlagenauswahl für ein einzelnes Dokument.
pub struct ZoneOcr {
    pub id: u64,
    pub template: Option<u64>,
}

impl View for ZoneOcr {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("Run zone OCR"));
        ui.label(RichText::new(t("OCR template")));
        pick_one(ui, cx, Kind::OcrTemplate, &mut self.template, 300.0);
        if buttons(ui, cx, t("Start"), self.template.is_some()) {
            let more = json!({ "template": self.template });
            let call = action(&Selection::one(self.id), "run_zone_ocr", &more);
            cx.submit(call.say(t("Zone OCR started.")));
        }
    }
}
