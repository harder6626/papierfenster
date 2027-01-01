//! Client für die API von Paperless-ngx (Version 10, ab Paperless-ngx 3.0).

use std::path::Path;
use std::time::Duration;

use bytes::Bytes;
use futures_util::{Stream, StreamExt, TryStreamExt};
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderValue};
use reqwest::multipart::{Form, Part};
use reqwest::{Body, Method, RequestBuilder, Response, StatusCode, Url, redirect};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Diese Version der API spricht die App.
pub const API_VERSION: u32 = 10;
const ACCEPT_JSON: &str = "application/json; version=10";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The server address is invalid.")]
    BadUrl,
    #[error("Login rejected or expired.")]
    Unauthorized,
    #[error("You do not have permission for this.")]
    Forbidden,
    /// Der Server kennt die API-Version nicht, ist also zu alt oder zu neu.
    #[error("This Paperless-ngx version is not supported. Version 3 is required.")]
    Version,
    #[error("The server redirects to {0}. Please enter that address.")]
    Redirect(String),
    #[error("{message}")]
    Server { status: u16, message: String },
    #[error("No connection to the server.")]
    Network(#[source] reqwest::Error),
    #[error("Unexpected answer from the server.")]
    Decode,
    #[error("File: {0}")]
    File(#[source] std::io::Error),
}

impl Error {
    /// Ein neuer Versuch kann helfen, z. B. ohne Internet oder während der Server neu startet.
    pub fn is_temporary(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::Server { status, .. } => matches!(status, 408 | 429 | 500..),
            _ => false,
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Self::Network(e.without_url())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Ergebnis der Anmeldung mit Benutzername und Passwort.
#[derive(Clone, PartialEq, Eq)]
pub enum Login {
    Token(String),
    /// Der Server verlangt den Code der Zwei-Faktor-Anmeldung.
    NeedsCode,
    Rejected,
}

/// Angaben, die beim Hochladen mitgeschickt werden.
#[derive(Debug, Clone, Default)]
pub struct Upload {
    pub title: Option<String>,
    pub tags: Vec<u64>,
}

#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: Url,
    token: Option<HeaderValue>,
}

/// Macht aus `papier.example.de` die Adresse `https://papier.example.de/api/`.
/// Ohne Angabe gilt https, damit das Passwort nie unverschlüsselt losgeht.
pub fn normalize_url(input: &str) -> Result<Url> {
    let s = input.trim().trim_end_matches('/');
    let s = ["/api", "/dashboard", "/accounts/login"].iter().find_map(|end| s.strip_suffix(end)).unwrap_or(s);
    if s.is_empty() {
        return Err(Error::BadUrl);
    }
    let full = if s.contains("://") { format!("{s}/api/") } else { format!("https://{s}/api/") };
    let url = Url::parse(&full).map_err(|_| Error::BadUrl)?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() || url.query().is_some() {
        return Err(Error::BadUrl);
    }
    Ok(url)
}

/// Kodiert einen Wert für eine Adresse.
pub fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'~' | b'.') {
            out.push(char::from(b));
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}

/// Hängt Angaben richtig kodiert an: `tags/` → `tags/?name=a%20b`.
pub fn with_query<K: AsRef<str>, V: AsRef<str>>(path: &str, query: &[(K, V)]) -> String {
    let query: Vec<String> =
        query.iter().map(|(k, v)| format!("{}={}", encode(k.as_ref()), encode(v.as_ref()))).collect();
    format!("{path}?{}", query.join("&"))
}

/// Weiterleitungen nur innerhalb desselben Servers folgen, damit das Token nie an fremde Adressen geht.
fn same_origin_redirects() -> redirect::Policy {
    redirect::Policy::custom(|attempt| {
        let same = attempt.previous().first().is_some_and(|first| first.origin() == attempt.url().origin());
        if same && attempt.previous().len() < 5 { attempt.follow() } else { attempt.stop() }
    })
}

impl Client {
    pub fn new(server: &str, token: Option<&str>) -> Result<Self> {
        let base = normalize_url(server)?;
        let http = reqwest::Client::builder()
            .user_agent(concat!("Papierfenster/", env!("CARGO_PKG_VERSION"), " (macOS)"))
            .redirect(same_origin_redirects())
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(120))
            .pool_idle_timeout(Duration::from_secs(300))
            .build()?;
        let client = Self { http, base, token: None };
        match token {
            Some(token) => client.with_token(token),
            None => Ok(client),
        }
    }

    /// Gleiche Verbindung, anderes Token.
    pub fn with_token(&self, token: &str) -> Result<Self> {
        let mut value =
            HeaderValue::from_str(&format!("Token {}", token.trim())).map_err(|_| Error::Unauthorized)?;
        value.set_sensitive(true);
        Ok(Self { token: Some(value), ..self.clone() })
    }

    /// Adresse der Weboberfläche, z. B. für Links.
    pub fn web_url(&self, path: &str) -> String {
        let base = self.base.as_str().trim_end_matches("api/");
        format!("{base}{}", path.trim_start_matches('/'))
    }

    fn request(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        let url = self.base.join(path).map_err(|_| Error::BadUrl)?;
        // Ein Pfad darf nie auf einen anderen Server zeigen.
        if url.origin() != self.base.origin() {
            return Err(Error::BadUrl);
        }
        let mut req = self.http.request(method, url).header(ACCEPT, ACCEPT_JSON);
        if let Some(token) = &self.token {
            req = req.header(AUTHORIZATION, token.clone());
        }
        Ok(req)
    }

    async fn send(req: RequestBuilder) -> Result<Response> {
        let res = req.send().await?;
        let status = res.status();
        if status.is_success() {
            return Ok(res);
        }
        if status.is_redirection() {
            let to = res.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("?");
            let to = Url::parse(to).map_or_else(|_| to.to_owned(), |u| u.origin().ascii_serialization());
            return Err(Error::Redirect(to));
        }
        if status == StatusCode::NOT_ACCEPTABLE {
            return Err(Error::Version);
        }
        let body = res.bytes().await.unwrap_or_default();
        let message = message(&body);
        Err(match status {
            StatusCode::UNAUTHORIZED => Error::Unauthorized,
            StatusCode::FORBIDDEN if message.contains("token") || message.contains("credentials") => {
                Error::Unauthorized
            }
            StatusCode::FORBIDDEN => Error::Forbidden,
            _ => {
                let reason = || status.canonical_reason().unwrap_or("?").to_owned();
                let message = if message.is_empty() { reason() } else { message };
                Error::Server { status: status.as_u16(), message: format!("{message} ({})", status.as_u16()) }
            }
        })
    }

    /// Meldet an und liefert das Token des Kontos.
    pub async fn login(&self, name: &str, password: &str, code: Option<&str>) -> Result<Login> {
        let mut body = json!({ "username": name, "password": password });
        if let Some(code) = code {
            body["code"] = code.into();
        }
        match Self::send(self.request(Method::POST, "token/")?.json(&body)).await {
            Ok(res) => {
                let value: Value = serde_json::from_slice(&res.bytes().await?).map_err(|_| Error::Decode)?;
                value["token"].as_str().map(|t| Login::Token(t.to_owned())).ok_or(Error::Decode)
            }
            Err(Error::Server { status: 400, message }) if message.contains("MFA code is required") => {
                Ok(Login::NeedsCode)
            }
            Err(Error::Server { status: 400, .. } | Error::Unauthorized) => Ok(Login::Rejected),
            Err(e) => Err(e),
        }
    }

    /// Prüft den Zugang und liefert Benutzer, Rechte und Einstellungen samt Server-Version.
    pub async fn ui_settings(&self) -> Result<(Value, String)> {
        let res = Self::send(self.request(Method::GET, "ui_settings/")?).await?;
        let header = |name: &str| res.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let api = header("x-api-version").and_then(|v| v.parse::<u32>().ok());
        let version = header("x-version").unwrap_or_default();
        if api.is_some_and(|v| v < API_VERSION) {
            return Err(Error::Version);
        }
        let value: Value = serde_json::from_slice(&res.bytes().await?).map_err(|_| Error::Decode)?;
        if !value["user"].is_object() {
            return Err(Error::Decode);
        }
        Ok((value, version))
    }

    /// Allgemeiner Aufruf. Leere Antworten werden zu `null`, reiner Text zu einem Text-Wert.
    pub async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
        let method = Method::from_bytes(method.as_bytes()).map_err(|_| Error::BadUrl)?;
        let mut req = self.request(method, path)?;
        if let Some(body) = body {
            req = req.json(body);
        }
        let res = Self::send(req).await?;
        let kind = res.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
        let body = res.bytes().await?;
        if body.is_empty() {
            return Ok(Value::Null);
        }
        match serde_json::from_slice(&body) {
            Ok(value) => Ok(value),
            // Eine Anmeldeseite statt Daten: Adresse falsch oder ein Proxy davor.
            Err(_) if kind.contains("html") => Err(Error::Decode),
            Err(_) => Ok(String::from_utf8_lossy(&body).into_owned().into()),
        }
    }

    pub async fn get(&self, path: &str) -> Result<Value> {
        self.call("GET", path, None).await
    }

    pub async fn bytes(&self, path: &str) -> Result<Bytes> {
        Ok(Self::send(self.request(Method::GET, path)?).await?.bytes().await?)
    }

    /// Speichert eine Antwort als Datei. Erst vollständig geladen bekommt sie ihren Namen.
    pub async fn save(&self, method: &str, path: &str, body: Option<&Value>, to: &Path) -> Result<()> {
        let method = Method::from_bytes(method.as_bytes()).map_err(|_| Error::BadUrl)?;
        let mut req = self.request(method, path)?;
        if let Some(body) = body {
            req = req.json(body);
        }
        let mut stream = Self::send(req).await?.bytes_stream();
        let mut part = to.as_os_str().to_owned();
        part.push(".part");
        let part = Path::new(&part);
        let result = async {
            let mut file = tokio::fs::File::create(part).await.map_err(Error::File)?;
            while let Some(chunk) = stream.next().await {
                file.write_all(&chunk?).await.map_err(Error::File)?;
            }
            file.flush().await.map_err(Error::File)?;
            tokio::fs::rename(part, to).await.map_err(Error::File)
        }
        .await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(part).await;
        }
        result
    }

    /// Antwort Stück für Stück, für den KI-Chat.
    pub async fn stream(
        &self,
        path: &str,
        body: &Value,
    ) -> Result<impl Stream<Item = Result<Bytes>> + use<>> {
        let res = Self::send(self.request(Method::POST, path)?.json(body)).await?;
        Ok(res.bytes_stream().map_err(Error::from))
    }

    /// Schickt eine Datei in einem Formularfeld, z. B. ein Logo oder eine neue Version.
    pub async fn send_file(
        &self,
        method: &str,
        path: &str,
        field: &str,
        file: &Path,
        more: &[(String, String)],
    ) -> Result<Value> {
        let method = Method::from_bytes(method.as_bytes()).map_err(|_| Error::BadUrl)?;
        let mut form = Form::new().part(field.to_owned(), file_part(file, |_| ()).await?);
        for (key, value) in more {
            form = form.text(key.clone(), value.clone());
        }
        let res = Self::send(self.request(method, path)?.multipart(form)).await?;
        Ok(serde_json::from_slice(&res.bytes().await?).unwrap_or_default())
    }

    /// Lädt ein Dokument hoch; das Ergebnis ist die Nummer der Aufgabe auf dem Server.
    /// `progress` bekommt die Zahl der gerade gesendeten Bytes.
    pub async fn upload(
        &self,
        file: &Path,
        about: &Upload,
        progress: impl Fn(u64) + Send + Sync + 'static,
    ) -> Result<String> {
        let mut form = Form::new().part("document", file_part(file, progress).await?);
        if let Some(title) = &about.title {
            form = form.text("title", title.clone());
        }
        for tag in &about.tags {
            form = form.text("tags", tag.to_string());
        }
        let res = Self::send(self.request(Method::POST, "documents/post_document/")?.multipart(form)).await?;
        let value: Value = serde_json::from_slice(&res.bytes().await?).map_err(|_| Error::Decode)?;
        value.as_str().map(str::to_owned).ok_or(Error::Decode)
    }

    /// Stand einer Aufgabe; `None`, solange der Server sie noch nicht kennt.
    pub async fn task(&self, id: &str) -> Result<Option<Value>> {
        let mut list = self.get(&with_query("tasks/", &[("task_id", id)])).await?;
        Ok(list["results"].as_array_mut().and_then(|l| (!l.is_empty()).then(|| l.swap_remove(0))))
    }

    /// Nummer eines Dokuments mit genau diesem Inhalt (SHA-256 des Originals).
    pub async fn find_checksum(&self, sha256: &str) -> Result<Option<u64>> {
        let query = [("checksum__iexact", sha256), ("fields", "id"), ("page_size", "1")];
        let found = self.get(&with_query("documents/", &query)).await?;
        Ok(found["results"][0]["id"].as_u64())
    }
}

