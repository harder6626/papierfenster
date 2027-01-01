//! Verbindung zwischen Oberfläche und Hintergrund-Aufgaben.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock, mpsc};
use std::time::Duration;

use eframe::egui::Context;
use paperless_api::{Client, Error, Login};
use papierfenster_cache::Cache;
use tokio::runtime::Runtime;
use tokio::sync::Notify;
use tokio::task::AbortHandle;

use crate::App;
use crate::config::{self, Config};
use crate::i18n::{t, tf};
use crate::session::Session;

const CHECK: Duration = Duration::from_secs(60);
const CHECK_OFFLINE: Duration = Duration::from_secs(10);

/// Etwas, das im Haupt-Thread mit der App passieren soll.
pub type Run = Box<dyn FnOnce(&mut App) + Send>;

pub struct Backend {
    pub cache: Arc<Cache>,
    pub ctx: Context,
    rt: Runtime,
    client: RwLock<Option<Client>>,
    tx: mpsc::Sender<Run>,
    /// Zählt bei jeder An- und Abmeldung hoch; alte Ergebnisse werden verworfen.
    epoch: AtomicU64,
    online: AtomicBool,
    check_now: Notify,
}

/// Fehler in der Sprache des Nutzers.
pub fn explain(e: &Error) -> String {
    match e {
        Error::Redirect(to) => tf("The server redirects to {}. Please enter that address.", &[to]),
        Error::File(e) => tf("File: {}", &[e]),
        Error::Server { message, .. } => message.clone(),
        Error::BadUrl => t("The server address is invalid.").into(),
        Error::Unauthorized => t("Login rejected or expired.").into(),
        Error::Forbidden => t("You do not have permission for this.").into(),
        Error::Version => t("This Paperless-ngx version is not supported. Version 3 is required.").into(),
        Error::Network(_) => t("No connection to the server.").into(),
        Error::Decode => t("Unexpected answer from the server.").into(),
    }
}

impl Backend {
    pub fn new(ctx: Context, cache: Arc<Cache>) -> (Arc<Self>, mpsc::Receiver<Run>) {
        let (tx, rx) = mpsc::channel();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()
            .expect("Hintergrund-Threads starten");
        let backend = Self {
            cache,
            ctx,
            rt,
            client: RwLock::default(),
            tx,
            epoch: AtomicU64::new(0),
            online: AtomicBool::new(true),
            check_now: Notify::new(),
        };
        (Arc::new(backend), rx)
    }

    pub fn run(&self, f: impl FnOnce(&mut App) + Send + 'static) {
        let _ = self.tx.send(Box::new(f));
        self.ctx.request_repaint();
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    pub fn run_for(&self, epoch: u64, f: impl FnOnce(&mut App) + Send + 'static) {
        if self.epoch() == epoch {
            self.run(f);
        }
    }

    pub fn spawn(&self, f: impl Future<Output = ()> + Send + 'static) -> AbortHandle {
        self.rt.spawn(f).abort_handle()
    }

    pub fn client(&self) -> Option<Client> {
        self.client.read().unwrap().clone()
    }

    pub fn is_online(&self) -> bool {
        self.online.load(Ordering::Relaxed)
    }

    pub fn check_soon(&self) {
        self.check_now.notify_one();
    }

    /// Merkt sich, ob der Server erreichbar ist.
    fn note<T>(&self, result: &Result<T, Error>) {
        match result {
            Err(Error::Network(_)) => {
                if self.online.swap(false, Ordering::Relaxed) {
                    self.check_soon();
                    self.ctx.request_repaint();
                }
            }
            _ => {
                if !self.online.swap(true, Ordering::Relaxed) {
                    self.run(|app| app.store.refresh(""));
                }
            }
        }
    }

    /// Holt etwas vom Server; `then` bekommt auch Fehler.
    pub fn fetch<T: Send + 'static, F: Future<Output = Result<T, Error>> + Send>(
        self: &Arc<Self>,
        call: impl FnOnce(Client) -> F + Send + 'static,
        then: impl FnOnce(&mut App, Result<T, Error>) + Send + 'static,
    ) {
        let Some(client) = self.client() else { return };
        let (this, epoch) = (self.clone(), self.epoch());
        self.spawn(async move {
            let result = call(client).await;
            if this.epoch() != epoch {
                return;
            }
            this.note(&result);
            if matches!(result, Err(Error::Unauthorized)) {
                this.run_for(epoch, |app| app.logged_out(t("Login expired. Please log in again.").into()));
            }
            this.run_for(epoch, move |app| then(app, result));
        });
    }

