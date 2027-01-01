//! PDF-Editor: Seiten drehen, umsortieren, löschen und in mehrere Dokumente teilen.

use std::path::PathBuf;

use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use serde_json::{Value, json};

use crate::i18n::{t, tf};
use crate::store::Call;
use crate::theme::{self, icon};
use crate::view::{Cx, View, buttons, muted, title};

#[derive(Debug, Clone, PartialEq)]
struct Page {
    /// Seitenzahl im Original, ab 1.
    number: usize,
    rotate: i64,
    chosen: bool,
    /// Nach dieser Seite beginnt ein neues Dokument.
    split: bool,
}

pub struct PdfEditor {
    id: u64,
    path: PathBuf,
    pages: Vec<Page>,
    /// Als neue Version speichern statt neue Dokumente anzulegen.
    update: bool,
    metadata: bool,
    delete: bool,
}

const TILE: egui::Vec2 = vec2(150.0, 206.0);

impl PdfEditor {
    pub fn new(id: u64, path: PathBuf, count: usize) -> Self {
        let page = |number| Page { number, rotate: 0, chosen: false, split: false };
        Self { id, path, pages: (1..=count).map(page).collect(), update: true, metadata: true, delete: false }
    }

    /// Anweisungen für den Server.
    fn operations(pages: &[Page]) -> Vec<Value> {
        let mut doc = 0;
        let mut out = Vec::new();
        for (i, page) in pages.iter().enumerate() {
            out.push(json!({ "page": page.number, "rotate": page.rotate.rem_euclid(360), "doc": doc }));
            // Eine Trennung hinter der letzten Seite zählt nicht.
            if page.split && i + 1 < pages.len() {
                doc += 1;
            }
        }
        out
    }

    fn splits(&self) -> usize {
        self.pages.iter().take(self.pages.len().saturating_sub(1)).filter(|p| p.split).count()
    }

    fn image(&self, cx: &mut Cx, number: usize) -> Option<egui::TextureHandle> {
        let name = format!("seite-{}-{number}", self.path.display());
        if let Some(texture) = cx.images.peek(&name) {
            return Some(texture);
        }
        cx.images.make(name, self.path.clone(), number - 1);
        None
    }

    fn tile(&mut self, ui: &mut Ui, cx: &mut Cx, i: usize) -> Option<(usize, usize)> {
        let c = theme::of(ui);
        let (rect, response) = ui.allocate_exact_size(TILE, Sense::click_and_drag());
        response.dnd_set_drag_payload(i);
        let image = self.image(cx, self.pages[i].number);
        let page = &mut self.pages[i];
        if response.clicked() {
            page.chosen = !page.chosen;
        }
        let label = tf("Page {}", &[&page.number]);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, page.chosen, &label));
        ui.painter().rect_filled(rect, 8.0, if page.chosen { c.chosen } else { c.card });
        let sheet = Rect::from_center_size(pos2(rect.center().x, rect.top() + 84.0), vec2(136.0, 152.0));
        if let Some(image) = image {
            let size = image.resolution_vec2();
            let turned = if page.rotate.rem_euclid(180) == 90 { vec2(size.y, size.x) } else { size };
            let scale = (sheet.width() / turned.x).min(sheet.height() / turned.y);
            egui::Image::new((image.id(), size * scale))
                .rotate((page.rotate as f32).to_radians(), vec2(0.5, 0.5))
                .paint_at(ui, Rect::from_center_size(sheet.center(), size * scale));
        }
        let font = egui::FontId::proportional(12.0);
        ui.painter().text(
            pos2(rect.left() + 10.0, rect.bottom() - 18.0),
            Align2::LEFT_CENTER,
            label,
            font,
            c.muted,
        );
        let small = |x: f32, symbol, text: &str, color: Color32| {
            let at = Rect::from_center_size(pos2(rect.right() - x, rect.bottom() - 18.0), vec2(26.0, 26.0));
            let response = ui.interact(at, Id::unique(("seite", i, symbol)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
            if response.hovered() {
                ui.painter().circle_filled(at.center(), 12.0, c.hover);
            }
            theme::paint_icon(ui.painter(), at.center(), symbol, 17.0, color);
            response.on_hover_text(text).clicked()
        };
        if small(16.0, icon::SPLIT, t("Split after this page"), if page.split { c.primary } else { c.muted })
        {
            page.split = !page.split;
        }
        if small(42.0, icon::TURN_RIGHT, t("Rotate"), c.muted) {
            page.rotate = (page.rotate + 90) % 360;
        }
        if page.split {
            let bar =
                Rect::from_min_max(rect.right_top() + vec2(3.0, 0.0), rect.right_bottom() + vec2(7.0, 0.0));
            ui.painter().rect_filled(bar, CornerRadius::same(2), c.primary);
        }
        if response.dnd_hover_payload::<usize>().is_some() {
            ui.painter().rect_stroke(rect, 8.0, (2.0, c.primary), egui::StrokeKind::Inside);
        }
        response.dnd_release_payload::<usize>().map(|from| (*from, i))
    }
}

