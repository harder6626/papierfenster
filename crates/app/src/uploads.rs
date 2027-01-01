//! Seite „Inbox & Übertragungen“.

use std::sync::atomic::Ordering;

use eframe::egui::{self, Align, Layout, ProgressBar, RichText, ScrollArea, Ui};

use crate::i18n::{bytes, t, tf};
use crate::inbox::{Item, State};
use crate::shell::Route;
use crate::theme::{self, icon};
use crate::view::{Cx, View, header, hint, muted};

#[derive(Default)]
pub struct Uploads;

impl View for Uploads {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let items = cx.engine.items();
        header(ui, cx, t("Inbox & uploads"), |ui, cx| {
            if theme::primary_button(ui, t("Upload documents…")).clicked() {
                cx.run(|app| app.pick_files());
            }
            let paused = cx.engine.is_paused();
            let (symbol, text) = if paused { (icon::PLAY, t("Resume")) } else { (icon::PAUSE, t("Pause")) };
            if theme::icon_button(ui, symbol, text).clicked() {
                cx.engine.pause(!paused);
            }
            if items.iter().any(|i| matches!(i.state, State::Failed(_)))
                && theme::icon_button(ui, icon::REFRESH, t("Retry all")).clicked()
            {
                cx.run(|app| app.retry(None));
            }
            if items.iter().any(|i| !i.state.is_open())
                && theme::text_button(ui, icon::CLOSE, t("Clear list")).clicked()
            {
                cx.engine.tidy();
            }
        });
        let inbox = &cx.config.inbox;
        theme::card(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t("Settings…")).clicked() {
                        cx.go(Route::Settings);
                    }
                    if inbox.on && ui.button(t("Show in Finder")).clicked() {
                        crate::mac::open(&inbox.folder);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let text = if inbox.on {
                            tf(
                                "Files in “{}” are uploaded automatically and then moved to “Done”.",
                                &[&inbox.folder.file_name().unwrap_or_default().to_string_lossy()],
                            )
                        } else {
                            t("The inbox folder is switched off.").to_owned()
                        };
                        ui.add(egui::Label::new(text).wrap());
                    });
                });
            });
            if inbox.on {
                muted(ui, t("Subfolders become tags: “Inbox/Invoice/x.pdf” gets the tag “Invoice”."));
            }
        });
        ui.add_space(10.0);
        if items.is_empty() {
            return hint(ui, t("Drop files here or put them in the inbox folder."));
        }
        if items.iter().any(|i| i.state.is_open()) {
            crate::images::repaint_soon(ui.ctx());
        }
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for item in items.iter().rev() {
                row(ui, cx, item);
            }
        });
    }
}

fn row(ui: &mut Ui, cx: &mut Cx, item: &Item) {
    let c = theme::of(ui);
    let (symbol, color, text) = match &item.state {
        State::Waiting if cx.engine.is_paused() => (icon::PAUSE, c.muted, t("Paused").to_owned()),
        State::Waiting => (icon::HISTORY, c.muted, t("Waiting").to_owned()),
        State::Sending => (icon::UPLOAD, c.primary, t("Uploading…").to_owned()),
        State::Processing => {
            (icon::REFRESH, c.primary, t("The server is processing the document…").to_owned())
        }
        State::Done(_) => (icon::CHECK_CIRCLE, c.ok, t("Done").to_owned()),
        State::Known(_) => (icon::CHECK_CIRCLE, c.ok, t("Already on the server").to_owned()),
        State::Failed(reason) => (icon::WARN, c.danger, reason.clone()),
    };
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        ui.label(RichText::new(symbol).font(theme::symbols(22.0)).color(color));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(14.0);
            if let Some(id) = item.state.document()
                && ui.button(t("Open")).clicked()
            {
                cx.go(Route::Document(id));
            }
            if matches!(item.state, State::Failed(_)) {
                let id = item.id;
                if ui.button(t("Retry")).clicked() {
                    cx.run(move |app| app.retry(Some(id)));
                }
                if item.is_inbox() && ui.button(t("Show in Finder")).clicked() {
                    crate::mac::reveal(&item.path);
                }
            }
            ui.label(RichText::new(bytes(item.size)).color(c.muted));
            if item.state == State::Sending {
                let sent = item.sent.load(Ordering::Relaxed) as f32 / item.size.max(1) as f32;
                ui.add(ProgressBar::new(sent.min(1.0)).desired_width(120.0));
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add_space(4.0);
                ui.add(egui::Label::new(item.name()).truncate());
                let text = RichText::new(text).size(12.5).color(color);
                ui.add(egui::Label::new(text).truncate());
            });
        });
    });
    ui.separator();
}
