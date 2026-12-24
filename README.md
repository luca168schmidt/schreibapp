# Schreibapp

Handschrift-Notiz-App in Rust für Stifteingabe (Surface Pen, Wacom, Touch-Displays mit Stift),
inspiriert von GoodNotes. Alle Daten bleiben lokal.

> Stand: **Dezember 2026** – Meilensteine 1–8 und die Funktionen aus „Teil B“ (Zeichenhilfen, PDF-Werkzeuge,
> Lernmodus, Vorlagen, Schwärzen u. a.). Aktueller Stand und Testanleitungen: [PROGRESS.md](PROGRESS.md),
> Entscheidungen: [DECISIONS.md](DECISIONS.md), ursprünglicher Plan: [docs/PLAN.md](docs/PLAN.md).

## Funktionen (aktueller Stand)

| Bereich | Status |
|---|---|
| Fenster mit GPU-Rendering (wgpu, 4× MSAA, niedrige Latenz ohne VSync-Warten) | ✅ |
| Stifteingabe über die Windows Pointer API: Druck, Neigung, Radierer-Rückseite, Seitentaste, alle Zwischenpunkte | ✅ |
| Maus/Touchpad als Fallback (konstanter Druck); Finger verschiebt die Ansicht | ✅ |
| Druckabhängige Strichbreite, Farbe, Breite, Drucksensitivität | ✅ |
| Zoom (Strg+Mausrad, Pinch) und Scrollen | ✅ |
| Eigenes Dateiformat `.snote` (atomar gespeichert) | ✅ |
| Stift-Diagnose in der Statusleiste (Druck, Neigung, Radierer, Abtastrate) | ✅ |
| Stifte: Füller (Federwinkel), Kugelschreiber, Bleistift (Körnung), Textmarker (hinter der Schrift, ohne Nachdunkeln) | ✅ |
| Farbwähler mit Hex-Eingabe, Favoriten-Farben, Stift-Presets (werden gespeichert) | ✅ |
| Handschriftglättung 0–100 % (Live-Stabilisierung + Catmull-Rom) | ✅ |
| Rückgängig/Wiederholen, unbegrenzt pro Dokument | ✅ |
| Radierer: punktuell (Strich wird geteilt, Standard) oder ganzer Strich, einstellbare Größe | ✅ |
| Radierer-Rückseite des Stifts radiert automatisch mit dem zuletzt gewählten Modus | ✅ |
| Durchstreichen-Löschen (Kritzeln über Geschriebenem), an/aus, Empfindlichkeit | ✅ |
| Radierer flüssig auch bei großem Kreis; Vorschau-Kreis mit Positionsvorhersage | ✅ |
| Mehrere Seiten: einfügen, duplizieren, löschen, umsortieren (Ziehen), alles rückgängig machbar | ✅ |
| Papiervorlagen: Blanko, Liniert, Kariert, Gepunktet, Millimeter, Notenlinien, Cornell; Abstand, Papier-/Linienfarbe (auch frei wählbar); jederzeit änderbar (Seite, Auswahl oder alle) | ✅ |
| Formate A4, A5, US Letter, eigenes Maß, Hoch-/Querformat, Endlos (wächst beim Schreiben und Scrollen) | ✅ |
| Seitenleiste mit Miniaturen (ein-/ausblendbar), Mehrfachauswahl | ✅ |
| PDF importieren (auch per Ziehen), scharf bei jedem Zoom, leere Seiten dazwischen | ✅ |
| Export als PDF (Striche als Vektoren, Originaltext bleibt erhalten) und PNG | ✅ |
| Textsuche im PDF mit Hervorhebung | ✅ |
| Tabs (umsortierbar, beim Start wieder geöffnet) | ✅ |
| Bibliothek mit Ordnern und Vorschaubildern, Umbenennen/Verschieben/Papierkorb, Speicherordner wählbar | ✅ |
| Autosave, Absturz-Wiederherstellung (Journal), rotierende Backups | ✅ |
| Formerkennung: Linie, Pfeil, Kreis, Ellipse, Dreieck, Rechteck, Vieleck (Strich zeichnen, Stift kurz halten) | ✅ |
| Lasso: verschieben, skalieren, drehen, umfärben, kopieren, ausschneiden, einfügen, duplizieren, löschen | ✅ |
| Bilder: einfügen (Menü, Ziehen, Strg+V), verschieben/skalieren/drehen, verlustfrei zuschneiden, im Export | ✅ |
| Textfelder: Größe, Farbe, Umbruch; per Lasso verschieben/skalieren/drehen; als echter Text im PDF | ✅ |
| Koordinatensystem, Tabelle, Zahlenstrahl einfügen (mit Vorschau, danach frei bearbeitbar) | ✅ |
| Lineal: verschieben, drehen (15°-Raster), Striche an der Kante werden exakt gerade | ✅ |
| Laserpointer (verblassende Leuchtspur, wird nicht gespeichert) | ✅ |
| Präsentationsmodus: Vollbild, ganze Seite, Blättern mit Pfeilen/Leertaste | ✅ |
| Hell/Dunkel/Wie Windows, Einstellungen-Dialog | ✅ |
| Frei belegbare Tastenkürzel | ✅ |
| Sticker: Auswahl speichern und wieder einfügen | ✅ |
| Ebenen | zurückgestellt (Format kann es schon) |

