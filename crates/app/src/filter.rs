//! Filter der Dokumentenliste, im gleichen Format wie gespeicherte Ansichten der Weboberfläche.

use eframe::egui::{self, DragValue, Popup, PopupCloseBehavior, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use crate::fields::{self, DATA_TYPES};
use crate::i18n::{n, t, tf};
use crate::store::{Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::{Cx, choice, muted};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub kind: u64,
    pub value: Option<String>,
}

impl Rule {
    pub fn new(kind: u64, value: &str) -> Self {
        Self { kind, value: Some(value.to_owned()) }
    }

    fn text(&self) -> &str {
        self.value.as_deref().unwrap_or_default()
    }
}

/// Liest Regeln vom Server. Alte Suchen nach Zusatzfeldern werden wie im Web umgeschrieben.
pub fn read(rules: &[Value]) -> Vec<Rule> {
    let mut out: Vec<Rule> = rules
        .iter()
        .map(|r| {
            let value = match &r["value"] {
                Value::Null => None,
                Value::String(s) => Some(s.clone()),
                v => Some(v.to_string()),
            };
            Rule { kind: r.number("rule_type"), value }
        })
        .collect();
    let old = |kind| -> Vec<Value> {
        let rules = out.iter().filter(|r: &&Rule| r.kind == kind);
        rules.filter_map(|r| r.text().parse::<u64>().ok()).map(|id| json!([id, "exists", true])).collect()
    };
    let (all, any) = (old(38), old(39));
    if !all.is_empty() || !any.is_empty() {
        let (word, list) = if all.is_empty() { ("OR", any) } else { ("AND", all) };
        out.push(Rule::new(42, &json!([word, list]).to_string()));
        out.retain(|r| r.kind != 38 && r.kind != 39);
    }
    out
}

pub fn write(rules: &[Rule]) -> Value {
    rules.iter().map(|r| json!({ "rule_type": r.kind, "value": r.value })).collect()
}

/// (Regel, Parameter, mehrere Werte, Parameter für „nicht zugeordnet“)
const PARAMS: [(u64, &str, bool, &str); 49] = [
    (0, "title_search", false, ""),
    (48, "title_search", false, ""),
    (19, "text", false, ""),
    (49, "text", false, ""),
    (1, "content__icontains", false, ""),
    (2, "archive_serial_number", false, ""),
    (18, "archive_serial_number__isnull", false, ""),
    (23, "archive_serial_number__gt", false, ""),
    (24, "archive_serial_number__lt", false, ""),
    (3, "correspondent__id", false, "correspondent__isnull"),
    (26, "correspondent__id__in", true, ""),
    (27, "correspondent__id__none", true, ""),
    (4, "document_type__id", false, "document_type__isnull"),
    (28, "document_type__id__in", true, ""),
    (29, "document_type__id__none", true, ""),
    (25, "storage_path__id", false, "storage_path__isnull"),
    (30, "storage_path__id__in", true, ""),
    (31, "storage_path__id__none", true, ""),
    (5, "is_in_inbox", false, ""),
    (6, "tags__id__all", true, ""),
    (7, "is_tagged", false, ""),
    (17, "tags__id__none", true, ""),
    (22, "tags__id__in", true, ""),
    (8, "created__date__lt", false, ""),
    (9, "created__date__gt", false, ""),
    (43, "created__date__lte", false, ""),
    (44, "created__date__gte", false, ""),
    (10, "created__year", false, ""),
    (11, "created__month", false, ""),
    (12, "created__day", false, ""),
    (13, "added__date__lt", false, ""),
    (14, "added__date__gt", false, ""),
    (45, "added__date__lte", false, ""),
    (46, "added__date__gte", false, ""),
    (15, "modified__date__lt", false, ""),
    (16, "modified__date__gt", false, ""),
    (20, "query", false, ""),
    (21, "more_like_id", false, ""),
    (32, "owner__id", false, ""),
    (33, "owner__id__in", true, ""),
    (34, "owner__isnull", false, ""),
    (35, "owner__id__none", true, ""),
    (37, "shared_by__id", false, ""),
    (36, "custom_fields__icontains", false, ""),
    (40, "custom_fields__id__none", true, ""),
    (41, "has_custom_fields", false, ""),
    (42, "custom_field_query", false, ""),
    (47, "mime_type", false, ""),
    (50, "has_duplicates", false, ""),
];

/// Regeln mit Ja oder Nein.
const BOOLEAN: [u64; 6] = [5, 7, 18, 34, 41, 50];

/// Regeln als Abfrage für `documents/`.
pub fn params(rules: &[Rule]) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    for rule in rules {
        let Some((kind, name, multi, null)) = PARAMS.iter().find(|p| p.0 == rule.kind) else { continue };
        let (name, value) = match rule.value.as_deref() {
            None | Some("") if !null.is_empty() => (*null, "1".to_owned()),
            Some("-1") if !null.is_empty() => (*null, "0".to_owned()),
            v if BOOLEAN.contains(kind) => {
                (*name, if matches!(v, Some("true" | "1")) { "1" } else { "0" }.to_owned())
            }
            v => (*name, v.unwrap_or_default().to_owned()),
        };
        match out.iter_mut().find(|p| p.0 == name) {
            Some(p) if *multi => p.1 = format!("{},{value}", p.1),
            Some(p) => p.1 = value,
            None => out.push((name, value)),
        }
    }
    out
}

