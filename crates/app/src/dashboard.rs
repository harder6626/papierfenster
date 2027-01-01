//! Übersicht: Zahlen, gespeicherte Ansichten, Hochladen.

use std::time::Duration;

use eframe::egui::{self, Align, Layout, RichText, Sense, Ui, vec2};

use crate::documents;
use crate::filter::Rule;
use crate::i18n::{number, t, tf};
use crate::shell::Route;
use crate::store::{Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::{Cx, View, header, muted, page};

#[derive(Default)]
pub struct Dashboard;

impl View for Dashboard {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let name = cx.session.name();
        let text = if name.is_empty() { t("Dashboard").to_owned() } else { tf("Hello {}", &[&name]) };
        header(ui, cx, &text, |_, _| {});
        page(ui, 1400.0, |ui| {
            if cx.session.can("view_document") {
                numbers(ui, cx);
            }
            drop_area(ui, cx);
            let list = cx.store.list(Kind::SavedView);
            let shown = cx.session.setting_ids("saved_views.dashboard_views_visible_ids");
            let order = cx.session.setting_ids("saved_views.dashboard_views_sort_order");
            let mut views: Vec<_> = list.items.iter().filter(|v| shown.contains(&v.number("id"))).collect();
            views.sort_by_key(|v| order.iter().position(|i| *i == v.number("id")).unwrap_or(usize::MAX));
            if views.is_empty() && cx.store.is_loaded(Kind::SavedView) {
                ui.add_space(10.0);
                muted(ui, t("Saved views can be shown here. Switch them on under “Saved views”."));
            }
            for view in views {
                ui.add_space(14.0);
                theme::card(ui).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let title = RichText::new(label(view)).font(theme::medium(16.0));
                        if ui.add(egui::Label::new(title).sense(Sense::click())).clicked() {
                            cx.go(Route::SavedView(view.number("id")));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.link(t("Show all")).clicked() {
                                cx.go(Route::SavedView(view.number("id")));
                            }
                        });
                    });
                    ui.push_id(view.number("id"), |ui| documents::preview(ui, cx, view));
                });
            }
        });
    }
}

fn numbers(ui: &mut Ui, cx: &mut Cx) {
    let Some(s) = cx.store.live("statistics/", Duration::from_secs(60)) else { return };
    let inbox: Vec<Rule> = s.ids("inbox_tags").iter().map(|id| Rule::new(22, &id.to_string())).collect();
    let tiles: Vec<(&str, u64, Route)> = [
        (t("Documents in inbox"), s["documents_inbox"].as_u64(), Route::Documents(inbox)),
        (t("Total documents"), s["documents_total"].as_u64(), Route::Documents(Vec::new())),
        (
            t("Current ASN"),
            s["current_asn"].as_u64().filter(|n| *n > 0),
            Route::Documents(vec![Rule::new(18, "false")]),
        ),
        (t("Tags"), s["tag_count"].as_u64(), Route::Manage(Kind::Tag)),
        (t("Correspondents"), s["correspondent_count"].as_u64(), Route::Manage(Kind::Correspondent)),
        (t("Document types"), s["document_type_count"].as_u64(), Route::Manage(Kind::DocumentType)),
        (t("Storage paths"), s["storage_path_count"].as_u64(), Route::Manage(Kind::StoragePath)),
    ]
    .into_iter()
    .filter_map(|(text, value, route)| Some((text, value?, route)))
    .collect();
    // Gleich breite Kacheln; so viele nebeneinander, wie ins Fenster passen.
    let gap = 10.0;
    let wide = ui.available_width();
    let columns = (((wide + gap) / 190.0) as usize).clamp(1, tiles.len().max(1));
    let width = (wide + gap) / columns as f32 - gap;
    for row in tiles.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (text, value, route) in row {
                let c = theme::of(ui);
                let card = theme::card(ui);
                let inner = width - card.total_margin().sum().x;
                let card = card.show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(inner);
                        ui.label(RichText::new(number(*value)).font(theme::medium(24.0)));
                        ui.add(egui::Label::new(RichText::new(*text).size(12.5).color(c.muted)).truncate());
                    });
                });
                let response = ui.interact(card.response.rect, ui.scope_id().with(text), Sense::click());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *text));
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    cx.go(route.clone());
                }
            }
        });
        ui.add_space(gap - ui.spacing().item_spacing.y);
    }
    let types = s.list("document_file_type_counts");
    if types.len() > 1 {
        let total: u64 = types.iter().map(|x| x.number("mime_type_count")).sum();
        let parts: Vec<String> = types
            .iter()
            .take(6)
            .map(|x| {
                let share = x.number("mime_type_count") as f64 / total.max(1) as f64 * 100.0;
                format!("{} {share:.0} %", x.text("mime_type").rsplit('/').next().unwrap_or_default())
            })
            .collect();
        ui.add_space(6.0);
        muted(ui, parts.join("  ·  "));
    }
    ui.add_space(12.0);
}

fn drop_area(ui: &mut Ui, cx: &mut Cx) {
    if !cx.session.can("add_document") {
        return;
    }
    let c = theme::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Upload documents…")));
    let fill = if response.hovered() { c.hover } else { c.bg };
    ui.painter().rect(rect, 12.0, fill, (1.0, c.border), egui::StrokeKind::Inside);
    theme::paint_icon(ui.painter(), rect.center() - vec2(0.0, 12.0), icon::UPLOAD, 24.0, c.primary);
    ui.painter().text(
        rect.center() + vec2(0.0, 16.0),
        egui::Align2::CENTER_CENTER,
        t("Drop documents here or click to upload"),
        egui::FontId::proportional(13.5),
        c.muted,
    );
    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        cx.run(|app| app.pick_files());
    }
}
