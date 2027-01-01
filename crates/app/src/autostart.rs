//! „Bei der Anmeldung am Mac öffnen“. macOS merkt sich das selbst, sichtbar unter
//! Systemeinstellungen → Allgemein → Anmeldeobjekte.

use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// Geht nur mit der fertigen App, nicht beim Start über `cargo run`.
pub fn available() -> bool {
    std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
}

pub fn is_on() -> bool {
    // SAFETY: einfache Abfrage ohne Zeiger; die Klasse gibt es seit macOS 13.
    available() && unsafe { SMAppService::mainAppService().status() } == SMAppServiceStatus::Enabled
}

pub fn set(on: bool) -> Result<(), String> {
    // SAFETY: wie oben; Fehler kommen als Result zurück.
    let result = unsafe {
        let app = SMAppService::mainAppService();
        if on { app.registerAndReturnError() } else { app.unregisterAndReturnError() }
    };
    result.map_err(|e| e.localizedDescription().to_string())
}