/// Treffer nach Ähnlichkeit sortieren geht nur mit Volltextsuche.
pub fn is_fulltext(rules: &[Rule]) -> bool {
    rules.iter().any(|r| matches!(r.kind, 20 | 21))
}

/// Alle Regeln eines Bereichs, z. B. Tags.
struct Relation {
    title: &'static str,
    kind: Kind,
    icon: char,
    /// Genau dieses, eines davon, keines davon.
    one: u64,
    any: u64,
    none: u64,
}

const RELATIONS: [Relation; 4] = [
    Relation { title: n("Tags"), kind: Kind::Tag, icon: icon::TAG, one: 6, any: 22, none: 17 },
    Relation {
        title: n("Correspondent"),
        kind: Kind::Correspondent,
        icon: icon::PERSON,
        one: 3,
        any: 26,
        none: 27,
    },
    Relation {
        title: n("Document type"),
        kind: Kind::DocumentType,
        icon: icon::TYPE,
        one: 4,
        any: 28,
        none: 29,
    },
    Relation {
        title: n("Storage path"),
        kind: Kind::StoragePath,
        icon: icon::FOLDER,
        one: 25,
        any: 30,
        none: 31,
    },
];

const RELATIVE: [(&str, &str); 12] = [
    ("[-1 week to now]", n("Within 1 week")),
    ("[-1 month to now]", n("Within 1 month")),
    ("[-3 month to now]", n("Within 3 months")),
    ("[-1 year to now]", n("Within 1 year")),
    ("\"this year\"", n("This year")),
    ("\"this month\"", n("This month")),
    ("\"today\"", n("Today")),
    ("\"yesterday\"", n("Yesterday")),
    ("\"previous week\"", n("Previous week")),
    ("\"previous month\"", n("Previous month")),
    ("\"previous quarter\"", n("Previous quarter")),
    ("\"previous year\"", n("Previous year")),
];

/// Wonach das Textfeld sucht: Regel und Name.
const TARGETS: [(u64, &str); 6] = [
    (49, n("Title & content")),
    (48, n("Title")),
    (20, n("Advanced search")),
    (2, n("ASN")),
    (47, n("File type")),
    (36, n("Custom fields")),
];

/// Bedienfläche für einen Satz Regeln.
#[derive(Default)]
pub struct Editor {
    text: String,
    target: u64,
    /// Regeln, zu denen `text` gehört; bei fremder Änderung wird neu gelesen.
    known: Option<Vec<Rule>>,
    typed: Option<std::time::Instant>,
    pub focus: bool,
}

