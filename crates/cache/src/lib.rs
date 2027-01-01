//! Lokaler Speicher: Antworten und Dateien zum Offline-Lesen und das Tagebuch der Inbox.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Zwischenspeicher: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("Zwischenspeicher: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Wie weit eine Datei aus der Inbox ist. Die Reihenfolge verhindert doppeltes Hochladen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Beim Server angekommen, wird dort verarbeitet.
    Sent { task: String },
    /// Auf dem Server gespeichert; die Datei muss nur noch nach „Erledigt“.
    Stored { document: Option<u64> },
    /// Vom Server abgelehnt. Erst nach einer Änderung der Datei oder auf Wunsch erneut versuchen.
    Failed { reason: String },
}

pub struct Cache {
    db: Mutex<Connection>,
    dir: PathBuf,
    limit: AtomicU64,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl Cache {
    pub fn open(dir: &Path) -> Result<Self> {
        let files = dir.join("dateien");
        std::fs::create_dir_all(&files)?;
        let db = Connection::open(dir.join("speicher.sqlite"))?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             CREATE TABLE IF NOT EXISTS antworten (pfad TEXT PRIMARY KEY, inhalt TEXT NOT NULL, zeit INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS dateien (name TEXT PRIMARY KEY, groesse INTEGER NOT NULL,
                 benutzt INTEGER NOT NULL, dokument INTEGER);
             CREATE TABLE IF NOT EXISTS gemerkt (dokument INTEGER PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS inbox (konto TEXT NOT NULL, merkmal TEXT NOT NULL, schritt TEXT NOT NULL,
                 wert TEXT, zeit INTEGER NOT NULL, PRIMARY KEY (konto, merkmal));",
        )?;
        Ok(Self { db: Mutex::new(db), dir: files, limit: AtomicU64::new(1 << 30) })
    }

    /// Höchstgröße der Dateien; dauerhaft gemerkte Dokumente zählen nicht mit.
    pub fn set_limit(&self, bytes: u64) {
        self.limit.store(bytes, Ordering::Relaxed);
    }

    pub fn answer(&self, path: &str) -> Option<Value> {
        let db = self.db.lock().unwrap();
        let text: Option<String> = db
            .query_row("SELECT inhalt FROM antworten WHERE pfad = ?1", [path], |r| r.get(0))
            .optional()
            .ok()
            .flatten();
        serde_json::from_str(&text?).ok()
    }

    pub fn put_answer(&self, path: &str, value: &Value) -> Result<()> {
        let sql = "INSERT OR REPLACE INTO antworten VALUES (?1, ?2, ?3)";
        self.db.lock().unwrap().execute(sql, params![path, value.to_string(), now()])?;
        Ok(())
    }

    /// Pfad einer gespeicherten Datei. Gilt als Benutzung.
    pub fn file(&self, name: &str) -> Option<PathBuf> {
        let path = self.dir.join(safe(name));
        if !path.is_file() {
            return None;
        }
        let sql = "UPDATE dateien SET benutzt = ?2 WHERE name = ?1";
        let _ = self.db.lock().unwrap().execute(sql, params![safe(name), now()]);
        Some(path)
    }

    /// Ort für eine neue Datei; danach [`Self::added`] aufrufen.
    pub fn place(&self, name: &str) -> PathBuf {
        self.dir.join(safe(name))
    }

    pub fn added(&self, name: &str, document: Option<u64>) -> Result<()> {
        let size = std::fs::metadata(self.place(name))?.len();
        let sql = "INSERT OR REPLACE INTO dateien VALUES (?1, ?2, ?3, ?4)";
        self.db
            .lock()
            .unwrap()
            .execute(sql, params![safe(name), size as i64, now(), document.map(|d| d as i64)])?;
        Ok(())
    }

    pub fn write(&self, name: &str, data: &[u8], document: Option<u64>) -> Result<()> {
        let path = self.place(name);
        let part = path.with_extension("teil");
        std::fs::write(&part, data)?;
        std::fs::rename(&part, &path)?;
        self.added(name, document)
    }

    /// Vergisst alle Dateien eines Dokuments, z. B. nach dem Bearbeiten oder Löschen.
    pub fn forget(&self, document: u64) -> Result<()> {
        let db = self.db.lock().unwrap();
        let names: Vec<String> = db
            .prepare("SELECT name FROM dateien WHERE dokument = ?1")?
            .query_map([document as i64], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        for name in names {
            let _ = std::fs::remove_file(self.dir.join(&name));
        }
        db.execute("DELETE FROM dateien WHERE dokument = ?1", [document as i64])?;
        Ok(())
    }

    pub fn is_pinned(&self, document: u64) -> bool {
        let sql = "SELECT 1 FROM gemerkt WHERE dokument = ?1";
        self.db.lock().unwrap().query_row(sql, [document as i64], |_| Ok(())).is_ok()
    }

    pub fn pin(&self, document: u64, on: bool) -> Result<()> {
        let sql = if on {
            "INSERT OR IGNORE INTO gemerkt VALUES (?1)"
        } else {
            "DELETE FROM gemerkt WHERE dokument = ?1"
        };
        self.db.lock().unwrap().execute(sql, [document as i64])?;
        Ok(())
    }

    pub fn pinned(&self) -> Result<Vec<u64>> {
        let db = self.db.lock().unwrap();
        let mut query = db.prepare("SELECT dokument FROM gemerkt ORDER BY dokument DESC")?;
        let ids = query.query_map([], |r| r.get::<_, i64>(0))?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(ids.into_iter().map(|id| id as u64).collect())
    }

    /// Dokumente, deren Datei hier liegt, zuletzt benutzte zuerst.
    pub fn offline(&self) -> Result<Vec<u64>> {
        let db = self.db.lock().unwrap();
        let mut query = db.prepare(
            "SELECT dokument FROM dateien WHERE dokument IS NOT NULL AND name LIKE 'dokument%'
             GROUP BY dokument ORDER BY MAX(benutzt) DESC",
        )?;
        let ids = query.query_map([], |r| r.get::<_, i64>(0))?.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(ids.into_iter().map(|id| id as u64).collect())
    }

    /// Belegter Platz in Bytes.
    pub fn size(&self) -> u64 {
        let sql = "SELECT COALESCE(SUM(groesse), 0) FROM dateien";
        self.db.lock().unwrap().query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0) as u64
    }

    /// Löscht am längsten Unbenutztes, bis die Höchstgröße eingehalten ist.
    pub fn maintain(&self) -> Result<()> {
        let db = self.db.lock().unwrap();
        let free = "FROM dateien WHERE dokument IS NULL OR dokument NOT IN (SELECT dokument FROM gemerkt)";
        let mut size: i64 =
            db.query_row(&format!("SELECT COALESCE(SUM(groesse), 0) {free}"), [], |r| r.get(0))?;
        let limit = self.limit.load(Ordering::Relaxed) as i64;
        if size > limit {
            let list: Vec<(String, i64)> = db
                .prepare(&format!("SELECT name, groesse {free} ORDER BY benutzt"))?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<std::result::Result<_, _>>()?;
            for (name, bytes) in list {
                if size <= limit / 10 * 9 {
                    break;
                }
                let _ = std::fs::remove_file(self.dir.join(&name));
                db.execute("DELETE FROM dateien WHERE name = ?1", [&name])?;
                size -= bytes;
            }
        }
        // Alte Listen und Suchen nicht ewig aufheben.
        db.execute(
            "DELETE FROM antworten WHERE pfad NOT IN (SELECT pfad FROM antworten ORDER BY zeit DESC LIMIT 2000)",
            [],
        )?;
        Ok(())
    }

    /// Nach dem Abmelden: alles vom Server löschen. Das Tagebuch der Inbox bleibt, sonst käme bei der
    /// nächsten Anmeldung etwas doppelt an.
    pub fn clear(&self) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute_batch("DELETE FROM antworten; DELETE FROM dateien; DELETE FROM gemerkt; VACUUM;")?;
        for entry in std::fs::read_dir(&self.dir)?.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
        Ok(())
    }

    /// Stand einer Inbox-Datei. `mark` erkennt Pfad und Inhalt wieder.
    pub fn step(&self, account: &str, mark: &str) -> Option<Step> {
        let sql = "SELECT schritt, wert FROM inbox WHERE konto = ?1 AND merkmal = ?2";
        let row = |r: &rusqlite::Row| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?));
        let (step, value) = self.db.lock().unwrap().query_row(sql, [account, mark], row).ok()?;
        match step.as_str() {
            "gesendet" => Some(Step::Sent { task: value? }),
            "gespeichert" => Some(Step::Stored { document: value.and_then(|v| v.parse().ok()) }),
            "fehler" => Some(Step::Failed { reason: value.unwrap_or_default() }),
            _ => None,
        }
    }

    pub fn set_step(&self, account: &str, mark: &str, step: &Step) -> Result<()> {
        let (name, value) = match step {
            Step::Sent { task } => ("gesendet", Some(task.clone())),
            Step::Stored { document } => ("gespeichert", document.map(|d| d.to_string())),
            Step::Failed { reason } => ("fehler", Some(reason.clone())),
        };
        let sql = "INSERT OR REPLACE INTO inbox VALUES (?1, ?2, ?3, ?4, ?5)";
        self.db.lock().unwrap().execute(sql, params![account, mark, name, value, now()])?;
        Ok(())
    }

    pub fn clear_step(&self, account: &str, mark: &str) -> Result<()> {
        let sql = "DELETE FROM inbox WHERE konto = ?1 AND merkmal = ?2";
        self.db.lock().unwrap().execute(sql, [account, mark])?;
        Ok(())
    }
}

