//! Seiten der App, Seitenleiste und Kopfzeile.

use eframe::egui::{self, Align, FontId, Layout, Rect, Role, ScrollArea, Sense, Ui, WidgetInfo, pos2, vec2};

use crate::filter::Rule;
use crate::i18n::{number, t};
use crate::inbox::State;
use crate::store::{Json, Kind, label};
use crate::theme::{self, icon};
use crate::view::Cx;

pub const WIDTH: f32 = 236.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Dashboard,
    /// Alle Dokumente, wahlweise schon gefiltert.
    Documents(Vec<Rule>),
    SavedView(u64),
    Document(u64),
    Uploads,
    Offline,
    Manage(Kind),
    Workflows,
    Mail,
    OcrTemplates,
    Trash,
    ShareLinks,
    Users,
    Tasks,
    Logs,
    Config,
    Status,
    Settings,
    Profile,
    Chat,
}

/// Gemeinsame Angaben der App für die Seitenleiste.
pub struct Side<'a> {
    pub page: &'a Route,
    pub open: &'a mut Vec<(u64, String)>,
}

pub fn show(ui: &mut Ui, cx: &mut Cx, side: Side) {
    let can = |right: &str| cx.session.can(&format!("view_{right}"));
    let (docs, tag, corr, typ, path, field) = (
        can("document"),
        can("tag"),
        can("correspondent"),
        can("documenttype"),
        can("storagepath"),
        can("customfield"),
    );
    let (saved, flows, mail, ocr) =
        (can("savedview"), can("workflow"), can("mailaccount") || can("mailrule"), can("ocrtemplate"));
    let (users, tasks, config, links) = (
        can("user") || can("group"),
        can("paperlesstask"),
        can("applicationconfiguration"),
        can("sharelink"),
    );
    let admin = cx.session.is_admin() || cx.session.user.flag("is_staff");
    let page = side.page;
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let item = |ui: &mut Ui, cx: &mut Cx, icon, text: &str, route: Route, count: Option<u64>| {
            if entry(ui, icon, text, *page == route, count).clicked() {
                cx.go(route);
            }
        };
        item(ui, cx, icon::HOME, t("Dashboard"), Route::Dashboard, None);
        if docs {
            item(ui, cx, icon::DOCS, t("Documents"), Route::Documents(Vec::new()), None);
        }
        let open = cx.engine.items().iter().filter(|i| i.state.is_open()).count();
        let failed = cx.engine.items().iter().filter(|i| matches!(i.state, State::Failed(_))).count();
        let count = Some((open + failed) as u64).filter(|n| *n > 0);
        item(ui, cx, icon::INBOX, t("Inbox & uploads"), Route::Uploads, count);
        item(ui, cx, icon::PIN, t("Available offline"), Route::Offline, None);
        if docs && cx.session.ai() {
            item(ui, cx, icon::CHAT, t("Chat"), Route::Chat, None);
        }
        if saved {
            let views = cx.store.list(Kind::SavedView);
            let shown = cx.session.setting_ids("saved_views.sidebar_views_visible_ids");
            let order = cx.session.setting_ids("saved_views.sidebar_views_sort_order");
            let mut views: Vec<_> =
                views.items.iter().filter(|v| shown.contains(&v.number("id"))).cloned().collect();
            views.sort_by_key(|v| order.iter().position(|i| *i == v.number("id")).unwrap_or(usize::MAX));
            if !views.is_empty() {
                heading(ui, t("Saved views"));
            }
            let counts = cx.session.setting("saved_views.sidebar_views_show_count").as_bool() != Some(false);
            for view in views {
                let id = view.number("id");
                let count = counts.then(|| crate::documents::count(cx, &view)).flatten();
                item(ui, cx, icon::FILTER, label(&view), Route::SavedView(id), count);
            }
        }
        if !side.open.is_empty() {
            heading(ui, t("Open documents"));
            let mut close = None;
            for (id, title) in side.open.iter() {
                let response = entry(ui, icon::DOC, title, *page == Route::Document(*id), None);
                if closer(ui, response.rect, title) {
                    close = Some(*id);
                } else if response.clicked() {
                    cx.go(Route::Document(*id));
                }
            }
            if let Some(id) = close {
                cx.run(move |app| app.close_document(id));
            }
        }
        if tag || corr || typ || path || field || saved || flows || mail || docs {
            heading(ui, t("Manage"));
        }
        for (show, kind, icon, text) in [
            (corr, Kind::Correspondent, icon::PERSON, t("Correspondents")),
            (tag, Kind::Tag, icon::TAGS, t("Tags")),
            (typ, Kind::DocumentType, icon::TYPE, t("Document types")),
            (path, Kind::StoragePath, icon::FOLDER, t("Storage paths")),
            (field, Kind::CustomField, icon::FIELDS, t("Custom fields")),
            (saved, Kind::SavedView, icon::VIEWS, t("Saved views")),
        ] {
            if show {
                item(ui, cx, icon, text, Route::Manage(kind), None);
            }
        }
        for (show, route, icon, text) in [
            (flows, Route::Workflows, icon::WORKFLOW, t("Workflows")),
            (ocr, Route::OcrTemplates, icon::OCR, t("OCR templates")),
            (mail, Route::Mail, icon::MAIL, t("Mail")),
            (links, Route::ShareLinks, icon::LINK, t("Share links")),
            (docs, Route::Trash, icon::TRASH, t("Trash")),
        ] {
            if show {
                item(ui, cx, icon, text, route, None);
            }
        }
        heading(ui, t("Administration"));
        for (show, route, icon, text) in [
            (true, Route::Settings, icon::SETTINGS, t("Settings")),
            (config, Route::Config, icon::CONFIG, t("Configuration")),
            (users, Route::Users, icon::PEOPLE, t("Users & groups")),
            (tasks, Route::Tasks, icon::TASKS, t("File tasks")),
            (admin, Route::Logs, icon::LOGS, t("Logs")),
            (admin, Route::Status, icon::STATUS, t("System status")),
        ] {
            if show {
                item(ui, cx, icon, text, route, None);
            }
        }
        ui.add_space(10.0);
    });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    let c = theme::of(ui);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(egui::RichText::new(text).size(12.0).color(c.muted));
    });
    ui.add_space(2.0);
}

