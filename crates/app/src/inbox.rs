//! Hochladen: überwachter Inbox-Ordner und von Hand gewählte Dateien. Läuft ohne Fenster weiter.
//!
//! Eine Inbox-Datei wird erst verschoben, wenn der Server sie sicher gespeichert hat. Jeder Schritt steht
//! im Tagebuch ([`papierfenster_cache::Step`]), damit nach einem Neustart nichts doppelt ankommt.

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use notify::Watcher;
use paperless_api::{Client, Error, Upload};
use papierfenster_cache::{Cache, Step};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use crate::backend::{explain, free_name};
use crate::i18n::{is_german, t};
use crate::store::Json;

const PARALLEL: usize = 3;
/// So lange muss eine Datei unverändert sein.
const SETTLE: Duration = Duration::from_millis(1500);
/// Unvollständig wirkende PDFs bekommen mehr Zeit, z. B. von langsamen Scannern.
const SETTLE_BROKEN: Duration = Duration::from_secs(30);
/// Auch ohne Meldung vom System gelegentlich nachsehen.
const LOOK: Duration = Duration::from_secs(20);
const AGAIN: Duration = Duration::from_secs(20);
/// Namen des Ordners für Fertiges; beide Sprachen sind immer reserviert.
const DONE: [&str; 2] = ["Erledigt", "Done"];
/// Halb geladene Dateien von Browsern und anderen Programmen.
const UNFINISHED: [&str; 7] = ["download", "crdownload", "part", "partial", "tmp", "teil", "icloud"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Waiting,
    Sending,
    /// Angekommen, der Server liest den Text aus.
    Processing,
    Done(Option<u64>),
    /// War schon auf dem Server.
    Known(Option<u64>),
    Failed(String),
}