/// Ein Name kann nie aus dem Ordner herausführen.
fn safe(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_pinned_and_recent_files() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::open(dir.path()).unwrap();
        for id in 1..=3 {
            cache.write(&format!("dokument-{id}"), &[0; 100], Some(id)).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        cache.pin(1, true).unwrap();
        cache.set_limit(120);
        cache.maintain().unwrap();
        assert!(cache.file("dokument-1").is_some() && cache.file("dokument-3").is_some());
        assert!(cache.file("dokument-2").is_none());
        assert_eq!(cache.size(), 200);
        cache.clear().unwrap();
        assert!(cache.file("dokument-1").is_none() && cache.pinned().unwrap().is_empty());
    }

    #[test]
    fn remembers_inbox_steps_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let step = Step::Sent { task: "abc".into() };
        Cache::open(dir.path()).unwrap().set_step("ich", "x.pdf|1|2", &step).unwrap();
        let cache = Cache::open(dir.path()).unwrap();
        cache.clear().unwrap();
        assert_eq!(cache.step("ich", "x.pdf|1|2"), Some(step));
        assert_eq!(cache.step("anderer", "x.pdf|1|2"), None);
    }

    #[test]
    fn names_stay_inside_the_folder() {
        assert_eq!(safe("../../a b"), ".._.._a_b");
    }
}