fn entry(ui: &mut Ui, symbol: char, text: &str, active: bool, count: Option<u64>) -> egui::Response {
    let c = theme::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 31.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), active, text));
    if active || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 8.0, if active { c.active } else { c.hover });
    }
    let color = if active { c.primary } else { c.fg };
    theme::paint_icon(ui.painter(), pos2(rect.left() + 20.0, rect.center().y), symbol, 18.0, color);
    let mut right = rect.right() - 10.0;
    if let Some(n) = count {
        let text = ui.painter().layout_no_wrap(number(n), FontId::proportional(12.0), c.muted);
        right -= text.size().x;
        ui.painter().galley(pos2(right, rect.center().y - text.size().y / 2.0), text, c.muted);
        right -= 6.0;
    }
    paint_text(ui, text, Rect::from_x_y_ranges(rect.left() + 38.0..=right, rect.y_range()), color);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Einzeiliger Text, der mit … endet, wenn er nicht passt.
pub fn paint_text(ui: &Ui, text: &str, rect: Rect, color: egui::Color32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(13.5), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, color);
}

/// Kleines × am rechten Rand eines Eintrags.
fn closer(ui: &Ui, rect: Rect, text: &str) -> bool {
    let at = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(24.0, 24.0));
    if !ui.rect_contains_pointer(rect) {
        return false;
    }
    let response = ui.interact(at, ui.scope_id().with(("zu", text)), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Close")));
    let c = theme::of(ui);
    if response.hovered() {
        ui.painter().circle_filled(at.center(), 11.0, c.border);
    }
    theme::paint_icon(ui.painter(), at.center(), icon::CLOSE, 14.0, c.fg);
    response.clicked()
}

/// Kopfzeile: Zurück, Suche, Verbindung, hell/dunkel, Profil.
pub fn top(ui: &mut Ui, cx: &mut Cx, can_go_back: bool, search: &mut crate::quick::Finder) {
    ui.horizontal_centered(|ui| {
        ui.add_enabled_ui(can_go_back, |ui| {
            if theme::icon_button(ui, icon::BACK, t("Back")).clicked() {
                cx.run(|app| app.go_back());
            }
        });
        let width = (ui.available_width() - 260.0).clamp(160.0, 620.0);
        search.bar(ui, cx, width);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let name = cx.session.name();
            if theme::icon_button(ui, icon::PERSON, if name.is_empty() { t("Profile") } else { &name })
                .clicked()
            {
                cx.go(Route::Profile);
            }
            let dark = ui.visuals().dark_mode;
            let (symbol, text) =
                if dark { (icon::SUN, t("Light mode")) } else { (icon::MOON, t("Dark mode")) };
            if theme::icon_button(ui, symbol, text).clicked() {
                cx.run(move |app| app.change(|c| c.dark = Some(!dark)));
            }
            if theme::icon_button(ui, icon::UPLOAD, t("Upload documents…")).clicked() {
                cx.run(|app| app.pick_files());
            }
            if !cx.backend.is_online() {
                let c = theme::of(ui);
                if theme::button(ui, Some(icon::CLOUD_OFF), t("Offline"), c.warn, Some(c.field)).clicked() {
                    cx.backend.check_soon();
                    cx.say(t("Trying to reach the server…"));
                }
            }
        });
    });
}
