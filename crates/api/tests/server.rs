//! Gegen ein echtes Paperless, nur mit erfundenen Daten und einem Wegwerf-Konto:
//! `PAPERLESS_URL=… PAPERLESS_USER=… PAPERLESS_PASSWORD=… cargo test -p paperless-api --test server -- --ignored`

use std::time::{Duration, SystemTime};

use paperless_api::{Client, Login, Upload};
use serde_json::json;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} fehlt"))
}

#[tokio::test]
#[ignore = "braucht einen Server"]
async fn upload_edit_and_delete() {
    let server = env("PAPERLESS_URL");
    let client = Client::new(&server, None).unwrap();
    let wrong = client.login(&env("PAPERLESS_USER"), "falsch", None).await.unwrap();
    assert!(matches!(wrong, Login::Rejected));
    let login = client.login(&env("PAPERLESS_USER"), &env("PAPERLESS_PASSWORD"), None).await.unwrap();
    let Login::Token(token) = login else { panic!("kein Token") };
    let client = client.with_token(&token).unwrap();
    let (settings, version) = client.ui_settings().await.unwrap();
    assert!(settings["user"]["id"].is_u64());
    assert!(version.contains("3."), "{version}");

    let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
    let tag = client.call("POST", "tags/", Some(&json!({ "name": format!("Probe {stamp}") }))).await.unwrap();
    let tag = tag["id"].as_u64().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("probe.txt");
    std::fs::write(&file, format!("Erfundene Rechnung {stamp}")).unwrap();
    let about = Upload { title: Some("Probe".into()), tags: vec![tag] };
    let task = client.upload(&file, &about, |_| ()).await.unwrap();

    let mut last = None;
    for _ in 0..90 {
        last = client.task(&task).await.unwrap();
        if last.as_ref().is_some_and(|t| t["status"] == "success" || t["status"] == "failure") {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let last = last.expect("Aufgabe unbekannt");
    assert_eq!(last["status"], "success", "{last}");

    let found = client.get(&format!("documents/?tags__id__all={tag}")).await.unwrap();
    assert_eq!(found["count"], 1);
    let path = format!("documents/{}/", found["results"][0]["id"]);
    assert_eq!(found["results"][0]["title"], "Probe");
    client.call("PATCH", &path, Some(&json!({ "title": "Geändert" }))).await.unwrap();
    assert_eq!(client.get(&path).await.unwrap()["title"], "Geändert");
    let original = client.bytes(&format!("{path}download/?original=true")).await.unwrap();
    assert_eq!(original, std::fs::read(&file).unwrap());

    client.call("DELETE", &path, None).await.unwrap();
    assert!(client.get(&path).await.is_err());
    client.call("DELETE", &format!("tags/{tag}/"), None).await.unwrap();
}