impl State {
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Waiting | Self::Sending | Self::Processing)
    }

    pub fn document(&self) -> Option<u64> {
        match self {
            Self::Done(id) | Self::Known(id) => *id,
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct Item {
    pub id: u64,
    pub path: PathBuf,
    pub size: u64,
    pub sent: Arc<AtomicU64>,
    pub state: State,
    /// Aus einem überwachten Ordner, mit Merkmal für das Tagebuch.
    inbox: Option<(Watched, String)>,
    /// Nach Netzproblemen erst später wieder versuchen.
    not_before: Option<Instant>,
}

impl Item {
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    pub fn is_inbox(&self) -> bool {
        self.inbox.is_some()
    }
}

/// Was nach außen gemeldet wird, wenn gerade nichts mehr läuft.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub done: Vec<(String, Option<u64>)>,
    pub failed: Vec<(String, String)>,
}

type OnReport = Box<dyn Fn(Report) + Send + Sync>;
type OnChange = Box<dyn Fn() + Send + Sync>;

pub struct Engine {
    cache: Arc<Cache>,
    items: Mutex<Vec<Item>>,
    report: Mutex<Report>,
    paused: AtomicBool,
    workers: AtomicUsize,
    next_id: AtomicU64,
    wake: Notify,
    /// Wechselt mit Anmeldung und Ordner; alte Aufgaben hören dann auf.
    run: AtomicU64,
    on_report: OnReport,
    on_change: OnChange,
}

/// Wohin und für wen hochgeladen wird.
#[derive(Clone)]
pub struct Target {
    pub client: Client,
    /// Konto und Server; das Tagebuch gilt nur dafür.
    pub account: String,
}

impl Engine {
    pub fn new(cache: Arc<Cache>, on_report: OnReport, on_change: OnChange) -> Arc<Self> {
        Arc::new(Self {
            cache,
            items: Mutex::default(),
            report: Mutex::default(),
            paused: AtomicBool::new(false),
            workers: AtomicUsize::new(0),
            next_id: AtomicU64::new(1),
            wake: Notify::new(),
            run: AtomicU64::new(0),
            on_report,
            on_change,
        })
    }

    pub fn items(&self) -> Vec<Item> {
        self.items.lock().unwrap().clone()
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn pause(&self, on: bool) {
        self.paused.store(on, Ordering::Relaxed);
        self.wake.notify_one();
        (self.on_change)();
    }

    /// Hört auf und vergisst die Liste. Dateien bleiben, wo sie sind.
    pub fn stop(&self) {
        self.run.fetch_add(1, Ordering::SeqCst);
        self.items.lock().unwrap().clear();
        *self.report.lock().unwrap() = Report::default();
        self.wake.notify_one();
        (self.on_change)();
    }

    /// Entfernt Fertiges und Wartendes aus der Anzeige.
    pub fn tidy(&self) {
        self.items.lock().unwrap().retain(|i| matches!(i.state, State::Sending | State::Processing));
        (self.on_change)();
    }

    /// Versucht Fehlgeschlagenes noch einmal.
    pub fn retry(&self, target: &Target, only: Option<u64>) {
        for item in self.items.lock().unwrap().iter_mut() {
            if matches!(item.state, State::Failed(_)) && only.is_none_or(|id| id == item.id) {
                if let Some((_, mark)) = &item.inbox {
                    let _ = self.cache.clear_step(&target.account, mark);
                }
                item.state = State::Waiting;
                item.not_before = None;
            }
        }
        self.wake.notify_one();
    }

    /// Von Hand gewählte Dateien und Ordner. Die Originale bleiben, wo sie sind.
    pub fn add(&self, paths: Vec<PathBuf>) -> usize {
        let files = collect(paths, None);
        let mut items = self.items.lock().unwrap();
        let mut new = 0;
        for (path, size) in files {
            if !items.iter().any(|i| i.path == path && i.state.is_open()) {
                items.push(self.item(path, size, None));
                new += 1;
            }
        }
        drop(items);
        self.wake.notify_one();
        (self.on_change)();
        new
    }

    fn item(&self, path: PathBuf, size: u64, inbox: Option<(Watched, String)>) -> Item {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        Item { id, path, size, sent: Arc::default(), state: State::Waiting, inbox, not_before: None }
    }

    /// Läuft, bis [`Self::stop`] oder ein neuer Aufruf kommt. `folders` = Inbox und Gedrucktes.
    pub async fn work(self: Arc<Self>, target: Target, folders: Vec<Watched>) {
        let run = self.run.fetch_add(1, Ordering::SeqCst) + 1;
        self.wake.notify_one();
        let this = self.clone();
        // Hält die Beobachtung am Leben, solange diese Aufgabe läuft.
        let _watcher = (!folders.is_empty()).then(|| {
            let mut watcher = notify::recommended_watcher(move |_| this.wake.notify_one())
                .map_err(|e| eprintln!("Inbox: {e}"))
                .ok()?;
            for w in &folders {
                if let Err(e) = watcher.watch(&w.folder, notify::RecursiveMode::Recursive) {
                    eprintln!("Inbox: {e}");
                }
            }
            Some(watcher)
        });
        let mut seen: HashMap<String, Instant> = HashMap::new();
        while self.run.load(Ordering::SeqCst) == run {
            let soon = self.look(&folders, &target.account, &mut seen).await;
            self.start(&target, run);
            let pause = if soon { SETTLE } else { LOOK };
            let _ = tokio::time::timeout(pause, self.wake.notified()).await;
            // Viele Meldungen auf einmal zusammenfassen.
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Sieht die Ordner durch. `true` = bald wieder nachsehen, weil noch etwas kopiert wird.
    async fn look(&self, folders: &[Watched], account: &str, seen: &mut HashMap<String, Instant>) -> bool {
        let roots = folders.to_vec();
        let all = move || -> Vec<(Watched, PathBuf, u64)> {
            let files = |w: Watched| {
                let files = collect(vec![w.folder.clone()], Some(&w.folder));
                files.into_iter().map(move |(path, size)| (w.clone(), path, size))
            };
            roots.into_iter().flat_map(files).collect()
        };
        let Ok(files) = tokio::task::spawn_blocking(all).await else { return false };
        let now = Instant::now();
        let mut soon = false;
        let marks: HashSet<String> = files.iter().map(|(_, p, size)| mark(p, *size)).collect();
        seen.retain(|m, _| marks.contains(m));
        let mut changed = false;
        for (watched, path, size) in files {
            let mark = mark(&path, size);
            let since = *seen.entry(mark.clone()).or_insert(now);
            let known = self.items.lock().unwrap().iter().any(|i| {
                i.path == path && (i.state.is_open() || i.inbox.as_ref().is_some_and(|(_, m)| *m == mark))
            });
            if known {
                continue;
            }
            let need = if looks_complete(&path) { SETTLE } else { SETTLE_BROKEN };
            if since.elapsed() < need {
                soon = true;
                continue;
            }
            let mut item = self.item(path.clone(), size, Some((watched, mark.clone())));
            if let Some(Step::Failed { reason }) = self.cache.step(account, &mark) {
                item.state = State::Failed(reason);
            }
            let mut items = self.items.lock().unwrap();
            // Eine geänderte Datei ersetzt ihren alten Eintrag.
            items.retain(|i| i.path != path || i.state.is_open());
            items.push(item);
            changed = true;
        }
        // Von Hand entfernte Dateien nicht weiter als Fehler zeigen.
        self.items.lock().unwrap().retain(|i| {
            !(i.inbox.is_some() && matches!(i.state, State::Failed(_) | State::Waiting) && !i.path.exists())
        });
        if changed {
            (self.on_change)();
        }
        soon
    }

    fn start(self: &Arc<Self>, target: &Target, run: u64) {
        while !self.is_paused() && self.has_work() && self.workers.load(Ordering::SeqCst) < PARALLEL {
            self.workers.fetch_add(1, Ordering::SeqCst);
            let (this, target) = (self.clone(), target.clone());
            tokio::spawn(async move {
                while this.run.load(Ordering::SeqCst) == run
                    && let Some(item) = this.next()
                {
                    let result = this.one(&target, &item, run).await;
                    if this.run.load(Ordering::SeqCst) != run {
                        break;
                    }
                    this.finish(&item, result);
                }
                this.workers.fetch_sub(1, Ordering::SeqCst);
                this.wake.notify_one();
            });
            // Erst den nächsten Helfer starten, wenn mehr als eine Datei wartet.
            if self.items.lock().unwrap().iter().filter(|i| i.state == State::Waiting).count() <= 1 {
                break;
            }
        }
    }

    fn has_work(&self) -> bool {
        self.items.lock().unwrap().iter().any(ready)
    }

    fn next(&self) -> Option<Item> {
        if self.is_paused() {
            return None;
        }
        let mut items = self.items.lock().unwrap();
        let item = items.iter_mut().find(|i| ready(i))?;
        item.state = State::Sending;
        item.sent.store(0, Ordering::Relaxed);
        Some(item.clone())
    }

    fn set(&self, id: u64, state: State) {
        if let Some(item) = self.items.lock().unwrap().iter_mut().find(|i| i.id == id) {
            item.state = state;
        }
        (self.on_change)();
    }

    fn finish(&self, item: &Item, result: Result<State, Trouble>) {
        let mut items = self.items.lock().unwrap();
        let Some(entry) = items.iter_mut().find(|i| i.id == item.id) else { return };
        let mut report = self.report.lock().unwrap();
        match result {
            Ok(state) => {
                report.done.push((item.name(), state.document()));
                entry.state = state;
            }
            // Unbekannte Aufgabe: von vorn, die Prüfsumme verhindert Doppeltes.
            Err(trouble @ (Trouble::Later(_) | Trouble::Lost)) => {
                if let Trouble::Later(reason) = &trouble {
                    eprintln!("{}: {reason}", item.name());
                }
                eprintln!("{}: {trouble:?}", item.name());
                entry.state = State::Waiting;
                entry.not_before = Some(Instant::now() + AGAIN);
            }
            Err(Trouble::Gone) => {
                let id = item.id;
                items.retain(|i| i.id != id);
            }
            Err(Trouble::Failed(reason)) => {
                report.failed.push((item.name(), reason.clone()));
                entry.state = State::Failed(reason);
            }
        }
        let idle = !items.iter().any(|i| i.state.is_open() && i.not_before.is_none());
        let report = if idle { std::mem::take(&mut *report) } else { Report::default() };
        drop(items);
        if report != Report::default() {
            (self.on_report)(report);
        }
        (self.on_change)();
    }

    async fn one(&self, target: &Target, item: &Item, run: u64) -> Result<State, Trouble> {
        let Some((watched, mark)) = &item.inbox else {
            let (task, known) = self.send(target, item, &[]).await?;
            return match task {
                Some(task) => self.wait(target, &task, run).await,
                None => Ok(State::Known(known)),
            };
        };
        let note = |step: &Step| {
            self.cache.set_step(&target.account, mark, step).map_err(|e| Trouble::Later(e.to_string()))
        };
        let state = match self.cache.step(&target.account, mark) {
            Some(Step::Stored { document }) => Ok(State::Done(document)),
            Some(Step::Sent { task }) => {
                self.set(item.id, State::Processing);
                self.wait(target, &task, run).await
            }
            Some(Step::Failed { .. }) | None => {
                let tags = self.tags(target, &watched.folder, &item.path).await?;
                match self.send(target, item, &tags).await? {
                    (Some(task), _) => {
                        note(&Step::Sent { task: task.clone() })?;
                        self.set(item.id, State::Processing);
                        self.wait(target, &task, run).await
                    }
                    (None, known) => Ok(State::Known(known)),
                }
            }
        };
        match state {
            Ok(state) => {
                note(&Step::Stored { document: state.document() })?;
                let (watched, path, mark) = (watched.clone(), item.path.clone(), mark.clone());
                tokio::task::spawn_blocking(move || put_away(&watched, &path, &mark))
                    .await
                    .map_err(|e| Trouble::Later(e.to_string()))?
                    .map_err(|e| Trouble::Later(e.to_string()))?;
                Ok(state)
            }
            Err(Trouble::Failed(reason)) => {
                note(&Step::Failed { reason: reason.clone() })?;
                Err(Trouble::Failed(reason))
            }
            Err(Trouble::Lost) => {
                // Der Server kennt die Aufgabe nicht mehr: von vorn, die Prüfsumme verhindert Doppeltes.
                let _ = self.cache.clear_step(&target.account, mark);
                Err(Trouble::Later("Aufgabe unbekannt".into()))
            }
            Err(other) => Err(other),
        }
    }

    /// Lädt hoch, falls der Server die Datei noch nicht hat. Ergebnis: Aufgabe oder vorhandenes Dokument.
    async fn send(
        &self,
        target: &Target,
        item: &Item,
        tags: &[u64],
    ) -> Result<(Option<String>, Option<u64>), Trouble> {
        let path = item.path.clone();
        let sum = tokio::task::spawn_blocking(move || checksum(&path))
            .await
            .map_err(|e| Trouble::Later(e.to_string()))?
            .map_err(|e| Trouble::file(&e))?;
        if let Some(id) = target.client.find_checksum(&sum).await? {
            return Ok((None, Some(id)));
        }
        let sent = item.sent.clone();
        let about = Upload { title: None, tags: tags.to_vec() };
        let task = target.client.upload(&item.path, &about, move |n| {
            sent.fetch_add(n, Ordering::Relaxed);
        });
        let task = task.await?;
        self.set(item.id, State::Processing);
        Ok((Some(task), None))
    }

    /// Wartet, bis der Server das Dokument verarbeitet hat.
    async fn wait(&self, target: &Target, task: &str, run: u64) -> Result<State, Trouble> {
        let began = Instant::now();
        let mut unknown = 0;
        while self.run.load(Ordering::SeqCst) == run {
            match target.client.task(task).await? {
                Some(task) => {
                    if let Some(result) = outcome(&task) {
                        return result;
                    }
                }
                None => unknown += 1,
            }
            if unknown > 20 {
                return Err(Trouble::Lost);
            }
            let pause = if began.elapsed() < Duration::from_secs(20) { 1 } else { 4 };
            tokio::time::sleep(Duration::from_secs(pause)).await;
        }
        Err(Trouble::Later("angehalten".into()))
    }

    /// Unterordner der Inbox werden zu Tags; fehlende legt die App an.
    async fn tags(&self, target: &Target, folder: &Path, file: &Path) -> Result<Vec<u64>, Trouble> {
        let mut ids = Vec::new();
        let inside = file.parent().and_then(|p| p.strip_prefix(folder).ok());
        for part in inside.into_iter().flat_map(Path::components) {
            // macOS zerlegt Umlaute in Dateinamen, der Server erwartet sie zusammengesetzt.
            let name = compose(&part.as_os_str().to_string_lossy());
            let path = paperless_api::with_query("tags/", &[("name__iexact", &name)]);
            let found = target.client.get(&path).await?;
            let id = match found["results"][0]["id"].as_u64() {
                Some(id) => id,
                None => {
                    let body =
                        json!({ "name": name, "matching_algorithm": 6, "match": "", "is_insensitive": true });
                    target.client.call("POST", "tags/", Some(&body)).await?.number("id")
                }
            };
            ids.push(id);
        }
        Ok(ids)
    }
}

/// Ein überwachter Ordner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    pub folder: PathBuf,
    /// Gedrucktes: nach dem Hochladen löschen statt nach „Erledigt“ verschieben.
    pub printed: bool,
}

/// Warum eine Datei gerade nicht fertig wurde.
#[derive(Debug)]
enum Trouble {
    /// Vorübergehend, von selbst noch einmal versuchen.
    Later(String),
    Failed(String),
    /// Die Datei ist nicht mehr da.
    Gone,
    /// Der Server kennt die Aufgabe nicht.
    Lost,
}

impl Trouble {
    fn file(e: &std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::NotFound { Self::Gone } else { Self::Failed(e.to_string()) }
    }
}

impl From<Error> for Trouble {
    fn from(e: Error) -> Self {
        match &e {
            Error::File(io) => Self::file(io),
            // Nach dem Anmelden geht es von selbst weiter.
            Error::Unauthorized => Self::Later(explain(&e)),
            e if e.is_temporary() => Self::Later(explain(e)),
            e => Self::Failed(explain(e)),
        }
    }
}

fn ready(item: &Item) -> bool {
    item.state == State::Waiting && item.not_before.is_none_or(|t| t <= Instant::now())
}

/// Ergebnis einer Aufgabe; `None` = läuft noch.
fn outcome(task: &Value) -> Option<Result<State, Trouble>> {
    let result = &task["result_data"];
    let document = result["document_id"].as_u64().or_else(|| task["related_document_ids"][0].as_u64());
    match task.text("status").to_lowercase().as_str() {
        "success" => Some(Ok(State::Done(document))),
        // Liegt das vorhandene im Papierkorb, wäre „Erledigt“ falsch.
        "failure" if result["duplicate_of"].is_u64() && result.flag("duplicate_in_trash") => {
            Some(Err(Trouble::Failed(t("Already on the server, but in the trash.").into())))
        }
        "failure" if result["duplicate_of"].is_u64() => {
            Some(Ok(State::Known(result["duplicate_of"].as_u64())))
        }
        "failure" | "revoked" => {
            let reason = [result.text("error_message"), result.text("reason")];
            let reason = reason.into_iter().find(|r| !r.is_empty());
            let reason = reason.unwrap_or(t("The server could not process the file."));
            Some(Err(Trouble::Failed(reason.to_owned())))
        }
        _ => None,
    }
}

/// Name des Ordners für Fertiges: ein vorhandener, sonst in der Sprache des Nutzers.
fn done_folder(inbox: &Path) -> PathBuf {
    let existing = DONE.iter().map(|n| inbox.join(n)).find(|p| p.is_dir());
    existing.unwrap_or_else(|| inbox.join(if is_german() { DONE[0] } else { DONE[1] }))
}

/// Räumt eine fertige Datei weg, ohne je etwas zu überschreiben.
fn put_away(watched: &Watched, file: &Path, mark_before: &str) -> std::io::Result<()> {
    let Ok(meta) = std::fs::symlink_metadata(file) else { return Ok(()) };
    if mark(file, meta.len()) != mark_before {
        // Inzwischen geändert: gilt als neue Datei und bleibt liegen.
        return Ok(());
    }
    if watched.printed {
        return std::fs::remove_file(file);
    }
    let folder = done_folder(&watched.folder);
    std::fs::create_dir_all(&folder)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    move_new(file, &folder, &name)
}

/// Verschiebt in einen Ordner und nimmt einen freien Namen, falls es ihn schon gibt.
pub fn move_new(file: &Path, folder: &Path, name: &str) -> std::io::Result<()> {
    for _ in 0..100 {
        match rename_new(file, &free_name(folder, name)) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            other => return other,
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Umbenennen, das fehlschlägt, wenn es das Ziel schon gibt.
fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    let (from, to) = (CString::new(from.as_os_str().as_bytes())?, CString::new(to.as_os_str().as_bytes())?);
    // SAFETY: beide Zeiger sind gültige, mit Null beendete Texte.
    match unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// Erkennt eine Datei wieder; nach einer Änderung gilt sie als neu.
fn mark(path: &Path, size: u64) -> String {
    let time = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let time = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    format!("{}|{size}|{time}", path.display())
}

/// Ein fertiges PDF endet mit `%%EOF`. Andere Formate lassen sich so nicht prüfen.
fn looks_complete(path: &Path) -> bool {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        return true;
    }
    let tail = || -> std::io::Result<Vec<u8>> {
        let mut file = std::fs::File::open(path)?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(size.saturating_sub(2048)))?;
        let mut tail = Vec::new();
        file.read_to_end(&mut tail)?;
        Ok(tail)
    };
    tail().is_ok_and(|t| t.windows(5).any(|w| w == b"%%EOF"))
}

fn checksum(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut sha = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        match file.read(&mut buf)? {
            0 => break,
            n => sha.update(&buf[..n]),
        }
    }
    Ok(sha.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn compose(name: &str) -> String {
    objc2_foundation::NSString::from_str(name).precomposedStringWithCanonicalMapping().to_string()
}

/// Alle Dateien mit Größe, auch aus Unterordnern. In der Inbox ohne den Ordner für Fertiges.
fn collect(mut paths: Vec<PathBuf>, inbox: Option<&Path>) -> Vec<(PathBuf, u64)> {
    let mut files = Vec::new();
    let chosen: HashSet<PathBuf> = paths.iter().cloned().collect();
    while let Some(path) = paths.pop() {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Verknüpfungen nicht folgen, sonst drohen Endlosschleifen.
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if !chosen.contains(&path) && (name.starts_with('.') || name == "Icon\r") {
            continue;
        }
        if meta.is_dir() {
            let reserved = inbox.is_some_and(|i| path.parent() == Some(i))
                && DONE.iter().any(|d| d.eq_ignore_ascii_case(&name));
            if !reserved {
                let inside = std::fs::read_dir(&path).into_iter().flatten().flatten();
                paths.extend(inside.map(|e| e.path()));
            }
        } else if meta.is_file() && meta.len() > 0 {
            let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            // Der Finder gibt Dateien, die er noch kopiert, als Erstellungsdatum den 24.01.1984.
            let copying = meta.created().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            let copying = copying.is_some_and(|d| (443_664_000..443_923_200).contains(&d.as_secs()));
            if !(UNFINISHED.contains(&ext.as_str()) || inbox.is_some() && copying) {
                files.push((path, meta.len()));
            }
        }
    }
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use papierfenster_mock::Mock;
    use std::sync::Mutex as StdMutex;

    const PDF: &[u8] = b"%PDF-1.4 Inhalt %%EOF";

    struct World {
        dir: tempfile::TempDir,
        mock: Mock,
        engine: Arc<Engine>,
        reports: Arc<StdMutex<Vec<Report>>>,
    }

    impl World {
        async fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir(dir.path().join("inbox")).unwrap();
            std::fs::create_dir(dir.path().join("gedruckt")).unwrap();
            let mock = Mock::start().await;
            let (engine, reports) = Self::engine(dir.path());
            Self { dir, mock, engine, reports }
        }

        fn engine(dir: &Path) -> (Arc<Engine>, Arc<StdMutex<Vec<Report>>>) {
            let cache = Arc::new(Cache::open(&dir.join("daten")).unwrap());
            let reports: Arc<StdMutex<Vec<Report>>> = Arc::default();
            let r = reports.clone();
            (Engine::new(cache, Box::new(move |x| r.lock().unwrap().push(x)), Box::new(|| ())), reports)
        }

        fn run(&self) {
            let client = Client::new(&self.mock.url, Some("geheim")).unwrap();
            let target = Target { client, account: "ich".into() };
            tokio::spawn(self.engine.clone().work(
                target,
                vec![
                    Watched { folder: self.inbox(""), printed: false },
                    Watched { folder: self.inbox("").with_file_name("gedruckt"), printed: true },
                ],
            ));
        }

        /// Wie ein Neustart der App: neuer Zustand, gleiches Tagebuch.
        fn restart(&mut self) {
            self.engine.stop();
            (self.engine, self.reports) = Self::engine(self.dir.path());
            self.run();
        }

        fn inbox(&self, sub: &str) -> PathBuf {
            let root = self.dir.path().canonicalize().unwrap().join("inbox");
            if sub.is_empty() { root } else { root.join(sub) }
        }

        fn put(&self, sub: &str, data: &[u8]) {
            let path = self.inbox(sub);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, data).unwrap();
        }

        async fn until(&self, what: &str, ok: impl Fn(&Self) -> bool) {
            for _ in 0..300 {
                if ok(self) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            panic!(
                "Zeit abgelaufen: {what}; {:?}",
                self.engine.items().iter().map(|i| &i.state).collect::<Vec<_>>()
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn moves_only_after_the_server_has_it() {
        let w = World::new().await;
        w.mock.hold_tasks(true);
        w.run();
        w.put("a.pdf", PDF);
        w.until("Verarbeitung", |w| w.engine.items().iter().any(|i| i.state == State::Processing)).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(w.inbox("a.pdf").exists(), "noch nicht bestätigt, also noch da");
        w.mock.hold_tasks(false);
        w.until("verschoben", |w| w.inbox("Done/a.pdf").exists()).await;
        assert!(!w.inbox("a.pdf").exists());
        w.until("Meldung", |w| !w.reports.lock().unwrap().is_empty()).await;
        assert_eq!(w.reports.lock().unwrap()[0].done.len(), 1);
        assert_eq!(w.mock.uploads().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn printed_files_survive_until_the_server_has_them() {
        let mut w = World::new().await;
        w.mock.hold_tasks(true);
        w.put("../gedruckt/Brief.pdf", PDF);
        w.run();
        let processing = |w: &World| w.engine.items().iter().any(|i| i.state == State::Processing);
        w.until("Verarbeitung", processing).await;
        w.restart();
        w.until("Verarbeitung nach Neustart", processing).await;
        assert!(w.inbox("../gedruckt/Brief.pdf").exists(), "noch nicht bestätigt, also noch da");
        w.mock.hold_tasks(false);
        w.until("gelöscht", |w| !w.inbox("../gedruckt/Brief.pdf").exists()).await;
        assert_eq!(w.mock.uploads().len(), 1);
        assert!(w.mock.uploads()[0].tags.is_empty());
        assert!(!w.inbox("Done").exists() && !w.inbox("../gedruckt/Done").exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn same_name_never_overwrites_and_folders_become_tags() {
        let w = World::new().await;
        w.put("Done/a.pdf", b"alt");
        w.put("Rechnung/Strom/a.pdf", PDF);
        w.run();
        w.until("verschoben", |w| w.inbox("Done/a 2.pdf").exists()).await;
        assert_eq!(std::fs::read(w.inbox("Done/a.pdf")).unwrap(), b"alt");
        let uploads = w.mock.uploads();
        assert_eq!(uploads.len(), 1, "der Ordner für Fertiges wird nie hochgeladen");
        assert_eq!(uploads[0].tags, [w.mock.tag("Rechnung").unwrap(), w.mock.tag("Strom").unwrap()]);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn known_documents_are_not_sent_again() {
        let w = World::new().await;
        w.put("a.pdf", PDF);
        w.run();
        w.until("erste", |w| w.inbox("Done/a.pdf").exists()).await;
        w.put("kopie.pdf", PDF);
        w.until("zweite", |w| w.inbox("Done/kopie.pdf").exists()).await;
        assert_eq!(w.mock.uploads().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn rejected_files_stay_and_are_not_repeated() {
        let mut w = World::new().await;
        w.mock.fail_tasks(Some("Kaputt"));
        w.put("a.pdf", PDF);
        w.run();
        let failed = |w: &World| w.engine.items().iter().any(|i| i.state == State::Failed("Kaputt".into()));
        w.until("Fehler", failed).await;
        w.restart();
        w.until("Fehler nach Neustart", failed).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(w.inbox("a.pdf").exists());
        assert_eq!(w.mock.uploads().len(), 1);
        // Erst auf Wunsch noch einmal.
        w.mock.fail_tasks(None);
        let client = Client::new(&w.mock.url, Some("geheim")).unwrap();
        w.engine.retry(&Target { client, account: "ich".into() }, None);
        w.until("verschoben", |w| w.inbox("Done/a.pdf").exists()).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn restart_during_processing_does_not_send_twice() {
        let mut w = World::new().await;
        w.mock.hold_tasks(true);
        w.put("a.pdf", PDF);
        w.run();
        w.until("Verarbeitung", |w| w.engine.items().iter().any(|i| i.state == State::Processing)).await;
        w.restart();
        w.until("Verarbeitung", |w| w.engine.items().iter().any(|i| i.state == State::Processing)).await;
        w.mock.hold_tasks(false);
        w.until("verschoben", |w| w.inbox("Done/a.pdf").exists()).await;
        assert_eq!(w.mock.uploads().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn server_errors_keep_the_file_waiting() {
        let w = World::new().await;
        w.mock.broken(true);
        w.put("a.pdf", PDF);
        w.run();
        w.until("wartet", |w| w.engine.items().iter().any(|i| i.not_before.is_some())).await;
        assert!(w.inbox("a.pdf").exists() && w.mock.uploads().is_empty());
        assert!(w.reports.lock().unwrap().is_empty(), "kein Fehlalarm");
    }

    #[test]
    fn skips_unfinished_and_hidden_files() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.pdf", ".DS_Store", "b.pdf.crdownload", "leer.pdf", "c.PNG"] {
            std::fs::write(dir.path().join(name), if name == "leer.pdf" { b"" } else { PDF }).unwrap();
        }
        let names: Vec<String> = collect(vec![dir.path().to_owned()], None)
            .iter()
            .map(|f| f.0.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.pdf", "c.PNG"]);
        assert!(looks_complete(&dir.path().join("a.pdf")));
        std::fs::write(dir.path().join("halb.pdf"), b"%PDF-1.4 In").unwrap();
        assert!(!looks_complete(&dir.path().join("halb.pdf")));
    }

    #[test]
    fn changed_files_are_not_moved() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.pdf");
        std::fs::write(&file, PDF).unwrap();
        for printed in [false, true] {
            put_away(&Watched { folder: dir.path().into(), printed }, &file, "andere|1|2").unwrap();
            assert!(file.exists());
        }
    }
}
