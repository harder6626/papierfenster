//! Dokumente ohne Verbindung lesen: zuletzt geöffnete und dauerhaft markierte.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Align, Layout, RichText, Sense, Ui, vec2};
use paperless_api::{Client, Error};
use papierfenster_cache::Cache;
use serde_json::Value;

use crate::i18n::{bytes, date, t, tf};
use crate::images;
use crate::shell::Route;
use crate::store::Json;
use crate::theme::{self, icon};
use crate::view::{Cx, View, header, hint, muted, page};

/// Abfrage eines Dokuments mit allen Angaben.
pub fn detail(id: u64) -> String {
    format!("documents/{id}/?full_perms=true")
}

/// Name der Datei im Speicher; ändert sich mit der Datei auf dem Server.
pub fn file_name(doc: &Value, version: Option<u64>) -> String {
    let id = doc.number("id");
    let versions = doc.list("versions");
    let latest = versions.iter().max_by_key(|v| v["version_index"].as_u64().unwrap_or(0));
    let wanted = version.or_else(|| latest.map(|v| v.number("id"))).unwrap_or(id);
    let sum = versions.iter().find(|v| v.number("id") == wanted).map_or("", |v| v.text("checksum"));
    // Ohne Prüfsumme hilft nur das Änderungsdatum.
    let sum = if sum.is_empty() { doc.text("modified") } else { sum };
    let sum: String = sum.chars().filter(char::is_ascii_alphanumeric).take(20).collect();
    format!("dokument-{id}-{wanted}-{sum}")
}

/// Holt die Vorschau-Datei aus dem Speicher oder vom Server.
pub async fn fetch(
    client: Client,
    cache: Arc<Cache>,
    doc: Value,
    version: Option<u64>,
) -> Result<PathBuf, Error> {
    let name = file_name(&doc, version);
    if let Some(file) = cache.file(&name) {
        return Ok(file);
    }
    let id = doc.number("id");
    let to = cache.place(&name);
    let path = images::versioned(format!("documents/{id}/preview/"), version);
    client.save("GET", &path, None, &to).await?;
    if let Err(e) = cache.added(&name, Some(id)) {
        eprintln!("{e}");
    }
    Ok(to)
}

/// Dauerhaft offline behalten: Angaben und Datei gleich laden.
pub fn pin(cx: &mut Cx, doc: &Value, on: bool) {
    let id = doc.number("id");
    if let Err(e) = cx.backend.cache.pin(id, on) {
        return cx.say(e.to_string());
    }
    if !on {
        return cx.say(t("The document is no longer kept offline."));
    }
    let cache = cx.backend.cache.clone();
    cx.backend.request(
        move |c: Client| async move {
            let path = detail(id);
            let doc = c.get(&path).await?;
            if let Err(e) = cache.put_answer(&path, &doc) {
                eprintln!("{e}");
            }
            fetch(c, cache, doc, None).await
        },
        |app, _| app.say(t("The document stays available offline.")),
    );
}

#[derive(Default)]
pub struct Offline;

impl View for Offline {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        header(ui, cx, t("Available offline"), |_, _| {});
        let cache = cx.backend.cache.clone();
        let ids = cache.offline().unwrap_or_default();
        muted(
            ui,
            tf(
                "Recently opened documents stay readable without a connection. Used: {} of {}.",
                &[&bytes(cache.size()), &bytes(u64::from(cx.config.cache_gb) * 1_000_000_000)],
            ),
        );
        ui.add_space(8.0);
        let docs: Vec<Value> = ids.iter().filter_map(|id| cache.answer(&detail(*id))).collect();
        if docs.is_empty() {
            return hint(ui, t("No documents"));
        }
        page(ui, 1000.0, |ui| {
            for doc in &docs {
                let id = doc.number("id");
                let c = theme::of(ui);
                let pinned = cache.is_pinned(id);
                let mut toggle = false;
                let row = ui.horizontal(|ui| {
                    ui.set_min_height(44.0);
                    let (rect, _) = ui.allocate_exact_size(vec2(36.0, 40.0), Sense::hover());
                    let image = cx.images.thumb(id, doc.text("modified"));
                    images::paint_top(ui, image.as_ref(), rect, 4);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (symbol, text) = if pinned {
                            (icon::PIN_ON, t("No longer keep offline"))
                        } else {
                            (icon::PIN, t("Keep available offline"))
                        };
                        toggle = theme::icon_button(ui, symbol, text).clicked();
                        ui.label(RichText::new(date(doc.text("created"))).color(c.muted));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            if ui.add(egui::Link::new(doc.text("title"))).clicked() {
                                cx.go(Route::Document(id));
                            }
                        });
                    });
                });
                if toggle {
                    pin(cx, doc, !pinned);
                }
                ui.painter().hline(row.response.rect.x_range(), row.response.rect.bottom(), (1.0, c.border));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_new_version_gets_a_new_file() {
        let old = json!({"id": 5, "versions": [{"id": 5, "version_index": null, "checksum": "aa"}]});
        let mut new = old.clone();
        new["versions"].as_array_mut().unwrap().push(json!({"id": 9, "version_index": 1, "checksum": "bb"}));
        assert_eq!(file_name(&old, None), "dokument-5-5-aa");
        assert_eq!(file_name(&new, None), "dokument-5-9-bb");
        assert_eq!(file_name(&new, Some(5)), file_name(&old, None));
    }
}