## Bedienung

| Aktion | Eingabe |
|---|---|
| Schreiben | Stift oder linke Maustaste auf der Seite |
| Ansicht verschieben | Mausrad / Touchpad / ein Finger |
| Zoomen | Strg + Mausrad, Pinch-Geste, Buttons „−“/„+“ |
| Seitenbreite einpassen | Strg+0 |
| Werkzeuge Stift / Radierer / Lasso / Text / Lineal | P / E / L / T / R |
| Präsentieren an/aus, darin blättern | F5; Pfeiltasten, Bild↑/↓, Leertaste; Esc beendet |
| Seitenleiste ein/aus | Strg+B |
| Neue Notiz / Öffnen / Sofort speichern / Speichern unter | Strg+N / Strg+O / Strg+S / Strg+Umschalt+S |
| Tab schließen / nächster / vorheriger Tab | Strg+W / Strg+Tab / Strg+Umschalt+Tab |
| Rückgängig / Wiederholen | Strg+Z / Strg+Y oder Strg+Umschalt+Z |
| Lasso-Auswahl kopieren / ausschneiden / einfügen / duplizieren | Strg+C / Strg+X / Strg+V / Strg+D |
| Lasso-Auswahl löschen / aufheben | Entf / Esc |
| Eigene Farbe, Sticker, Preset oder Vorlage löschen | lange drücken (0,5 s) oder Rechtsklick; Standardfarben bleiben |
| Menü für Seite, Tab oder Notiz; Einstellungen eines Werkzeugs | lange drücken oder Rechtsklick |
| Seiten und Tabs umsortieren, Notiz in einen Ordner | mit der Maus ziehen; mit Finger oder Stift halten, dann ziehen |
| Textfeld bearbeiten | Doppeltipp mit dem Finger oder Text-Werkzeug |
| Radieren | Stift umdrehen (Radierer-Rückseite) oder Werkzeug „Radierer“ |
| Striche löschen per Geste | Schnell hin und her über das Geschriebene kritzeln |
| Gerade Linie | Lineal einblenden und an seiner Kante entlang schreiben, oder Strich zeichnen und kurz halten |

Alle Kürzel außer Kopieren/Ausschneiden/Einfügen/Entf/Strg+D/Strg+Tab lassen sich unter
⋯ → Einstellungen … → Tastenkürzel ändern (Taste antippen, neue Kombination drücken).

Einstellungen (Stifte, Favoriten, Presets, Glättung, Erscheinungsbild, Tastenkürzel) liegen unter Windows in
`%APPDATA%\Schreibapp\Schreibapp\config\settings.json`.

