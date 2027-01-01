//! Suche über alles: oben im Fenster und als eigenes kleines Fenster per Tastenkürzel.

use eframe::egui::{
    self, Align2, Area, Context, Frame, Id, Key, Modifiers, Order, Rect, ScrollArea, Sense, TextEdit, Ui,
    ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2,
};
use serde_json::Value;

use crate::filter::Rule;
use crate::i18n::{date, n, t};
use crate::shell::{self, Route};
use crate::store::{Json, Kind, label, query};
use crate::theme::{self, icon};
use crate::view::{Cx, muted};

const LIMIT: usize = 40;

#[derive(Default)]
pub struct Finder {
    pub text: String,
    chosen: usize,
    open: bool,
    /// Beim nächsten Zeichnen ins Suchfeld springen.
    pub focus: bool,
    /// Erst suchen, wenn kurz nicht getippt wurde.
    asked: String,
    typed: Option<std::time::Instant>,
}

struct Hit {
    icon: char,
    group: &'static str,
    title: String,
    detail: String,
    route: Route,
}

impl Finder {
    pub fn focused() -> Self {
        Self { focus: true, ..Self::default() }
    }

    fn hits(&mut self, ui: &Ui, cx: &mut Cx) -> (Vec<Hit>, bool) {
        let text = self.text.trim().to_owned();
        if text != self.asked {
            let wait = std::time::Duration::from_millis(220);
            if self.typed.is_none_or(|t| t.elapsed() < wait) {
                ui.ctx().request_repaint_after(wait);
            } else {
                self.asked.clone_from(&text);
                self.chosen = 0;
            }
        }
        if self.asked.chars().count() < 3 {
            return (Vec::new(), false);
        }
        let db_only = cx.session.setting("search.db_only").as_bool().unwrap_or(false);
        let path = query("search/", &[("query", self.asked.clone()), ("db_only", db_only.to_string())]);
        let Some(found) = cx.store.get(&path) else { return (Vec::new(), cx.store.is_loading(&path)) };
        (hits(cx, &found), false)
    }

    /// Suchfeld mit aufklappenden Treffern.
    pub fn bar(&mut self, ui: &mut Ui, cx: &mut Cx, width: f32) {
        let id = Id::unique("suche-oben");
        let edit = TextEdit::singleline(&mut self.text).id(id).hint_text(t("Search documents and more…"));
        let response = ui.add(edit.desired_width(width).margin(vec2(12.0, 7.0)));
        if std::mem::take(&mut self.focus) {
            response.request_focus();
        }
        if response.changed() {
            self.typed = Some(std::time::Instant::now());
            self.open = true;
        }
        if response.gained_focus() {
            self.open = true;
        }
        if !self.open || self.text.trim().is_empty() {
            return;
        }
        let (hits, loading) = self.hits(ui, cx);
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let area = Area::new(Id::unique("suche-treffer"))
            .order(Order::Foreground)
            .fixed_pos(response.rect.left_bottom() + vec2(0.0, 6.0))
            .show(ui.ctx(), |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width.max(420.0));
                    self.list(ui, cx, &hits, loading, enter, response.has_focus())
                })
            });
        let away = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p) && !response.rect.contains(p))
        });
        if area.inner.inner || away || ui.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
            if area.inner.inner {
                self.text.clear();
                self.asked.clear();
            }
        }
    }

    /// Trefferliste mit Tastatur-Bedienung; `true` = etwas wurde geöffnet.
    fn list(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        hits: &[Hit],
        loading: bool,
        enter: bool,
        keys: bool,
    ) -> bool {
        // Ganz oben immer: alle passenden Dokumente in der Liste zeigen.
        let total = hits.len() + 1;
        if keys {
            let (up, down) = ui.input_mut(|i| {
                (i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::ArrowDown))
            });
            if down {
                self.chosen = (self.chosen + 1) % total;
            }
            if up {
                self.chosen = (self.chosen + total - 1) % total;
            }
        }
        // Mit Treffern ist der erste Treffer vorgewählt.
        let chosen = if self.chosen == 0 && !hits.is_empty() { 1 } else { self.chosen };
        let mut go = None;
        ScrollArea::vertical().max_height(440.0).min_scrolled_height(440.0).show(ui, |ui| {
            let mut group = "";
            for (i, hit) in hits.iter().enumerate() {
                if group != hit.group {
                    group = hit.group;
                    muted(ui, t(group));
                }
                if row(ui, hit, chosen == i + 1, keys) {
                    go = Some(i + 1);
                }
            }
            if loading {
                muted(ui, t("Searching…"));
            } else if hits.is_empty() && self.asked.chars().count() >= 3 {
                muted(ui, t("No results"));
            }
            let all = Hit {
                icon: icon::SEARCH,
                group: "",
                title: t("Show all matching documents").to_owned(),
                detail: String::new(),
                route: Route::Dashboard,
            };
            if row(ui, &all, chosen == 0, false) {
                go = Some(0);
            }
        });
        if enter {
            go = Some(chosen.min(hits.len()));
        }
        match go {
            Some(0) => cx.go(Route::Documents(vec![Rule::new(20, self.text.trim())])),
            Some(i) => cx.go(hits[i - 1].route.clone()),
            None => return false,
        }
        true
    }

    /// Eigenes Fenster über allen anderen Programmen. `true` = schließen.
    pub fn window(&mut self, ctx: &Context, cx: &mut Cx) -> bool {
        let builder = ViewportBuilder::default()
            .with_title(t("Quick search…").trim_end_matches('…'))
            .with_inner_size([600.0, 460.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_always_on_top();
        let mut close = false;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("schnellsuche"), builder, |ui, _| {
            let c = theme::of(ui);
            let frame = Frame::new()
                .fill(c.bg)
                .stroke(egui::Stroke::new(1.0, c.border))
                .corner_radius(14)
                .inner_margin(14);
            frame.show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                let id = Id::unique("suche-schnell");
                let edit = TextEdit::singleline(&mut self.text)
                    .id(id)
                    .font(theme::medium(20.0))
                    .align(egui::Align2::LEFT_CENTER);
                let response = ui.add(
                    edit.hint_text(t("Search documents and more…"))
                        .desired_width(f32::INFINITY)
                        .margin(vec2(10.0, 8.0)),
                );
                if std::mem::take(&mut self.focus) {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
                    response.request_focus();
                }
                if response.changed() {
                    self.typed = Some(std::time::Instant::now());
                }
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let (hits, loading) = self.hits(ui, cx);
                ui.add_space(8.0);
                if self.text.trim().is_empty() {
                    muted(ui, t("At least three letters. Enter opens, Esc closes."));
                } else {
                    close |= self.list(ui, cx, &hits, loading, enter, true);
                }
                if close {
                    cx.run(|_| crate::mac::show_window());
                }
            });
            close |= ui.input(|i| {
                let view = i.viewport();
                // Erst wenn das Fenster schon einmal aktiv war, schließt ein Klick daneben.
                if view.focused == Some(true) {
                    self.open = true;
                    crate::mac::end_veil();
                }
                i.key_pressed(Key::Escape)
                    || view.close_requested()
                    || self.open && view.focused == Some(false)
            });
        });
        close
    }
}

