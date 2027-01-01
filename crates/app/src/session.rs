//! Angemeldeter Benutzer: Rechte und Einstellungen vom Server.

use serde_json::Value;

use crate::store::Json;

#[derive(Default, Clone)]
pub struct Session {
    pub user: Value,
    pub settings: Value,
    permissions: std::collections::HashSet<String>,
    pub version: String,
}

impl Session {
    pub fn new(value: &Value, version: String) -> Self {
        Self {
            user: value["user"].clone(),
            settings: value["settings"].clone(),
            permissions: value
                .list("permissions")
                .iter()
                .filter_map(|p| p.as_str().map(str::to_owned))
                .collect(),
            version,
        }
    }

    pub fn id(&self) -> u64 {
        self.user.number("id")
    }

    pub fn is_admin(&self) -> bool {
        self.user.flag("is_superuser")
    }

    /// Name zum Anzeigen: Vor- und Nachname, sonst Benutzername.
    pub fn name(&self) -> String {
        let full = format!("{} {}", self.user.text("first_name"), self.user.text("last_name"));
        if full.trim().is_empty() { self.user.text("username").to_owned() } else { full.trim().to_owned() }
    }

    /// Recht wie `view_document`, `add_tag`, `change_workflow`, `delete_user`.
    pub fn can(&self, permission: &str) -> bool {
        self.is_admin() || self.permissions.contains(permission)
    }

    /// Darf ein einzelnes Objekt ändern: eigenes, freigegebenes oder ohne Besitzer.
    pub fn can_change(&self, object: &Value) -> bool {
        self.is_admin()
            || object["owner"].is_null()
            || object["owner"].as_u64() == Some(self.id())
            || object.flag("user_can_change")
    }

    pub fn owns(&self, object: &Value) -> bool {
        self.is_admin() || object["owner"].is_null() || object["owner"].as_u64() == Some(self.id())
    }

    /// Einstellung der Weboberfläche, z. B. `saved_views.sidebar_views_visible_ids`.
    pub fn setting(&self, path: &str) -> &Value {
        path.split('.').fold(&self.settings, |v, key| &v[key])
    }

    /// Setzt eine Einstellung im eigenen Abbild; gespeichert wird sie danach mit allen anderen.
    pub fn set_setting(&mut self, path: &str, value: Value) {
        let mut at = &mut self.settings;
        for key in path.split('.') {
            if !at.is_object() {
                *at = Value::Object(serde_json::Map::new());
            }
            at = &mut at[key];
        }
        *at = value;
    }

    pub fn setting_ids(&self, path: &str) -> Vec<u64> {
        self.setting(path).as_array().into_iter().flatten().filter_map(Value::as_u64).collect()
    }

    pub fn ai(&self) -> bool {
        self.setting("ai_enabled").as_bool().unwrap_or(false)
    }

    pub fn notes(&self) -> bool {
        self.setting("notes_enabled").as_bool().unwrap_or(true)
    }

    pub fn page_size(&self) -> u64 {
        self.setting("documentListSize").as_u64().filter(|n| *n > 0).unwrap_or(50)
    }
}
