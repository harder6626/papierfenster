//! OCR-Vorlagen: Bereiche auf einer Beispielseite aufziehen und testen.

use eframe::egui::{self, Color32, Rect, RichText, ScrollArea, Sense, StrokeKind, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::fields::{self, Permissions};
use crate::form::{self, Field, Input, default_rights};
use crate::i18n::{count, n, t, tf};
use crate::manage::{ALGORITHMS, by_text, edit_buttons, line};
use crate::store::{Call, Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::{Cx, View, buttons, header, hint, muted, page, section, title, toggle, waiting};

const TEMPLATE: &[Field] = &[
    Field::new("name", n("Template name"), Input::Text),
    Field::new("enabled", n("Enabled"), Input::Bool),
    Field::new(
        "matching_algorithm",
        n("Matching algorithm"),
        Input::Numbers(ALGORITHMS.split_first().expect("nicht leer").1),
    ),
    Field::new("match", n("Matching pattern"), Input::Text).when(by_text),
    Field::new("is_insensitive", n("Case insensitive"), Input::Bool).when(by_text),
];

const ZONE: &[Field] = &[
    Field::new("name", n("Name"), Input::Text),
    Field::new(
        "target",
        n("Target"),
        Input::Words(&[
            ("custom_field", n("Custom field")),
            ("title", n("Title")),
            ("asn", n("Archive serial number")),
            ("created", n("Date created")),
        ]),
    ),
    Field::new("custom_field", n("Custom field"), Input::One(Kind::CustomField))
        .when(|v| v["target"] == "custom_field"),
    Field::new("page", n("Page"), Input::Integer).hint(n("1 is the first page, -1 the last one.")),
    Field::new("ocr_language", n("OCR language"), Input::Text)
        .hint(n("Empty = language of the server, e.g. deu+eng")),
    Field::new(
        "transform",
        n("Transform"),
        Input::Words(&[
            ("none", n("None")),
            ("strip", n("Strip whitespace")),
            ("uppercase", n("Uppercase")),
            ("lowercase", n("Lowercase")),
            ("numeric", n("Numeric only")),
            ("strip_punctuation", n("Remove leading/trailing punctuation")),
            ("date", n("Parse date")),
            ("qr_code", n("Read QR/barcode")),
        ]),
    ),
    Field::new("date_format", n("Date format"), Input::Text)
        .hint(n("For example %d.%m.%Y. Empty = detect automatically."))
        .when(|v| v["transform"] == "date"),
    Field::new("validation_regex", n("Validation regex"), Input::Text),
];

/// Lage und Größe eines Bereichs, dazu die Größe des Bildes, auf dem er gezeichnet wurde.
const PLACE: [&str; 9] =
    ["id", "x", "y", "width", "height", "order", "zone_source_width", "zone_source_height", "custom_field"];

pub struct Templates;

impl View for Templates {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("OCR templates"), |ui, cx| {
            if cx.session.can("add_ocrtemplate") && theme::primary_button(ui, t("Add Template")).clicked() {
                cx.open(Editor::new(cx, None));
            }
        });
        muted(ui, t("Templates read values from fixed areas of documents that share the same layout."));
        ui.add_space(8.0);
        let list = cx.store.list(Kind::OcrTemplate);
        if !cx.store.is_loaded(Kind::OcrTemplate) {
            return waiting(ui, cx, "ocr_templates/?page_size=100000");
        }
        if list.items.is_empty() {
            return hint(ui, t("No OCR templates defined."));
        }
        page(ui, 900.0, |ui| {
            for o in &list.items {
                line(
                    ui,
                    cx,
                    |ui, cx| {
                        if edit_buttons(ui, cx, Kind::OcrTemplate, o) {
                            cx.open(Editor::new(cx, Some(o)));
                        }
                        let mut on = o.flag("enabled");
                        let can = cx.session.can("change_ocrtemplate") && cx.session.can_change(o);
                        if ui.add_enabled_ui(can, |ui| toggle(ui, &mut on, t("Enabled"))).inner {
                            let path = format!("ocr_templates/{}/", o.number("id"));
                            cx.call(Call::patch(path, json!({ "enabled": on })).refresh("ocr_templates/"));
                        }
                    },
                    |ui, _| {
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(label(o)).truncate());
                            muted(ui, count(o.list("zones").len() as u64, "{} zone", "{} zones"));
                        });
                    },
                );
            }
        });
    }
}

