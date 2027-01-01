#!/usr/bin/env python3
"""Sammelt die Lizenztexte aller fremden Bausteine: lizenzen.py <Zieldatei>"""
import collections, json, pathlib, re, subprocess, sys

root = pathlib.Path(__file__).resolve().parent.parent
run = lambda *a: subprocess.run(["cargo", *a], cwd=root, check=True, capture_output=True, text=True).stdout
used = set()
for target in ("aarch64-apple-darwin", "x86_64-apple-darwin"):
    tree = run("tree", "-p", "fotofenster", "-e", "normal", "--target", target, "--prefix", "none", "--format", "{p}")
    used |= {tuple(line.split()[:2]) for line in tree.splitlines() if line}
packages = [p for p in json.loads(run("metadata", "--format-version", "1"))["packages"]
            if (p["name"], "v" + p["version"]) in used and p["source"]]
own = root / "scripts/lizenzen"
parts = ["""Fotofenster für Immich
Copyright (C) 2026 harder6626

Dieses Programm ist freie Software unter der GNU Affero General Public License, Version 3 (Text unten).
Es kommt ohne jede Gewährleistung. Quelltext: https://github.com/harder6626/fotofenster

Inoffizielles Projekt, nicht vom Immich-Team. „Immich“ ist eine Marke ihres Inhabers.
API-Beschreibung und Texte der Server-Einstellungen: Immich-Projekt, AGPL-3.0, https://github.com/immich-app/immich
Karten: © OpenStreetMap-Mitwirkende, https://www.openstreetmap.org/copyright
Geschrieben in Rust, dessen Standardbibliothek unter MIT oder Apache-2.0 steht.
""", (root / "LICENSE").read_text()]
for name, file in (("Schrift Google Sans", "GoogleSans-OFL.txt"), ("Material Design Icons", "MaterialDesignIcons.txt"),
                   ("Apache-Lizenz 2.0 (gilt auch für die Symbole)", "Apache-2.0.txt")):
    parts.append(f"{name}\n\n{(own / file).read_text()}")
texts, missing = collections.defaultdict(list), []
for p in sorted(packages, key=lambda p: p["name"]):
    folder = pathlib.Path(p["manifest_path"]).parent
    label = f"{p['name']} {p['version']} ({p['license'] or 'siehe Text'})"
    files = [f for f in folder.rglob("*") if f.is_file() and len(f.relative_to(folder).parts) <= 3
             and re.match(r"(licen[sc]e|copying|notice|unlicense|ofl|ufl)", f.name, re.I)
             and f.suffix.lower() in ("", ".txt", ".md") or f.name.upper().startswith("LICENSE-")]
    for f in files:
        texts[f.read_text(errors="replace").strip()].append(label)
    if not files:
        missing.append(f"{label}, {', '.join(p['authors']) or p['repository']}")
for text, names in sorted(texts.items(), key=lambda t: t[1][0]):
    parts.append("Gilt für: " + ", ".join(dict.fromkeys(names)) + "\n\n" + text)
mit = next(t for t in texts if "Permission is hereby granted, free of charge" in t and "THE SOFTWARE IS PROVIDED" in t)
mit = mit[mit.index("Permission is hereby"):]
parts.append("Ohne eigene Lizenzdatei. Es gilt die jeweils genannte Lizenz:\n\n" + "\n".join(missing) + "\n\nMIT-Lizenz:\n\n" + mit)
pathlib.Path(sys.argv[1]).write_text(("\n\n" + "=" * 100 + "\n\n").join(p.strip() for p in parts) + "\n")
print(f"{len(packages)} Bausteine, {len(missing)} ohne Lizenzdatei:", *[m.split(",")[0] for m in missing], sep="\n  ")
