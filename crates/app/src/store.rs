//! Daten vom Server: einmal laden, merken, nach Änderungen auffrischen, offline aus dem Speicher holen.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use paperless_api::{Client, Error, with_query};
use serde_json::Value;

use crate::App;
use crate::backend::{Backend, explain};
use crate::i18n::{n, t};

const RETRY: Duration = Duration::from_secs(15);

/// Nur diese Antworten werden auf dem Mac gespeichert, nie Konten, Schlüssel oder Protokolle.
const OFFLINE: [&str; 8] = [
    "documents/",
    "tags/",
    "correspondents/",
    "document_types/",
    "storage_paths/",
    "custom_fields/",
    "saved_views/",
    "statistics/",
];

#[derive(Default)]
struct Entry {
    value: Option<Arc<Value>>,
    /// Kommt vom Server, nicht aus dem Speicher.
    fresh: bool,
    loading: bool,
    stale: bool,
    used: bool,
    at: Option<Instant>,
    failed: Option<(Instant, String)>,
}

/// Objekte, die Dokumenten zugeordnet werden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Tag,
    Correspondent,
    DocumentType,
    StoragePath,
    CustomField,
    SavedView,
    User,
    Group,
    Workflow,
    MailAccount,
    MailRule,
    OcrTemplate,
}

impl Kind {
    pub fn path(self) -> &'static str {
        match self {
            Self::Tag => "tags/",
            Self::Correspondent => "correspondents/",
            Self::DocumentType => "document_types/",
            Self::StoragePath => "storage_paths/",
            Self::CustomField => "custom_fields/",
            Self::SavedView => "saved_views/",
            Self::User => "users/",
            Self::Group => "groups/",
            Self::Workflow => "workflows/",
            Self::MailAccount => "mail_accounts/",
            Self::MailRule => "mail_rules/",
            Self::OcrTemplate => "ocr_templates/",
        }
    }

    /// Name des Rechts ohne `view_`, `add_`, `change_`, `delete_`.
    pub fn right(self) -> &'static str {
        match self {
            Self::Tag => "tag",
            Self::Correspondent => "correspondent",
            Self::DocumentType => "documenttype",
            Self::StoragePath => "storagepath",
            Self::CustomField => "customfield",
            Self::SavedView => "savedview",
            Self::User => "user",
            Self::Group => "group",
            Self::Workflow => "workflow",
            Self::MailAccount => "mailaccount",
            Self::MailRule => "mailrule",
            Self::OcrTemplate => "ocrtemplate",
        }
    }

    fn list_path(self) -> String {
        match self {
            // Mit allen Rechten, damit sie sich bearbeiten lassen.
            Self::Tag | Self::Correspondent | Self::DocumentType | Self::StoragePath => {
                format!("{}?page_size=100000&full_perms=true", self.path())
            }
            Self::SavedView | Self::MailAccount | Self::MailRule => {
                format!("{}?page_size=100000&full_perms=true", self.path())
            }
            _ => format!("{}?page_size=100000", self.path()),
        }
    }
}

/// Alle Objekte einer Art, nach Namen sortiert, mit schnellem Zugriff über die Nummer.
#[derive(Default)]
pub struct List {
    pub items: Vec<Value>,
    index: HashMap<u64, usize>,
}

impl List {
    fn new(kind: Kind, value: &Value) -> Self {
        let mut items: Vec<Value> = Vec::new();
        let list = value.as_array().map_or_else(|| value.list("results"), Vec::as_slice);
        for item in list {
            add(item, &mut items);
        }
        if kind != Kind::Tag {
            items.sort_by_cached_key(|i| label(i).to_lowercase());
        } else {
            items = tree(items);
        }
        let index = items.iter().enumerate().map(|(i, v)| (v.number("id"), i)).collect();
        Self { items, index }
    }

    pub fn get(&self, id: u64) -> Option<&Value> {
        self.index.get(&id).map(|i| &self.items[*i])
    }

    pub fn name(&self, id: u64) -> String {
        self.get(id).map_or_else(|| t("Private").to_owned(), |i| label(i).to_owned())
    }

    pub fn by_name(&self, name: &str) -> Option<&Value> {
        self.items.iter().find(|i| label(i).to_lowercase() == name.trim().to_lowercase())
    }
}