impl Editor {
    fn read(&mut self, rules: &[Rule]) {
        if self.known.as_deref() == Some(rules) {
            return;
        }
        self.known = Some(rules.to_vec());
        self.target = if self.target == 0 { 49 } else { self.target };
        self.text.clear();
        for rule in rules {
            let target = match rule.kind {
                0 | 48 => 48,
                19 | 49 => 49,
                2 | 36 | 47 => rule.kind,
                20 => 20,
                _ => continue,
            };
            let text = if target == 20 { without_dates(rule.text()) } else { rule.text().to_owned() };
            if !text.is_empty() {
                (self.target, self.text) = (target, text);
            }
        }
    }

    /// `true` = Regeln haben sich geändert.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, rules: &mut Vec<Rule>) -> bool {
        self.read(rules);
        let before = rules.clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.spacing_mut().interact_size.y = 34.0;
            self.search(ui, rules);
            for relation in &RELATIONS {
                if cx.session.can(&format!("view_{}", relation.kind.right())) {
                    relate(ui, cx, relation, rules);
                }
            }
            dates(ui, rules);
            if cx.session.can("view_customfield") {
                custom(ui, cx, rules);
            }
            owners(ui, cx, rules);
            more(ui, rules);
            if let Some(rule) = rules.iter().position(|r| r.kind == 21) {
                let id = rules[rule].text().parse().unwrap_or(0);
                let name = fields::titles(cx, &[id]).remove(&id).unwrap_or_else(|| format!("#{id}"));
                let c = theme::of(ui);
                let text = tf("Similar to “{}”  ×", &[&name]);
                if theme::chip(ui, &text, c.active, c.primary).clicked() {
                    rules.remove(rule);
                }
            }
            if !rules.is_empty() && theme::text_button(ui, icon::CLOSE, t("Reset filters")).clicked() {
                rules.clear();
            }
        });
        *rules != before
    }

    fn search(&mut self, ui: &mut Ui, rules: &mut Vec<Rule>) {
        let old = self.target;
        let names: Vec<(u64, &str)> = TARGETS.iter().map(|(k, text)| (*k, t(text))).collect();
        egui::ComboBox::from_id_salt("suchziel")
            .selected_text(names.iter().find(|x| x.0 == self.target).map_or("", |x| x.1))
            .width(130.0)
            .show_ui(ui, |ui| {
                for (kind, text) in &names {
                    ui.selectable_value(&mut self.target, *kind, *text);
                }
            });
        let hint = match self.target {
            20 => t("e.g. tag:bill created:[2026 to 2027]"),
            47 => "application/pdf",
            _ => t("Filter"),
        };
        let edit = ui.add(
            TextEdit::singleline(&mut self.text)
                .hint_text(hint)
                .desired_width(210.0)
                .min_size(vec2(0.0, 34.0))
                .align(egui::Align2::LEFT_CENTER),
        );
        if std::mem::take(&mut self.focus) {
            edit.request_focus();
        }
        if edit.changed() || self.target != old {
            self.typed = Some(std::time::Instant::now());
        }
        // Kurz warten, damit nicht jeder Buchstabe eine Suche auslöst.
        let wait = std::time::Duration::from_millis(350);
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        match self.typed {
            Some(at) if at.elapsed() >= wait || enter => {
                self.typed = None;
                let date_parts = rules.iter().find(|r| r.kind == 20).map(|r| only_dates(r.text()));
                rules.retain(|r| !matches!(r.kind, 0 | 48 | 19 | 49 | 20 | 2 | 36 | 47));
                let text = self.text.trim();
                let dates = date_parts.unwrap_or_default();
                if self.target == 20 {
                    let all: Vec<&str> = [text, &dates].into_iter().filter(|p| !p.is_empty()).collect();
                    if !all.is_empty() {
                        rules.push(Rule::new(20, &all.join(",")));
                    }
                } else {
                    if !text.is_empty() {
                        rules.push(Rule::new(self.target, text));
                    }
                    if !dates.is_empty() {
                        rules.push(Rule::new(20, &dates));
                    }
                }
                self.known = Some(rules.clone());
            }
            Some(_) => ui.ctx().request_repaint_after(wait),
            None => {}
        }
    }
}