    /// Holt etwas vom Server und meldet Fehler als Hinweis.
    pub fn request<T: Send + 'static, F: Future<Output = Result<T, Error>> + Send>(
        self: &Arc<Self>,
        call: impl FnOnce(Client) -> F + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        self.fetch(call, move |app, result| match result {
            Ok(value) => then(app, value),
            Err(e) => app.say(explain(&e)),
        });
    }

    /// Beim Start: Token aus dem Schlüsselbund holen, ohne das Fenster aufzuhalten.
    pub fn restore(self: &Arc<Self>, config: Config) {
        let this = self.clone();
        self.rt.spawn_blocking(move || {
            let client = config
                .load_token()
                .and_then(|token| Client::new(&config.server, Some(&token)).map_err(|e| explain(&e)));
            match client {
                Ok(client) => this.run(move |app| app.ready(client, None)),
                Err(e) => this.run(move |app| app.logged_out(e)),
            }
        });
    }

    /// Meldet an: mit Passwort (und Code) oder mit einem fertigen Token.
    pub fn login(self: &Arc<Self>, mut config: Config, secret: String, code: Option<String>, is_token: bool) {
        let this = self.clone();
        self.spawn(async move {
            let result: Result<Option<_>, String> = async {
                let client = Client::new(&config.server, None).map_err(|e| explain(&e))?;
                let token = if is_token {
                    secret.trim().to_owned()
                } else {
                    let login = client.login(config.account.trim(), &secret, code.as_deref()).await;
                    match login.map_err(|e| explain(&e))? {
                        Login::Token(token) => token,
                        Login::NeedsCode => return Ok(None),
                        Login::Rejected if code.is_some() => {
                            return Err(t("The code is wrong or expired.").into());
                        }
                        Login::Rejected => return Err(t("User name or password is wrong.").into()),
                    }
                };
                let client = client.with_token(&token).map_err(|e| explain(&e))?;
                let (value, version) = client.ui_settings().await.map_err(|e| match e {
                    Error::Unauthorized => t("The API token is invalid.").to_owned(),
                    e => explain(&e),
                })?;
                let session = Session::new(&value, version);
                config.account = session.user["username"].as_str().unwrap_or_default().to_owned();
                let stored = config.clone();
                tokio::task::spawn_blocking(move || stored.store_token(&token))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| tf("Keychain: {}", &[&e]))?;
                Ok(Some((client, config, session)))
            }
            .await;
            this.run(move |app| match result {
                Ok(Some((client, config, session))) => {
                    if config.owner() != app.config.owner() {
                        // Dokumente eines anderen Kontos dürfen nicht auftauchen.
                        app.forget_everything();
                    }
                    app.config.server = config.server;
                    app.config.account = config.account;
                    app.config.save();
                    app.ready(client, Some(session));
                }
                Ok(None) => app.login_answer(None),
                Err(text) => app.login_answer(Some(text)),
            });
        });
    }

    /// Verbindung steht: Benutzer laden und den Server regelmäßig prüfen.
    pub fn activate(self: &Arc<Self>, client: Client) {
        *self.client.write().unwrap() = Some(client.clone());
        let epoch = self.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        let this = self.clone();
        self.spawn(async move {
            while this.epoch() == epoch {
                let result = client.ui_settings().await;
                if this.epoch() != epoch {
                    return;
                }
                this.note(&result);
                match result {
                    Ok((value, version)) => {
                        this.run_for(epoch, move |app| app.session = Arc::new(Session::new(&value, version)));
                    }
                    Err(Error::Unauthorized) => {
                        let text = t("Login expired. Please log in again.").to_owned();
                        return this.run_for(epoch, move |app| app.logged_out(text));
                    }
                    Err(e @ Error::Version) => this.run_for(epoch, move |app| app.say(explain(&e))),
                    Err(e) => eprintln!("{e}"),
                }
                let pause = if this.is_online() { CHECK } else { CHECK_OFFLINE };
                let _ = tokio::time::timeout(pause, this.check_now.notified()).await;
            }
        });
    }

    pub fn disconnect(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        *self.client.write().unwrap() = None;
        self.online.store(true, Ordering::Relaxed);
        self.check_soon();
    }

    /// Räumt alte Offline-Dateien regelmäßig weg.
    pub fn start_maintenance(self: &Arc<Self>) {
        let cache = self.cache.clone();
        self.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(60)).await;
                let cache = cache.clone();
                if let Ok(Err(e)) = tokio::task::spawn_blocking(move || cache.maintain()).await {
                    eprintln!("{e}");
                }
            }
        });
    }

    /// Speichert eine Server-Antwort im Ordner „Downloads“ und bietet an, sie zu zeigen.
    pub fn download(
        self: &Arc<Self>,
        method: &'static str,
        path: String,
        body: Option<serde_json::Value>,
        name: &str,
    ) {
        let to = free_name(&config::downloads_dir(), &clean_name(name));
        self.request(
            move |c: Client| async move {
                c.save(method, &path, body.as_ref(), &to).await?;
                Ok(to)
            },
            |app, path| app.saved(path),
        );
    }
}

/// Macht aus einem Titel einen Dateinamen.
pub fn clean_name(name: &str) -> String {
    let name: String =
        name.chars().map(|c| if matches!(c, '/' | ':' | '\\') || c.is_control() { '-' } else { c }).collect();
    let name: String = name.trim().trim_start_matches('.').chars().take(200).collect();
    if name.is_empty() { "Dokument".into() } else { name }
}

/// Hängt eine Nummer an, statt eine vorhandene Datei zu überschreiben.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    let mut path = dir.join(name);
    for n in 2.. {
        if !path.exists() {
            break;
        }
        path = dir.join(format!("{stem} {n}{ext}"));
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(free_name(dir.path(), "a.pdf"), dir.path().join("a.pdf"));
        std::fs::write(dir.path().join("a.pdf"), b"").unwrap();
        assert_eq!(free_name(dir.path(), "a.pdf"), dir.path().join("a 2.pdf"));
        assert_eq!(clean_name("../Rechnung 1/2.pdf"), "-Rechnung 1-2.pdf");
    }
}