/// Verschachtelte Tags kommen je nach Abfrage als Liste oder als Baum.
fn add(item: &Value, out: &mut Vec<Value>) {
    if out.iter().rev().take(200).any(|i| i["id"] == item["id"]) {
        return;
    }
    let mut own = item.clone();
    let children = own.as_object_mut().and_then(|o| o.remove("children"));
    out.push(own);
    for child in children.iter().flat_map(|c| c.as_array().into_iter().flatten()) {
        if child.is_object() {
            add(child, out);
        }
    }
}

/// Ordnet Tags unter ihre Eltern und merkt sich die Tiefe in `depth`.
fn tree(items: Vec<Value>) -> Vec<Value> {
    let known: std::collections::HashSet<u64> = items.iter().map(|i| i.number("id")).collect();
    let mut below: HashMap<u64, Vec<Value>> = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for item in items {
        if seen.insert(item.number("id")) {
            let parent = item["parent"].as_u64().filter(|p| known.contains(p)).unwrap_or(0);
            below.entry(parent).or_default().push(item);
        }
    }
    for list in below.values_mut() {
        list.sort_by_cached_key(|i| label(i).to_lowercase());
    }
    fn walk(id: u64, depth: u64, below: &mut HashMap<u64, Vec<Value>>, out: &mut Vec<Value>) {
        for mut item in below.remove(&id).unwrap_or_default() {
            let id = item.number("id");
            item["depth"] = depth.into();
            out.push(item);
            walk(id, depth + 1, below, out);
        }
    }
    let mut out = Vec::new();
    walk(0, 0, &mut below, &mut out);
    out
}

pub fn label(item: &Value) -> &str {
    item["name"].as_str().or_else(|| item["username"].as_str()).unwrap_or_default()
}

pub struct Store {
    backend: Arc<Backend>,
    entries: HashMap<String, Entry>,
    lists: HashMap<Kind, (Arc<Value>, Arc<List>)>,
}

impl Store {
    pub fn new(backend: Arc<Backend>) -> Self {
        Self { backend, entries: HashMap::new(), lists: HashMap::new() }
    }

    /// Antwort auf `GET path`. Veraltete oder gespeicherte Daten sind sofort da, bis frische kommen.
    pub fn get(&mut self, path: &str) -> Option<Arc<Value>> {
        self.load(path, "GET", path, None)
    }

    /// Wie `get`, aber beim ersten Mal nur Daten direkt vom Server, außer er ist nicht erreichbar.
    pub fn get_fresh(&mut self, path: &str) -> Option<Arc<Value>> {
        let value = self.get(path);
        let e = self.entries.get(path)?;
        value.filter(|_| e.fresh || !self.backend.is_online())
    }

    fn load(
        &mut self,
        key: &str,
        method: &'static str,
        path: &str,
        body: Option<&Value>,
    ) -> Option<Arc<Value>> {
        let first = !self.entries.contains_key(key);
        let e = self.entries.entry(key.to_owned()).or_default();
        e.used = true;
        let offline = method == "GET" && OFFLINE.iter().any(|p| path.starts_with(p));
        if first && offline {
            e.value = self.backend.cache.answer(path).map(Arc::new);
        }
        let wait = e.failed.as_ref().is_some_and(|(t, _)| t.elapsed() < RETRY);
        if !e.loading && !wait && (!e.fresh || e.stale) && self.backend.client().is_some() {
            e.loading = true;
            e.stale = false;
            let (key, url, body) = (key.to_owned(), path.to_owned(), body.cloned());
            let cache = self.backend.cache.clone();
            self.backend.fetch(
                move |c: Client| async move {
                    let value = c.call(method, &url, body.as_ref()).await?;
                    if offline && let Err(e) = cache.put_answer(&url, &value) {
                        eprintln!("{e}");
                    }
                    Ok(value)
                },
                move |app, result| app.store.loaded(&key, result),
            );
        }
        e.value.clone()
    }

    /// Abfragen, die der Server nur als `POST` annimmt.
    pub fn post(&mut self, path: &str, body: &Value) -> Option<Arc<Value>> {
        self.load(&format!("post:{path} {body}"), "POST", path, Some(body))
    }

    /// Wie `get`, aber höchstens `every` alt, solange die Seite offen ist.
    pub fn live(&mut self, path: &str, every: Duration) -> Option<Arc<Value>> {
        if let Some(e) = self.entries.get_mut(path) {
            e.stale |= e.at.is_some_and(|t| t.elapsed() > every);
        }
        self.backend.ctx.request_repaint_after(every);
        self.get(path)
    }

