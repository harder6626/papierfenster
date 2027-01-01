#!/bin/zsh
# Baut „Papierfenster.app“ (im Finder „Papierfenster für Paperless“) fertig mit Symbol und lokaler Signatur, dazu ZIP und DMG im Ordner fertig/.
#   scripts/app-bauen.sh         für Macs mit Apple-Chip
#   scripts/app-bauen.sh intel   für Intel-Macs
set -e
cd "${0:A:h}/.."
# Ohne das sucht die Intel-App Apples Swift-Bibliotheken am falschen Ort und startet nicht.
export MACOSX_DEPLOYMENT_TARGET=13.0
# Keine Ordnerpfade mit dem Benutzernamen in die App schreiben.
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
export CFLAGS="-ffile-prefix-map=$HOME=/build"
case "$1" in
    "") target=() out=target/release name="Apple-Chip" ;;
    intel) target=(--target x86_64-apple-darwin) out=target/x86_64-apple-darwin/release name=Intel ;;
    *) echo "Unbekannt: $1 (möglich: intel)"; exit 1 ;;
esac
(cd crates/app && cargo bundle --release --format osx $target)
app="$PWD/$out/bundle/osx/Papierfenster.app"
plist="$app/Contents/Info.plist"

put() { plutil -replace "$1" "$2" "$3" "$plist" }
put CFBundleDevelopmentRegion -string en
put CFBundleLocalizations -json '["de", "en"]'
put NSHighResolutionCapable -bool true
put LSMinimumSystemVersion -string $MACOSX_DEPLOYMENT_TARGET
# Server im Heimnetz ohne https erlauben.
put NSAppTransportSecurity -json '{"NSAllowsLocalNetworking": true}'
# „Öffnen mit“ für PDFs, Bilder und Office-Dateien; nie als Standard-App.
put CFBundleDocumentTypes -json '[{"CFBundleTypeName": "Document", "CFBundleTypeRole": "Viewer", "LSHandlerRank": "Alternate",
  "LSItemContentTypes": ["com.adobe.pdf", "public.image", "public.plain-text", "com.apple.mail.email", "public.email-message",
  "org.openxmlformats.wordprocessingml.document", "org.openxmlformats.spreadsheetml.sheet",
  "org.openxmlformats.presentationml.presentation", "org.oasis-open.opendocument.text"]}]'
# Rechtsklick im Finder → Dienste.
put NSServices -json '[{"NSMenuItem": {"default": "Send to Papierfenster"}, "NSMessage": "sendToPapierfenster",
  "NSPortName": "Papierfenster", "NSSendFileTypes": ["public.data"], "NSRequiredContext": {"NSApplicationIdentifier": "com.apple.finder"}}]'

# Texte je Sprache; im Finder heißt die App „Papierfenster für Paperless“.
put LSHasLocalizedDisplayName -bool true
texts() {
    mkdir -p "$app/Contents/Resources/$1.lproj"
    {
        echo "CFBundleDisplayName = \"$2\";\nCFBundleName = \"Papierfenster\";\nNSLocalNetworkUsageDescription = \"$3\";"
        for place in DesktopFolder DocumentsFolder DownloadsFolder RemovableVolumes NetworkVolumes; do
            echo "NS${place}UsageDescription = \"$4\";"
        done
    } > "$app/Contents/Resources/$1.lproj/InfoPlist.strings"
    echo "\"Send to Papierfenster\" = \"$5\";" > "$app/Contents/Resources/$1.lproj/ServicesMenu.strings"
}
net="So Papierfenster can reach your server on the home network."
files="So Papierfenster can upload documents from folders you choose."
put NSLocalNetworkUsageDescription -string "$net"
for place in DesktopFolder DocumentsFolder DownloadsFolder RemovableVolumes NetworkVolumes; do
    put "NS${place}UsageDescription" -string "$files"
done
texts en "Papierfenster for Paperless" "$net" "$files" "Send to Papierfenster"
texts de "Papierfenster für Paperless" "Damit Papierfenster deinen Server im Heimnetz erreicht." \
    "Damit Papierfenster Dokumente aus Ordnern hochladen kann, die du auswählst." "An Papierfenster senden"
python3 scripts/lizenzen.py "$app/Contents/Resources/Lizenzen.txt"

codesign --force --deep -s - "$app"
codesign --verify --deep --strict "$app"
if otool -L "$app/Contents/MacOS/papierfenster" | grep @rpath; then
    echo "Fehler: Diese Bibliotheken fehlen auf anderen Macs."
    exit 1
fi
echo "Fertig: $app"

mkdir -p fertig
zip="$PWD/fertig/Papierfenster ($name).zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "Zum Weitergeben: $zip"
zsh scripts/dmg-bauen.sh "$app" "fertig/Papierfenster ($name).dmg"
