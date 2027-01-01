//! Fragen an die Dokumente, falls auf dem Server KI eingeschaltet ist.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Key, ScrollArea, TextEdit, Ui};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::task::AbortHandle;

use crate::backend::explain;
use crate::fields;
use crate::i18n::t;
use crate::shell::Route;
use crate::store::Json;
use crate::theme::{self, icon};
use crate::view::{Cx, View, header, muted};

/// Danach folgen die Quellen als JSON.
const SOURCES: &str = "\n\n__PAPERLESS_CHAT_METADATA__";

#[derive(Default)]
struct Answer {
    data: Vec<u8>,
    done: bool,
    error: Option<String>,
}

struct Turn {
    question: String,
    answer: Arc<Mutex<Answer>>,
    task: AbortHandle,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
pub struct Chat {
    turns: Vec<Turn>,
    input: String,
    /// Nur nach diesem Dokument fragen.
    about: Vec<u64>,
}

/// Trennt den Text von den Quellen, auch wenn erst ein Teil da ist.
fn split(data: &[u8]) -> (String, Vec<Value>) {
    let text = String::from_utf8_lossy(data);
    let (answer, sources) = text.split_once(SOURCES).unwrap_or((&text, ""));
    let sources: Value = serde_json::from_str(sources).unwrap_or_default();
    (answer.trim_end_matches('\u{FFFD}').to_owned(), sources.list("references").to_vec())
}

impl Chat {
    fn ask(&mut self, cx: &mut Cx) {
        let question = std::mem::take(&mut self.input).trim().to_owned();
        let Some(client) = cx.backend.client() else { return };
        let answer = Arc::new(Mutex::new(Answer::default()));
        let (out, ctx) = (answer.clone(), cx.backend.ctx.clone());
        let mut body = json!({ "q": question });
        if let Some(id) = self.about.last() {
            body["document_id"] = (*id).into();
        }
        let task = cx.backend.spawn(async move {
            let result = async {
                let mut stream = Box::pin(client.stream("documents/chat/", &body).await?);
                while let Some(chunk) = stream.next().await {
                    out.lock().unwrap().data.extend_from_slice(&chunk?);
                    ctx.request_repaint();
                }
                Ok::<_, paperless_api::Error>(())
            }
            .await;
            let mut out = out.lock().unwrap();
            out.done = true;
            out.error = result.err().map(|e| explain(&e));
            ctx.request_repaint();
        });
        self.turns.push(Turn { question, answer, task });
    }
}

impl View for Chat {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Chat"), |ui, _| {
            if !self.turns.is_empty() && ui.button(t("Clear list")).clicked() {
                self.turns.clear();
            }
        });
        muted(ui, t("Every question stands on its own. Answers can be wrong, check them in the document."));
        ui.add_space(6.0);
        let busy = self.turns.last().is_some_and(|turn| !turn.answer.lock().unwrap().done);
        let height = (ui.available_height() - 110.0).max(100.0);
        ScrollArea::vertical().auto_shrink(false).max_height(height).stick_to_bottom(true).show(ui, |ui| {
            ui.set_max_width(760.0);
            for turn in &self.turns {
                let c = theme::of(ui);
                egui::Frame::new().fill(c.active).corner_radius(10).inner_margin(10).show(ui, |ui| {
                    ui.add(egui::Label::new(&turn.question).wrap());
                });
                ui.add_space(6.0);
                let answer = turn.answer.lock().unwrap();
                let (text, sources) = split(&answer.data);
                ui.add(egui::Label::new(text).wrap().selectable(true));
                if let Some(error) = &answer.error {
                    ui.colored_label(c.danger, error);
                }
                if !answer.done {
                    ui.spinner();
                }
                ui.horizontal_wrapped(|ui| {
                    for s in &sources {
                        if theme::text_button(ui, icon::DOC, s.text("title")).clicked() {
                            cx.go(Route::Document(s.number("id")));
                        }
                    }
                });
                ui.add_space(14.0);
            }
        });
        ui.horizontal(|ui| {
            ui.label(t("Only about this document:"));
            if fields::documents(ui, cx, &mut self.about, 360.0) {
                self.about = self.about.last().copied().into_iter().collect();
            }
        });
        ui.horizontal(|ui| {
            let edit =
                TextEdit::singleline(&mut self.input).hint_text(t("Ask a question about your documents…"));
            let response = ui.add_enabled(!busy, edit.desired_width(ui.available_width().min(700.0) - 50.0));
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let click = theme::icon_button(ui, icon::SEND, t("Send")).clicked();
            if (enter || click) && !busy && !self.input.trim().is_empty() {
                self.ask(cx);
                response.request_focus();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_cut_off_the_answer() {
        let data = "Hallo.\n\n__PAPERLESS_CHAT_METADATA__{\"references\":[{\"id\":3,\"title\":\"A\"}]}";
        let (text, sources) = split(data.as_bytes());
        assert_eq!(text, "Hallo.");
        assert_eq!(sources[0].number("id"), 3);
        assert_eq!(split("Hä".as_bytes().split_last().unwrap().1).0, "H");
    }
}