    /// Alle Objekte einer Art; leer, solange nichts geladen ist.
    pub fn list(&mut self, kind: Kind) -> Arc<List> {
        let Some(value) = self.get(&kind.list_path()) else { return Arc::default() };
        match self.lists.get(&kind) {
            Some((of, list)) if Arc::ptr_eq(of, &value) => list.clone(),
            _ => {
                let list = Arc::new(List::new(kind, &value));
                self.lists.insert(kind, (value, list.clone()));
                list
            }
        }
    }

    pub fn is_loaded(&self, kind: Kind) -> bool {
        self.entries.get(&kind.list_path()).is_some_and(|e| e.value.is_some())
    }

    pub fn is_loading(&self, path: &str) -> bool {
        self.entries.get(path).is_some_and(|e| e.loading)
    }

    pub fn error(&self, path: &str) -> Option<&str> {
        let e = self.entries.get(path)?;
        e.failed.as_ref().map(|(_, text)| text.as_str())
    }

    fn loaded(&mut self, path: &str, result: Result<Value, Error>) {
        let Some(e) = self.entries.get_mut(path) else { return };
        e.loading = false;
        match result {
            Ok(value) => {
                e.value = Some(Arc::new(value));
                e.fresh = true;
                e.at = Some(Instant::now());
                e.failed = None;
            }
            Err(error) => {
                eprintln!("{path}: {error}");
                // Gelöscht oder nicht mehr erlaubt: nichts Altes weiter zeigen.
                if matches!(error, Error::Forbidden | Error::Server { status: 400..500, .. }) {
                    e.value = None;
                }
                e.fresh = false;
                e.failed = Some((Instant::now(), explain(&error)));
                self.backend.ctx.request_repaint_after(RETRY);
            }
        }
    }

    /// Alles, was mit `start` beginnt, beim nächsten Anzeigen neu laden.
    pub fn refresh(&mut self, start: &str) {
        for (path, e) in &mut self.entries {
            if path.trim_start_matches("post:").starts_with(start) {
                e.stale = true;
                e.failed = None;
            }
        }
    }

    /// Beim Seitenwechsel: lange Ungenutztes vergessen, den Rest beim nächsten Mal auffrischen.
    pub fn expire(&mut self) {
        self.entries.retain(|_, e| std::mem::take(&mut e.used) || e.loading);
        self.refresh("");
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.lists.clear();
    }

    /// Schickt eine Änderung an den Server.
    pub fn call(&self, call: Call) {
        let Call { method, path, body, what, say, refresh, then, failed, window } = call;
        if self.backend.client().is_none() || !self.backend.is_online() {
            self.backend.run(move |app| {
                app.unlock_window(window);
                app.say(t("Offline: changes are not possible right now."));
            });
            self.backend.check_soon();
            return;
        }
        self.backend.fetch(
            move |c: Client| async move { c.call(method, &path, body.as_ref()).await },
            move |app, result| {
                app.unlock_window(window);
                refresh.iter().for_each(|r| app.store.refresh(r));
                match result {
                    Ok(value) => {
                        app.windows.retain(|w| Some(w.id) != window);
                        if let Some(text) = say {
                            app.say(text);
                        }
                        then.into_iter().for_each(|f| f(app, &value));
                        if let Some(task) = value["task_id"].as_str() {
                            app.store.follow(task.to_owned(), refresh);
                        }
                    }
                    Err(e) => {
                        app.say(format!("{} {}", t(what), explain(&e)));
                        failed.into_iter().for_each(|f| f(app, &Value::Null));
                    }
                }
            },
        );
    }

    /// Sammelaktionen erledigt der Server erst nach der Antwort. Danach noch einmal neu laden.
    fn follow(&self, task: String, refresh: Vec<&'static str>) {
        self.backend.fetch(
            move |c: Client| async move {
                let mut wait = Duration::from_millis(300);
                let end = Instant::now() + Duration::from_secs(600);
                while Instant::now() < end {
                    tokio::time::sleep(wait).await;
                    wait = (wait * 3 / 2).min(Duration::from_secs(5));
                    // Ohne das Recht, Aufgaben zu sehen, bleibt nur kurzes Warten.
                    let found = match c.task(&task).await {
                        Err(Error::Forbidden) => {
                            tokio::time::sleep(Duration::from_secs(3)).await;
                            return Ok(Value::Null);
                        }
                        other => other?,
                    };
                    if let Some(found) = found
                        && matches!(found.text("status"), "success" | "failure" | "revoked")
                    {
                        return Ok(found);
                    }
                }
                Ok(Value::Null)
            },
            move |app, result| {
                refresh.iter().for_each(|r| app.store.refresh(r));
                match result {
                    Ok(task) if matches!(task.text("status"), "failure" | "revoked") => {
                        app.say(t("The server could not finish the change. Details are under “File tasks”."));
                    }
                    Ok(_) => {}
                    Err(e) => eprintln!("Aufgabe: {e}"),
                }
            },
        );
    }
}

