//! Kleiner Paperless-Server mit erfundenen Daten, nur zum Testen.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone)]
pub struct Sent {
    pub name: String,
    pub sha256: String,
    pub tags: Vec<u64>,
}

#[derive(Default)]
struct Data {
    uploads: Vec<Sent>,
    tags: Vec<(u64, String)>,
    hold: bool,
    fail: Option<String>,
    broken: bool,
}

type Shared = Arc<Mutex<Data>>;

/// Läuft, bis die tokio-Umgebung endet.
pub struct Mock {
    pub url: String,
    data: Shared,
}

impl Mock {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("freier Port");
        let url = format!("http://{}", listener.local_addr().expect("Adresse"));
        let data = Shared::default();
        let app = router(data.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { url, data }
    }

    /// Aufgaben bleiben in Arbeit, solange das an ist.
    pub fn hold_tasks(&self, on: bool) {
        self.data.lock().unwrap().hold = on;
    }

    pub fn fail_tasks(&self, reason: Option<&str>) {
        self.data.lock().unwrap().fail = reason.map(str::to_owned);
    }

    /// Der Server antwortet auf alles mit Fehler 502.
    pub fn broken(&self, on: bool) {
        self.data.lock().unwrap().broken = on;
    }

    pub fn uploads(&self) -> Vec<Sent> {
        self.data.lock().unwrap().uploads.clone()
    }

    pub fn tag(&self, name: &str) -> Option<u64> {
        self.data.lock().unwrap().tags.iter().find(|t| t.1 == name).map(|t| t.0)
    }
}

fn page(results: Vec<Value>) -> Json<Value> {
    Json(json!({ "count": results.len(), "next": null, "previous": null, "results": results }))
}

fn router(data: Shared) -> Router {
    Router::new()
        .route("/api/ui_settings/", get(ui_settings))
        .route("/api/documents/", get(documents))
        .route("/api/documents/post_document/", post(upload))
        .route("/api/tasks/", get(tasks))
        .route("/api/tags/", get(tags).post(new_tag))
        .route("/api/{*rest}", get(|Path(_): Path<String>| async { page(Vec::new()) }))
        .layer(axum::middleware::from_fn_with_state(data.clone(), guard))
        .with_state(data)
}

async fn guard(
    State(data): State<Shared>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if data.lock().unwrap().broken {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    if !req.headers().contains_key("authorization") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    next.run(req).await
}

async fn ui_settings() -> Response {
    let user = json!({ "id": 1, "username": "test", "is_staff": true, "is_superuser": true, "groups": [] });
    let body = json!({ "user": user, "settings": {}, "permissions": [] });
    ([("x-api-version", "10"), ("x-version", "3.6.3")], Json(body)).into_response()
}

async fn documents(State(data): State<Shared>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let data = data.lock().unwrap();
    let wanted = q.get("checksum__iexact");
    let all = data.uploads.iter().enumerate();
    page(
        all.filter(|(_, u)| wanted.is_none_or(|w| *w == u.sha256))
            .map(|(i, u)| json!({ "id": i + 1, "title": u.name, "tags": u.tags, "created": "2026-12-04" }))
            .collect(),
    )
}

async fn upload(State(data): State<Shared>, mut form: Multipart) -> Json<Value> {
    let mut sent = Sent { name: String::new(), sha256: String::new(), tags: Vec::new() };
    while let Ok(Some(field)) = form.next_field().await {
        match field.name() {
            Some("document") => {
                sent.name = field.file_name().unwrap_or_default().to_owned();
                let bytes = field.bytes().await.expect("Datei");
                sent.sha256 = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
            }
            Some("tags") => sent.tags.extend(field.text().await.ok().and_then(|t| t.parse::<u64>().ok())),
            _ => {}
        }
    }
    let mut data = data.lock().unwrap();
    data.uploads.push(sent);
    Json(format!("aufgabe-{}", data.uploads.len()).into())
}

async fn tasks(State(data): State<Shared>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let data = data.lock().unwrap();
    let id = q.get("task_id").cloned().unwrap_or_default();
    let number: u64 = id.trim_start_matches("aufgabe-").parse().unwrap_or(0);
    let (status, result) = match &data.fail {
        _ if data.hold => ("started", Value::Null),
        Some(reason) => ("failure", json!({ "error_type": "ConsumerError", "error_message": reason })),
        None => ("success", json!({ "document_id": number })),
    };
    page(vec![
        json!({ "id": number, "task_id": id, "status": status, "result_data": result, "related_document_ids": [] }),
    ])
}

async fn tags(State(data): State<Shared>, Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    let data = data.lock().unwrap();
    let wanted = q.get("name__iexact").map(|n| n.to_lowercase());
    let found = data.tags.iter().filter(|t| wanted.as_ref().is_none_or(|w| *w == t.1.to_lowercase()));
    page(found.map(|(id, name)| json!({ "id": id, "name": name })).collect())
}

async fn new_tag(State(data): State<Shared>, Json(body): Json<Value>) -> Json<Value> {
    let mut data = data.lock().unwrap();
    let (id, name) = (data.tags.len() as u64 + 1, body["name"].as_str().unwrap_or_default().to_owned());
    data.tags.push((id, name.clone()));
    Json(json!({ "id": id, "name": name }))
}