/// Knopf eines Filters; hervorgehoben, wenn er etwas einschränkt.
fn button(ui: &mut Ui, symbol: char, text: &str, active: bool) -> egui::Response {
    let c = theme::of(ui);
    let (color, fill) = if active { (c.primary, Some(c.active)) } else { (c.fg, Some(c.field)) };
    theme::button(ui, Some(symbol), text, color, fill)
}

fn ids(rules: &[Rule], kind: u64) -> Vec<u64> {
    rules.iter().filter(|r| r.kind == kind).filter_map(|r| r.text().parse().ok()).collect()
}

fn relate(ui: &mut Ui, cx: &mut Cx, r: &Relation, rules: &mut Vec<Rule>) {
    let is_tag = r.kind == Kind::Tag;
    let any_tag = is_tag && !ids(rules, r.any).is_empty();
    let mut yes: Vec<u64> = [ids(rules, r.one), ids(rules, r.any)].concat();
    let mut no = ids(rules, r.none);
    let mut unset = if is_tag {
        rules.iter().any(|x| x.kind == 7 && matches!(x.text(), "false" | "0"))
    } else {
        rules.iter().any(|x| x.kind == r.one && x.text().is_empty())
    };
    let names = cx.store.list(r.kind);
    let text = match (&yes[..], &no[..]) {
        _ if unset => tf("{}: none", &[&t(r.title)]),
        ([id], []) => names.name(*id),
        ([], []) => t(r.title).to_owned(),
        _ => format!("{} ({})", t(r.title), yes.len() + no.len()),
    };
    let b = button(ui, r.icon, &text, unset || !yes.is_empty() || !no.is_empty());
    let mut any = any_tag;
    let (was_unset, was_any) = (unset, any);
    let changed = fields::pick_changes(ui, cx, r.kind, &b, &mut yes, &mut no, |ui, _| {
        muted(ui, t("Click once to include, twice to exclude."));
        ui.checkbox(&mut unset, t("Not assigned"));
        if is_tag {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut any, false, t("All"));
                ui.selectable_value(&mut any, true, t("Any"));
            });
        }
    });
    if !changed && unset == was_unset && any == was_any {
        return;
    }
    rules.retain(|x| ![r.one, r.any, r.none].contains(&x.kind) && !(is_tag && x.kind == 7));
    if unset && (!was_unset || !changed) {
        rules.push(if is_tag { Rule::new(7, "false") } else { Rule { kind: r.one, value: None } });
        return;
    }
    let include = if is_tag && !any { r.one } else { r.any };
    rules.extend(yes.iter().map(|id| Rule::new(include, &id.to_string())));
    rules.extend(no.iter().map(|id| Rule::new(r.none, &id.to_string())));
}

fn part<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split(',').map(str::trim).find(|p| is_date(p, name))
}

fn is_date(part: &str, name: &str) -> bool {
    let rest = part.strip_prefix(name).and_then(|p| p.strip_prefix(':'));
    rest.is_some_and(|rest| RELATIVE.iter().any(|(q, _)| *q == rest))
}

fn only_dates(query: &str) -> String {
    let parts = query.split(',').map(str::trim);
    parts.filter(|p| is_date(p, "created") || is_date(p, "added")).collect::<Vec<_>>().join(",")
}

fn without_dates(query: &str) -> String {
    let parts = query.split(',').map(str::trim);
    parts.filter(|p| !is_date(p, "created") && !is_date(p, "added")).collect::<Vec<_>>().join(",")
}

