<p align="center"><img src="docs/bilder/logo.png" width="128" alt=""></p>
<h1 align="center">Papierfenster for Paperless</h1>
<p align="center">
  Documents from your own <a href="https://docs.paperless-ngx.com">Paperless-ngx</a> server, in a real Mac app.<br>
  Written in Rust, without an embedded browser. · <a href="README.md">Deutsch</a>
</p>

> Unofficial project, neither supported nor reviewed by the Paperless-ngx team. All pictures show made-up documents.

![Document with all fields](docs/bilder/dokument.png)

## Inbox in the Finder
On first launch the app creates `~/Paperless Inbox` and shows it in the Finder sidebar.
- Drop a PDF: the app uploads it and moves it to `Done` once the server has finished
- Subfolders become tags: `Paperless Inbox/Invoice/x.pdf` gets the tag “Invoice”
- On errors the file stays and the app shows why. Nothing is ever deleted or overwritten
- Works with the window closed, as long as the menu bar icon is visible

Apple no longer offers an official interface for the sidebar. Should it fail, the app explains how to add the folder by
hand (select it in the Finder, ⌃⌘T).

## More
- **Quick search** from anywhere with ⌃⌥P (configurable)
- **Finder:** right click → Services → “Send to Papierfenster”, or “Open with”
- **Printing:** in any app, Print → PDF → “Send to Papierfenster” puts the document into Paperless
- **Notification** when a document is ready; a click opens it
- **Offline reading:** recent and pinned documents
- Almost everything from the web interface, including administration and the PDF editor:
  [feature list](docs/funktionen.md) (German)
- English and German, light and dark

## Install
macOS 13 or newer. Download the DMG for Apple silicon or Intel from “Releases”, open it and drag the app to
Applications. Then enter server address, user name and password.

**macOS blocks the app?** It is not registered with Apple. System Settings → Privacy & Security → “Open Anyway”. After an
update macOS asks for the keychain once: “Always Allow”.

Built for **Paperless-ngx 3.6.3** (API version 10). Used and checked on an Apple silicon Mac with macOS 27; nobody has
used the Intel build on an Intel Mac yet.

## Security
- Your password is not stored. The token is kept only in the macOS keychain
- The app talks only to your server: no analytics, no ads
- Offline documents are stored unencrypted in your user folder and deleted when you sign out

## Build
See [CONTRIBUTING.md](CONTRIBUTING.md). In short: `cargo run -p papierfenster`, or `scripts/app-bauen.sh [intel]` for the
finished app.

## License
[GPL-3.0](LICENSE), like Paperless-ngx, where the API description and some of the texts come from.
