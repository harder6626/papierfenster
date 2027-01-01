//! Verwaltungsseiten.

use eframe::egui::Ui;

use crate::shell::Route;
use crate::view::{Cx, View, hint};

struct Empty;

impl View for Empty {
    fn show(&mut self, ui: &mut Ui, _cx: &mut Cx) {
        hint(ui, "…");
    }
}

pub fn build(_route: &Route) -> Box<dyn View> {
    Box::new(Empty)
}

/// Seiten per Name öffnen, nur für Bildschirmfotos.
#[cfg(feature = "devtools")]
pub fn open_by_name(app: &mut crate::App, name: &str) {
    let (name, id) = name.split_once(':').unwrap_or((name, ""));
    let id = id.parse().unwrap_or(0);
    app.go(match name {
        "documents" => Route::Documents(Vec::new()),
        "document" => Route::Document(id),
        "view" => Route::SavedView(id),
        "uploads" => Route::Uploads,
        "offline" => Route::Offline,
        _ => Route::Dashboard,
    });
}
