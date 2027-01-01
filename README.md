<p align="center"><img src="docs/bilder/logo.png" width="128" alt=""></p>
<h1 align="center">Papierfenster für Paperless</h1>
<p align="center">
  Deine Dokumente vom eigenen <a href="https://docs.paperless-ngx.com">Paperless-ngx</a>-Server, als richtige Mac-App.<br>
  In Rust geschrieben, ohne eingebauten Browser. · <a href="README.en.md">English</a>
</p>

> Inoffizielles Projekt. Es gehört nicht zum Paperless-ngx-Team und wird von ihm weder unterstützt noch geprüft.
> Alle Bilder zeigen erfundene Dokumente.

![Dokument mit allen Feldern](docs/bilder/dokument.png)

| Dokumente | Startseite |
|---|---|
| ![Dokumente](docs/bilder/dokumente.png) | ![Startseite](docs/bilder/start.png) |

## Inbox im Finder
Beim ersten Start legt die App den Ordner `~/Paperless Inbox` an und zeigt ihn in der Finder-Seitenleiste.
- PDF hineinziehen: Die App lädt sie hoch und verschiebt sie nach `Erledigt`, sobald der Server fertig ist
- Unterordner werden zu Tags: `Paperless Inbox/Rechnung/x.pdf` bekommt den Tag „Rechnung“
- Bei einem Fehler bleibt die Datei liegen und die App zeigt den Grund. Es wird nie etwas gelöscht oder überschrieben
- Das klappt auch bei geschlossenem Fenster, solange das Symbol in der Menüleiste zu sehen ist

Apple bietet für die Seitenleiste keine offizielle Schnittstelle mehr. Falls es einmal nicht klappt, erklärt die App
den Weg von Hand (Ordner im Finder markieren, ⌃⌘T).

## Außerdem
- **Schnellsuche** von überall mit ⌃⌥P (änderbar)
- **Finder:** Rechtsklick → Dienste → „An Papierfenster senden“, oder „Öffnen mit“
- **Drucken:** in jeder App Drucken → PDF → „An Papierfenster“, und das Dokument landet in Paperless
- **Mitteilung**, wenn ein Dokument fertig ist; ein Klick öffnet es
- **Offline lesen:** zuletzt geöffnete und angeheftete Dokumente
- Fast alles aus der Web-Oberfläche, auch Verwaltung und PDF-Editor: [Funktionsliste](docs/funktionen.md)
- Deutsch und Englisch, hell und dunkel

## Installieren
Ab macOS 13. Unter „Releases“ die passende DMG laden (Apple-Menü → „Über diesen Mac“ zeigt, ob Apple-Chip oder
Intel), öffnen und die App in „Programme“ ziehen. Dann Server-Adresse, Benutzername und Passwort eingeben.

**macOS blockiert die App?** Sie ist nicht bei Apple angemeldet. Systemeinstellungen → Datenschutz & Sicherheit →
„Dennoch öffnen“. Nach einer neuen Version fragt macOS einmal nach dem Schlüsselbund: „Immer erlauben“.

Gebaut für **Paperless-ngx 3.6.3** (API-Version 10). Bedient und geprüft auf einem Mac mit Apple-Chip und macOS 27;
die Intel-Fassung ist noch nie auf einem Intel-Mac bedient worden.

## Sicherheit
- Dein Passwort wird nicht gespeichert. Das Token liegt nur im macOS-Schlüsselbund
- Die App spricht nur mit deinem Server: keine Statistik, keine Werbung
- Offline-Dokumente liegen unverschlüsselt in deinem Benutzerordner und werden beim Abmelden gelöscht

## Tasten
| Taste | Wirkung |
|---|---|
| ⌃⌥P | Schnellsuche, von überall |
| ⌘U / ⇧⌘I | Hochladen / Inbox-Ordner öffnen |
| ⌘1 / ⌘2 | Startseite / Dokumente |
| ⌘F / ⌘S | Suchen / Dokument speichern |
| ⌘[ / ⌘R | Zurück / Neu laden |
| ⌘, | Einstellungen |

## Selbst bauen
```sh
cargo run -p papierfenster      # ausprobieren
scripts/app-bauen.sh            # fertige App, ZIP und DMG für Apple-Chip
scripts/app-bauen.sh intel      # dasselbe für Intel
```
Nötig: Rust, `cargo install cargo-bundle`, Python 3; für Intel `rustup target add x86_64-apple-darwin`.
Mehr dazu in [CONTRIBUTING.md](CONTRIBUTING.md).

## Lizenz
[GPL-3.0](LICENSE), wie Paperless-ngx, von dem die API-Beschreibung und ein Teil der Texte stammen.
