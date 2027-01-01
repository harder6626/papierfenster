#!/bin/zsh
# Baut „Fotofenster.app“ (im Finder „Fotofenster für Immich“) fertig mit Symbol und lokaler Signatur, dazu ZIP und DMG im Ordner fertig/.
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
app="$PWD/$out/bundle/osx/Fotofenster.app"
plist="$app/Contents/Info.plist"

put() { plutil -replace "$1" "$2" "$3" "$plist" }
put CFBundleDevelopmentRegion -string de
put CFBundleLocalizations -json '["de"]'
put NSHighResolutionCapable -bool true
put LSMinimumSystemVersion -string $MACOSX_DEPLOYMENT_TARGET
# Videos von Servern im Heimnetz ohne https erlauben.
put NSAppTransportSecurity -json '{"NSAllowsLocalNetworking": true}'
put NSLocalNetworkUsageDescription -string "Damit Fotofenster deinen Server im Heimnetz erreicht."
why="Damit Fotofenster Fotos aus Ordnern hochladen kann, die du auswählst."
for place in DesktopFolder DocumentsFolder DownloadsFolder RemovableVolumes NetworkVolumes; do
    put "NS${place}UsageDescription" -string "$why"
done

# Langer Name im Finder, kurzer Dateiname ohne Umlaut.
put LSHasLocalizedDisplayName -bool true
mkdir -p "$app/Contents/Resources/de.lproj"
echo 'CFBundleDisplayName = "Fotofenster für Immich";\nCFBundleName = "Fotofenster";' > "$app/Contents/Resources/de.lproj/InfoPlist.strings"
python3 scripts/lizenzen.py "$app/Contents/Resources/Lizenzen.txt"

codesign --force --deep -s - "$app"
codesign --verify --deep --strict "$app"
if otool -L "$app/Contents/MacOS/fotofenster" | grep @rpath; then
    echo "Fehler: Diese Bibliotheken fehlen auf anderen Macs."
    exit 1
fi
echo "Fertig: $app"

mkdir -p fertig
zip="$PWD/fertig/Fotofenster ($name).zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "Zum Weitergeben: $zip"
zsh scripts/dmg-bauen.sh "$app" "fertig/Fotofenster ($name).dmg"