struct Editor {
    draft: Value,
    rights: Option<Permissions>,
    sample: Vec<u64>,
    page: u64,
    zone: Option<usize>,
    /// Ecke, an der das Aufziehen begann, in Anteilen der Seite.
    start: Option<egui::Pos2>,
    tested: Option<Value>,
}

impl Editor {
    fn new(cx: &Cx, template: Option<&Value>) -> Self {
        let new = json!({
            "name": "", "enabled": true, "matching_algorithm": 1, "match": "", "is_insensitive": true,
            "zones": [], "combine_formats": {},
        });
        let rights = match template {
            Some(o) => cx.session.owns(o).then(|| Permissions::of(o)),
            None => Some(default_rights(cx)),
        };
        let draft = template.cloned().unwrap_or(new);
        let sample = draft["sample_document"].as_u64().into_iter().collect();
        Self { draft, rights, sample, page: 1, zone: None, start: None, tested: None }
    }

    fn body(&self) -> Value {
        let mut body = form::body(TEMPLATE, &self.draft);
        let zones: Vec<Value> =
            self.draft.list("zones").iter().enumerate().map(|(i, z)| zone_body(z, i)).collect();
        // Vorlagen für die Zusammensetzung nur für Ziele, die noch vorkommen.
        let keys: Vec<String> = zones.iter().filter_map(target).collect();
        body["combine_formats"] = self.draft["combine_formats"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, v)| keys.contains(k) && v.as_str().is_some_and(|s| !s.trim().is_empty()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<serde_json::Map<_, _>>()
            .into();
        for (key, zone_key) in
            [("source_width", "zone_source_width"), ("source_height", "zone_source_height")]
        {
            let first = zones.first().map(|z| z[zone_key].clone()).filter(|v| !v.is_null());
            let old = self.draft.get(key).cloned().filter(|v| !v.is_null());
            body[key] = old.or(first).unwrap_or(1.into());
        }
        body["zones"] = zones.into();
        body["sample_document"] = json!(self.sample.last());
        if let Some(rights) = &self.rights {
            rights.write(&mut body);
        }
        body
    }

    fn left(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if let Some(i) = self.zone {
            if theme::text_button(ui, icon::BACK, t("All zones")).clicked() {
                self.zone = None;
                return;
            }
            let Some(zone) = self.draft["zones"].get_mut(i) else {
                self.zone = None;
                return;
            };
            form::show(ui, cx, ZONE, zone);
            let now = zone.clone();
            ui.horizontal(|ui| {
                if let Some(document) = self.sample.last()
                    && ui.button(t("Test")).clicked()
                {
                    let mut zone = zone_body(&now, i);
                    if zone.text("name").is_empty() {
                        zone["name"] = "test".into();
                    }
                    self.tested = Some(json!({ "document": document, "zone": zone }));
                    cx.store.refresh("ocr_templates/test-zone/");
                }
                if theme::danger_button(ui, t("Delete zone")).clicked() {
                    self.zone = None;
                    self.tested = None;
                    self.draft["zones"].as_array_mut().into_iter().for_each(|l| {
                        l.remove(i);
                    });
                }
            });
            self.result(ui, cx);
            return;
        }
        form::show(ui, cx, TEMPLATE, &mut self.draft);
        section(ui, t("Zones"));
        if self.draft.list("zones").is_empty() {
            muted(ui, t("No zones yet. Drag anywhere on the page to create one."));
        }
        for (i, z) in self.draft.list("zones").iter().enumerate() {
            let name = if z.text("name").is_empty() { t("Unnamed") } else { z.text("name") };
            if ui
                .add(egui::Button::new(name).right_text("").min_size(vec2(ui.available_width(), 28.0)))
                .clicked()
            {
                self.zone = Some(i);
                self.tested = None;
                self.page = z["page"].as_u64().unwrap_or(1).max(1);
            }
        }
        self.combine(ui, cx);
        if let Some(rights) = &mut self.rights {
            ui.add_space(8.0);
            ui.collapsing(t("Permissions"), |ui| rights.show(ui, cx));
        }
    }

    /// Mehrere Bereiche mit demselben Ziel lassen sich zu einem Wert zusammensetzen.
    fn combine(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let keys: Vec<String> = self.draft.list("zones").iter().filter_map(target).collect();
        let mut double: Vec<&String> =
            keys.iter().filter(|k| keys.iter().filter(|o| o == k).count() > 1).collect();
        double.sort();
        double.dedup();
        for key in double {
            let name = match key.parse() {
                Ok(id) => cx.store.list(Kind::CustomField).name(id),
                Err(_) => key.clone(),
            };
            ui.add_space(6.0);
            let mut text = self.draft["combine_formats"].text(key).to_owned();
            if crate::view::field(ui, &tf("Combine format for “{}”", &[&name]), &mut text) {
                self.draft["combine_formats"][key] = text.into();
            }
            muted(ui, t("Write zone names in braces, for example {First name} {Last name}."));
        }
    }

    fn result(&self, ui: &mut Ui, cx: &mut Cx) {
        let Some(test) = &self.tested else { return };
        ui.add_space(6.0);
        let found = cx.store.post("ocr_templates/test-zone/", test);
        let key = format!("post:ocr_templates/test-zone/ {test}");
        if cx.store.is_loading(&key) {
            ui.spinner();
            return;
        }
        let Some(found) = found else {
            return muted(ui, cx.store.error(&key).unwrap_or_default());
        };
        let show = |v: &str, empty: &str| if v.is_empty() { empty.to_owned() } else { v.to_owned() };
        muted(ui, t("OCR text"));
        ui.label(show(found.text("raw_text"), t("Nothing detected")));
        muted(ui, t("Value"));
        ui.label(show(found.text("value"), t("Empty")));
        if let Some(ok) = found["regex_match"].as_bool() {
            let c = theme::of(ui);
            if ok {
                ui.colored_label(c.primary, t("Regex matches"));
            } else {
                ui.colored_label(c.danger, t("Regex does not match"));
            }
        }
    }

    fn right(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let width = ui.available_width();
        if fields::documents(ui, cx, &mut self.sample, width.min(420.0)) {
            self.sample = self.sample.last().copied().into_iter().collect();
            self.page = 1;
        }
        let Some(id) = self.sample.last().copied() else {
            ui.add_space(30.0);
            return muted(ui, t("Choose a sample document to draw zones on."));
        };
        let doc = cx.store.get(&format!("documents/{id}/")).unwrap_or_default();
        crate::view::pager(ui, &mut self.page, 1, doc.number("page_count").max(1));
        let path = format!("ocr_templates/document-page-image/{id}/{}/", self.page);
        let Some(image) = cx.images.remote(&path) else {
            return muted(ui, t("Loading page..."));
        };
        let size = image.resolution_vec2();
        let scale = (width - 14.0) / size.x;
        let (rect, response) = ui.allocate_exact_size(size * scale, Sense::click_and_drag());
        ui.painter().image(
            image.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let c = theme::of(ui);
        let last = doc.number("page_count").max(1);
        let mut picked = None;
        for (i, z) in self.draft.list("zones").iter().enumerate() {
            let on = match z["page"].as_i64() {
                Some(-1) => last,
                Some(p) => p.max(1) as u64,
                None => 1,
            };
            if on != self.page {
                continue;
            }
            let area = place(z, &self.draft, rect);
            let active = self.zone == Some(i);
            let color = if active { c.primary } else { c.warn };
            ui.painter().rect_filled(area, 2.0, color.gamma_multiply(0.15));
            ui.painter().rect_stroke(area, 2.0, (if active { 2.5 } else { 1.5 }, color), StrokeKind::Inside);
            ui.painter().text(
                area.left_top() + vec2(3.0, 2.0),
                egui::Align2::LEFT_TOP,
                z.text("name"),
                egui::FontId::proportional(11.0),
                color,
            );
            if response.clicked() && response.interact_pointer_pos().is_some_and(|p| area.contains(p)) {
                picked = Some(i);
            }
        }
        if picked.is_some() {
            self.zone = picked;
            self.tested = None;
        }
        if response.drag_started() {
            self.start = ui.input(|i| i.pointer.press_origin());
        }
        let Some(start) = self.start else { return };
        if let Some(now) = response.interact_pointer_pos() {
            let area = Rect::from_two_pos(start, now).intersect(rect);
            ui.painter().rect_stroke(area, 2.0, (2.0, c.primary), StrokeKind::Inside);
            if response.drag_stopped() {
                self.start = None;
                if area.width() > 6.0 && area.height() > 6.0 {
                    self.drawn(
                        Rect::from_min_size(((area.min - rect.min) / scale).to_pos2(), area.size() / scale),
                        size,
                    );
                }
            }
        }
    }

    /// Ausgewählten Bereich verschieben oder einen neuen anlegen.
    fn drawn(&mut self, area: Rect, size: egui::Vec2) {
        let at = self.zone.unwrap_or_else(|| {
            let list = self.draft["zones"].as_array_mut().expect("immer eine Liste");
            let name = tf("Zone {}", &[&(list.len() + 1)]);
            list.push(
                json!({ "name": name, "target": "custom_field", "transform": "strip", "page": self.page }),
            );
            list.len() - 1
        });
        let zone = &mut self.draft["zones"][at];
        for (key, value) in [
            ("x", area.left()),
            ("y", area.top()),
            ("width", area.width()),
            ("height", area.height()),
            ("zone_source_width", size.x),
            ("zone_source_height", size.y),
        ] {
            zone[key] = (value.round() as u64).into();
        }
        if zone["page"] != -1 {
            zone["page"] = self.page.into();
        }
        self.zone = Some(at);
        self.tested = None;
    }
}

/// Ziel eines Bereichs, wie der Server es für `combine_formats` nennt.
fn target(zone: &Value) -> Option<String> {
    match zone.text("target") {
        "custom_field" => zone["custom_field"].as_u64().map(|id| id.to_string()),
        other => Some(other.to_owned()),
    }
}

fn zone_body(zone: &Value, order: usize) -> Value {
    let mut body = form::body(ZONE, zone);
    for key in PLACE {
        if let Some(v) = zone.get(key) {
            body[key] = v.clone();
        }
    }
    if zone["target"] != "custom_field" {
        body["custom_field"] = Value::Null;
    }
    body["order"] = order.into();
    body
}

/// Lage auf dem Bildschirm; Bereiche können auf einem anders großen Bild gezeichnet worden sein.
fn place(zone: &Value, template: &Value, rect: Rect) -> Rect {
    let source = |zone_key: &str, key: &str| {
        zone[zone_key].as_f64().or_else(|| template[key].as_f64()).unwrap_or(1.0).max(1.0) as f32
    };
    let fx = rect.width() / source("zone_source_width", "source_width");
    let fy = rect.height() / source("zone_source_height", "source_height");
    let v = |key: &str| zone.number(key) as f32;
    let min = rect.min + vec2(v("x") * fx, v("y") * fy);
    Rect::from_min_size(min, vec2(v("width") * fx, v("height") * fy))
}

impl View for Editor {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let id = self.draft["id"].as_u64();
        title(ui, if id.is_none() { t("Create OCR template") } else { t("Edit OCR template") });
        let height = (ui.ctx().content_rect().height() - 240.0).max(300.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(320.0, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(320.0);
                ScrollArea::vertical().id_salt("links").max_height(height).show(ui, |ui| {
                    ui.set_width(310.0);
                    self.left(ui, cx);
                });
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ScrollArea::vertical()
                    .id_salt("rechts")
                    .max_height(height)
                    .show(ui, |ui| ui.vertical(|ui| self.right(ui, cx)));
            });
        });
        let ready = !self.draft.text("name").trim().is_empty() && !self.draft.list("zones").is_empty();
        if !ready {
            ui.label(RichText::new(t("A name and at least one zone are required.")).size(13.0).weak());
        }
        if buttons(ui, cx, t("Save"), ready) {
            let call = match id {
                Some(id) => Call::patch(format!("ocr_templates/{id}/"), self.body()),
                None => Call::post("ocr_templates/", self.body()),
            };
            cx.submit(call.refresh("ocr_templates/").say(t("Saved.")));
        }
    }

    fn width(&self) -> f32 {
        1000.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_are_scaled_from_their_own_page() {
        let screen = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 200.0));
        let template = json!({ "source_width": 1000, "source_height": 1000 });
        let zone = json!({ "x": 50, "y": 100, "width": 10, "height": 20 });
        assert_eq!(place(&zone, &template, screen).min, pos2(15.0, 40.0));
        let own = json!({
            "x": 50, "y": 100, "width": 10, "height": 20, "zone_source_width": 100, "zone_source_height": 400,
        });
        assert_eq!(place(&own, &template, screen), Rect::from_min_size(pos2(60.0, 70.0), vec2(10.0, 10.0)));
    }
}
