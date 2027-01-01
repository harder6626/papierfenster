# Mitmachen · Contributing
Fehler und Ideen gern als Issue, auf Deutsch oder Englisch. · Issues are welcome in German or English.

## Aufbau
| Ordner | Inhalt |
|---|---|
| `crates/api` | Verbindung zum Server |
| `crates/cache` | SQLite: Offline-Dateien, Stand der Inbox |
| `crates/app` | Die App (egui, native Teile über objc2) |
| `crates/mock` | Erfundener Server für Tests; prüft jede Anfrage gegen `spec/` |
| `scripts` | App, DMG, Logo und Lizenztexte |

## Vor einem Pull Request
```sh
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```
- Neue Texte auf Englisch als `t("…")` schreiben und in `crates/app/assets/de.json` übersetzen. Ein Test findet Lücken
- Nie mit echten Dokumenten testen. `PAPIERFENSTER_DIR=/tmp/probe` nimmt einen eigenen Ordner für alle Daten
- Mit `--features devtools` bedient `PAPIERFENSTER_SCRIPT` die App, z. B. `wait 2; page documents; shot bild.png; quit`