fn dates(ui: &mut Ui, rules: &mut Vec<Rule>) {
    let query = rules.iter().find(|r| r.kind == 20).map(|r| r.text().to_owned()).unwrap_or_default();
    let active = !only_dates(&query).is_empty() || rules.iter().any(|r| matches!(r.kind, 8..=16 | 43..=46));
    let b = button(ui, icon::CALENDAR, t("Dates"), active);
    Popup::menu(&b).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        for (title, name, from, to, old) in
            [(t("Created"), "created", 44, 43, [9, 8]), (t("Added"), "added", 46, 45, [14, 13])]
        {
            ui.push_id(name, |ui| {
                ui.label(egui::RichText::new(title).font(theme::medium(14.0)));
                let now = part(&query, name).and_then(|p| p.split_once(':')).map(|p| p.1.to_owned());
                let mut chosen = now.clone().unwrap_or_default();
                let mut options = vec![(String::new(), t("Any time"))];
                options.extend(RELATIVE.iter().map(|(q, text)| ((*q).to_owned(), t(text))));
                if choice(ui, "zeitraum", &mut chosen, &options) {
                    let mut parts: Vec<String> = query
                        .split(',')
                        .map(|p| p.trim().to_owned())
                        .filter(|p| !p.is_empty() && !is_date(p, name))
                        .collect();
                    if !chosen.is_empty() {
                        parts.push(format!("{name}:{chosen}"));
                    }
                    rules.retain(|r| r.kind != 20);
                    if !parts.is_empty() {
                        rules.push(Rule::new(20, &parts.join(",")));
                    }
                }
                ui.horizontal(|ui| {
                    for (text, kind, old) in [(t("From"), from, old[0]), (t("To"), to, old[1])] {
                        ui.label(text);
                        let now = rules.iter().find(|r| r.kind == kind || r.kind == old);
                        let mut value = now.map(|r| r.text().to_owned()).unwrap_or_default();
                        if ui.push_id(kind, |ui| fields::date(ui, &mut value, 130.0)).inner {
                            rules.retain(|r| r.kind != kind && r.kind != old);
                            if !value.is_empty() {
                                rules.push(Rule::new(kind, &value));
                            }
                        }
                    }
                });
                ui.add_space(8.0);
            });
        }
    });
}

fn owners(ui: &mut Ui, cx: &mut Cx, rules: &mut Vec<Rule>) {
    let me = cx.session.id().to_string();
    let now = rules.iter().find(|r| matches!(r.kind, 32..=35 | 37)).cloned();
    let text = match &now {
        None => t("Permissions").to_owned(),
        Some(r) if r.kind == 34 => t("Unowned").to_owned(),
        Some(r) if r.kind == 37 => t("Shared by me").to_owned(),
        Some(r) if r.kind == 35 => t("Shared with me").to_owned(),
        Some(r) if r.kind == 32 && r.text() == me => t("My documents").to_owned(),
        Some(_) => t("Users").to_owned(),
    };
    let b = button(ui, icon::LOCK, &text, now.is_some());
    Popup::menu(&b).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_min_width(240.0);
        let mut set = None;
        for (text, rule) in [
            (t("All"), None),
            (t("My documents"), Some(Rule::new(32, &me))),
            (t("Shared with me"), Some(Rule::new(35, &me))),
            (t("Shared by me"), Some(Rule::new(37, &me))),
            (t("Unowned"), Some(Rule::new(34, "true"))),
        ] {
            if ui.selectable_label(now == rule, text).clicked() {
                set = Some(rule.into_iter().collect::<Vec<_>>());
            }
        }
        if cx.session.can("view_user") {
            ui.separator();
            ui.label(t("Users"));
            let mut users = ids(rules, 33);
            if fields::pick_many(ui, cx, Kind::User, &mut users, 230.0) {
                set = Some(users.iter().map(|id| Rule::new(33, &id.to_string())).collect());
            }
        }
        if let Some(new) = set {
            rules.retain(|r| !matches!(r.kind, 32..=35 | 37));
            rules.extend(new);
        }
    });
}

