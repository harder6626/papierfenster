//! Formulare aus Feldbeschreibungen. Bearbeitet wird direkt das JSON-Objekt, das der Server versteht.

use eframe::egui::{self, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::fields::{self, Permissions, pick_many, pick_one};
use crate::i18n::t;
use crate::store::{Call, Json, Kind};
use crate::view::{Cx, View, buttons, choice, muted, secret, switch, title};

#[derive(Clone, Copy)]
pub enum Input {
    Text,
    Lines(usize),
    Secret,
    Integer,
    /// Zahl, die auch leer bleiben darf.
    Float,
    Bool,
    /// Ja, Nein oder die Voreinstellung des Servers.
    Maybe,
    Numbers(&'static [(i64, &'static str)]),
    Words(&'static [(&'static str, &'static str)]),
    /// Feste Werte des Servers, unübersetzt, oder leer.
    Options(&'static [&'static str]),
    One(Kind),
    Many(Kind),
    Color,
    Json,
    /// Mehrere feste Zahlen zum Ankreuzen.
    CheckNumbers(&'static [(i64, &'static str)]),
    CheckWords(&'static [(&'static str, &'static str)]),
    /// Liste von Texten, einer pro Zeile.
    Strings,
    /// Name und Wert, ein Paar pro Zeile.
    Pairs,
    /// Abfrage nach Zusatzfeldern.
    Query,
    /// Wird von der Seite selbst behandelt.
    File,
}

#[derive(Clone, Copy)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub input: Input,
    pub hint: &'static str,
    /// Nur zeigen, wenn es zu den anderen Angaben passt.
    pub when: Option<fn(&Value) -> bool>,
}

impl Field {
    pub const fn new(key: &'static str, label: &'static str, input: Input) -> Self {
        Self { key, label, input, hint: "", when: None }
    }

