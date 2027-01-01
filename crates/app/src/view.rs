//! Gemeinsames für Seiten und Fenster: Zugriff auf Daten, Rückfragen, Formular-Bausteine.

use std::sync::Arc;

use eframe::egui::{
    self, Align, ComboBox, Id, Layout, RichText, ScrollArea, Sense, TextEdit, Ui, pos2, vec2,
};
use serde_json::Value;

use crate::App;
use crate::backend::Backend;
use crate::config::Config;
use crate::i18n::{t, tf};
use crate::images::Images;
use crate::inbox::Engine;
use crate::session::Session;
use crate::shell::Route;
use crate::store::{Call, Store};
use crate::theme::{self, icon};

/// Eine Seite oder der Inhalt eines Fensters.
pub trait View: std::any::Any {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx);

    /// Die Seite wird gerade nicht mehr gezeigt, bleibt aber für „Zurück“ erhalten.
    fn hide(&mut self) {}

    /// Es gibt ungespeicherte Änderungen.
    fn is_dirty(&self) -> bool {
        false
    }

    fn width(&self) -> f32 {
        440.0
    }
}

/// Aktion nach dem Zeichnen, mit Zugriff auf die ganze App.
type Later = Box<dyn FnOnce(&mut App)>;

/// Was eine Ansicht beim Zeichnen benutzen darf.
pub struct Cx<'a> {
    pub store: &'a mut Store,
    pub images: &'a mut Images,
    pub backend: &'a Arc<Backend>,
    pub session: &'a Arc<Session>,
    pub config: &'a Config,
    pub engine: &'a Arc<Engine>,
    /// Dokumente der zuletzt gezeigten Liste, für „Nächstes“ und „Voriges“.
    pub neighbors: &'a Arc<Vec<u64>>,
    /// Ein Fenster liegt über der Seite.
    pub covered: bool,
    /// Passiert nach dem Zeichnen.
    pub later: Vec<Later>,
    /// Nummer des Fensters, das gerade gezeichnet wird.
    pub window: Option<u64>,
}

impl Cx<'_> {
    pub fn run(&mut self, f: impl FnOnce(&mut App) + 'static) {
        self.later.push(Box::new(f));
    }

    pub fn call(&mut self, call: Call) {
        self.store.call(call);
    }

    /// Schickt ab und schließt das Fenster erst, wenn der Server zugestimmt hat.
    pub fn submit(&mut self, mut call: Call) {
        call.window = self.window;
        let id = self.window;
        self.store.call(call);
        self.run(move |app| {
            if let Some(w) = app.windows.iter_mut().find(|w| Some(w.id) == id) {
                w.busy = true;
            }
        });
    }

    pub fn open(&mut self, view: impl View + 'static) {
        self.run(move |app| app.open_window(Box::new(view)));
    }

    pub fn go(&mut self, route: Route) {
        self.run(move |app| app.go(route));
    }

    pub fn close(&mut self) {
        let id = self.window;
        self.run(move |app| app.windows.retain(|w| Some(w.id) != id));
    }

    pub fn say(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.run(move |app| app.say(text));
    }

    /// Fragt nach, bevor etwas Endgültiges passiert.
    pub fn confirm(&mut self, title: impl Into<String>, text: impl Into<String>, yes: &str, call: Call) {
        let (title, text) = (title.into(), text.into());
        self.open(Confirm { title, text, yes: yes.to_owned(), call: Some(call) });
    }

    pub fn copy(&mut self, ui: &Ui, text: impl Into<String>) {
        ui.copy_text(text.into());
        self.say(t("Copied."));
    }
}

pub struct Window {
    pub id: u64,
    pub view: Box<dyn View>,
    /// Wartet auf den Server.
    pub busy: bool,
}

impl Window {
    /// `true` = Fenster schließen (Esc oder Klick daneben).
    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx) -> bool {
        cx.window = Some(self.id);
        let response = theme::modal(ctx, Id::unique(("fenster", self.id))).show(ctx, |ui| {
            let width = self.view.width().min(ctx.content_rect().width() - 60.0);
            ui.set_width(width);
            let height = ctx.content_rect().height() - 90.0;
            ui.set_max_height(height);
            ui.add_enabled_ui(!self.busy, |ui| {
                ScrollArea::vertical().max_height(height).show(ui, |ui| {
                    ui.set_width(width);
                    self.view.show(ui, cx);
                });
            });
        });
        response.should_close() && !self.busy
    }
}

struct Confirm {
    title: String,
    text: String,
    yes: String,
    call: Option<Call>,
}

impl View for Confirm {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        title(ui, &self.title);
        ui.label(&self.text);
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if theme::danger_button(ui, &self.yes).clicked()
                && let Some(call) = self.call.take()
            {
                cx.call(call);
                cx.close();
            }
            if ui.button(t("Cancel")).clicked() {
                cx.close();
            }
        });
    }
}

pub fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::medium(18.0)));
    ui.add_space(8.0);
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) {
    let color = theme::of(ui).muted;
    ui.add(egui::Label::new(RichText::new(text).size(13.0).color(color)).wrap());
}