/// Seltenere Filter.
fn more(ui: &mut Ui, rules: &mut Vec<Rule>) {
    let active = rules.iter().any(|r| matches!(r.kind, 5 | 18 | 23 | 24 | 41 | 50));
    let b = button(ui, icon::MORE, t("More"), active);
    Popup::menu(&b).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        for (kind, text, yes, no) in [
            (5, n("Inbox"), n("In the inbox"), n("Not in the inbox")),
            (18, n("ASN"), n("Without ASN"), n("With ASN")),
            (50, n("Duplicates"), n("Has duplicates"), n("Has no duplicates")),
            (41, n("Custom fields"), n("With custom fields"), n("Without custom fields")),
        ] {
            let mut now = rules.iter().find(|r| r.kind == kind).map(|r| matches!(r.text(), "true" | "1"));
            ui.horizontal(|ui| {
                ui.set_min_width(330.0);
                ui.label(t(text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let options = [(None, t("Any")), (Some(true), t(yes)), (Some(false), t(no))];
                    if choice(ui, ("mehr", kind), &mut now, &options) {
                        rules.retain(|r| r.kind != kind);
                        rules.extend(now.map(|on| Rule::new(kind, &on.to_string())));
                    }
                });
            });
        }
        ui.horizontal(|ui| {
            for (kind, text) in [(23, t("ASN greater than")), (24, t("ASN less than"))] {
                let mut value: u64 =
                    rules.iter().find(|r| r.kind == kind).and_then(|r| r.text().parse().ok()).unwrap_or(0);
                ui.label(text);
                if ui.add(DragValue::new(&mut value)).changed() {
                    rules.retain(|r| r.kind != kind);
                    if value > 0 {
                        rules.push(Rule::new(kind, &value.to_string()));
                    }
                }
            }
        });
    });
}

const OPERATORS: [(&str, &str); 10] = [
    ("exists", n("Exists")),
    ("isnull", n("Is null")),
    ("exact", n("Equal to")),
    ("icontains", n("Contains (case-insensitive)")),
    ("gt", n("Greater than")),
    ("gte", n("Greater than or equal to")),
    ("lt", n("Less than")),
    ("lte", n("Less than or equal to")),
    ("contains", n("Contains")),
    ("in", n("In")),
];

/// Welche Vergleiche es je Feldart gibt, wie im Web.
fn operators(data_type: &str) -> &'static [&'static str] {
    match data_type {
        "date" => &["exists", "isnull", "exact", "gte", "lte"],
        "boolean" => &["exists", "isnull", "exact"],
        "integer" | "float" => &["exists", "isnull", "exact", "gt", "gte", "lt", "lte"],
        "monetary" => &["exists", "isnull", "exact", "icontains", "gt", "gte", "lt", "lte"],
        "documentlink" => &["exists", "isnull", "contains"],
        "select" => &["exists", "isnull", "exact", "in"],
        "longtext" => &["exists", "isnull", "icontains"],
        _ => &["exists", "isnull", "exact", "icontains"],
    }
}

fn custom(ui: &mut Ui, cx: &mut Cx, rules: &mut Vec<Rule>) {
    let now = rules.iter().find(|r| r.kind == 42).map(|r| r.text().to_owned());
    let b = button(ui, icon::FIELDS, t("Custom fields"), now.is_some() || rules.iter().any(|r| r.kind == 40));
    let id = b.id.with("abfrage");
    Popup::menu(&b).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(520.0).show(|ui| {
        ui.set_min_width(500.0);
        let mut text = now.clone();
        if query(ui, cx, id, &mut text) {
            rules.retain(|r| r.kind != 42);
            rules.extend(text.as_deref().map(|q| Rule::new(42, q)));
        }
    });
}

