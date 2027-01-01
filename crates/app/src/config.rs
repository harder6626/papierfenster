//! Einstellungen (Datei) und Zugangsdaten (macOS-Schlüsselbund).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::t;

const SERVICE: &str = "Papierfenster";

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub server: String,
    /// Leer = nicht angemeldet.
    pub account: String,
    /// Immer dunkel (`true`) oder hell (`false`); leer = wie das System.
    pub dark: Option<bool>,
    /// „de“, „en“ oder leer = wie das System.
    pub language: String,
    /// Höchstgröße der Dateien zum Offline-Lesen in GB.
    pub cache_gb: u32,
    pub inbox: Inbox,
    /// Kürzel der Schnellsuche; leer = aus.
    pub hotkey: String,
    /// Schon einmal ins PDF-Menü des Druckdialogs eingetragen; danach entscheidet nur noch der Nutzer.
    pub in_print_menu: bool,
    pub notify_done: bool,
    pub notify_failed: bool,
    /// Nach dem Schließen des Fensters in der Menüleiste weiterlaufen.
    pub keep_running: bool,
    pub list: ListStyle,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inbox {
    pub on: bool,
    pub folder: PathBuf,
    /// Schon einmal in die Seitenleiste eingetragen; danach entscheidet nur noch der Nutzer.
    pub in_sidebar: bool,
}

/// Aussehen der Dokumentenliste, wenn keine gespeicherte Ansicht offen ist.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListStyle {
    pub mode: String,
    pub fields: Vec<String>,
    pub sort: String,
    pub reverse: bool,
}

impl Default for ListStyle {
    fn default() -> Self {
        Self {
            mode: "smallCards".into(),
            fields: ["title", "created", "tag", "correspondent", "documenttype", "asn", "pagecount"]
                .map(str::to_owned)
                .into(),
            sort: "created".into(),
            reverse: true,
        }
    }
}

impl Default for Inbox {
    fn default() -> Self {
        Self { on: true, folder: home("Paperless Inbox"), in_sidebar: false }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: String::new(),
            account: String::new(),
            dark: None,
            language: String::new(),
            cache_gb: 2,
            inbox: Inbox::default(),
            hotkey: "Control+Alt+KeyP".into(),
            in_print_menu: false,
            notify_done: true,
            notify_failed: true,
            keep_running: true,
            list: ListStyle::default(),
        }
    }
}

/// Ordner im Benutzerordner; beim Testen in einem eigenen Ordner.
pub fn home(sub: &str) -> PathBuf {
    #[cfg(feature = "devtools")]
    if let Some(dir) = std::env::var_os("PAPIERFENSTER_DIR") {
        return PathBuf::from(dir).join(sub);
    }
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(sub)
}

/// Hier liegen Einstellungen, Offline-Dateien und das Tagebuch der Inbox.
pub fn data_dir() -> PathBuf {
    home("Library/Application Support/Papierfenster")
}

pub fn downloads_dir() -> PathBuf {
    home("Downloads")
}

impl Config {
    pub fn load() -> Self {
        let text = std::fs::read(data_dir().join("config.json")).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    pub fn save(&self) {
        let dir = data_dir();
        let result = std::fs::create_dir_all(&dir).and_then(|()| {
            let part = dir.join("config.json.teil");
            std::fs::write(&part, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(part, dir.join("config.json"))
        });
        if let Err(e) = result {
            eprintln!("Einstellungen nicht gespeichert: {e}");
        }
    }

    pub fn logged_in(&self) -> bool {
        !self.account.is_empty()
    }

    /// Wem der Zugang gehört, für Schlüsselbund und Inbox.
    pub fn owner(&self) -> String {
        format!("{} @ {}", self.account, self.server)
    }

    fn entry(&self) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, &self.owner()).map_err(|e| e.to_string())
    }

    /// Kann blockieren (Nachfrage von macOS), daher nie im UI-Thread aufrufen.
    pub fn load_token(&self) -> Result<String, String> {
        #[cfg(feature = "devtools")]
        if let Ok(token) = std::env::var("PAPIERFENSTER_TEST_TOKEN") {
            return Ok(token);
        }
        self.entry()?.get_password().map_err(|e| match e {
            keyring::Error::NoEntry => t("Please log in again: no access found in the keychain.").to_owned(),
            e => e.to_string(),
        })
    }

    pub fn store_token(&self, token: &str) -> Result<(), String> {
        // Tests fassen den echten Schlüsselbund nicht an.
        #[cfg(feature = "devtools")]
        if std::env::var_os("PAPIERFENSTER_TEST_TOKEN").is_some() {
            return Ok(());
        }
        self.entry()?.set_password(token).map_err(|e| e.to_string())
    }

    pub fn delete_token(&self) {
        #[cfg(feature = "devtools")]
        if std::env::var_os("PAPIERFENSTER_TEST_TOKEN").is_some() {
            return;
        }
        if let Ok(entry) = self.entry() {
            let _ = entry.delete_credential();
        }
    }
}
