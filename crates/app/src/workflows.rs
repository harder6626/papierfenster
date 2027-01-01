//! Workflows: Auslöser und Aktionen.

use eframe::egui::{self, RichText, Ui};
use serde_json::{Value, json};

use crate::fields::{custom_value, for_server};
use crate::form::{self, Field, Input};
use crate::i18n::{count, n, t, tf};
use crate::manage::{ALGORITHMS, edit_buttons, line};
use crate::store::{Call, Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::{Cx, View, buttons, header, hint, muted, page, section, title, toggle, waiting};

const TRIGGERS: &[(i64, &str)] = &[
    (1, n("Consumption Started")),
    (2, n("Document Added")),
    (3, n("Document Updated")),
    (4, n("Scheduled")),
    (5, n("Manual")),
];

const ACTIONS: &[(i64, &str)] = &[
    (1, n("Assignment")),
    (2, n("Removal")),
    (3, n("Email")),
    (4, n("Webhook")),
    (5, n("Password removal")),
    (6, n("Move to trash")),
    (7, n("Remote OCR")),
    (8, n("Apply AI suggestions")),
];

fn kind(v: &Value) -> i64 {
    v["type"].as_i64().unwrap_or(0)
}

/// Für fertige Dokumente gibt es mehr Filter als zu Beginn der Verarbeitung.
fn known(v: &Value) -> bool {
    matches!(kind(v), 2..=4)
}

fn starts(v: &Value) -> bool {
    kind(v) == 1
}

fn scheduled(v: &Value) -> bool {
    kind(v) == 4
}

fn filters(v: &Value) -> bool {
    kind(v) != 5
}

const WORKFLOW: &[Field] = &[
    Field::new("name", n("Name"), Input::Text),
    Field::new("order", n("Sort order"), Input::Integer),
    Field::new("enabled", n("Enabled"), Input::Bool),
];

const TRIGGER: &[Field] = &[
    Field::new("type", n("Trigger type"), Input::Numbers(TRIGGERS)),
    Field::new("schedule_offset_days", n("Offset days"), Input::Integer)
        .hint(n("Positive values trigger after the date, negative values before."))
        .when(scheduled),
    Field::new(
        "schedule_date_field",
        n("Relative to"),
        Input::Words(&[
            ("added", n("Added")),
            ("created", n("Created")),
            ("modified", n("Modified")),
            ("custom_field", n("Custom Field")),
        ]),
    )
    .when(scheduled),
    Field::new("schedule_date_custom_field", n("Custom field"), Input::One(Kind::CustomField))
        .hint(n("Custom field to use for date."))
        .when(|v| scheduled(v) && v["schedule_date_field"] == "custom_field"),
    Field::new("schedule_is_recurring", n("Recurring"), Input::Bool)
        .hint(n("Trigger is recurring."))
        .when(scheduled),
    Field::new("schedule_recurring_interval_days", n("Recurring interval days"), Input::Integer)
        .hint(n("Repeat the trigger every n days."))
        .when(|v| scheduled(v) && v["schedule_is_recurring"] == true),
    Field::new(
        "sources",
        n("Filter sources"),
        Input::CheckNumbers(&[
            (1, n("Consume Folder")),
            (2, n("API Upload")),
            (3, n("Mail Fetch")),
            (4, n("Web UI")),
        ]),
    )
    .when(starts),
    Field::new("filter_filename", n("Filter filename"), Input::Text)
        .hint(n("Apply to documents that match this filename. Wildcards such as *.pdf or *invoice* are allowed. Case insensitive."))
        .when(filters),
    Field::new("filter_path", n("Filter path"), Input::Text)
        .hint(n("Apply to documents that match this path. Wildcards specified as * are allowed. Case-normalized."))
        .when(starts),
    Field::new("filter_mailrule", n("Filter mail rule"), Input::One(Kind::MailRule))
        .hint(n("Apply to documents consumed via this mail rule."))
        .when(starts),
    Field::new("matching_algorithm", n("Content matching algorithm"), Input::Numbers(ALGORITHMS.split_first().expect("nicht leer").1))
        .when(known),
    Field::new("match", n("Content matching pattern"), Input::Text)
        .when(|v| known(v) && crate::manage::by_text(v)),
    Field::new("is_insensitive", n("Case insensitive"), Input::Bool)
        .when(|v| known(v) && crate::manage::by_text(v)),
    Field::new("filter_has_tags", n("Has any of these tags"), Input::Many(Kind::Tag)).when(known),
    Field::new("filter_has_all_tags", n("Has all of these tags"), Input::Many(Kind::Tag)).when(known),
    Field::new("filter_has_not_tags", n("Does not have these tags"), Input::Many(Kind::Tag)).when(known),
    Field::new("filter_has_correspondent", n("Has correspondent"), Input::One(Kind::Correspondent)).when(known),
    Field::new("filter_has_any_correspondents", n("Has any of these correspondents"), Input::Many(Kind::Correspondent))
        .when(known),
    Field::new("filter_has_not_correspondents", n("Does not have correspondents"), Input::Many(Kind::Correspondent))
        .when(known),
    Field::new("filter_has_document_type", n("Has document type"), Input::One(Kind::DocumentType)).when(known),
    Field::new("filter_has_any_document_types", n("Has any of these document types"), Input::Many(Kind::DocumentType))
        .when(known),
    Field::new("filter_has_not_document_types", n("Does not have document types"), Input::Many(Kind::DocumentType))
        .when(known),
    Field::new("filter_has_storage_path", n("Has storage path"), Input::One(Kind::StoragePath)).when(known),
    Field::new("filter_has_any_storage_paths", n("Has any of these storage paths"), Input::Many(Kind::StoragePath))
        .when(known),
    Field::new("filter_has_not_storage_paths", n("Does not have storage paths"), Input::Many(Kind::StoragePath))
        .when(known),
    Field::new("filter_custom_field_query", n("Matches custom field query"), Input::Query).when(known),
];

fn assigns(v: &Value) -> bool {
    kind(v) == 1
}

fn removes(v: &Value) -> bool {
    kind(v) == 2
}

macro_rules! remove {
    ($all:literal, $some:literal, $all_text:expr, $text:expr, $input:expr) => {
        [
            Field::new($all, $all_text, Input::Bool).when(removes),
            Field::new($some, $text, $input).when(|v| removes(v) && v[$all] != true),
        ]
    };
}

const ACTION: &[Field] = &[
    Field::new("type", n("Action type"), Input::Numbers(ACTIONS)),
    Field::new("assign_title", n("Assign title"), Input::Text)
        .hint(n("Can include placeholders such as {{ created_year }} or {{ correspondent }}."))
        .when(assigns),
    Field::new("assign_tags", n("Assign tags"), Input::Many(Kind::Tag)).when(assigns),
    Field::new("assign_document_type", n("Assign document type"), Input::One(Kind::DocumentType))
        .when(assigns),
    Field::new("assign_correspondent", n("Assign correspondent"), Input::One(Kind::Correspondent))
        .when(assigns),
    Field::new("assign_storage_path", n("Assign storage path"), Input::One(Kind::StoragePath)).when(assigns),
    Field::new("assign_owner", n("Assign owner"), Input::One(Kind::User)).when(assigns),
    Field::new("assign_view_users", n("Assign view permissions: users"), Input::Many(Kind::User))
        .when(assigns),
    Field::new("assign_view_groups", n("Assign view permissions: groups"), Input::Many(Kind::Group))
        .when(assigns),
    Field::new("assign_change_users", n("Assign edit permissions: users"), Input::Many(Kind::User))
        .when(assigns),
    Field::new("assign_change_groups", n("Assign edit permissions: groups"), Input::Many(Kind::Group))
        .when(assigns),
    Field::new("assign_custom_fields", n("Assign custom fields"), Input::Many(Kind::CustomField))
        .when(assigns),
];

const REMOVE: [[Field; 2]; 7] = [
    remove!("remove_all_tags", "remove_tags", n("Remove all tags"), n("Remove tags"), Input::Many(Kind::Tag)),
    remove!(
        "remove_all_correspondents",
        "remove_correspondents",
        n("Remove all correspondents"),
        n("Remove correspondents"),
        Input::Many(Kind::Correspondent)
    ),
    remove!(
        "remove_all_document_types",
        "remove_document_types",
        n("Remove all document types"),
        n("Remove document types"),
        Input::Many(Kind::DocumentType)
    ),
    remove!(
        "remove_all_storage_paths",
        "remove_storage_paths",
        n("Remove all storage paths"),
        n("Remove storage paths"),
        Input::Many(Kind::StoragePath)
    ),
    remove!(
        "remove_all_custom_fields",
        "remove_custom_fields",
        n("Remove all custom fields"),
        n("Remove custom fields"),
        Input::Many(Kind::CustomField)
    ),
    remove!(
        "remove_all_owners",
        "remove_owners",
        n("Remove all owners"),
        n("Remove owners"),
        Input::Many(Kind::User)
    ),
    remove!(
        "remove_all_permissions",
        "remove_view_users",
        n("Remove all permissions"),
        n("Remove view permissions: users"),
        Input::Many(Kind::User)
    ),
];

const ACTION_MORE: &[Field] = &[
    Field::new("remove_view_groups", n("Remove view permissions: groups"), Input::Many(Kind::Group))
        .when(some_rights),
    Field::new("remove_change_users", n("Remove edit permissions: users"), Input::Many(Kind::User))
        .when(some_rights),
    Field::new("remove_change_groups", n("Remove edit permissions: groups"), Input::Many(Kind::Group))
        .when(some_rights),
    Field::new("passwords", n("Passwords"), Input::Strings)
        .hint(n("One password per line. They are tried one after the other."))
        .when(|v| kind(v) == 5),
    Field::new(
        "ai_suggestion_fields",
        n("Fields to fill"),
        Input::CheckWords(&[
            ("title", n("Title")),
            ("tags", n("Tags")),
            ("correspondent", n("Correspondent")),
            ("document_type", n("Document type")),
            ("storage_path", n("Storage path")),
            ("created", n("Created date")),
        ]),
    )
    .when(|v| kind(v) == 8),
    Field::new("ai_create_missing", n("Create missing objects"), Input::Bool).when(|v| kind(v) == 8),
    Field::new("ai_overwrite_existing", n("Overwrite existing values"), Input::Bool).when(|v| kind(v) == 8),
];

fn some_rights(v: &Value) -> bool {
    removes(v) && v["remove_all_permissions"] != true
}

const EMAIL: &[Field] = &[
    Field::new("subject", n("Email subject"), Input::Text),
    Field::new("body", n("Email body"), Input::Lines(4)),
    Field::new("to", n("Email recipients"), Input::Text).hint(n("Several addresses separated by commas.")),
    Field::new("include_document", n("Attach document"), Input::Bool),
];

const WEBHOOK: &[Field] = &[
    Field::new("url", n("Webhook url"), Input::Text),
    Field::new("use_params", n("Use parameters for webhook body"), Input::Bool),
    Field::new("as_json", n("Send webhook payload as JSON"), Input::Bool),
    Field::new("params", n("Webhook params"), Input::Pairs).when(|v| v["use_params"] == true),
    Field::new("body", n("Webhook body"), Input::Lines(4)).when(|v| v["use_params"] != true),
    Field::new("headers", n("Webhook headers"), Input::Pairs),
    Field::new("include_document", n("Include document"), Input::Bool),
];

pub struct Workflows;

impl View for Workflows {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Workflows"), |ui, cx| {
            if cx.session.can("add_workflow")
                && theme::primary_button(ui, &tf("New: {}", &[&t("Workflow")])).clicked()
            {
                cx.open(Editor::new(json!({
                    "name": "", "order": 0, "enabled": true, "triggers": [new_trigger()], "actions": [new_action()],
                })));
            }
        });
        let list = cx.store.list(Kind::Workflow);
        if !cx.store.is_loaded(Kind::Workflow) {
            return waiting(ui, cx, "workflows/?page_size=100000");
        }
        if list.items.is_empty() {
            return hint(ui, t("No workflows defined."));
        }
        let mut items: Vec<&Value> = list.items.iter().collect();
        items.sort_by_key(|w| w["order"].as_i64());
        page(ui, 900.0, |ui| {
            for w in items {
                line(
                    ui,
                    cx,
                    |ui, cx| {
                        if edit_buttons(ui, cx, Kind::Workflow, w) {
                            cx.open(Editor::new(w.clone()));
                        }
                        if cx.session.can("add_workflow")
                            && theme::icon_button(ui, icon::COPY, t("Copy")).clicked()
                        {
                            cx.open(Editor::new(copy(w)));
                        }
                        let mut on = w.flag("enabled");
                        let can = cx.session.can("change_workflow");
                        if ui.add_enabled_ui(can, |ui| toggle(ui, &mut on, t("Enabled"))).inner {
                            let path = format!("workflows/{}/", w.number("id"));
                            cx.call(Call::patch(path, json!({ "enabled": on })).refresh("workflows/"));
                        }
                    },
                    |ui, _| {
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(label(w)).truncate());
                            let names = |key: &str, options: &[(i64, &str)]| {
                                let list: Vec<&str> = w
                                    .list(key)
                                    .iter()
                                    .filter_map(|v| options.iter().find(|o| o.0 == kind(v)).map(|o| t(o.1)))
                                    .collect();
                                list.join(", ")
                            };
                            let (when, what) = (names("triggers", TRIGGERS), names("actions", ACTIONS));
                            muted(ui, format!("{when} → {what}"));
                        });
                    },
                );
            }
        });
    }
}

