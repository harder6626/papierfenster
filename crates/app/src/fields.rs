//! Eingabefelder für alles, was Dokumenten zugeordnet wird: Tags, Personen, Datum, Zusatzfelder, Rechte.

use eframe::egui::{
    self, Align, Color32, DragValue, Id, Layout, Popup, PopupCloseBehavior, Response, RichText, ScrollArea,
    TextEdit, Ui, vec2,
};
use serde_json::{Value, json};

use crate::dates;
use crate::i18n::{self, n, t, tf};
use crate::store::{Call, Json, Kind, label, query};
use crate::theme::{self, icon};
use crate::view::{Cx, choice, muted, toggle};

/// Knopf, der wie ein Auswahlfeld aussieht.
pub fn select_button(ui: &mut Ui, text: &str, empty: bool, width: f32) -> Response {
    let c = theme::of(ui);
    let text = RichText::new(text).color(if empty { c.muted } else { c.fg });
    ui.add(
        egui::Button::new(text)
            .truncate()
            .right_text(RichText::new(icon::DOWN).font(theme::symbols(16.0)).color(c.muted))
            .min_size(vec2(width, 28.0))
            .fill(c.field),
    )
}

/// Was in einer Auswahlliste angeklickt wurde.
enum Pick {
    Toggle(u64),
    Create(String),
}

/// Liste mit Suchfeld unter einem Knopf. `mark` liefert das Symbol vor jedem Eintrag.
fn list(
    ui: &mut Ui,
    cx: &mut Cx,
    kind: Kind,
    button: &Response,
    mark: &dyn Fn(u64) -> Option<char>,
    create: bool,
    top: impl FnOnce(&mut Ui, &mut Cx),
) -> Option<Pick> {
    let mut pick = None;
    let id = button.id.with("liste");
    let create = create && cx.session.can(&format!("add_{}", kind.right()));
    Popup::menu(button).id(id).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(280.0).show(
        |ui| {
            let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            let edit = TextEdit::singleline(&mut text).id(id.with("suche")).hint_text(t("Search"));
            let edit = ui.add(edit.desired_width(f32::INFINITY).align(egui::Align2::LEFT_CENTER));
            if !ui.data(|d| d.get_temp::<bool>(id.with("offen")).unwrap_or(false)) {
                edit.request_focus();
                ui.data_mut(|d| d.insert_temp(id.with("offen"), true));
            }
            top(ui, cx);
            let all = cx.store.list(kind);
            let wanted = text.trim().to_lowercase();
            let found: Vec<&Value> =
                all.items.iter().filter(|i| label(i).to_lowercase().contains(&wanted)).collect();
            let enter =
                edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !wanted.is_empty();
            if enter && let Some(first) = found.first() {
                pick = Some(Pick::Toggle(first.number("id")));
            }
            ScrollArea::vertical().max_height(300.0).min_scrolled_height(300.0).show_rows(
                ui,
                28.0,
                found.len(),
                |ui, rows| {
                    ui.set_min_width(264.0);
                    for item in &found[rows] {
                        let number = item.number("id");
                        ui.horizontal(|ui| {
                            ui.add_space(item.number("depth") as f32 * 14.0);
                            let symbol = mark(number).unwrap_or(' ');
                            let color = theme::of(ui).primary;
                            ui.label(RichText::new(symbol).font(theme::symbols(16.0)).color(color));
                            if kind == Kind::Tag {
                                dot(ui, theme::hex(item.text("color")));
                            }
                            let space = ui.available_width();
                            let button = egui::Button::new(label(item)).truncate().frame_when_inactive(false);
                            if ui.add(button.right_text("").min_size(vec2(space, 26.0))).clicked() {
                                pick = Some(Pick::Toggle(number));
                            }
                        });
                    }
                },
            );
            let exact = all.by_name(&text).is_some();
            if create && !wanted.is_empty() && !exact {
                let name = text.trim().to_owned();
                if theme::text_button(ui, icon::PLUS, &tf("Create “{}”", &[&name])).clicked()
                    || (enter && found.is_empty())
                {
                    pick = Some(Pick::Create(name));
                }
            } else if found.is_empty() {
                muted(ui, t("No results"));
            }
            if pick.is_some() {
                text.clear();
            }
            ui.data_mut(|d| d.insert_temp(id, text));
        },
    );
    if !Popup::is_id_open(ui.ctx(), id) {
        ui.data_mut(|d| {
            d.remove::<bool>(id.with("offen"));
            d.remove::<String>(id);
        });
    }
    pick
}

fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}

/// Legt ein Objekt an; seine Nummer holt sich das Feld `mailbox` beim nächsten Zeichnen ab.
fn create(cx: &mut Cx, kind: Kind, name: String, mailbox: Id) {
    let body = match kind {
        Kind::Tag => json!({ "name": name, "color": "#a6cee3", "matching_algorithm": 6, "match": "" }),
        Kind::StoragePath => json!({ "name": name, "path": "{{ title }}" }),
        _ => json!({ "name": name, "matching_algorithm": 6, "match": "" }),
    };
    let ctx = cx.backend.ctx.clone();
    let call = Call::post(kind.path(), body).refresh(kind.path());
    cx.call(call.then(move |_, made| {
        ctx.data_mut(|d| d.insert_temp(mailbox, made.number("id")));
    }));
}

fn created(ui: &Ui, mailbox: Id) -> Option<u64> {
    ui.data_mut(|d| d.remove_temp::<u64>(mailbox)).filter(|id| *id > 0)
}

/// Ein Objekt auswählen, oder keins.
pub fn pick_one(ui: &mut Ui, cx: &mut Cx, kind: Kind, value: &mut Option<u64>, width: f32) -> bool {
    let name = value.map(|id| cx.store.list(kind).name(id));
    let button = select_button(ui, name.as_deref().unwrap_or(t("None")), value.is_none(), width);
    let mailbox = button.id.with("neu");
    let now = *value;
    let mut clear = false;
    let creatable = !matches!(kind, Kind::User | Kind::Group | Kind::StoragePath);
    let pick =
        list(ui, cx, kind, &button, &|id| (now == Some(id)).then_some(icon::CHECK), creatable, |ui, _| {
            clear = now.is_some() && ui.button(t("None")).clicked();
        });
    let mut changed = false;
    match pick {
        Some(Pick::Toggle(id)) => {
            *value = if now == Some(id) { None } else { Some(id) };
            changed = true;
        }
        Some(Pick::Create(name)) => create(cx, kind, name, mailbox),
        None if clear => {
            *value = None;
            changed = true;
        }
        None => {}
    }
    if changed {
        Popup::close_id(ui.ctx(), button.id.with("liste"));
    }
    if let Some(id) = created(ui, mailbox) {
        *value = Some(id);
        changed = true;
    }
    changed
}

/// Mehrere Objekte auswählen; gewählte stehen als Schildchen darüber.
pub fn pick_many(ui: &mut Ui, cx: &mut Cx, kind: Kind, value: &mut Vec<u64>, width: f32) -> bool {
    let mut changed = false;
    if !value.is_empty() {
        let mut gone = None;
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(width);
            for id in value.iter() {
                if chip(ui, cx, kind, *id, true).clicked() {
                    gone = Some(*id);
                }
            }
        });
        if let Some(id) = gone {
            value.retain(|v| *v != id);
            changed = true;
        }
    }
    let button = select_button(ui, t("Add…"), true, width);
    let mailbox = button.id.with("neu");
    let now = value.clone();
    let creatable = !matches!(kind, Kind::User | Kind::Group | Kind::StoragePath | Kind::CustomField);
    let pick =
        list(ui, cx, kind, &button, &|id| now.contains(&id).then_some(icon::CHECK), creatable, |_, _| {});
    match pick {
        Some(Pick::Toggle(id)) => {
            if now.contains(&id) {
                value.retain(|v| *v != id);
            } else {
                value.push(id);
            }
            changed = true;
        }
        Some(Pick::Create(name)) => create(cx, kind, name, mailbox),
        None => {}
    }
    if let Some(id) = created(ui, mailbox) {
        value.push(id);
        changed = true;
    }
    changed
}

/// Objekte mit drei Zuständen: `+` hinzufügen, `−` entfernen, sonst unverändert.
pub fn pick_changes(
    ui: &mut Ui,
    cx: &mut Cx,
    kind: Kind,
    button: &Response,
    add: &mut Vec<u64>,
    remove: &mut Vec<u64>,
    top: impl FnOnce(&mut Ui, &mut Cx),
) -> bool {
    let (plus, minus) = (add.clone(), remove.clone());
    let mark = move |id| {
        if plus.contains(&id) { Some(icon::CHECK) } else { minus.contains(&id).then_some(icon::CLOSE) }
    };
    let Some(Pick::Toggle(id)) = list(ui, cx, kind, button, &mark, false, top) else { return false };
    if add.contains(&id) {
        add.retain(|v| *v != id);
        remove.push(id);
    } else if remove.contains(&id) {
        remove.retain(|v| *v != id);
    } else {
        add.push(id);
    }
    true
}