fn row(ui: &mut Ui, hit: &Hit, chosen: bool, scroll: bool) -> bool {
    let c = theme::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &hit.title));
    if chosen || response.hovered() {
        ui.painter().rect_filled(rect, 8.0, if chosen { c.active } else { c.hover });
    }
    if chosen && scroll {
        response.scroll_to_me(None);
    }
    theme::paint_icon(ui.painter(), pos2(rect.left() + 18.0, rect.center().y), hit.icon, 17.0, c.muted);
    let mut right = rect.right() - 10.0;
    if !hit.detail.is_empty() {
        let at = pos2(right, rect.center().y);
        let font = egui::FontId::proportional(12.0);
        right = ui.painter().text(at, Align2::RIGHT_CENTER, &hit.detail, font, c.muted).left() - 8.0;
    }
    shell::paint_text(
        ui,
        &hit.title,
        Rect::from_x_y_ranges(rect.left() + 34.0..=right, rect.y_range()),
        c.fg,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn hits(cx: &mut Cx, found: &Value) -> Vec<Hit> {
    let people = cx.store.list(Kind::Correspondent);
    let mut out = Vec::new();
    for doc in found.list("documents") {
        let from = doc["correspondent"].as_u64().map(|id| people.name(id));
        let detail = [from.unwrap_or_default(), date(doc.text("created"))];
        out.push(Hit {
            icon: icon::DOC,
            group: n("Documents"),
            title: doc.text("title").to_owned(),
            detail: detail.into_iter().filter(|d| !d.is_empty()).collect::<Vec<_>>().join(" · "),
            route: Route::Document(doc.number("id")),
        });
    }
    let mut add = |key: &str, icon, group, route: &dyn Fn(u64) -> Route| {
        for item in found.list(key) {
            let (title, detail) = (label(item).to_owned(), String::new());
            out.push(Hit { icon, group, title, detail, route: route(item.number("id")) });
        }
    };
    let rule = |kind: u64| move |id: u64| Route::Documents(vec![Rule::new(kind, &id.to_string())]);
    add("saved_views", icon::FILTER, n("Saved views"), &Route::SavedView);
    add("tags", icon::TAG, n("Tags"), &rule(6));
    add("correspondents", icon::PERSON, n("Correspondents"), &rule(3));
    add("document_types", icon::TYPE, n("Document types"), &rule(4));
    add("storage_paths", icon::FOLDER, n("Storage paths"), &rule(25));
    add("custom_fields", icon::FIELDS, n("Custom fields"), &|_| Route::Manage(Kind::CustomField));
    add("workflows", icon::WORKFLOW, n("Workflows"), &|_| Route::Workflows);
    add("mail_accounts", icon::MAIL, n("Mail"), &|_| Route::Mail);
    add("mail_rules", icon::MAIL, n("Mail"), &|_| Route::Mail);
    add("users", icon::PEOPLE, n("Users & groups"), &|_| Route::Users);
    add("groups", icon::PEOPLE, n("Users & groups"), &|_| Route::Users);
    out.truncate(LIMIT);
    out
}