fn new_trigger() -> Value {
    json!({
        "type": 2, "sources": [1, 2, 3, 4], "matching_algorithm": 0, "match": "", "is_insensitive": true,
        "schedule_offset_days": 0, "schedule_is_recurring": false, "schedule_recurring_interval_days": 1,
        "schedule_date_field": "added",
    })
}

fn new_action() -> Value {
    json!({ "type": 1 })
}

/// Kopie ohne Nummern, sonst würden die Teile des Originals umgehängt.
fn copy(w: &Value) -> Value {
    fn strip(v: &mut Value) {
        match v {
            Value::Object(map) => {
                map.remove("id");
                map.values_mut().for_each(strip);
            }
            Value::Array(list) => list.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut new = w.clone();
    for key in ["triggers", "actions"] {
        strip(&mut new[key]);
    }
    new["id"] = Value::Null;
    new["enabled"] = false.into();
    new["name"] = tf("{} (copy)", &[&label(w)]).into();
    new
}

struct Editor {
    draft: Value,
    tab: usize,
}

impl Editor {
    fn new(draft: Value) -> Self {
        Self { draft, tab: 0 }
    }
}

/// Alle Felder einer Aktion.
fn action_fields() -> Vec<Field> {
    ACTION.iter().chain(REMOVE.iter().flatten()).chain(ACTION_MORE).copied().collect()
}

fn part(fields: &[Field], v: &Value) -> Value {
    let mut out = form::body(fields, v);
    if !v["id"].is_null() {
        out["id"] = v["id"].clone();
    }
    out
}

fn body(cx: &mut Cx, draft: &Value) -> Value {
    let mut out = form::body(WORKFLOW, draft);
    out["triggers"] = draft.list("triggers").iter().map(|v| part(TRIGGER, v)).collect();
    let fields = cx.store.list(Kind::CustomField);
    let all = action_fields();
    out["actions"] = draft
        .list("actions")
        .iter()
        .map(|v| {
            let mut new = part(&all, v);
            // Werte nur für Felder, die noch ausgewählt sind.
            let values: serde_json::Map<String, Value> = v
                .ids("assign_custom_fields")
                .iter()
                .filter_map(|id| {
                    let value = &v["assign_custom_fields_values"][id.to_string()];
                    let value = fields.get(*id).map_or_else(|| value.clone(), |f| for_server(f, value));
                    (!value.is_null()).then(|| (id.to_string(), value))
                })
                .collect();
            new["assign_custom_fields_values"] = values.into();
            new["email"] = if kind(v) == 3 { part(EMAIL, &v["email"]) } else { Value::Null };
            new["webhook"] = if kind(v) == 4 { part(WEBHOOK, &v["webhook"]) } else { Value::Null };
            new
        })
        .collect();
    out
}

fn parts(ui: &mut Ui, list: &mut Value, heading: &str, mut show: impl FnMut(&mut Ui, &mut Value)) {
    let mut gone = None;
    let mut up = None;
    let list = list.as_array_mut().into_iter().flatten();
    for (i, v) in list.enumerate() {
        ui.push_id((heading, i), |ui| {
            theme::card(ui).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} {}", t(heading), i + 1)).strong());
                    if theme::icon_button(ui, icon::TRASH, t("Delete")).clicked() {
                        gone = Some(i);
                    }
                    if i > 0 && theme::icon_button(ui, icon::UP, t("Move up")).clicked() {
                        up = Some(i);
                    }
                });
                show(ui, v);
            });
        });
        ui.add_space(6.0);
    }
    ui.data_mut(|d| d.insert_temp(egui::Id::unique("wf-weg"), (gone, up)));
}