    pub const fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }

    pub const fn when(mut self, when: fn(&Value) -> bool) -> Self {
        self.when = Some(when);
        self
    }

    pub fn show(&self, ui: &mut Ui, cx: &mut Cx, draft: &mut Value) {
        if self.when.is_some_and(|when| !when(draft)) {
            return;
        }
        let width = ui.available_width() - 4.0;
        let value = draft[self.key].clone();
        let text = || match &value {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            v => v.to_string(),
        };
        let name = if self.label.is_empty() { "" } else { t(self.label) };
        ui.push_id(self.key, |ui| {
            if let Input::Bool = self.input {
                let mut on = value.as_bool().unwrap_or(false);
                let hint = if self.hint.is_empty() { "" } else { t(self.hint) };
                if switch(ui, &mut on, name, hint) {
                    draft[self.key] = on.into();
                }
                return;
            }
            let label = (!name.is_empty()).then(|| ui.label(RichText::new(name).size(13.0)).id);
            let named = |r: egui::Response| match label {
                Some(id) => r.labelled_by(id),
                None => r,
            };
            match self.input {
                Input::Text | Input::Lines(_) => {
                    let mut text = text();
                    let edit = match self.input {
                        Input::Lines(rows) => TextEdit::multiline(&mut text).desired_rows(rows),
                        _ => TextEdit::singleline(&mut text),
                    };
                    if named(ui.add(edit.desired_width(width))).changed() {
                        // Leer heißt leer, außer der Server kannte dort schon „nichts“.
                        draft[self.key] =
                            if text.is_empty() && value.is_null() { Value::Null } else { text.into() };
                    }
                }
                Input::Secret => {
                    let mut text = text();
                    if secret(ui, "", &mut text) {
                        draft[self.key] = text.into();
                    }
                }
                Input::Integer | Input::Float => {
                    // Beim Tippen bleibt es Text, erst `clean` macht Zahlen daraus.
                    let mut text = text();
                    let edit = TextEdit::singleline(&mut text).desired_width(140.0);
                    if named(ui.add(edit)).changed() {
                        draft[self.key] = if text.trim().is_empty() { Value::Null } else { text.into() };
                    }
                }
                Input::Maybe => {
                    let mut now = value.as_bool();
                    let options = [(None, t("Default")), (Some(true), t("Yes")), (Some(false), t("No"))];
                    if choice(ui, "wahl", &mut now, &options) {
                        draft[self.key] = json!(now);
                    }
                }
                Input::Numbers(options) => {
                    let mut now = value.as_i64();
                    let options: Vec<(Option<i64>, &str)> =
                        options.iter().map(|(v, text)| (Some(*v), t(text))).collect();
                    if choice(ui, "wahl", &mut now, &options) {
                        draft[self.key] = json!(now);
                    }
                }
                Input::Words(options) => {
                    let mut now = text();
                    let options: Vec<(String, &str)> =
                        options.iter().map(|(v, text)| ((*v).to_owned(), t(text))).collect();
                    if choice(ui, "wahl", &mut now, &options) {
                        draft[self.key] = now.into();
                    }
                }
                Input::Options(options) => {
                    let mut now = value.as_str().map(str::to_owned).filter(|s| !s.is_empty());
                    let mut list = vec![(None, t("Default"))];
                    list.extend(options.iter().map(|v| (Some((*v).to_owned()), *v)));
                    if choice(ui, "wahl", &mut now, &list) {
                        draft[self.key] = json!(now);
                    }
                }
                Input::One(kind) => {
                    let mut now = value.as_u64();
                    if pick_one(ui, cx, kind, &mut now, width) {
                        draft[self.key] = json!(now);
                    }
                }
                Input::Many(kind) => {
                    let mut now = draft.ids(self.key);
                    if pick_many(ui, cx, kind, &mut now, width) {
                        draft[self.key] = json!(now);
                    }
                }
                Input::Color => {
                    let mut text = text();
                    fields::color(ui, &mut text);
                    if value != *text {
                        draft[self.key] = text.into();
                    }
                }
                Input::Json => {
                    let mut text = match &value {
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        v => serde_json::to_string_pretty(v).unwrap_or_default(),
                    };
                    let edit = TextEdit::multiline(&mut text).desired_rows(3).desired_width(width);
                    if named(ui.add(edit.code_editor())).changed() {
                        // Bleibt Text bis zum Speichern, sonst springt er beim Tippen.
                        draft[self.key] =
                            if text.trim().is_empty() { Value::Null } else { text.clone().into() };
                    }
                    if !text.trim().is_empty() && serde_json::from_str::<Value>(&text).is_err() {
                        ui.colored_label(crate::theme::of(ui).danger, t("This is not valid JSON."));
                    }
                }
                Input::CheckNumbers(options) => {
                    let options: Vec<_> = options.iter().map(|o| (Value::from(o.0), o.1)).collect();
                    checks(ui, &mut draft[self.key], &options);
                }
                Input::CheckWords(options) => {
                    let options: Vec<_> = options.iter().map(|o| (Value::from(o.0), o.1)).collect();
                    checks(ui, &mut draft[self.key], &options);
                }
                Input::Strings | Input::Pairs => {
                    let mut text = as_lines(&value);
                    let hint = if matches!(self.input, Input::Pairs) { t("Name: value") } else { "" };
                    let edit = TextEdit::multiline(&mut text).desired_rows(2).desired_width(width);
                    if named(ui.add(edit.hint_text(hint))).changed() {
                        draft[self.key] = text.into();
                    }
                }
                Input::Query => {
                    let mut now = value.as_str().map(str::to_owned).filter(|s| !s.is_empty());
                    let id = ui.scope_id().with("abfrage");
                    if crate::filter::query(ui, cx, id, &mut now) {
                        draft[self.key] = json!(now);
                    }
                }
                Input::Bool | Input::File => {}
            }
            if !self.hint.is_empty() {
                muted(ui, t(self.hint));
            }
            ui.add_space(6.0);
        });
    }

    /// Wert so, wie der Server ihn braucht.
    pub fn clean(&self, value: &Value) -> Value {
        match (self.input, value) {
            (Input::Integer, Value::String(s)) => {
                s.trim().parse::<i64>().map_or_else(|_| value.clone(), Value::from)
            }
            (Input::Float, Value::String(s)) => {
                let text = s.trim().replace(',', ".");
                match (text.parse::<i64>(), text.parse::<f64>()) {
                    (Ok(n), _) => n.into(),
                    (_, Ok(n)) => n.into(),
                    _ => value.clone(),
                }
            }
            (Input::Json, Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| value.clone()),
            (Input::Strings, Value::String(s)) => json!(crate::view::split_lines(s)),
            (Input::Pairs, Value::String(s)) => crate::view::split_lines(s)
                .into_iter()
                .filter_map(|line| line.split_once(':'))
                .map(|(name, value)| (name.trim().to_owned(), Value::from(value.trim())))
                .collect::<serde_json::Map<_, _>>()
                .into(),
            (_, v) => v.clone(),
        }
    }
}

