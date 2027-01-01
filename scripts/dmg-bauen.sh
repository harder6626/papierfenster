#!/bin/zsh
# Packt eine fertige App in ein DMG mit eigenem Hintergrund: scripts/dmg-bauen.sh <App> <Ziel.dmg>
set -e
app="${1:A}" dmg="${2:A}"
cd "${0:A:h}/.."
if [[ ! -x .venv/bin/dmgbuild ]]; then
    python3 -m venv .venv
    .venv/bin/pip install -q dmgbuild
fi
rm -f "$dmg"
.venv/bin/dmgbuild -s scripts/dmg/aufbau.py -D app="$app" -D symbol="$PWD/crates/app/assets/icon.icns" \
    -D hintergrund="$PWD/scripts/dmg/hintergrund.tiff" "Papierfenster für Paperless" "$dmg" > /dev/null
codesign --force -s - "$dmg"
hdiutil verify -quiet "$dmg"
echo "DMG: $dmg"