/// Abfrage nach Zusatzfeldern bearbeiten; `text` ist die Form für den Server.
pub fn query(ui: &mut Ui, cx: &mut Cx, id: egui::Id, text: &mut Option<String>) -> bool {
    let stored = text.as_deref().and_then(|q| serde_json::from_str::<Value>(q).ok());
    // Halb fertige Abfragen bleiben nur hier; erst vollständige kommen in die Regeln.
    let mut draft: Value = ui
        .data(|d| d.get_temp::<(Option<String>, Value)>(id))
        .filter(|(of, _)| of == text)
        .map(|d| d.1)
        .or_else(|| stored.map(as_group))
        .unwrap_or_else(|| json!(["AND", [[Value::Null, "exists", true]]]));
    group(ui, cx, &mut draft, 0);
    let new = clean(&draft).map(|q| q.to_string());
    let changed = new != *text;
    *text = new;
    ui.data_mut(|d| d.insert_temp(id, (text.clone(), draft)));
    changed
}

fn is_group(v: &Value) -> bool {
    matches!(v[0].as_str(), Some("AND" | "OR" | "NOT"))
}

/// Eine einzelne Bedingung bekommt eine Gruppe um sich herum.
fn as_group(v: Value) -> Value {
    if is_group(&v) { v } else { json!(["AND", [v]]) }
}

/// Lässt Unfertiges weg; `None` = nichts übrig.
fn clean(v: &Value) -> Option<Value> {
    if !is_group(v) {
        let done =
            v[0].is_u64() && v[1].is_string() && !v[2].is_null() && v[2] != json!("") && v[2] != json!([]);
        return done.then(|| v.clone());
    }
    let parts: Vec<Value> = match &v[1] {
        // „NOT“ darf im Web auch eine einzelne Bedingung enthalten.
        one if one[0].is_u64() || is_group(one) => clean(one).into_iter().collect(),
        list => list.as_array()?.iter().filter_map(clean).collect(),
    };
    (!parts.is_empty()).then(|| json!([v[0], parts]))
}

fn group(ui: &mut Ui, cx: &mut Cx, v: &mut Value, depth: usize) {
    if v[1][0].is_u64() || is_group(&v[1]) {
        v[1] = json!([v[1].clone()]);
    }
    let mut word = v[0].as_str().unwrap_or("AND").to_owned();
    ui.horizontal(|ui| {
        for (w, text) in [("AND", t("All")), ("OR", t("Any")), ("NOT", t("None of them"))] {
            ui.selectable_value(&mut word, w.to_owned(), text);
        }
        if theme::text_button(ui, icon::PLUS, t("Condition")).clicked() {
            v[1].as_array_mut().into_iter().for_each(|l| l.push(json!([Value::Null, "exists", true])));
        }
        if depth < 3 && theme::text_button(ui, icon::PLUS, t("Group")).clicked() {
            let new = json!(["OR", [[Value::Null, "exists", true]]]);
            v[1].as_array_mut().into_iter().for_each(|l| l.push(new.clone()));
        }
    });
    v[0] = word.into();
    let mut gone = None;
    for (i, part) in v[1].as_array_mut().into_iter().flatten().enumerate() {
        ui.push_id((depth, i), |ui| {
            ui.horizontal_top(|ui| {
                if theme::icon_button(ui, icon::CLOSE, t("Remove")).clicked() {
                    gone = Some(i);
                }
                ui.vertical(|ui| {
                    if is_group(part) {
                        theme::card(ui).show(ui, |ui| group(ui, cx, part, depth + 1));
                    } else {
                        ui.horizontal(|ui| condition(ui, cx, part));
                    }
                });
            });
        });
    }
    if let (Some(i), Some(list)) = (gone, v[1].as_array_mut()) {
        list.remove(i);
    }
}