fn as_lines(value: &Value) -> String {
    let plain = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
    match value {
        Value::String(s) => s.clone(),
        Value::Array(list) => list.iter().map(plain).collect::<Vec<_>>().join("\n"),
        Value::Object(map) => {
            map.iter().map(|(k, v)| format!("{k}: {}", plain(v))).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

fn checks(ui: &mut Ui, list: &mut Value, options: &[(Value, &'static str)]) {
    if !list.is_array() {
        *list = json!([]);
    }
    let list = list.as_array_mut().expect("gerade angelegt");
    ui.horizontal_wrapped(|ui| {
        for (value, text) in options {
            let mut on = list.contains(value);
            if ui.checkbox(&mut on, t(text)).changed() {
                if on { list.push(value.clone()) } else { list.retain(|v| v != value) }
            }
        }
    });
}

pub fn show(ui: &mut Ui, cx: &mut Cx, fields: &[Field], draft: &mut Value) {
    for field in fields {
        field.show(ui, cx, draft);
    }
}

/// Nur die beschriebenen Felder, mit richtigen Zahlen.
pub fn body(fields: &[Field], draft: &Value) -> Value {
    fields
        .iter()
        .filter(|f| !matches!(f.input, Input::File) && draft.get(f.key).is_some())
        .map(|f| (f.key.to_owned(), f.clean(&draft[f.key])))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// Fenster zum Anlegen und Bearbeiten eines Objekts.
pub struct Edit {
    title: String,
    path: &'static str,
    id: Option<u64>,
    draft: Value,
    fields: &'static [Field],
    /// Besitzer und Rechte, falls es sie für diese Objekte gibt.
    rights: Option<Permissions>,
    show_rights: bool,
    /// Dokument zum Ausprobieren eines Speicherpfads.
    sample: Vec<u64>,
}

impl Edit {
    fn test_path(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.collapsing(t("Test path"), |ui| {
            fields::documents(ui, cx, &mut self.sample, 440.0);
            let path = self.draft.text("path");
            if let Some(id) = self.sample.last().filter(|_| !path.trim().is_empty()) {
                let body = json!({ "document": id, "path": path });
                match cx.store.post("storage_paths/test/", &body).as_deref() {
                    Some(Value::String(result)) if !result.is_empty() => {
                        ui.monospace(result);
                    }
                    Some(_) => muted(ui, t("Path test failed")),
                    None => muted(ui, t("Loading...")),
                }
            }
            self.sample = self.sample.last().copied().into_iter().collect();
        });
    }

    pub fn new(
        title: impl Into<String>,
        path: &'static str,
        fields: &'static [Field],
        object: Value,
        rights: Option<Permissions>,
    ) -> Self {
        let id = object["id"].as_u64();
        Self {
            title: title.into(),
            path,
            id,
            draft: object,
            fields,
            rights,
            show_rights: false,
            sample: Vec::new(),
        }
    }
}

/// Voreingestellte Rechte für neue Objekte aus den Einstellungen.
pub fn default_rights(cx: &Cx) -> Permissions {
    let s = cx.session;
    let owner = match s.setting("permissions.default_owner") {
        // Ausdrücklich „niemand“ ist etwas anderes als nie eingestellt.
        Value::Null if s.setting("permissions").get("default_owner").is_some() => None,
        v => v.as_u64().or(Some(s.id())),
    };
    Permissions {
        owner,
        view_users: s.setting_ids("permissions.default_view_users"),
        view_groups: s.setting_ids("permissions.default_view_groups"),
        change_users: s.setting_ids("permissions.default_edit_users"),
        change_groups: s.setting_ids("permissions.default_edit_groups"),
    }
}

impl View for Edit {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, &self.title);
        if self.rights.is_some() {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.show_rights, false, t("Details"));
                ui.selectable_value(&mut self.show_rights, true, t("Permissions"));
            });
            ui.add_space(6.0);
        }
        match &mut self.rights {
            Some(rights) if self.show_rights => {
                rights.show(ui, cx);
            }
            _ => show(ui, cx, self.fields, &mut self.draft),
        }
        if self.path == Kind::StoragePath.path() && !self.show_rights {
            self.test_path(ui, cx);
        }
        let ready = self.draft["name"].as_str().is_none_or(|n| !n.trim().is_empty())
            && (self.fields.iter().all(|f| f.key != "name") || self.draft["name"].is_string());
        if buttons(ui, cx, t("Save"), ready) {
            let mut body = body(self.fields, &self.draft);
            if let Some(rights) = &self.rights {
                rights.write(&mut body);
            }
            let call = match self.id {
                Some(id) => Call::patch(format!("{}{id}/", self.path), body),
                None => Call::post(self.path, body),
            };
            let call = call.refresh(self.path).refresh("documents/").refresh("statistics/");
            cx.submit(call.say(t("Saved.")));
        }
    }

    fn width(&self) -> f32 {
        500.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers_become_numbers() {
        const FIELDS: &[Field] = &[
            Field::new("a", "", Input::Integer),
            Field::new("b", "", Input::Float),
            Field::new("c", "", Input::Json),
            Field::new("d", "", Input::Text),
            Field::new("e", "", Input::Pairs),
            Field::new("f", "", Input::Strings),
        ];
        let draft = json!({
            "a": "12", "b": "1,5", "c": "{\"x\": 1}", "d": "7", "e": "A: b:c\n", "f": "x\n\ny", "fremd": 1,
        });
        let wanted = json!({
            "a": 12, "b": 1.5, "c": {"x": 1}, "d": "7", "e": {"A": "b:c"}, "f": ["x", "y"],
        });
        assert_eq!(body(FIELDS, &draft), wanted);
        assert_eq!(body(FIELDS, &json!({"a": null})), json!({"a": null}));
    }
}