/// Schildchen mit Namen, Tags in ihrer Farbe.
pub fn chip(ui: &mut Ui, cx: &mut Cx, kind: Kind, id: u64, removable: bool) -> Response {
    let all = cx.store.list(kind);
    let c = theme::of(ui);
    let (back, front) = match all.get(id).filter(|_| kind == Kind::Tag) {
        Some(tag) => (theme::hex(tag.text("color")), theme::hex(tag.text("text_color"))),
        None => (c.field, c.fg),
    };
    let name = all.name(id);
    let text = if removable { format!("{name}  ×") } else { name };
    theme::chip(ui, &text, back, front)
}

/// Datum mit Kalender. Leer = kein Datum.
pub fn date(ui: &mut Ui, value: &mut String, width: f32) -> bool {
    let shown = if value.is_empty() { t("No date").to_owned() } else { i18n::date(value) };
    let button = select_button(ui, &shown, value.is_empty(), width);
    let id = button.id.with("kalender");
    let before = value.clone();
    Popup::menu(&button).id(id).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(250.0);
        let start = dates::parse(value).unwrap_or_else(dates::today);
        let (mut y, mut m) = ui.data(|d| d.get_temp::<(i64, u32)>(id)).unwrap_or((start.0, start.1));
        let mut typed: String = ui.data(|d| d.get_temp(id.with("text"))).unwrap_or_else(|| value.clone());
        ui.horizontal(|ui| {
            let edit = TextEdit::singleline(&mut typed).hint_text("2026-12-31").desired_width(130.0);
            if ui.add(edit).changed()
                && let Some(iso) = read_date(&typed)
            {
                (y, m) = dates::parse(&iso).map_or((y, m), |d| (d.0, d.1));
                *value = iso;
            }
            if ui.button(t("Today")).clicked() {
                let (ty, tm, td) = dates::today();
                (y, m) = (ty, tm);
                *value = dates::iso(ty, tm, td);
                typed.clone_from(value);
            }
        });
        ui.horizontal(|ui| {
            if theme::icon_button(ui, icon::LEFT, t("Previous month")).clicked() {
                (y, m) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
            }
            ui.label(RichText::new(month(m)).strong());
            ui.add(DragValue::new(&mut y).range(1000..=9999).custom_formatter(|v, _| format!("{v:.0}")));
            if theme::icon_button(ui, icon::RIGHT, t("Next month")).clicked() {
                (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
            }
        });
        egui::Grid::new(id.with("tage")).spacing(vec2(2.0, 2.0)).show(ui, |ui| {
            let names = if i18n::is_german() {
                ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]
            } else {
                ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
            };
            for name in names {
                ui.vertical_centered(|ui| muted(ui, name));
            }
            ui.end_row();
            let first = dates::weekday(y, m, 1);
            for _ in 0..first {
                ui.label("");
            }
            for d in 1..=dates::month_days(y, m) {
                let iso = dates::iso(y, m, d);
                let day = egui::Button::new(d.to_string()).selected(*value == iso).min_size(vec2(32.0, 26.0));
                if ui.add(day).clicked() {
                    value.clone_from(&iso);
                    typed = iso;
                    ui.close();
                }
                if (first + d).is_multiple_of(7) {
                    ui.end_row();
                }
            }
        });
        if !value.is_empty() && ui.button(t("No date")).clicked() {
            value.clear();
            typed.clear();
            ui.close();
        }
        ui.data_mut(|data| {
            data.insert_temp(id, (y, m));
            data.insert_temp(id.with("text"), typed);
        });
    });
    if !Popup::is_id_open(ui.ctx(), id) {
        ui.data_mut(|d| {
            d.remove::<(i64, u32)>(id);
            d.remove::<String>(id.with("text"));
        });
    }
    *value != before
}