fn condition(ui: &mut Ui, cx: &mut Cx, v: &mut Value) {
    let all = cx.store.list(Kind::CustomField);
    let mut id = v[0].as_u64();
    let options: Vec<(Option<u64>, &str)> =
        all.items.iter().map(|f| (Some(f.number("id")), label(f))).collect();
    ui.scope(|ui| {
        ui.set_max_width(150.0);
        if choice(ui, "feld", &mut id, &options) {
            *v = json!([id, "exists", true]);
        }
    });
    let Some(field) = id.and_then(|id| all.get(id)) else { return };
    let allowed = operators(field.text("data_type"));
    let mut op = v[1].as_str().unwrap_or("exists").to_owned();
    let options: Vec<(String, &str)> = OPERATORS
        .iter()
        .filter(|o| allowed.contains(&o.0))
        .map(|(o, text)| ((*o).to_owned(), t(text)))
        .collect();
    if choice(ui, "vergleich", &mut op, &options) {
        v[2] = match op.as_str() {
            "exists" | "isnull" => true.into(),
            "in" | "contains" => json!([]),
            _ if field.text("data_type") == "boolean" => true.into(),
            _ => Value::Null,
        };
        v[1] = op.clone().into();
    }
    match op.as_str() {
        "exists" | "isnull" => {
            let mut on = v[2].as_bool().unwrap_or(true);
            if choice(ui, "janein", &mut on, &[(true, t("Yes")), (false, t("No"))]) {
                v[2] = on.into();
            }
        }
        "in" => {
            for option in field["extra_data"].list("select_options") {
                let id = &option["id"];
                let on = v[2].as_array().is_some_and(|l| l.contains(id));
                if ui.selectable_label(on, option.text("label")).clicked()
                    && let Some(list) = v[2].as_array_mut()
                {
                    if on { list.retain(|x| x != id) } else { list.push(id.clone()) }
                }
            }
        }
        // Beträge vergleicht der Server als reine Zahl.
        "gt" | "gte" | "lt" | "lte" if field.text("data_type") == "monetary" => {
            let mut amount = v[2].as_f64().unwrap_or(0.0);
            if ui.add(DragValue::new(&mut amount).max_decimals(2)).changed() || v[2].is_null() {
                v[2] = amount.into();
            }
        }
        _ => {
            let mut value = v[2].clone();
            if fields::custom_value(ui, cx, field, &mut value, 150.0) {
                v[2] = fields::for_server(field, &value);
            }
        }
    }
}

/// Name einer Feldart.
pub fn type_name(data_type: &str) -> &'static str {
    DATA_TYPES.iter().find(|d| d.0 == data_type).map_or("", |d| t(d.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_become_the_same_query_as_on_the_web() {
        let rules = [
            Rule::new(6, "1"),
            Rule::new(6, "2"),
            Rule { kind: 3, value: None },
            Rule::new(4, "-1"),
            Rule::new(7, "false"),
            Rule::new(0, "x"),
        ];
        let expected = [
            ("tags__id__all", "1,2"),
            ("correspondent__isnull", "1"),
            ("document_type__isnull", "0"),
            ("is_tagged", "0"),
            ("title_search", "x"),
        ];
        assert_eq!(params(&rules), expected.map(|(k, v)| (k, v.to_owned())));
    }

    #[test]
    fn all_known_rules_have_a_parameter() {
        // 38 und 39 schreibt `read` um.
        for kind in (0..=50).filter(|k| ![38, 39].contains(k)) {
            assert!(PARAMS.iter().any(|p| p.0 == kind), "Regel {kind}");
        }
        let old = read(&[json!({"rule_type": 39, "value": "5"})]);
        assert_eq!(old, [Rule::new(42, r#"["OR",[[5,"exists",true]]]"#)]);
    }

    #[test]
    fn dates_stay_apart_from_text() {
        let q = "strom,created:[-1 week to now],added:\"today\",created:[2025 to 2026]";
        assert_eq!(only_dates(q), "created:[-1 week to now],added:\"today\"");
        assert_eq!(without_dates(q), "strom,created:[2025 to 2026]");
    }

    #[test]
    fn unfinished_conditions_are_dropped() {
        assert_eq!(clean(&json!(["AND", [[null, "exists", true]]])), None);
        let nested = json!(["AND", [[1, "exact", "a"], ["OR", [[2, "exact", null]]]]]);
        assert_eq!(clean(&nested), Some(json!(["AND", [[1, "exact", "a"]]])));
        assert_eq!(clean(&json!(["NOT", [3, "exists", true]])), Some(json!(["NOT", [[3, "exists", true]]])));
    }
}