async fn file_part(file: &Path, progress: impl Fn(u64) + Send + Sync + 'static) -> Result<Part> {
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let input = tokio::fs::File::open(file).await.map_err(Error::File)?;
    let size = input.metadata().await.map_err(Error::File)?.len();
    // `take`: wächst die Datei währenddessen, stimmt die angekündigte Länge trotzdem.
    let stream =
        futures_util::stream::try_unfold((input.take(size), progress), |(mut input, progress)| async move {
            let mut buf = vec![0; 128 * 1024];
            let n = input.read(&mut buf).await?;
            buf.truncate(n);
            progress(n as u64);
            Ok::<_, std::io::Error>((n > 0).then(|| (Bytes::from(buf), (input, progress))))
        });
    Ok(Part::stream_with_length(Body::wrap_stream(stream), size).file_name(name))
}

/// Verständlicher Text aus einer Fehlerantwort. Django nennt Fehler je Feld, auch verschachtelt.
fn message(body: &[u8]) -> String {
    fn collect(value: &Value, name: &str, out: &mut Vec<String>) {
        match value {
            Value::String(s) if matches!(name, "" | "detail" | "error" | "non_field_errors") => {
                out.push(s.clone())
            }
            Value::String(s) => out.push(format!("{name}: {s}")),
            Value::Array(list) => list.iter().for_each(|v| collect(v, name, out)),
            Value::Object(map) => map.iter().for_each(|(k, v)| collect(v, k, out)),
            _ => {}
        }
    }
    let text = String::from_utf8_lossy(body);
    let mut out = Vec::new();
    match serde_json::from_slice::<Value>(body) {
        Ok(value) => collect(&value, "", &mut out),
        Err(_) if !text.trim_start().starts_with('<') => out.push(text.trim().chars().take(300).collect()),
        Err(_) => {}
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_addresses() {
        let url = |s| normalize_url(s).unwrap().to_string();
        assert_eq!(url(" papier.example.de/ "), "https://papier.example.de/api/");
        assert_eq!(url("http://192.168.1.5:8000"), "http://192.168.1.5:8000/api/");
        assert_eq!(url("https://a.de/paperless/api/"), "https://a.de/paperless/api/");
        assert_eq!(url("https://a.de/dashboard"), "https://a.de/api/");
        assert!(normalize_url("").is_err() && normalize_url("ftp://a.de").is_err());
        let client = Client::new("a.de/paperless", None).unwrap();
        assert_eq!(client.web_url("/share/x"), "https://a.de/paperless/share/x");
    }

    #[test]
    fn never_leaves_the_server() {
        let client = Client::new("a.de", Some("geheim")).unwrap();
        assert!(client.request(Method::GET, "https://b.de/api/tags/").is_err());
        assert!(client.request(Method::GET, "//b.de/x").is_err());
        assert!(client.request(Method::GET, "tags/?page=2").is_ok());
    }

    #[test]
    fn explains_errors() {
        assert_eq!(message(br#"{"name":["Zu kurz."],"detail":"Nein."}"#), "Nein. name: Zu kurz.");
        assert_eq!(message(br#"{"non_field_errors":["Falsch."]}"#), "Falsch.");
        assert_eq!(message(b"<html>500</html>"), "");
        assert_eq!(message(b"Insufficient permissions"), "Insufficient permissions");
    }

    #[test]
    fn queries_are_encoded() {
        assert_eq!(with_query("tags/", &[("name", "a b&c")]), "tags/?name=a%20b%26c");
    }
}
