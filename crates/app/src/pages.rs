//! Welche Ansicht zu welcher Verwaltungsseite gehört.

use crate::shell::Route;
use crate::store::Kind;
use crate::view::View;
use crate::{admin, chat, mail, manage, ocr, people, settings, workflows};

pub fn build(route: &Route) -> Box<dyn View> {
    match route {
        Route::Manage(Kind::SavedView) => Box::new(manage::Views),
        Route::Manage(kind) => Box::new(manage::Manage::new(*kind)),
        Route::Workflows => Box::new(workflows::Workflows),
        Route::Mail => Box::new(mail::Mail),
        Route::OcrTemplates => Box::new(ocr::Templates),
        Route::Trash => Box::new(admin::Trash::default()),
        Route::ShareLinks => Box::new(admin::ShareLinks::default()),
        Route::Users => Box::new(people::People),
        Route::Tasks => Box::new(admin::Tasks::default()),
        Route::Logs => Box::new(admin::Logs::default()),
        Route::Config => Box::new(admin::ServerConfig::default()),
        Route::Status => Box::new(admin::Status),
        Route::Settings => Box::new(settings::Settings::new()),
        Route::Profile => Box::new(people::Profile::default()),
        Route::Chat => Box::new(chat::Chat::default()),
        // Diese Seiten baut `main` selbst.
        Route::Dashboard
        | Route::Documents(_)
        | Route::SavedView(_)
        | Route::Document(_)
        | Route::Uploads
        | Route::Offline => Box::new(crate::dashboard::Dashboard),
    }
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
        "tags" => Route::Manage(Kind::Tag),
        "correspondents" => Route::Manage(Kind::Correspondent),
        "types" => Route::Manage(Kind::DocumentType),
        "paths" => Route::Manage(Kind::StoragePath),
        "fields" => Route::Manage(Kind::CustomField),
        "views" => Route::Manage(Kind::SavedView),
        "workflows" => Route::Workflows,
        "mail" => Route::Mail,
        "ocr" => Route::OcrTemplates,
        "trash" => Route::Trash,
        "links" => Route::ShareLinks,
        "users" => Route::Users,
        "tasks" => Route::Tasks,
        "logs" => Route::Logs,
        "config" => Route::Config,
        "status" => Route::Status,
        "settings" => Route::Settings,
        "profile" => Route::Profile,
        "chat" => Route::Chat,
        _ => Route::Dashboard,
    });
}
