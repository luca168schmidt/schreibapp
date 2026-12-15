# Schreibapp

Handschrift-Notiz-App in Rust für Stifteingabe (Surface Pen, Wacom, Touch-Displays mit Stift),
inspiriert von GoodNotes. Alle Daten bleiben lokal.

> Stand: **Meilenstein 3** – Radierer (punktuell/ganzer Strich), Durchstreichen-Löschen; dazu aus M1/M2:
> GPU-Schreibfläche, Stifteingabe mit Druck/Neigung/Radierer-Rückseite, Stifttypen, Farben, Glättung, Rückgängig/Wiederholen. Den vollständigen Plan findest du in [docs/PLAN.md](docs/PLAN.md).

## Funktionen (aktueller Stand)

| Bereich | Status |
|---|---|
| Fenster mit GPU-Rendering (wgpu, 4× MSAA, niedrige Latenz ohne VSync-Warten) | ✅ |
| Stifteingabe über die Windows Pointer API: Druck, Neigung, Radierer-Rückseite, Seitentaste, alle Zwischenpunkte | ✅ |
| Maus/Touchpad als Fallback (konstanter Druck); Finger verschiebt die Ansicht | ✅ |
| Druckabhängige Strichbreite, Farbe, Breite, Drucksensitivität | ✅ |
| Zoom (Strg+Mausrad, Pinch) und Scrollen | ✅ |
| Speichern/Öffnen im eigenen Format `.snote` (atomar), Nachfrage bei ungespeicherten Änderungen | ✅ |
| Stift-Diagnose in der Statusleiste (Druck, Neigung, Radierer, Abtastrate) | ✅ |
| Stifte: Füller (Federwinkel), Kugelschreiber, Bleistift (Körnung), Textmarker (hinter der Schrift, ohne Nachdunkeln) | ✅ |
| Farbwähler mit Hex-Eingabe, Favoriten-Farben, Stift-Presets (werden gespeichert) | ✅ |
| Handschriftglättung 0–100 % (Live-Stabilisierung + Catmull-Rom) | ✅ |
| Rückgängig/Wiederholen, unbegrenzt pro Dokument | ✅ |
| Radierer: punktuell (Strich wird geteilt, Standard) oder ganzer Strich, einstellbare Größe | ✅ |
| Radierer-Rückseite des Stifts radiert automatisch mit dem zuletzt gewählten Modus | ✅ |
| Durchstreichen-Löschen (Kritzeln über Geschriebenem), an/aus, Empfindlichkeit | ✅ |
| Radierer flüssig auch bei großem Kreis; Vorschau als Systemzeiger ohne Nachlauf | ✅ |
| Mehrere Seiten: einfügen, duplizieren, löschen, umsortieren (Ziehen), alles rückgängig machbar | ✅ |
| Papiervorlagen: Blanko, Liniert, Kariert, Gepunktet, Millimeter, Notenlinien, Cornell; Abstand, Papier-/Linienfarbe; jederzeit änderbar (eine oder alle Seiten) | ✅ |
| Formate A4, A5, US Letter, Endlos (wächst beim Schreiben) | ✅ |
| Seitenleiste mit Miniaturen (ein-/ausblendbar) | ✅ |
| PDF-Import/-Export | Meilenstein 5 |
| Tabs, Bibliothek, Autosave | Meilenstein 6 |
| Formerkennung, Lasso, Bilder, Text | Meilenstein 7 |
| Koordinatensysteme, Vorlagen, Komfort | Meilenstein 8 |

## Bedienung

| Aktion | Eingabe |
|---|---|
| Schreiben | Stift oder linke Maustaste auf der Seite |
| Ansicht verschieben | Mausrad / Touchpad / ein Finger |
| Zoomen | Strg + Mausrad, Pinch-Geste, Buttons „−“/„+“ |
| Seitenbreite einpassen | Strg+0 |
| Neu / Öffnen / Speichern / Speichern unter | Strg+N / Strg+O / Strg+S / Strg+Umschalt+S |
| Rückgängig / Wiederholen | Strg+Z / Strg+Y oder Strg+Umschalt+Z |
| Favoriten-Farbe entfernen | Rechtsklick auf das Farbfeld |
| Radieren | Stift umdrehen (Radierer-Rückseite) oder Werkzeug „Radierer“ |
| Striche löschen per Geste | Schnell hin und her über das Geschriebene kritzeln |

Einstellungen (Stifte, Favoriten, Presets, Glättung) liegen unter Windows in
`%APPDATA%\Schreibapp\Schreibapp\config\settings.json`.

Eine `.snote`-Datei kann auch direkt beim Start übergeben werden: `schreibapp.exe datei.snote`.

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
| `ink-app` | eframe/egui-Anwendung |

## Lizenz

MIT OR Apache-2.0
