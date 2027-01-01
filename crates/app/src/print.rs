//! „An Papierfenster“ im PDF-Menü jedes Druckdialogs.
//!
//! macOS zeigt dort alles aus `~/Library/PDF Services` und öffnet das gedruckte PDF mit der verlinkten App.
//! Das PDF liegt dann nur in einem temporären Ordner. Deshalb kommt es sofort in einen eigenen Ordner,
//! bis der Server es hat.

use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

use crate::config::{data_dir, home};
use crate::i18n::is_german;
use crate::inbox::move_new;

/// Ordner des Druckdienstes von macOS; was darin liegt, gehört nur uns.
const PRINT_TEMP: &str = "com.apple.printtool.agent";

fn menu_dir() -> PathBuf {
    home("Library/PDF Services")
}

fn label() -> &'static str {
    if is_german() { "An Papierfenster" } else { "Send to Papierfenster" }
}

/// Die fertige App, falls sie an einem festen Platz liegt (nicht im DMG oder in Quarantäne).
fn app() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"))?;
    let fixed =
        !app.starts_with("/Volumes") && !app.components().any(|c| c.as_os_str() == "AppTranslocation");
    fixed.then(|| app.to_owned())
}

pub fn available() -> bool {
    app().is_some()
}

/// Eigene Einträge: Verknüpfungen auf diese App, auch an einem früheren Ort.
fn ours(dir: &Path) -> Vec<(PathBuf, PathBuf)> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    entries
        .filter_map(|link| std::fs::read_link(&link).ok().map(|target| (link, target)))
        .filter(|(_, target)| target.file_name().is_some_and(|n| n == "Papierfenster.app"))
        .collect()
}

pub fn is_on() -> bool {
    !ours(&menu_dir()).is_empty()
}

pub fn set(on: bool) -> Result<()> {
    let app = app().ok_or_else(|| Error::from(ErrorKind::NotFound))?;
    put(&menu_dir(), &app, label(), on)
}

/// Passt den Eintrag an, wenn die App umgezogen ist oder die Sprache gewechselt hat.
pub fn refresh() {
    if is_on()
        && available()
        && let Err(e) = set(true)
    {
        eprintln!("Druckmenü: {e}");
    }
}

fn put(dir: &Path, app: &Path, label: &str, on: bool) -> Result<()> {
    let wanted = dir.join(label);
    let old = ours(dir);
    if on && old.len() == 1 && old[0] == (wanted.clone(), app.to_owned()) {
        return Ok(());
    }
    for (link, _) in old {
        std::fs::remove_file(link)?;
    }
    if on {
        std::fs::create_dir_all(dir)?;
        // Schlägt fehl, wenn dort schon etwas Fremdes mit diesem Namen liegt.
        std::os::unix::fs::symlink(app, wanted)?;
    }
    Ok(())
}

/// Hier warten gedruckte Dokumente, bis der Server sie hat.
pub fn folder() -> Result<PathBuf> {
    let folder = data_dir().join("Gedruckt");
    std::fs::create_dir_all(&folder)?;
    folder.canonicalize()
}

/// Liegt die Datei nur vorübergehend da?
pub fn is_temporary(file: &Path) -> bool {
    let file = file.canonicalize().unwrap_or_else(|_| file.to_owned());
    file.is_file() && ["/private/var/folders", "/private/tmp"].iter().any(|t| file.starts_with(t))
}

/// Hebt eine vorübergehende Datei in `folder` auf.
pub fn keep(file: &Path, folder: &Path) -> Result<()> {
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // Versteckt, bis alles kopiert ist; so lädt niemand eine halbe Datei hoch.
    let part = folder.join(".teil");
    std::fs::copy(file, &part)?;
    std::fs::File::open(&part)?.sync_all()?;
    move_new(&part, folder, &name)?;
    if file.components().any(|c| c.as_os_str() == PRINT_TEMP) {
        let _ = std::fs::remove_file(file);
        // Löscht nur, wenn der Ordner leer ist.
        let _ = file.parent().map(std::fs::remove_dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_entry_follows_the_app_and_spares_others() {
        let dir = tempfile::tempdir().unwrap();
        let menu = dir.path().join("PDF Services");
        let (old, new) = (Path::new("/Alt/Papierfenster.app"), Path::new("/Applications/Papierfenster.app"));
        put(&menu, old, "Send to Papierfenster", true).unwrap();
        std::os::unix::fs::symlink("/Applications/Andere.app", menu.join("Andere")).unwrap();
        put(&menu, new, "An Papierfenster", true).unwrap();
        assert_eq!(ours(&menu), [(menu.join("An Papierfenster"), new.to_owned())]);
        put(&menu, new, "An Papierfenster", false).unwrap();
        assert!(ours(&menu).is_empty());
        assert!(menu.join("Andere").is_symlink());
        // Eine fremde Datei mit unserem Namen bleibt.
        std::fs::write(menu.join("An Papierfenster"), "fremd").unwrap();
        assert!(put(&menu, new, "An Papierfenster", true).is_err());
        assert_eq!(std::fs::read(menu.join("An Papierfenster")).unwrap(), b"fremd");
    }

    #[test]
    fn printed_files_are_kept_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let (spool, job) = (dir.path().join("Gedruckt"), dir.path().join(PRINT_TEMP).join("workflow.1"));
        std::fs::create_dir_all(&spool).unwrap();
        for text in ["eins", "zwei"] {
            std::fs::create_dir_all(&job).unwrap();
            std::fs::write(job.join("Brief.pdf"), text).unwrap();
            keep(&job.join("Brief.pdf"), &spool).unwrap();
            assert!(!job.exists(), "nichts Privates bleibt im temporären Ordner");
        }
        assert_eq!(std::fs::read(spool.join("Brief.pdf")).unwrap(), b"eins");
        assert_eq!(std::fs::read(spool.join("Brief 2.pdf")).unwrap(), b"zwei");
        assert_eq!(std::fs::read_dir(&spool).unwrap().count(), 2);
        // Andere vorübergehende Dateien werden nur kopiert.
        std::fs::write(dir.path().join("x.pdf"), "x").unwrap();
        keep(&dir.path().join("x.pdf"), &spool).unwrap();
        assert!(dir.path().join("x.pdf").exists());
    }
}