fn reorder(ui: &Ui, list: &mut Value) {
    let (gone, up) = ui
        .data_mut(|d| d.remove_temp::<(Option<usize>, Option<usize>)>(egui::Id::unique("wf-weg")))
        .unwrap_or_default();
    if let Some(list) = list.as_array_mut() {
        if let Some(i) = up {
            list.swap(i, i - 1);
        }
        if let Some(i) = gone {
            list.remove(i);
        }
    }
}

impl View for Editor {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let is_new = self.draft["id"].is_null();
        title(ui, if is_new { t("Create new workflow") } else { t("Edit workflow") });
        ui.horizontal(|ui| {
            let (a, b) = (self.draft.list("triggers").len(), self.draft.list("actions").len());
            ui.selectable_value(&mut self.tab, 0, t("General"));
            ui.selectable_value(&mut self.tab, 1, count(a as u64, "{} trigger", "{} triggers"));
            ui.selectable_value(&mut self.tab, 2, count(b as u64, "{} action", "{} actions"));
        });
        ui.add_space(8.0);
        match self.tab {
            0 => form::show(ui, cx, WORKFLOW, &mut self.draft),
            1 => {
                let list = &mut self.draft["triggers"];
                parts(ui, list, n("Trigger"), |ui, v| form::show(ui, cx, TRIGGER, v));
                reorder(ui, list);
                if theme::text_button(ui, icon::PLUS, t("Add Trigger")).clicked() {
                    list.as_array_mut().into_iter().for_each(|l| l.push(new_trigger()));
                }
            }
            _ => {
                let list = &mut self.draft["actions"];
                let fields = action_fields();
                parts(ui, list, n("Action"), |ui, v| {
                    form::show(ui, cx, &fields, v);
                    match kind(v) {
                        1 => values(ui, cx, v),
                        3 => nested(ui, cx, v, "email", EMAIL),
                        4 => nested(ui, cx, v, "webhook", WEBHOOK),
                        _ => {}
                    }
                });
                reorder(ui, list);
                if theme::text_button(ui, icon::PLUS, t("Add Action")).clicked() {
                    list.as_array_mut().into_iter().for_each(|l| l.push(new_action()));
                }
            }
        }
        if buttons(ui, cx, t("Save"), !self.draft.text("name").trim().is_empty()) {
            let body = body(cx, &self.draft);
            let call = match self.draft["id"].as_u64() {
                Some(id) => Call::patch(format!("workflows/{id}/"), body),
                None => Call::post("workflows/", body),
            };
            cx.submit(call.refresh("workflows/").say(t("Saved.")));
        }
    }

    fn width(&self) -> f32 {
        680.0
    }
}