fn month(m: u32) -> &'static str {
    const NAMES: [&str; 12] = [
        n("January"),
        n("February"),
        n("March"),
        n("April"),
        n("May"),
        n("June"),
        n("July"),
        n("August"),
        n("September"),
        n("October"),
        n("November"),
        n("December"),
    ];
    t(NAMES[m as usize - 1])
}

/// Versteht `2026-12-31`, `31.12.2026` und `31.12.26`.
pub fn read_date(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() == 10 && text.contains('-') {
        return dates::parse(text).map(|(y, m, d)| dates::iso(y, m, d));
    }
    let parts: Vec<&str> = text.split('.').map(str::trim).collect();
    let [d, m, y] = parts[..] else { return None };
    let year: i64 = y.parse().ok()?;
    let year = match y.len() {
        2 => 2000 + year,
        4 => year,
        _ => return None,
    };
    let iso = dates::iso(year, m.parse().ok()?, d.parse().ok()?);
    dates::parse(&iso).map(|_| iso)
}

/// Besitzer und Rechte eines Objekts.
#[derive(Clone, Default, PartialEq)]
pub struct Permissions {
    pub owner: Option<u64>,
    pub view_users: Vec<u64>,
    pub view_groups: Vec<u64>,
    pub change_users: Vec<u64>,
    pub change_groups: Vec<u64>,
}

impl Permissions {
    /// Liest `owner` und `permissions` eines Objekts.
    pub fn of(object: &Value) -> Self {
        Self::read(object["owner"].as_u64(), &object["permissions"])
    }

    pub fn read(owner: Option<u64>, p: &Value) -> Self {
        Self {
            owner,
            view_users: p["view"].ids("users"),
            view_groups: p["view"].ids("groups"),
            change_users: p["change"].ids("users"),
            change_groups: p["change"].ids("groups"),
        }
    }

    pub fn json(&self) -> Value {
        json!({
            "view": { "users": self.view_users, "groups": self.view_groups },
            "change": { "users": self.change_users, "groups": self.change_groups },
        })
    }