/// „Sichern“ und „Abbrechen“ unten im Fenster; `true` = sichern.
pub fn buttons(ui: &mut Ui, cx: &mut Cx, yes: &str, ready: bool) -> bool {
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        let clicked = ui.add_enabled_ui(ready, |ui| theme::primary_button(ui, yes).clicked()).inner;
        if ui.button(t("Cancel")).clicked() {
            cx.close();
        }
        clicked
    })
    .inner
}

/// Beschriftetes Textfeld.
pub fn field(ui: &mut Ui, label: &str, text: &mut String) -> bool {
    input(ui, label, text, false)
}

/// Feld für Geheimes: wird nicht angezeigt.
pub fn secret(ui: &mut Ui, label: &str, text: &mut String) -> bool {
    input(ui, label, text, true)
}

fn input(ui: &mut Ui, label: &str, text: &mut String, hidden: bool) -> bool {
    let name = ui.label(RichText::new(label).size(13.0));
    let edit = TextEdit::singleline(text).password(hidden).desired_width(f32::INFINITY);
    let changed = ui.add(edit).labelled_by(name.id).changed();
    ui.add_space(4.0);
    changed
}

/// Schalter mit Beschriftung links und Erklärung darunter.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, text: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let space = ui.available_width();
        ui.allocate_ui_with_layout(vec2(space - 60.0, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(space - 60.0);
            ui.add(egui::Label::new(label).wrap());
            if !text.is_empty() {
                muted(ui, text);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = toggle(ui, on, label);
        });
    });
    ui.add_space(4.0);
    changed
}

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    let changed = response.clicked();
    if changed {
        *on = !*on;
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, label));
    let c = theme::of(ui);
    let t = ui.ctx().animate_bool(response.id, *on);
    let back = if *on { c.primary } else { c.muted.gamma_multiply(0.35) };
    ui.painter().rect_filled(rect, 12.0, back);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
    let knob = if *on { c.on_primary } else { c.muted };
    ui.painter().circle_filled(pos2(x, rect.center().y), 8.0, knob);
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 14.0, (1.5, c.primary), egui::StrokeKind::Outside);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
    changed
}

/// Auswahlliste; `options` sind (Wert, Beschriftung).
pub fn choice<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    let now = options.iter().find(|o| o.0 == *value).map_or("–", |o| o.1);
    ComboBox::from_id_salt(id).selected_text(now).width(220.0).truncate().show_ui(ui, |ui| {
        for (option, text) in options {
            changed |= ui.selectable_value(value, option.clone(), *text).clicked();
        }
    });
    changed
}

/// Mehrzeiliger Text, eine Angabe pro Zeile.
pub fn lines(ui: &mut Ui, label: &str, list: &mut String, hint: &str) -> bool {
    ui.label(RichText::new(label).size(13.0));
    let edit = TextEdit::multiline(list).hint_text(hint).desired_rows(3).desired_width(f32::INFINITY);
    let changed = ui.add(edit).changed();
    ui.add_space(4.0);
    changed
}

pub fn split_lines(text: &str) -> Vec<&str> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect()
}

/// Leerer Text heißt „keine Angabe“.
pub fn or_null(text: &str) -> Value {
    if text.trim().is_empty() { Value::Null } else { text.trim().into() }
}

/// Lädt oder Fehlermeldung, solange eine Seite keine Daten hat.
pub fn waiting(ui: &mut Ui, cx: &Cx, path: &str) {
    match cx.store.error(path) {
        Some(text) => hint(ui, text),
        None => hint(ui, t("Loading...")),
    }
}

/// Großer Hinweis in der Mitte, z. B. „Keine Dokumente“.
pub fn hint(ui: &mut Ui, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.3).min(160.0));
        ui.label(RichText::new(text).size(16.0).color(theme::of(ui).muted));
    });
}

/// Titelzeile einer Seite; `actions` zeichnet von rechts nach links.
pub fn header(ui: &mut Ui, cx: &mut Cx, title: &str, actions: impl FnOnce(&mut Ui, &mut Cx)) {
    ui.horizontal(|ui| {
        ui.set_height(40.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            actions(ui, cx);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(title).font(theme::medium(22.0))).truncate());
            });
        });
    });
    ui.add_space(8.0);
}

/// Überschrift eines Abschnitts.
pub fn section(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).font(theme::medium(15.0)));
    ui.add_space(4.0);
}

/// Scrollbarer Inhalt in angenehmer Breite.
pub fn page(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_width(width.min(ui.available_width() - 12.0));
        add(ui);
        ui.add_space(24.0);
    });
}

/// Blättern: zeigt Seiten und ändert `page`. `true` = andere Seite gewählt.
pub fn pager(ui: &mut Ui, page: &mut u64, size: u64, count: u64) -> bool {
    let last = count.div_ceil(size.max(1)).max(1);
    let before = *page;
    *page = (*page).clamp(1, last);
    if last > 1 {
        ui.horizontal(|ui| {
            ui.add_enabled_ui(*page > 1, |ui| {
                if theme::icon_button(ui, icon::LEFT, t("Previous page")).clicked() {
                    *page -= 1;
                }
            });
            ui.label(tf("Page {} of {}", &[page, &last]));
            ui.add_enabled_ui(*page < last, |ui| {
                if theme::icon_button(ui, icon::RIGHT, t("Next page")).clicked() {
                    *page += 1;
                }
            });
        });
    }
    *page != before
}