fn nested(ui: &mut Ui, cx: &mut Cx, v: &mut Value, key: &str, fields: &[Field]) {
    if !v[key].is_object() {
        v[key] = json!({ "include_document": false, "use_params": true, "as_json": false });
    }
    form::show(ui, cx, fields, &mut v[key]);
}

/// Werte der zugewiesenen Zusatzfelder.
fn values(ui: &mut Ui, cx: &mut Cx, v: &mut Value) {
    let ids = v.ids("assign_custom_fields");
    if ids.is_empty() {
        return;
    }
    section(ui, t("Values"));
    let all = cx.store.list(Kind::CustomField);
    if !v["assign_custom_fields_values"].is_object() {
        v["assign_custom_fields_values"] = json!({});
    }
    for id in ids {
        let Some(field) = all.get(id) else { continue };
        ui.push_id(id, |ui| {
            ui.label(label(field));
            let value = &mut v["assign_custom_fields_values"][id.to_string()];
            custom_value(ui, cx, field, value, 400.0);
            ui.add_space(4.0);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_has_no_numbers_of_the_original() {
        let w = json!({
            "id": 1, "name": "A", "triggers": [{"id": 2, "filter_has_tags": [3]}],
            "actions": [{"id": 4, "email": {"id": 5, "to": "x"}}],
        });
        let new = copy(&w);
        assert_eq!(new["triggers"], json!([{"filter_has_tags": [3]}]));
        assert_eq!(new["actions"], json!([{"email": {"to": "x"}}]));
        assert!(new["id"].is_null() && new["enabled"] == false);
    }
}