impl View for PdfEditor {
    fn width(&self) -> f32 {
        860.0
    }

    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, t("PDF editor"));
        muted(
            ui,
            t("Click to select, drag to change the order. The scissors start a new document after the page."),
        );
        ui.horizontal(|ui| {
            let some = self.pages.iter().any(|p| p.chosen);
            if ui.button(if some { t("Clear selection") } else { t("Select all") }).clicked() {
                self.pages.iter_mut().for_each(|p| p.chosen = !some);
            }
            ui.add_enabled_ui(some, |ui| {
                for (symbol, text, step) in
                    [(icon::TURN_LEFT, t("Rotate left"), 270), (icon::TURN_RIGHT, t("Rotate right"), 90)]
                {
                    if theme::icon_button(ui, symbol, text).clicked() {
                        for page in self.pages.iter_mut().filter(|p| p.chosen) {
                            page.rotate = (page.rotate + step) % 360;
                        }
                    }
                }
                let all = self.pages.iter().all(|p| p.chosen);
                ui.add_enabled_ui(!all, |ui| {
                    if theme::icon_button(ui, icon::TRASH, t("Delete pages")).clicked() {
                        self.pages.retain(|p| !p.chosen);
                    }
                });
            });
        });
        let columns = ((ui.available_width() + 12.0) / (TILE.x + 12.0)).floor().max(1.0) as usize;
        let mut moved = None;
        let rows = self.pages.len().div_ceil(columns);
        ScrollArea::vertical().id_salt("seiten").max_height(430.0).show_rows(
            ui,
            TILE.y + 8.0,
            rows,
            |ui, rows| {
                ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                for row in rows {
                    ui.horizontal(|ui| {
                        for i in row * columns..((row + 1) * columns).min(self.pages.len()) {
                            moved = moved.or(self.tile(ui, cx, i));
                        }
                    });
                }
            },
        );
        if let Some((from, to)) = moved.filter(|(from, to)| from != to) {
            let page = self.pages.remove(from);
            self.pages.insert(to, page);
        }
        ui.add_space(8.0);
        let parts = self.splits() + 1;
        if parts > 1 {
            ui.label(tf("Creates {} new documents.", &[&parts]));
            self.update = false;
        } else {
            ui.radio_value(&mut self.update, true, t("Add as a new version of this document"));
            ui.radio_value(&mut self.update, false, t("Create a new document"));
        }
        if !self.update {
            ui.checkbox(&mut self.metadata, t("Copy metadata"));
            if cx.session.can("delete_document") {
                ui.checkbox(&mut self.delete, t("Delete original"));
            }
        }
        if buttons(ui, cx, t("Save"), !self.pages.is_empty()) {
            let body = json!({
                "documents": [self.id],
                "operations": Self::operations(&self.pages),
                "update_document": self.update,
                "include_metadata": self.metadata,
                "delete_original": self.delete && !self.update,
                "from_webui": true,
            });
            let call = Call::post("documents/edit_pdf/", body).refresh("documents/").refresh("tasks/");
            cx.submit(call.say(t("The server is working on it.")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_split_into_documents() {
        let mut editor = PdfEditor::new(1, PathBuf::new(), 3);
        editor.pages[0].split = true;
        editor.pages[2].split = true;
        editor.pages[1].rotate = 270;
        let expected = [
            json!({"page": 1, "rotate": 0, "doc": 0}),
            json!({"page": 2, "rotate": 270, "doc": 1}),
            json!({"page": 3, "rotate": 0, "doc": 1}),
        ];
        assert_eq!(PdfEditor::operations(&editor.pages), expected);
        assert_eq!(editor.splits(), 1);
    }
}