Notizen liegen standardmäßig in `Dokumente\Schreibapp-Notizen` (änderbar in der Bibliothek) und
werden automatisch gespeichert. Aus anderen Ordnern geöffnete Dateien werden genau dort geändert;
Änderungen durch andere Programme übernimmt die App. Absturz-Journale liegen unter
`%LOCALAPPDATA%\Schreibapp\Schreibapp\data\recovery\`, Backups, Papierkorb, Sticker und
unbeschriebene Originale von PDFs unter
`<Speicherordner>\.schreibapp\`.

Eine `.snote`- oder `.pdf`-Datei kann auch direkt beim Start übergeben werden:
`schreibapp.exe datei.snote` bzw. `schreibapp.exe skript.pdf`. Beides lässt sich auch ins
Fenster ziehen.

### PDF-Funktionen

Die PDF-Funktionen brauchen `pdfium.dll` neben der `schreibapp.exe`. Einmalig holen:

```powershell
tools\pdfium-holen.cmd
```

Das Skript lädt die vorgebauten Binärdateien von
[bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries) (Apache-2.0/BSD) nach
`vendor\pdfium\win-x64\` (für die Tests) und nach `target\release\`. Fehlt die Bibliothek, läuft
die App ohne PDF-Funktionen weiter und sagt das an den Knöpfen. Ein Beispiel-PDF zum Ausprobieren:
`cargo run --release -p ink-pdf --example beispiel_pdf -- beispiel.pdf`.

## Bauen

Voraussetzung: Rust stable (≥ 1.90) über <https://rustup.rs>.

### Windows (empfohlen: MSVC)

1. Visual Studio Build Tools mit „Desktopentwicklung mit C++“ installieren
   (`winget install Microsoft.VisualStudio.2022.BuildTools`), dann Rust per rustup.
2. Im Projektordner:

```powershell
cargo run --release
```

Die fertige Datei liegt in `target\release\schreibapp.exe`.

### Linux

Benötigt X11- bzw. Wayland-Bibliotheken (`libxkbcommon-x11`, `libxcursor`, `libxrandr`, `libxi`) und
einen Vulkan- oder OpenGL-Treiber.

```bash
cargo run --release
```

### Cross-Compile Linux → Windows

```bash
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

## Entwicklung

```bash
cargo build
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
# Windows-spezifischen Code auch unter Linux prüfen:
rustup target add x86_64-pc-windows-msvc
cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings
```

Bricht der Windows-Clippy-Lauf unter Linux im C-Code der Benchmark-Abhängigkeit `alloca` ab (`malloc.h` fehlt),
reicht für die Prüfung ein Platzhalter:

```bash
mkdir -p /tmp/winstub && echo '#define _alloca __builtin_alloca' > /tmp/winstub/malloc.h
export CC_x86_64_pc_windows_msvc=clang AR_x86_64_pc_windows_msvc=llvm-lib
export CFLAGS_x86_64_pc_windows_msvc="-I/tmp/winstub"
```

Regeln: kein `unwrap`/`expect`/`panic` im Produktivcode (per Clippy erzwungen), `unsafe` nur im
Windows-Backend von `ink-input`.

Log-Ausgabe steuern: `RUST_LOG=debug cargo run`.

### Performance (Radierer)

```bash
cargo bench -p ink-core --bench erase                       # criterion: alt vs. neu
cargo run --release -p ink-core --example erase_profile     # Zeit pro Phase
```

Testseite: 1 728 Striche / 69 120 Punkte, Radierbewegung mit 240 Stift-Ereignissen
(4 pro Frame). Radieren läuft über `ink_core::erase_session::EraseStroke` (Kapsel pro
Ereignis, Bounding-Box-Cache, Teilung in der Liste, ein minimaler Undo-Schritt), die
Netze über `ink_core::mesh_cache::ChunkedMesh` (Blöcke à 32 Striche, nur geänderte
Blöcke werden neu tesselliert und hochgeladen).

## Aufbau

| Crate | Aufgabe |
|---|---|
| `ink-core` | Datenmodell, Geometrie, Tessellierung (ohne GUI/I/O, voll getestet) |
| `ink-format` | Dateiformat `.snote` – siehe [docs/FILEFORMAT.md](docs/FILEFORMAT.md) |
| `ink-input` | Stifteingabe (Windows Pointer API, Fallback über egui) |
| `ink-render` | wgpu-Renderer der Schreibfläche |
| `ink-pdf` | pdfium-Anbindung: Kacheln rendern (eigener Thread), Export PDF/PNG, Textsuche |
| `ink-app` | eframe/egui-Anwendung |

## Lizenz

MIT OR Apache-2.0