    /// Schreibt Besitzer und Rechte in eine Anfrage.
    pub fn write(&self, body: &mut Value) {
        body["owner"] = json!(self.owner);
        body["set_permissions"] = self.json();
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool {
        let width = ui.available_width().min(420.0);
        let mut changed = false;
        ui.push_id("rechte", |ui| {
            ui.label(t("Owner"));
            changed |=
                ui.push_id("besitzer", |ui| pick_one(ui, cx, Kind::User, &mut self.owner, width)).inner;
            muted(ui, t("Objects without an owner can be viewed and edited by all users"));
            ui.add_space(6.0);
            for (text, users, groups) in [
                (t("View"), &mut self.view_users, &mut self.view_groups),
                (t("Edit"), &mut self.change_users, &mut self.change_groups),
            ] {
                ui.push_id(text, |ui| {
                    ui.label(RichText::new(text).font(theme::medium(14.0)));
                    ui.label(t("Users"));
                    changed |= ui.push_id("u", |ui| pick_many(ui, cx, Kind::User, users, width)).inner;
                    ui.label(t("Groups"));
                    changed |= ui.push_id("g", |ui| pick_many(ui, cx, Kind::Group, groups, width)).inner;
                });
                ui.add_space(6.0);
            }
            muted(ui, t("Edit permissions also grant viewing permissions"));
        });
        changed
    }
}

/// Arten von Zusatzfeldern.
pub const DATA_TYPES: [(&str, &str); 10] = [
    ("string", n("Text")),
    ("longtext", n("Long Text")),
    ("date", n("Date")),
    ("boolean", n("Boolean")),
    ("integer", n("Integer")),
    ("float", n("Number")),
    ("monetary", n("Monetary")),
    ("select", n("Select")),
    ("url", n("Url")),
    ("documentlink", n("Document Link")),
];

/// Wert eines Zusatzfelds bearbeiten. Zahlen bleiben beim Tippen Text, siehe [`for_server`].
pub fn custom_value(ui: &mut Ui, cx: &mut Cx, field: &Value, value: &mut Value, width: f32) -> bool {
    let as_text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    };
    match field.text("data_type") {
        "boolean" => {
            let mut on = value.as_bool().unwrap_or(false);
            let changed = toggle(ui, &mut on, label(field));
            if changed {
                *value = on.into();
            }
            changed
        }
        "date" => {
            let mut text = as_text(value);
            let changed = date(ui, &mut text, width);
            if changed {
                *value = crate::view::or_null(&text);
            }
            changed
        }
        "select" => {
            let mut now = value.clone();
            let mut options = vec![(Value::Null, t("None"))];
            let list = field["extra_data"].list("select_options");
            options.extend(list.iter().map(|o| (o["id"].clone(), o.text("label"))));
            let changed = choice(ui, ("auswahl", field.number("id")), &mut now, &options);
            if changed {
                *value = now;
            }
            changed
        }
        "documentlink" => {
            let mut ids: Vec<u64> =
                value.as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
            let changed = documents(ui, cx, &mut ids, width);
            if changed {
                *value = json!(ids);
            }
            changed
        }
        "monetary" => {
            let text = as_text(value);
            let split = text.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(text.len());
            let standard = field["extra_data"].text("default_currency");
            let standard = if standard.is_empty() { "EUR" } else { standard };
            let mut currency = if split == 0 { standard.to_owned() } else { text[..split].to_owned() };
            let mut amount = text[split..].to_owned();
            let mut changed = false;
            ui.horizontal(|ui| {
                changed |= ui
                    .add(TextEdit::singleline(&mut currency).desired_width(44.0).margin(vec2(8.0, 4.0)))
                    .changed();
                let edit = TextEdit::singleline(&mut amount).hint_text("0.00");
                changed |= ui.add(edit.desired_width(width - 92.0)).changed();
            });
            if changed {
                let code: String = currency
                    .chars()
                    .filter(char::is_ascii_alphabetic)
                    .take(3)
                    .collect::<String>()
                    .to_uppercase();
                *value = if amount.trim().is_empty() {
                    Value::Null
                } else {
                    format!("{code}{}", amount.trim().replace(',', ".")).into()
                };
            }
            changed
        }
        kind => {
            let mut text = as_text(value);
            let changed = if kind == "longtext" {
                ui.add(TextEdit::multiline(&mut text).desired_rows(3).desired_width(width)).changed()
            } else {
                ui.horizontal(|ui| {
                    let link = kind == "url" && text.starts_with("http");
                    let edit =
                        TextEdit::singleline(&mut text).desired_width(width - if link { 44.0 } else { 0.0 });
                    let changed = ui.add(edit).changed();
                    if link && theme::icon_button(ui, icon::OPEN, t("Open link")).clicked() {
                        crate::mac::open(&text);
                    }
                    changed
                })
                .inner
            };
            if changed {
                *value = if text.is_empty() { Value::Null } else { text.into() };
            }
            changed
        }
    }
}

/// Getippte Zahlen in echte umwandeln, damit der Server sie annimmt.
pub fn for_server(field: &Value, value: &Value) -> Value {
    let Some(text) = value.as_str() else { return value.clone() };
    match field.text("data_type") {
        "integer" => text.trim().parse::<i64>().map_or_else(|_| value.clone(), Value::from),
        "float" => text.trim().replace(',', ".").parse::<f64>().map_or_else(|_| value.clone(), Value::from),
        _ => value.clone(),
    }
}

/// Wert eines Zusatzfelds zum Lesen.
pub fn custom_text(cx: &mut Cx, field: &Value, value: &Value) -> String {
    match (field.text("data_type"), value) {
        (_, Value::Null) => String::new(),
        ("boolean", v) => t(if v.as_bool() == Some(true) { "Yes" } else { "No" }).to_owned(),
        ("date", Value::String(s)) => i18n::date(s),
        ("monetary", Value::String(s)) => money(s),
        ("select", v) => {
            let options = field["extra_data"].list("select_options");
            options.iter().find(|o| o["id"] == *v).map_or_else(String::new, |o| o.text("label").to_owned())
        }
        ("documentlink", v) => {
            let ids: Vec<u64> = v.as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
            let titles = titles(cx, &ids);
            ids.iter()
                .map(|id| titles.get(id).cloned().unwrap_or_else(|| format!("#{id}")))
                .collect::<Vec<_>>()
                .join(", ")
        }
        (_, Value::String(s)) => s.clone(),
        (_, v) => v.to_string(),
    }
}