type Then = Box<dyn FnOnce(&mut App, &Value) + Send>;

/// Eine Änderung auf dem Server samt dem, was danach passieren soll.
pub struct Call {
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// Anfang der Fehlermeldung.
    what: &'static str,
    say: Option<String>,
    refresh: Vec<&'static str>,
    then: Vec<Then>,
    failed: Vec<Then>,
    /// Fenster, das erst nach Erfolg zugeht.
    pub window: Option<u64>,
}

impl Call {
    fn new(method: &'static str, path: impl Into<String>, body: Option<Value>) -> Self {
        Self {
            method,
            path: path.into(),
            body,
            what: n("Not changed:"),
            say: None,
            refresh: Vec::new(),
            then: Vec::new(),
            failed: Vec::new(),
            window: None,
        }
    }

    pub fn post(path: impl Into<String>, body: Value) -> Self {
        Self::new("POST", path, (!body.is_null()).then_some(body))
    }

    pub fn patch(path: impl Into<String>, body: Value) -> Self {
        Self::new("PATCH", path, Some(body))
    }

    pub fn delete(path: impl Into<String>) -> Self {
        Self::new("DELETE", path, None)
    }

    /// Löschen mit Angaben im Inhalt.
    pub fn delete_with(path: impl Into<String>, body: Value) -> Self {
        Self::new("DELETE", path, Some(body))
    }

    /// Hinweis nach Erfolg.
    pub fn say(mut self, text: impl Into<String>) -> Self {
        self.say = Some(text.into());
        self
    }

    pub fn refresh(mut self, start: &'static str) -> Self {
        self.refresh.push(start);
        self
    }

    pub fn then(mut self, f: impl FnOnce(&mut App, &Value) + Send + 'static) -> Self {
        self.then.push(Box::new(f));
        self
    }

    pub fn failed(mut self, f: impl FnOnce(&mut App) + Send + 'static) -> Self {
        self.failed.push(Box::new(move |app, _| f(app)));
        self
    }
}

pub fn query(path: &str, pairs: &[(&str, String)]) -> String {
    with_query(path, pairs)
}

/// Kurze Zugriffe auf JSON-Werte.
pub trait Json {
    fn text(&self, key: &str) -> &str;
    fn flag(&self, key: &str) -> bool;
    fn number(&self, key: &str) -> u64;
    fn list(&self, key: &str) -> &[Value];
    fn ids(&self, key: &str) -> Vec<u64>;
}

impl Json for Value {
    fn text(&self, key: &str) -> &str {
        self[key].as_str().unwrap_or_default()
    }

    fn flag(&self, key: &str) -> bool {
        self[key].as_bool().unwrap_or_default()
    }

    fn number(&self, key: &str) -> u64 {
        self[key].as_u64().unwrap_or_default()
    }

    fn list(&self, key: &str) -> &[Value] {
        self[key].as_array().map(Vec::as_slice).unwrap_or_default()
    }

    fn ids(&self, key: &str) -> Vec<u64> {
        self.list(key).iter().filter_map(Value::as_u64).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tags_form_a_tree() {
        let value = json!({"results": [
            {"id": 1, "name": "wohnung", "parent": null, "children": [{"id": 3, "name": "Strom", "parent": 1, "children": []}]},
            {"id": 2, "name": "Auto", "parent": null},
            {"id": 3, "name": "Strom", "parent": 1},
            {"id": 4, "name": "Kind ohne Eltern", "parent": 99},
        ]});
        let list = List::new(Kind::Tag, &value);
        let names: Vec<(&str, u64)> = list.items.iter().map(|i| (label(i), i.number("depth"))).collect();
        assert_eq!(names, [("Auto", 0), ("Kind ohne Eltern", 0), ("wohnung", 0), ("Strom", 1)]);
        assert_eq!(list.name(3), "Strom");
        assert!(list.by_name(" AUTO ").is_some());
    }
}