/// `EUR1234.5` → `1.234,50 €`
fn money(text: &str) -> String {
    let split = text.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(text.len());
    let (code, amount) = text.split_at(split);
    let Ok(amount) = amount.parse::<f64>() else { return text.to_owned() };
    let cents = (amount.abs() * 100.0).round() as u64;
    let point = if i18n::is_german() { ',' } else { '.' };
    let sign = if amount < 0.0 { "−" } else { "" };
    let sum = format!("{sign}{}{point}{:02}", i18n::number(cents / 100), cents % 100);
    let code = match code {
        "EUR" => "€",
        "USD" => "$",
        "GBP" => "£",
        code => code,
    };
    format!("{sum} {code}").trim().to_owned()
}

/// Titel zu Dokumentnummern, so weit schon geladen.
pub fn titles(cx: &mut Cx, ids: &[u64]) -> std::collections::HashMap<u64, String> {
    if ids.is_empty() {
        return Default::default();
    }
    let list = ids.iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
    let path = query(
        "documents/",
        &[("id__in", list), ("fields", "id,title".into()), ("page_size", ids.len().to_string())],
    );
    let found = cx.store.get(&path).unwrap_or_default();
    found.list("results").iter().map(|d| (d.number("id"), d.text("title").to_owned())).collect()
}

/// Dokumente suchen und auswählen.
pub fn documents(ui: &mut Ui, cx: &mut Cx, ids: &mut Vec<u64>, width: f32) -> bool {
    let mut changed = false;
    let names = titles(cx, ids);
    let mut gone = None;
    for id in ids.iter() {
        ui.horizontal(|ui| {
            ui.set_max_width(width);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button(ui, icon::CLOSE, t("Remove")).clicked() {
                    gone = Some(*id);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let name = names.get(id).cloned().unwrap_or_else(|| format!("#{id}"));
                    if ui.add(egui::Link::new(name)).clicked() {
                        cx.go(crate::shell::Route::Document(*id));
                    }
                });
            });
        });
    }
    if let Some(id) = gone {
        ids.retain(|i| *i != id);
        changed = true;
    }
    let button = select_button(ui, t("Search for documents"), true, width);
    let id = button.id.with("suche");
    Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(320.0).show(|ui| {
        let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        ui.add(
            TextEdit::singleline(&mut text)
                .hint_text(t("Title"))
                .desired_width(f32::INFINITY)
                .align(egui::Align2::LEFT_CENTER),
        );
        let mut pairs = vec![("fields", "id,title,created".to_owned()), ("page_size", "12".to_owned())];
        if !text.trim().is_empty() {
            pairs.push(("title__icontains", text.trim().to_owned()));
        }
        let found = cx.store.get(&query("documents/", &pairs)).unwrap_or_default();
        for doc in found.list("results") {
            let (number, title) = (doc.number("id"), doc.text("title"));
            let title = format!("{title}  ·  {}", i18n::date(doc.text("created")));
            let button = egui::Button::new(title).truncate().frame_when_inactive(false);
            if !ids.contains(&number) && ui.add(button.right_text("").min_size(vec2(300.0, 26.0))).clicked() {
                ids.push(number);
                changed = true;
                ui.close();
            }
        }
        ui.data_mut(|d| d.insert_temp(id, text));
    });
    changed
}

/// Farbe aus einer Palette oder frei.
pub fn color(ui: &mut Ui, value: &mut String) {
    ui.horizontal(|ui| {
        let mut now = theme::hex(value);
        if ui.color_edit_button_srgba(&mut now).changed() {
            *value = theme::to_hex(now);
        }
        for c in [
            "#a6cee3", "#1f78b4", "#b2df8a", "#33a02c", "#fb9a99", "#e31a1c", "#fdbf6f", "#ff7f00",
            "#cab2d6", "#6a3d9a",
        ] {
            let (rect, response) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::click());
            ui.painter().circle_filled(rect.center(), 9.0, theme::hex(c));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, c));
            if response.clicked() {
                *value = c.to_owned();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_numbers_are_read() {
        assert_eq!(read_date("31.12.2026").as_deref(), Some("2026-12-31"));
        assert_eq!(read_date("1.2.26").as_deref(), Some("2026-02-01"));
        assert_eq!(read_date("2026-02-30"), None);
        assert_eq!(money("EUR1234.5"), "1,234.50 €");
        assert_eq!(money("-3"), "−3.00");
        assert_eq!(for_server(&json!({"data_type": "integer"}), &json!("12")), json!(12));
        assert_eq!(for_server(&json!({"data_type": "float"}), &json!("1,5")), json!(1.5));
    }
}
