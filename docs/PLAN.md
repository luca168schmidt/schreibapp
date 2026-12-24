# PLAN.md – Handschrift-Notiz-App in Rust (Arbeitstitel „Schreibapp“)

Stand: 15.12.2026 · Status: **freigegeben** (15.12.2026)
Zielplattform: Windows 10/11 (Surface + Surface Pen, Wacom), sekundär Linux/macOS.
Toolchain: Rust stable (aktuell 1.97), Edition 2024.

Annahmen, die noch bestätigt werden müssen, sind mit **[A]** markiert.

> Hinweis (22.12.2026): Das ist der ursprüngliche Plan. `ink-raster` und `xtask` wurden nie angelegt: PNG-Export läuft
> über pdfium, Miniaturen über den normalen Renderer, pdfium holt `tools\pdfium-holen.cmd`.
> Die tatsächliche Modulstruktur steht in der [README](../README.md).

---

## 1. Technologie-Entscheidungen

### 1.1 GUI + Rendering: `eframe`/`egui` 0.38 mit `wgpu`-Backend + eigener wgpu-Canvas

| Option | Pro | Contra |
|---|---|---|
| **egui/eframe + eigener wgpu-Paint-Callback** (gewählt) | Reife, schnelle UI für Toolbars, Dialoge, Tabs, Einstellungen; Canvas läuft als eigener wgpu-Renderpass (`egui_wgpu::CallbackTrait`) mit eigenen Shadern, Vertexbuffern und Texturen; ein Prozess, ein Fenster, plattformübergreifend | Immediate-Mode-UI muss man diszipliniert halten (Zustand nicht in der UI) |
| Vello / Xilem | Sehr schönes 2D-Vektorrendering | UI-Framework noch jung, viel Eigenbau für Widgets |
| Slint | Schöne deklarative UI | Eigener Canvas mit GPU-Zugriff umständlicher, Lizenz (GPL/kommerziell) |
| Iced | Gute Architektur (Elm) | Weniger Kontrolle über latenzkritische Eingabe, Canvas langsamer |
| Tauri/Web | Schnell gebaut | Nicht „nativ Rust“, Stiftlatenz und Pointer-API schlechter |

Begründung: Die Schreibfläche ist das einzige wirklich performancekritische Element. Sie bekommt einen
**eigenen wgpu-Renderer** (instanzierte Dreiecksstreifen pro Strich, Tiles als Texturen), während egui
nur die Bedienoberfläche zeichnet. So haben wir volle GPU-Kontrolle und trotzdem eine produktive UI.

Latenz-Maßnahmen:
- Present-Mode `Mailbox`/`Immediate` wenn verfügbar (statt FIFO-VSync), konfigurierbar.
- Der aktuell gezeichnete Strich („wet ink“) wird separat und als letztes gerendert; fertige Striche
  liegen in einem gecachten Seiten-Layer (Textur), der nur bei Änderungen neu gebaut wird.
- Eingabe-Events werden mit allen Zwischenpunkten (Coalesced Points / `GetPointerInfoHistory`)
  ausgewertet, nicht nur einer pro Frame.
- Später optional: Vorhersage der nächsten 1–2 Punkte (Prediction) wie bei Windows Ink.

### 1.2 Stifteingabe: winit-Touch + Windows-Pointer-API-Hook

eframe 0.38 nutzt winit 0.30. winit liefert Stiftpunkte als `Touch` mit Druck (`Force`), aber **keine
Neigung und keine Radierer-Erkennung**. Deshalb:

- Crate `ink-input` mit Trait `PenSource` und plattformspezifischen Backends.
- **Windows-Backend** (`windows` 0.101): Fenster-Subclassing (`SetWindowSubclass`) auf das HWND von eframe,
  Auswertung von `WM_POINTERDOWN/UPDATE/UP` mit `GetPointerPenInfoHistory` →
  Druck (0–1024), `tiltX/tiltY`, Rotation, `PEN_FLAG_ERASER`/`PEN_FLAG_INVERTED` (Radierer-Rückseite),
  `PEN_FLAG_BARREL` (Seitentaste), Zeitstempel. `EnableMouseInPointer` bleibt aus.
- Die Punkte gehen über einen lock-freien Kanal (`crossbeam-channel`) an die App;
  **Eingabe ist damit vom Rendern getrennt**.
- Fallback-Backend (Linux/macOS): winit-Touch/Maus mit Druck wo vorhanden, ohne Neigung.
- Handflächenerkennung: Touch-Events werden ignoriert, solange ein Stift in Reichweite ist
  (`WM_POINTERENTER`/Hover).
- Wechsel auf winit 0.31 (bringt native Stift-Events), sobald eframe es unterstützt.

### 1.3 PDF: `pdfium-render` 0.9 (Rendern, Text, Export)

- Rendern von PDF-Seiten zu Bitmaps in Tiles (256×256 bzw. 512×512 px) auf einem Worker-Thread.
- Textextraktion/-suche über `PdfPageText` (Zusatzfunktion).
- **Export**: Annotationen werden als echte Vektor-Pfadobjekte (`PdfPagePathObject`) in die Seiten
  geschrieben (Textmarker mit Transparenz/Multiply), Bilder als Image-Objekte, Text als Textobjekte.
  Leere/Vorlagen-Seiten werden als neue PDF-Seiten mit gezeichnetem Hintergrund erzeugt.
  So brauchen wir **nur eine PDF-Bibliothek**.
- Pdfium wird als `pdfium.dll` neben die .exe gelegt (vorgebaute Binaries von
  `bblanchon/pdfium-binaries`, Apache-2.0/BSD). Das Build-Skript `xtask fetch-pdfium` lädt sie.
- Alternative falls nötig: `hayro` (reines Rust, Rendering) + `krilla`/`pdf-writer` (Export). Wird
  nicht als Standard gewählt, weil pdfium deutlich ausgereifter ist.

### 1.4 Weitere Crates

| Zweck | Crate | Begründung |
|---|---|---|
| Serialisierung | `serde`, `serde_json`, `rmp-serde` | JSON für Metadaten (lesbar), MessagePack für Strichdaten (kompakt, schnell) |
| Containerformat | `zip` 9 | Standard-Archiv, mit jedem Tool inspizierbar |
| Geometrie | `kurbo` 0.13 | Bézier-Kurven, Affine-Transformationen, Hit-Tests |
| Tessellierung | eigene Strich-Tessellierung + `lyon` für Formen/Füllungen | variable Breite pro Punkt braucht eigenen Code, lyon für Polygone/Kreise |
| Räumlicher Index | `rstar` 0.14 | R-Baum für Radierer, Lasso, Durchstreichen, Sichtbarkeit |
| Rasterexport (PNG), Thumbnails | `tiny-skia` 0.12, `image` 0.25 | CPU-Rendering ohne GPU, auch in Tests |
| Dateidialoge | `rfd` 0.18 | native Dialoge |
| Zwischenablage | `arboard` | Bilder + Text |
| Pfade | `directories` 6 | Standard-Konfig-Ordner |
| Fehler | `thiserror` (Bibliotheken), `anyhow` (nur App-Rand) | kein `unwrap` im Produktivcode, Clippy-Lint `unwrap_used = deny` |
| Logging | `tracing`, `tracing-subscriber`, `tracing-appender` | Log-Datei für Absturzanalyse |
| IDs | `uuid` v7 | zeitlich sortierbar, stabil über Speichern hinweg |
| Tests | `proptest`, `insta` | Property-Tests für Geometrie, Snapshot-Tests für Dateiformat |

---

## 2. Workspace- und Modulstruktur

```
schreibapp/
├─ Cargo.toml                 (Workspace, gemeinsame Lints: unwrap_used/expect_used = deny)
├─ crates/
│  ├─ ink-core/               reine Logik, keine GUI, kein I/O → 100 % testbar
│  │  ├─ geom.rs              Punkte, Rechtecke, Transformationen (kurbo)
│  │  ├─ stroke.rs            Stroke, StrokePoint, Stil
│  │  ├─ smoothing.rs         Stabilisierung + Catmull-Rom
│  │  ├─ eraser.rs            ganzer Strich / pixelgenau (Strich teilen)
│  │  ├─ scribble.rs          Durchstreichen-Erkennung
│  │  ├─ shapes/              Formerkennung (Linie, Pfeil, Rechteck, Ellipse, Dreieck, Polygon)
│  │  ├─ document.rs          Document, Page, Layer, Elemente
│  │  ├─ paper.rs             Papiervorlagen + Parameter
│  │  ├─ selection.rs         Lasso, Hit-Tests
│  │  ├─ history.rs           Undo/Redo (Command-Pattern)
│  │  └─ spatial.rs           R-Baum pro Seite
│  ├─ ink-format/             Dateiformat .snote (Lesen, Schreiben, Migration, Autosave-Journal)
│  ├─ ink-render/             wgpu-Renderer: Tessellierung, Shader, Seiten-/Tile-Cache, Hintergründe
│  ├─ ink-raster/             CPU-Renderer (tiny-skia) für PNG-Export und Thumbnails
│  ├─ ink-pdf/                pdfium-Wrapper: Import, Tile-Rendering (Worker), Export, Textsuche
│  ├─ ink-input/              Stifteingabe (Windows Pointer API, Fallback winit)
│  └─ ink-app/                eframe-App: Tabs, Bibliothek, Werkzeuge, Einstellungen, Shortcuts
└─ xtask/                     Hilfsbefehle (pdfium laden, Release bauen)
```

Abhängigkeitsrichtung: `ink-app → {ink-render, ink-pdf, ink-input, ink-format, ink-raster} → ink-core`.
`ink-core` kennt weder wgpu noch pdfium.

Threads:
1. **UI-/Render-Thread** (eframe): zeichnet UI und Canvas.
2. **Eingabe**: Pointer-Nachrichten kommen im Fenster-Thread an, werden sofort in einen Kanal gelegt.
3. **PDF-Worker**: rendert Tiles nach Priorität (sichtbar > Nachbarseiten > Thumbnails).
4. **I/O-Worker**: Autosave, Thumbnails, Backups.

---

## 3. Datenmodell (ink-core)

```rust
struct Document {
    id: Uuid, title: String, created: Timestamp, modified: Timestamp,
    pages: Vec<Page>,                 // Reihenfolge = Vec-Reihenfolge
    assets: AssetTable,               // Original-PDF(s), Bilder (per Hash)
    settings: DocSettings,            // Scroll-Richtung, Standardvorlage
}

struct Page {
    id: Uuid,
    size: PageSize,                   // A4/A5/Letter/Custom in pt, oder Endless{width}
    background: Background,           // getrennte Ebene, jederzeit änderbar
    layers: Vec<Layer>,               // mind. 1; Ebenen-Feature nutzt mehrere
}

enum Background {
    Paper(PaperTemplate),             // Vorlage + Papierfarbe
    Pdf { asset: AssetId, page_index: u32, paper: Option<PaperTemplate> },
}

struct PaperTemplate {
    kind: PaperKind,                  // Blank, Lined, Grid, Dotted, Millimeter, Music, Cornell
    spacing_mm: f32, line_color: Rgba, paper_color: Rgba, margin: Option<f32>,
}

struct Layer { id: Uuid, name: String, visible: bool, locked: bool, items: Vec<Item> }

enum Item {                           // jede Item hat id + z-Ordnung über Position im Vec
    Stroke(Stroke),
    Shape(Shape),                     // erkannte/eingefügte Formen, parametrisch editierbar
    Image(ImageItem),                 // asset, Transform, Zuschnitt (crop rect)
    Text(TextBox),                    // Inhalt, Schrift, Größe, Farbe, Rahmen
    Template(TemplateItem),           // Koordinatensystem, Tabelle, Zahlenstrahl ... (parametrisch)
}

struct Stroke {
    id: Uuid,
    style: StrokeStyle,               // Tool (Füller/Kugelschreiber/Bleistift/Textmarker), Farbe, Breite,
                                      // Drucksensitivität, Glättung
    points: Vec<StrokePoint>,         // geglättete Punkte (Seitenkoordinaten in pt)
    bbox: Rect,                       // gecacht
}

struct StrokePoint { x: f32, y: f32, pressure: f32, tilt_x: i8, tilt_y: i8, t_ms: u32 }
```

Wichtige Regeln:
- Alle Koordinaten in **PDF-Punkten (1/72 Zoll) relativ zur Seite**, unabhängig vom Zoom.
- Strich wird als **Vektordaten** gespeichert; die Breite pro Punkt wird beim Tessellieren aus
  Druck × Stil berechnet (Stil später änderbar, z. B. Farbe per Lasso).
- Textmarker: eigener Render-Durchgang **unter** der normalen Tinte (Multiply-Blending).
- Undo/Redo: `Command`-Enum (AddItems, RemoveItems, ReplaceItems, TransformItems, PageOps,
  ChangeBackground ...) mit `apply`/`revert`; unbegrenzter Stapel pro Dokument (nicht persistent).
- Radierer pixelgenau: Kreis-Hit-Test gegen Segmente → Punkte innerhalb werden entfernt,
  Schnittpunkte interpoliert, Strich wird in 0..n neue Striche geteilt (ein Command).

---

## 4. Dateiformat `.snote` (Version 1)

ZIP-Archiv (Bilder/PDFs `Stored`, Daten `Deflate`):

```
mein-dokument.snote
├─ mimetype                    "application/x-schreibapp-note" (erste Datei, unkomprimiert)
├─ manifest.json               { "format": "schreibapp", "version": 1, "app_version": "0.1.0",
│                                "created": ..., "modified": ..., "page_order": [uuid, ...] }
├─ document.json               Titel, Einstellungen, Seiten-Metadaten (Größe, Hintergrund, Ebenen)
├─ pages/<page-uuid>.msgpack   Items einer Seite (Strokes kompakt als MessagePack)
├─ assets/<sha256>.pdf         Original-PDF(s), unverändert
├─ assets/<sha256>.png|jpg     eingefügte Bilder
└─ thumbnails/cover.png        Vorschaubild für die Bibliothek (+ optional pro Seite)
```

- **Versionierung**: `manifest.version` (Ganzzahl). Beim Laden laufen Migrationen `v1→v2→…`.
  Unbekannte Felder werden ignoriert (`#[serde(default)]`), neuere Hauptversionen werden
  mit klarer Fehlermeldung abgelehnt statt falsch gelesen.
- **Atomares Speichern**: in `datei.snote.tmp` schreiben, `fsync`, dann umbenennen.
- **Absturzsicherung**: Journal `datei.snote.journal` (append-only, ein MessagePack-Datensatz pro
  Command) im Ordner `<Speicherordner>/.schreibapp/recovery/`. Autosave alle N Sekunden bzw. nach
  Leerlauf schreibt die volle Datei und leert das Journal. Beim Start: Journal vorhanden →
  Wiederherstellen anbieten.
- **Backups (Zusatz)**: rotierende Kopien in `.schreibapp/backups/` (z. B. letzte 10).
- Formatdokumentation: `docs/FILEFORMAT.md` im Repo.

Bibliothek = normaler Ordnerbaum im Speicherordner; Ordner der App = echte Ordner auf der Platte.
App-Einstellungen (Speicherordner, Shortcuts, Favoriten, Presets, offene Tabs) in
`%APPDATA%\Schreibapp\settings.json`.

---

## 5. Rendering-Pipeline (ink-render)

1. **Sichtbarkeit**: Nur Seiten im Viewport (+1 Seite Puffer) werden gezeichnet.
2. **Hintergrund**: Papiervorlagen als Fragment-Shader (Linien/Gitter/Punkte prozedural, scharf
   bei jedem Zoom, kostet keinen Speicher). PDF-Hintergrund als Tiles aus dem LRU-Tile-Cache
   (Schlüssel: Asset, Seite, Zoomstufe als 2er-Potenz, Tile-Index); bis das scharfe Tile da ist,
   wird das nächstniedrigere skaliert angezeigt.
3. **Ink-Layer**: Striche werden einmal pro Strich tesselliert (Dreiecksstreifen mit runden
   Kappen, Breite aus Druck) und in GPU-Buffern pro Seite gehalten; Änderungen erneuern nur
   betroffene Striche. Bleistift: Textur-Shader mit Körnung. Textmarker: eigener Pass darunter.
4. **Wet Ink**: aktiver Strich wird jedes Frame neu und zuletzt gezeichnet.
5. **MSAA 4×** für glatte Kanten.
6. Thumbnails/PNG-Export über `ink-raster` (tiny-skia) – identische Tessellierungsparameter.

---

## 6. Algorithmen (alle in ink-core, mit Unit-Tests)

- **Glättung (0–100 %)**: Kombination aus (a) Echtzeit-Stabilisierung (gleitender, gewichteter
  Mittelwert / „Lazy Brush“-Ansatz, Stärke = Regler) und (b) Catmull-Rom-Resampling (zentripetal)
  nach Strichende. Tests: Rauschunterdrückung, Endpunkte bleiben erhalten, 0 % = Identität.
- **Durchstreichen**: Strich mit vielen Richtungswechseln (> k Umkehrungen) auf kleiner Fläche,
  hohe Pfadlänge/BBox-Diagonale-Quote → überlappende Striche (Anteil der Abdeckung ≥ Schwelle)
  werden gelöscht. Empfindlichkeit verschiebt die Schwellen.
- **Formerkennung** (Auslösen nach Halten ≥ 400 ms ohne Bewegung): Vereinfachung mit
  Ramer-Douglas-Peucker, dann Klassifikation: Linie (Fehler zur Ausgleichsgeraden), Ellipse/Kreis
  (Fit + Fehler), Polygon (Anzahl Ecken nach RDP, Schließung) → Dreieck/Rechteck (Winkel ≈ 90°)
  → Pfeil (Linie + zwei kurze Schenkel am Ende). Toleranz-Regler skaliert die Fehlergrenzen.
- **Radierer pixelgenau**: siehe Datenmodell; Tests für Teilung in 0/1/2/n Teile, Rand-Fälle.

---

## 7. UI-Konzept (Kurzfassung)

- Oben: **Tab-Leiste** (Dokumente, umsortierbar, schließbar, „+“ → Bibliothek).
- Darunter: **Werkzeugleiste** (Stifte mit Presets, Radierer, Textmarker, Lasso, Formen, Text,
  Bild, Lineal, Rückgängig/Wiederholen, Farbfavoriten).
- Links: **Seitenleiste** mit Miniaturen (ein-/ausblendbar, Drag & Drop).
- Mitte: Canvas (Scrollen vertikal oder horizontal, Zoom per Pinch / Strg+Rad).
- Einstellungen als eigener Tab/Dialog; Hell-/Dunkelmodus (Papier bleibt hell, außer man wählt
  eine dunkle Papierfarbe).
- UI-Sprache Deutsch **[A]**, Texte zentral in einer Datei, damit Englisch später leicht geht.

---

## 8. Meilensteine

Jeder Meilenstein endet mit: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`
grün, kurzer Zusammenfassung + Testanleitung für dich.

| # | Inhalt | Ergebnis zum Ausprobieren |
|---|---|---|
| **M1** | Workspace, Lints, CI-Skript; Fenster mit eframe/wgpu; Canvas mit einer Seite; Windows-Pointer-Backend (Druck, Neigung, Radierer-Flag erkannt + im Debug-Overlay angezeigt); Strich-Tessellierung mit Druck; `.snote` v1 Speichern/Laden; Tests fürs Format | Auf dem Surface schreiben, Druck sichtbar, Datei speichern/öffnen |
| **M2** | Stifttypen (Füller, Kugelschreiber, Bleistift, Textmarker), Farbwähler + Hex, Favoriten, Presets, Breite/Drucksensitivität, Glättungsregler, Undo/Redo, Zoom/Scroll | Unterschiedliche Stifte vergleichen, Strg+Z/Y |
| **M3** | Radierer (punktuell mit Teilung als Standard, „ganzer Strich“ umschaltbar, Details siehe 8.1), Größe, automatische Aktivierung über Stift-Rückseite, Durchstreichen-Löschen (ein/aus, Empfindlichkeit); R-Baum | Mit Stift-Rückseite radieren, Kritzeln löscht |
| **M4** | Mehrere Seiten, Papiervorlagen (alle inkl. Noten + Cornell), nachträglich änderbar, Formate inkl. endlos, Seiten hinzufügen/löschen/duplizieren/umsortieren, Seitenleiste mit Miniaturen | Vorlage auf beschriebener Seite wechseln |
| **M5** | PDF-Import, Tile-Rendering im Worker, leere Seiten dazwischen, Export als PDF (Vektor-Annotationen) und PNG, Textsuche (Zusatz) | PDF annotieren und exportiert in Acrobat/Browser prüfen |
| **M6** | Tabs (umsortieren, Wiederherstellen beim Start), Bibliothek mit Ordnern + Vorschaubildern, Speicherordner in Einstellungen, Autosave + Journal-Wiederherstellung, Backups (Zusatz) | App während des Schreibens beenden (Taskmanager) → Wiederherstellung |
| **M7** | Formerkennung (halten), editierbare Formen, Lasso (verschieben/skalieren/drehen/Farbe/Kopieren/Ausschneiden/Einfügen/Löschen), Bilder (Drag & Drop, Zwischenablage, Zuschnitt), Textfelder | Kreis zeichnen + halten → Ellipse |
| **M8** | Koordinatensysteme + weitere Vorlagen-Elemente, Sticker (Zusatz), anpassbare Shortcuts, Hell/Dunkel, Lineal, Präsentationsmodus/Laserpointer, Ebenen (optional), README-Feinschliff | Komplettes Feature-Set |
| später | OCR/Handschrifterkennung (z. B. Windows.Media.Ocr / Windows Ink Analysis), Suche in Handschrift | – |

---

### 8.1 Verbindliche Anforderungen für Meilenstein 3 (ergänzt am 15.12.2026 nach Lucas Test)

**Radierer**
- Standard-Radiermodus ist **punktuell**: Gelöscht wird nur der Teil eines Strichs, den der
  Radierer tatsächlich berührt. Der Strich wird dabei in Teilstriche aufgeteilt, der Rest bleibt
  unverändert (Stil, Druck- und Neigungswerte der verbleibenden Punkte bleiben erhalten; an den
  Schnittkanten werden Punkte interpoliert).
- „Ganzen Strich löschen“ gibt es nur als **zusätzlichen, umschaltbaren Modus**.
- Die **Radierer-Rückseite** des Stifts nutzt automatisch den **zuletzt gewählten Radiermodus**
  (der Modus wird in den Einstellungen gespeichert).
- Radierergröße einstellbar.

**Durchstreichen-Löschen**
- Schnelles Hin-und-her-Kritzeln über Geschriebenes wird als Löschgeste erkannt und löscht die
  überdeckten Striche.
- Die Geste selbst bleibt **nicht** als Strich stehen.
- Ein- und ausschaltbar, Empfindlichkeit einstellbar.

**Gemeinsam**
- Beides funktioniert vollständig mit Rückgängig/Wiederholen (eine Radier- bzw. Löschaktion =
  ein Undo-Schritt).

**Unit-Tests (Pflicht)**
- Strich wird beim punktuellen Radieren korrekt geteilt (Mitte → zwei Teile, Rand → ein Teil,
  vollständig überdeckt → kein Teil, nicht berührt → unverändert).
- Kritzel-Geste wird erkannt.
- Normale Schrift (z. B. Buchstaben, Wörter, Linien, Wellen, „m“/„w“) wird nicht fälschlich als
  Löschgeste erkannt.
- Undo/Redo stellt nach Radieren und Durchstreichen den exakten Ausgangszustand wieder her.

### 8.2 Eigene Entscheidungen zu Radierer-Performance und M4 (15.12.2026, ohne Rückfrage getroffen)

**Radierer-Performance (nach Lucas Test von M3)**
- Netze pro Seite in **Blöcken à 32 Striche in Zeichenreihenfolge** statt räumlicher Kacheln:
  So bleibt die Überdeckungsreihenfolge exakt erhalten. Nur geänderte Blöcke werden neu
  tesselliert und hochgeladen.
- Grobtest über ein **zwischengespeichertes `Vec<Rect>`** statt R-Baum/Grid: Bei ~2 000 Strichen
  dauert ein Durchlauf wenige Mikrosekunden, ein Index brächte keinen messbaren Vorteil. Bei
  Bedarf (z. B. sehr große Endlos-Seiten) kann später ein Grid ergänzt werden.
- Kein eigener Worker-Thread: Die Arbeit pro Frame liegt unter 2 ms (Messung auf dem Surface).

**Radierer-Vorschau** (überarbeitet nach Lucas Latenz-Messung, 15.12.2026)
- Ursprünglich: runder Systemzeiger beim Schweben. **Verworfen**: Das Protokoll zeigte, dass
  Windows während des Stift-Schwebens kein `WM_SETCURSOR` schickt (740 gesehen, 0 angewendet),
  der runde Zeiger also nie wirkte. Bleibt nur als umschaltbare Option „Systemzeiger“.
- Messung: Stift ~266 Punkte/s, ~200 Frames/s, Kreisposition beim Zeichnen ~3 ms alt, Übergabe an
  die GPU nach ~4 ms. Die App-Pipeline ist also schnell; der sichtbare Rest (~25–40 ms) liegt im
  Anzeigeweg (60-Hz-Display, DWM-Komposition, Scanout, Digitizer) und ist von der App nicht kürzbar.
- **Standard jetzt: „Overlay + Vorhersage“**: Kreis von der App an der neuesten Stiftposition,
  beim Schweben um **24 ms** anhand der Geschwindigkeit (letzte 50 ms) vorausberechnet, höchstens
  **80 physische Pixel**. Werte per Simulation auf Lucas Daten gewählt (mittlerer Abstand Kreis ↔
  Stift bei 25 ms Anzeigeweg: 43,5 px → ~21 px). Luca hat diese Variante als beste empfunden.
- Beim **Radieren mit Kontakt** keine Vorhersage, damit Kreis und radierte Stelle übereinstimmen.
- Alte Einstellungsdateien werden einmalig auf diese Werte gehoben (`preview_rev`), danach bleibt
  die eigene Wahl in der Statusleiste erhalten.
- Das Latenz-Protokoll bleibt als Diagnose (`SCHREIBAPP_LATENZ=1`, `tools/latenz-messen.cmd`).

**Meilenstein 4**
- **Aktuelle Seite** = Seite in der Mitte der Ansicht. Das Menü „Seite …“ wirkt auf sie oder,
  per Häkchen, auf alle Seiten.
- **Neue Seiten** übernehmen Format und Vorlage der Seite davor (wie bei GoodNotes).
- **Die letzte Seite** kann nicht gelöscht werden.
- **Abstände** als feste Auswahl (z. B. 6–10 mm liniert, 4–10 mm kariert) statt Schieberegler:
  Jede Wahl ergibt genau einen Undo-Schritt.
- **Vorlagen-Maße:**
  - Liniert: erste Linie 20 mm vom oberen Rand, rote Randlinie bei 25 mm.
  - Kariert/Gepunktet: Raster auf der Seite zentriert.
  - Millimeter: Linien bei 1/5/10 mm in drei Stärken.
  - Notenlinien: Abstand = gewählter Linienabstand, Systeme im 12-fachen Abstand.
  - Cornell: Kopfzeile, Stichwortspalte 30 % der Breite, Zusammenfassung 20 % der Höhe.
- **Farben:** Papierfarben (Weiß, Creme, Hellgrau, Dunkel) und Linienfarben als Vorauswahl.
  Freie Farbwahl folgt mit den Einstellungen in M8.
- **Endlos-Format:** A4-Breite, wächst um je eine A4-Höhe, sobald ins letzte Viertel geschrieben
  wird (im selben Undo-Schritt wie der Strich).
- **Darstellung:**
  - Vorlagen werden mit egui-Formen unter der Tinte gezeichnet, nur der sichtbare Teil. Raster
    feiner als 4 Bildschirmpunkte entfallen.
  - Miniaturen nutzen denselben GPU-Renderer und dieselben Block-Puffer wie die Hauptfläche
    (kein zweites Rendern auf der CPU).
- **Seitenleiste:**
  - 150 pt breit, ein-/ausblendbar (gespeichert).
  - Umsortieren per Ziehen oder Kontextmenü „Nach oben/unten“.
- **M4-Reste (15.12.2026, nach Lucas Freigabe „mach weiter“):**
  - Endlos-Seiten: Beim Scrollen bis zu **10 leere A4-Längen** unter dem Inhalt (vorher 2); Luca
    wollte „nicht unbegrenzt, aber schon groß“. Miniatur behält volle Breite und wächst nach unten.
  - **Querformat**: Formatwahl behält die Ausrichtung; Querformat wird als `Custom` mit
    vertauschten Maßen gespeichert (kein neues Dateiformat nötig) und als „A4 quer“ angezeigt.
    Endlos quer = A4-Höhe als Breite. **Eigenes Maß** 50–2000 mm.
  - **Freie Farben**: Farbwähler im Seiten-Menü wirkt live; ein Ziehen = ein Undo-Schritt.
  - **Mehrfachauswahl**: Knopf „Auswählen“ (für den Stift), alternativ Strg-/Umschalt-Klick.
    Duplizieren und Löschen der Auswahl je ein Undo-Schritt (eine Seite bleibt immer);
    Vorlage/Format/Farbe im Seiten-Menü wirken auf die Auswahl. Ziehen sortiert weiter einzeln um.
  - Miniaturen zeigen feine Raster (unter 4 Bildschirmpunkten) bewusst nicht.

### 8.3 Eigene Entscheidungen zu M5 (15.12.2026, Luca: „mach weiter“)

- **pdfium** wie geplant über `pdfium-render` 0.9.7, zur Laufzeit geladen (keine Build-Abhängigkeit).
  Suchreihenfolge: `SCHREIBAPP_PDFIUM`, Exe-Ordner, Arbeitsordner, `vendor/pdfium/<plattform>`.
  `tools\pdfium-holen.cmd` statt eines `xtask` (keine zusätzliche Crate nötig). Ohne pdfium läuft
  die App weiter; PDF-Knöpfe sind dann mit Begründung deaktiviert.
- **Dateiformat Version 2**: PDFs liegen unverändert und unkomprimiert unter `assets/<sha256>.pdf`,
  Hash wird beim Laden geprüft, nur referenzierte Assets werden gespeichert. Ältere App-Versionen
  lehnen v2-Dateien mit klarer Meldung ab („mit neuerer Version erstellt“).
- **Seiten**: Jede PDF-Seite wird eine Dokumentseite mit `Background::Pdf`. Das Format einer
  PDF-Seite ist fest; „+ Seite“ neben einer PDF-Seite erzeugt leeres Papier im selben Format.
  Vorlagen (z. B. Kariert) lassen sich zusätzlich **über** das PDF legen.
- **Import**: In ein leeres, unverändertes Dokument → das PDF wird die Notiz (Titel = Dateiname);
  sonst werden die Seiten nach der aktuellen Seite eingefügt (ein Undo-Schritt). Auch per Ziehen ins
  Fenster oder als Startargument.
- **Anzeige**: Kacheln 512 px, Zoomstufen als Zweierpotenzen (0,125–8 px/pt), passend zu
  Zoom × Bildschirmskalierung. Erst grobe Vorschau der ganzen Seite, dann scharfe Kacheln von der
  Mitte nach außen. Ein Dienst-Thread rendert nach einer Wunschliste, die jedes Frame ersetzt wird
  (veraltete Wünsche verfallen). Texturen-Grenze 384 MB, LRU.
- **Export**: PDF-Seiten werden aus dem Original kopiert (Text, Links, Vektoren bleiben erhalten),
  Papierseiten neu angelegt mit Papierfarbe und Muster als Vektoren. Striche als gefüllte
  Vektorpfade (Kreise + Tangenten-Trapeze, Nonzero-Regel, ein Pfad pro Strich → keine dunklen
  Überlappungen bei Transparenz); Textmarker mit Multiplizieren; Bleistift-Körnung als leichte
  Transparenz angenähert. Gedrehte PDF-Seiten und versetzte Seitenrahmen werden umgerechnet.
  PNG = gerenderter PDF-Export (150 oder 300 dpi), dadurch identisches Aussehen.
- **Suche**: pdfium-Textsuche ohne Groß-/Kleinschreibung über alle PDFs des Dokuments; Treffer
  werden gelb hervorgehoben, aktueller orange, mit Vor/Zurück.
- **Nicht in M5**: passwortgeschützte PDFs (klare Meldung), Formularfelder ausfüllen,
  PDF-Anmerkungen anderer Programme bearbeiten.

### 8.4 Eigene Entscheidungen zu M6 (15.12.2026, Luca: „kannst du M6 schon starten?“)

- **Jede offene Notiz ist eine Datei.** „+ Neue Notiz“ legt sofort `Notiz <Datum Uhrzeit>.snote`
  im aktuellen Bibliotheksordner an; PDF-Import aus der Bibliothek legt eine neue Notiz mit dem
  PDF-Namen an. Es gibt keine „Unbenannt“-Dokumente und keine Nachfrage „Speichern?“ mehr.
- **Autosave** schreibt die echte Datei: 2 s nach der letzten Änderung, wenn kein Stift/Finger
  aufliegt; bei Dauerschreiben spätestens alle 30 s (zwischen zwei Strichen). Außerdem beim
  Tab-Wechsel, Schließen und Beenden. Gespeichert wird in einem eigenen Thread, die Oberfläche
  wartet nie. „Speichern“ (Strg+S) bleibt und speichert sofort; „Speichern unter“ führt die
  Notiz am neuen Ort weiter.
- **Absturz-Journal** statt häufiger Vollspeicherung (PDFs können groß sein): Jede Änderung
  (Strich, Radieren, Seitenaktion, Rückgängig …) wird sofort als Eintrag angehängt
  (Länge + CRC32 + MessagePack, nach spätestens 1 s auf die Platte durchgeschrieben). Nach
  jedem Speichern wird das Journal auf die noch nicht gespeicherten Einträge gekürzt. Die Datei
  trägt im Manifest eine Kennung (`saved_by`: Sitzung + laufende Nummer), damit beim
  Wiederherstellen nichts doppelt angewendet wird. Abweichung vom Plan: Journale liegen **lokal**
  unter `%LOCALAPPDATA%\Schreibapp\Schreibapp\data\recovery\` statt im Speicherordner
  (der kann per OneDrive synchronisiert sein; dort würde jeder Strich eine Synchronisierung auslösen).
- **Wiederherstellung** geschieht beim Start automatisch ohne Rückfrage (es geht nichts verloren):
  betroffene Notizen öffnen sich als Tab, die Änderungen sind wieder da und per Rückgängig
  einzeln zurücknehmbar; die Statusleiste meldet „Nach unerwartetem Beenden wiederhergestellt …“.
  Eine zweite gleichzeitig laufende App wird über eine Sperrdatei pro Sitzung erkannt und nicht
  „wiederhergestellt“. Wurde die Datei inzwischen anderweitig geändert, wird nichts überschrieben;
  das Journal wandert nach `recovery\nicht-wiederherstellbar\`.
- **Backups** (abschaltbar in der Bibliothek): vor dem Überschreiben höchstens alle 10 min je Notiz
  eine Kopie nach `<Speicherordner>\.schreibapp\backups\<Notiz>\<Notiz> <Zeitstempel>.snote`,
  die letzten 10 bleiben.
- **Speicherordner**: Standard `Dokumente\Schreibapp-Notizen` (nicht `Dokumente\Schreibapp`, dort
  liegt der Quellcode). Änderbar in der Bibliothek („Ändern …“); vorhandene Notizen werden dabei
  nicht verschoben.
- **Bibliothek** = echter Ordnerbaum: Ordner und Notizen als Kacheln mit Vorschaubild der ersten
  Seite (gerendert wie der Export über pdfium, zwischengespeichert in `%LOCALAPPDATA%`, erneuert bei
  Dateiänderung). Rechtsklick (bzw. Stift lange drücken): Umbenennen, Verschieben nach,
  In den Papierkorb. **Löschen ist nie endgültig**: Der Papierkorb ist der Ordner
  `<Speicherordner>\.schreibapp\papierkorb\`. Offene Tabs folgen Umbenennen/Verschieben.
- **Tabs**: Bibliothek links fest, dann die offenen Notizen; Ziehen sortiert um, „×“, mittlere
  Maustaste oder Strg+W schließt, Strg+Tab / Strg+Umschalt+Tab wechselt. Offene Tabs und der aktive
  Tab werden in den Einstellungen gemerkt und beim Start wieder geöffnet.
- **Nicht in M6**: Papierkorb leeren/wiederherstellen in der App (Ordner im Explorer öffnen genügt
  vorerst), Suche/Sortierung in der Bibliothek, Notizen per Ziehen in Ordner verschieben.

### 8.5 Schlanke Oberfläche (15.12.2026, Luca: „UI schlank und modern“)

- Helles, ruhiges Farbschema (Leisten fast weiß, Akzent Blau #2F6FED, abgerundete Ecken, weiche
  Schatten), Schreibtisch-Grau hinter den Seiten.
- **Eine** Werkzeugleiste statt zwei Zeilen: links Seitenleiste, Rückgängig, Wiederholen; Mitte
  Stifte und Radierer als gezeichnete Symbole (Spitze in der aktuellen Farbe), dann Farbpunkte
  (Favoriten) und „+“ für eigene Farben; rechts Zoom (antippen = Seitenbreite), Seite, Suche, „⋯“.
- Einstellungen in Popovers: **aktives Werkzeug nochmal antippen** → Breite, Druck, Glättung,
  Durchstreichen, Presets (beim Radierer: Modus, Größe). „⋯“ enthält Neu/Öffnen/Speichern,
  PDF-Import/Export, Stift-Diagnose und Radierer-Vorschau.
- Statuszeile nur noch mit eingeschalteter Stift-Diagnose (einmalig ausgeschaltet über `ui_rev`);
  Meldungen erscheinen als kurze Einblendung unten in der Mitte.
- Tabs als ruhige Reiter (aktiver weiß), Bibliothek als Symbol ganz links; Bibliothek mit großer
  Überschrift und blauem „+ Neue Notiz“.
- Symbole werden als Vektorformen gezeichnet (die Standardschrift hat viele Symbole nicht).

---

## 9. Qualität & Arbeitsweise

- Workspace-Lints: `clippy::unwrap_used`, `clippy::expect_used`, `clippy::panic` = deny
  (in Tests erlaubt); `#![forbid(unsafe_code)]` überall außer im Windows-Teil von `ink-input`
  (dort gekapselt und dokumentiert).
- Tests: Unit-Tests in `ink-core`/`ink-format` (Glättung, Formerkennung, Radier-Teilung,
  Durchstreichen, Laden/Speichern inkl. Roundtrip und Migration), Property-Tests für Geometrie.
- Build/Tests laufen bei mir in einer Linux-Umgebung (Logik, Format, Clippy) **und** auf deinem
  Surface (Windows-spezifisch: Stift-API, Rendering) **[A]**.
- README mit Build-Anleitung (inkl. pdfium-Download), Funktionsübersicht, Shortcuts.

## 10. Risiken

| Risiko | Gegenmaßnahme |
|---|---|
| Stift-Latenz trotz egui | Mailbox-Present, wet-ink separat, Coalesced Points; notfalls Canvas in eigenem wgpu-Surface/Child-Fenster |
| HWND-Subclassing kollidiert mit winit | winit-Nachrichten unverändert weiterreichen, nur Pen-Pointer konsumieren; früh in M1 testen |
| pdfium-DLL-Verteilung | `xtask fetch-pdfium`, DLL neben der .exe, klare Fehlermeldung wenn sie fehlt |
| Große PDFs (> 500 Seiten) | Tiles + LRU-Cache mit Speichergrenze, Seiten lazy laden, Thumbnails im Hintergrund |
| Umfang | Meilensteine strikt nacheinander; Zusatzfunktionen nur, wenn Kern stabil |

### 8.6 Eigene Entscheidungen zu M7 (15.12.2026, Luca: „Kannst weiter machen“)

**Formerkennung (halten)**
- Auslöser: Stift am Strichende ≥ 450 ms innerhalb von 2,5 Bildschirmpunkten stillhalten (wie GoodNotes). Ohne Halten bleibt jeder Strich Freihand, damit normale Schrift nie versehentlich einrastet.
- Erkannt werden Linie (rastet bei ±6° waagerecht/senkrecht ein), Pfeil (in einem Zug gezeichnet), Kreis/Ellipse (Ellipse rastet bei ±8° achsparallel ein, fast runde Ellipsen werden Kreise), Dreieck, Rechteck (Winkel nahe 90° → exaktes Rechteck) und Vielecke bis 8 Ecken. Ellipsenradien kommen aus einer Kleinste-Quadrate-Anpassung, Vielecke mit ≥ 5 Ecken müssen deutlich besser passen als die Ellipse.
- Formen bleiben normale Striche (gleicher Stift, Farbe, mittlerer Druck). Radierer, Export, Undo und später das Lasso funktionieren damit ohne Sonderfälle. Ein Undo nimmt den ganzen Strich zurück.
- Nach dem Einrasten folgt der Strich dem Stift nicht mehr. Glättung und Durchstreichen-Geste werden für eingerastete Formen übersprungen.
- Einstellbar im Stift-Popover: „Formen erkennen (halten)“ (Standard an) und Toleranz (Standard 50 %).

**Lasso**
- Eigenes Werkzeug in der Werkzeugleiste (neben dem Radierer). Die Stift-Rückseite radiert auch im Lasso-Modus.
- Ein Strich gilt als ausgewählt, wenn mindestens 60 % seiner Punkte im Lasso liegen (kleine Überstände sind erlaubt, gestreifte Nachbarn nicht).
- Auswahl: Innen ziehen = verschieben, Ecken = proportional skalieren (gegenüberliegende Ecke bleibt fest, Strichbreite skaliert mit), runder Anfasser oben = drehen (rastet bei Vielfachen von 90° ein). Außerhalb tippen = neue Auswahl.
- Aktionen stehen in der Werkzeugleiste statt in einem schwebenden Menü: Auf dem Surface fängt die Zeichenfläche den Stift ab, Knöpfe über der Seite wären mit dem Stift nicht erreichbar. Die Farbpunkte färben im Lasso-Modus die Auswahl um (Deckkraft des Textmarkers bleibt).
- Tastatur: Strg+C/X/V, Strg+D (duplizieren), Entf/Rücktaste, Esc. Weil egui Strg+V nur bei Text in der Zwischenablage meldet, legt Kopieren den Text „Schreibapp-Auswahl“ in die Windows-Zwischenablage. Einfügen setzt die Elemente in die Mitte der aktuellen Ansicht.
- Geänderte Elemente bekommen eine neue ID (neue Änderungsart `ReplaceItem`), damit der Netz-Cache die Änderung erkennt. Ziehen wird live angewendet und beim Loslassen als ein Undo-Schritt gespeichert.

**Bilder**
- Einfügen über ⋯ → „Bild einfügen …“, per Ziehen ins Fenster (an der Zeigerposition) und mit Strg+V aus der Zwischenablage (Screenshots, Snipping Tool). PNG und JPEG werden unverändert eingebettet, GIF/BMP/WebP/Zwischenablage als PNG; höchstens 64 MB pro Bild.
- Startgröße: natürliche Größe bei 96 dpi, höchstens 60 % der Seitenbreite bzw. der sichtbaren Höhe, mittig in der Ansicht und ganz auf der Seite. Das Bild ist danach gleich mit dem Lasso ausgewählt.
- Bilder liegen immer unter der Handschrift (man kann darauf schreiben), auch im PDF-/PNG-Export. Der Radierer lässt Bilder in Ruhe; löschen über Lasso → Papierkorb.
- Verschieben, Skalieren, Drehen, Kopieren, Duplizieren laufen über das Lasso. Beim Kopieren werden die Bilddaten mitgenommen, Einfügen klappt also auch in anderen Notizen.
- Zuschneiden: Bei genau einem ausgewählten Bild erscheint das Zuschneiden-Symbol. Ecken und Kantenmitten verschieben die Ränder, der abgeschnittene Teil wird blass angezeigt, „Original“ hebt den Zuschnitt auf. Das Original bleibt immer vollständig in der Datei (verlustfrei, jederzeit rückgängig).
- Anzeige: Dekodieren im Hintergrund, Textur höchstens 4096 px (Speicher/GPU). Die Datei enthält das Original in voller Auflösung.
- Dateiformat Version 3 (Element `image`, Assets `png`/`jpg`). Alte App-Versionen lehnen Version-3-Dateien ab.
- Die Lasso-Aktionen sind jetzt Symbole (Kopieren, Ausschneiden, Duplizieren, Löschen, Zuschneiden, Einfügen), damit die Leiste auch mit Auswahl auf den Surface-Bildschirm passt.

**Textfelder**
- Eigenes Text-Werkzeug („T“ in der Leiste). Auf die Seite tippen legt ein Textfeld an (Umbruchbreite 260 pt bzw. bis kurz vor den rechten Rand), Tippen auf ein vorhandenes Feld bearbeitet es. Abschließen durch Tippen daneben, Werkzeugwechsel oder Esc. Leere Felder verschwinden; ein Feld leeren löscht es.
- Größe im Popover des Text-Werkzeugs (8–72 pt, Standard 16), Farbe über die Farbleiste. Verschieben, Skalieren (auch die Schrift), Drehen, Umfärben, Kopieren und Löschen über das Lasso, genau wie bei Strichen und Bildern.
- Bearbeitet wird unverdreht in einem Eingabefeld über der Seite; gedrehter Text wird nach dem Abschließen wieder gedreht angezeigt.
- Die umbrochenen Zeilen werden mitgespeichert, damit Anzeige und PDF-Export gleich umbrechen. Schrift ist die App-Schrift (Ubuntu Light); im PDF eingebettet und als echter, durchsuchbarer Text (Umlaute getestet).
- Text liegt über der Handschrift (Bilder darunter). Der Radierer lässt Text in Ruhe.
- Tastatur: Ohne angesteckte Tastatur auf dem Surface die Bildschirmtastatur über die Taskleiste öffnen; ob Windows sie automatisch öffnet, prüfen wir beim Test. Wenn nicht, kommt ein automatisches Öffnen später dazu.

### 8.7 Eigene Entscheidungen zu M8 (16.12.2026, Luca: „Kannst du mit M8 weitermachen“)

**Vorlagen-Elemente**
- ⋯ → „Koordinatensystem, Tabelle, Zahlenstrahl …“ öffnet einen Dialog mit Werten und Live-Vorschau. Koordinatensystem: x/y-Bereich, Schritt, Einheit in cm, Gitter und Beschriftung an/aus. Tabelle: Zeilen, Spalten, Zellgröße, abgesetzte Kopfzeile. Zahlenstrahl: Bereich, Schritt, Einheit, Beschriftung.
- Eingefügt wird als gewöhnliche Striche und Textfelder (Zahlen mit echtem Minuszeichen, Komma als Dezimaltrenner), mittig in der Ansicht und gleich mit dem Lasso ausgewählt. So funktionieren Verschieben, Skalieren, Radieren, Undo und Export ohne Sonderfälle. Nachträglich die Parameter ändern geht dadurch nicht; dafür einfach löschen und neu einfügen (bewusst einfach gehalten).

**Lineal**
- Symbol in der Werkzeugleiste blendet ein 20 × 1,8 cm großes Lineal mittig in der Ansicht ein (mm/cm-Skala, Winkelanzeige). Es gehört nicht zum Dokument und wird nicht gespeichert oder exportiert.
- Mitte ziehen (Stift, Maus oder Finger) verschiebt es; der runde Knopf am rechten Ende dreht es, nahe Vielfachen von 15° rastet es ein (±2°).
- Ein Strich, der innerhalb von 18 Bildschirmpixeln einer Längskante beginnt, wird auf diese Kante projiziert und bleibt exakt gerade. Die Formerkennung durch Halten ist für solche Striche aus.

**Laserpointer und Präsentationsmodus**
- Laser ist ein eigenes Werkzeug (Symbol neben dem Lineal). Die Spur leuchtet rot, bleibt nach dem Absetzen 0,7 s stehen und blendet in 0,6 s aus. Beim Schweben zeigt ein roter Punkt, wohin der Stift zeigt. Spuren liegen in Dokumentkoordinaten (wandern beim Scrollen mit), werden aber nie gespeichert, exportiert oder ins Undo aufgenommen. Die Stift-Rückseite radiert weiterhin.
- Präsentieren (Bildschirm-Symbol rechts, ⋯-Menü oder F5): Vollbild, Tabs, Seitenleiste und große Werkzeugleiste verschwinden; übrig bleibt eine schmale Leiste mit Laser, Stift, Radierer, Seite vor/zurück und „Beenden“. Es wird immer eine ganze Seite eingepasst (auch neu, sobald das Vollbild seine endgültige Größe hat). Pfeiltasten, Bild↑/↓ und Leertaste blättern, Esc beendet. Startet mit dem Laser; beim Beenden kommen das vorige Werkzeug und die vorige Ansicht zurück.
- Die schmale Leiste bleibt sichtbar, weil der Stift-Capture über der Seite keine schwebenden Knöpfe erreicht (siehe 8.6).

**Hell/Dunkel und Einstellungen**
- ⋯ → „Einstellungen …“ bündelt Erscheinungsbild (Hell, Dunkel, Wie Windows), die Stift-Optionen (Radierer-Vorschau, Vorlauf, Stift-Diagnose; vorher direkt im ⋯-Menü) und die Tastenkürzel.
- Standard bleibt „Hell“, damit sich die abgenommene Oberfläche nicht von selbst ändert. Dunkel färbt nur die Oberfläche; die Seiten behalten ihre Papierfarbe (sonst stimmen Export und Bildschirm nicht überein).
- Tastenkürzel: 16 Aktionen (Rückgängig, Wiederholen, Speichern, Speichern unter, Öffnen, Neu, Tab schließen, Einpassen, Präsentieren, Seitenleiste, Stift P, Radierer E, Lasso L, Text T, Laser (frei), Lineal R). Belegen per Klick und Tastendruck, Esc bricht ab. Ist die Kombination schon vergeben, wandert sie (Hinweis im Dialog). Gespeichert werden nur Abweichungen; unbekannte Einträge aus neueren Versionen werden übersprungen. Einzeltasten ohne Strg wirken nicht, solange ein Textfeld den Fokus hat. Kopieren/Ausschneiden/Einfügen/Entf/Strg+D/Strg+Tab bleiben fest; Strg+Umschalt+Z bleibt zusätzlich „Wiederholen“, solange es frei ist. Menü- und Tooltip-Texte zeigen die aktuelle Belegung.

**Sticker**
- Lasso-Auswahl → Stern mit Plus „Als Sticker speichern“. Jeder Sticker ist eine kleine `.snote`-Datei (eine Seite genau in Inhaltsgröße) in `<Speicherordner>\.schreibapp\sticker`. So gelten Dateiformat und Bilddaten unverändert, alles bleibt lokal und wird mit dem Notizordner gesichert.
- Stern in der Werkzeugleiste öffnet die Ablage (neueste zuerst, bis 200). Antippen fügt den Sticker mittig in die Ansicht ein, ausgewählt mit dem Lasso (verschieben/skalieren sofort möglich, Undo wie Einfügen). „Bearbeiten“ zeigt rote ×; gelöschte Sticker landen im Papierkorb der Bibliothek, nicht endgültig.
- Vorschauen zeichnen Striche und Text, Bilder als grauer Platzhalter (spart Decodieren im Popover).

**Ebenen (optional) – zurückgestellt**
- Das Dateiformat hat schon Ebenen (`Page.layers`), die Oberfläche bleibt aber bei einer Ebene. Begründung: GoodNotes-artiges Schreiben braucht sie selten, die Werkzeuge (Radierer, Lasso, Bilder unter/Text über der Schrift) decken die üblichen Fälle ab, und eine Ebenen-Leiste würde die schlanke Oberfläche belasten. Kann später ohne Formatänderung nachgerüstet werden.

## 11. Ausbau nach M8 (Nachtauftrag 16.12.2026)

Sortiert nach Nutzen und Aufwand: einfache, nützliche Funktionen zuerst. Jede Funktion wird
einzeln umgesetzt, getestet (build --release, test, clippy) und committet. Stand und
Fehlschläge stehen in PROGRESS.md, Entscheidungen in DECISIONS.md.

Bereits vorhanden (nur geprüft): Lineal mit Winkelanzeige (M8), eigene Sticker (M8),
Präsentationsmodus mit Laser (M8), absturzsicheres Speichern (Temp-Datei + Umbenennen, M6),
Papierkorb (M6), Bilder per Ziehen/Zwischenablage (M7), Export PDF/PNG (M5), Tabellen (M8),
Mehrfachauswahl von Seiten (M4), Füller mit Federwinkel (M2), eigenes Papierformat (M4).

**M9 Komfort (klein, sofort spürbar)**
1. Zuletzt verwendete Farben automatisch merken.
2. Stift-Vorschau beim Schweben (Punkt in Strichbreite und Farbe).
3. Textmarker optional automatisch gerade.
4. Fokusmodus (nur Seite und Leiste).
5. Leistungsanzeige im Debug-Modus (FPS, Frame-Zeit, Speicher).
6. Bibliothek sortieren (Name, Änderung, zuletzt geöffnet).
7. Einstellungen exportieren/importieren.

**M10 Technik und Mathe**
1. Rechen-Kern (Ausdrücke mit Funktionen, Konstanten, Variablen) + Taschenrechner-Feld.
2. Funktionsplotter (mehrere Funktionen, Farben, als Striche skalierbar).
3. Vorlagen: Wahrheitstabelle, KV-Diagramm (2–4 Variablen), Zeitdiagramm.
4. Koordinatensysteme: logarithmisch (Bode), Polar, komplexe Ebene, Einheiten an den Achsen.

**M11 Bearbeiten**
1. Selektiver Radierer (nur Stift, Textmarker, Formen oder Bilder).
2. Lasso: Rechteck-Modus und Filter nach Inhaltsart.
3. Pipette (Farbe von Strich, Text oder Bildpixel übernehmen).
4. Befehlspalette (Strg+K).

**M12 Lernen**
1. Seiten markieren (wichtig, unklar, prüfungsrelevant) und filtern.
2. Prüfungs-Timer mit Countdown.
3. Klebeband (Bereich abdecken, per Tipp auf-/zudecken) + Lernmodus.
4. Haftnotizen mit Text.

**M13 Export und Bibliothek**
JPG-Export und Seitenbereiche, Backup des Ordners als ZIP, Ordnerfarben, Tags/Filter,
Drucken (über das System-PDF), Versionsverlauf aus den Backups.

**M14 Diagramme**
Formen mit Füllung, Rahmen, Ecken und Text; Schaltzeichen-Bibliothek (R, C, L, Diode,
Transistor, Quellen, Gatter, Flipflop) am Raster; Blockschaltbild/Zustandsdiagramm;
Verbinder, die an Formkanten einrasten und mitwandern; Einrasten/Hilfslinien.

**M15 Seiten und Dokumente**
Ebenen (hinzufügen, ausblenden, sperren, sortieren), Lesezeichen und Inhaltsverzeichnis,
interne Links, Seiten zwischen Dokumenten kopieren, Papiervorlage aus Bild/PDF,
Split-View, Handschrift ausrichten/Abstand einfügen.

**M16 PDFs**
Folien-Layout mit Notizplatz, Ränder vergrößern, drehen/zuschneiden, zusammenführen/
aufteilen, Links anklickbar, Formulare; Prüfung mit 500+ Seiten.

**M17 Audio** (Aufnahme mit Zeitstempeln, Replay, Tipp auf Strich springt) – braucht
eine Audio-Bibliothek (cpal) und ein erweitertes Format.

**M18 Erkennung (zuletzt, lokal)** – Ansatz: ONNX-Modell (z. B. TrOCR-klein bzw. ein
Online-Handschrift-Modell) über `ort` lokal; Suche in Handschrift über erkannte Wörter
mit Strich-Bounding-Boxen. Modell (> 50 MB) und Laufzeit sind für eine Nacht zu groß;
wird hier nur geplant.

**Weitere Komfortpunkte (nach Aufwand eingeordnet)**: Präsentation auf zweitem
Bildschirm, Stifttasten frei belegen, Werkzeug-Schnellwechsel per gehaltener Taste,
Handflächenerkennung (Touch beim Schreiben ignorieren – Grundlage existiert schon,
Finger schreiben nie), anpassbare Werkzeugleiste, Passwortschutz (verschlüsselt),
Integritätsprüfung beim Laden mit Meldung beschädigter Seiten, Füller-Spitzenform
mit Neigung.

## 12. Auftrag 16.12.2026 abends – Teil B (nach Teil A)

Teil A (Fixes A1–A6) ist fertig, siehe PROGRESS.md. Teil B ist nach Nutzen und Aufwand
geordnet und in Pakete geteilt, die parallel in eigenen Worktrees entstehen und einzeln
committet werden. Jedes Paket hält seine Logik in eigenen Modulen; in app.rs/toolbar.rs
kommen nur Einstiegspunkte. Design bleibt unverändert (Luca: „Layout und Design sind
perfekt“) – neue Bedienelemente folgen den vorhandenen Theme-Werten.

**Welle 1 (hoher Nutzen, mittlerer Aufwand)**
- **B1 Stifte und Linien:** Strichstile (durchgezogen, gestrichelt, gepunktet, Strich-Punkt),
  Linienenden (Pfeil, Doppelpfeil, Punkt, Querstrich), Gerade-Linie-Stift, Formen füllen
  (Farbe, Deckkraft) und Schraffuren, Handschrift-Hilfslinie, Handschrift aufräumen,
  Bézier-/Spline-Form mit Ziehpunkten, Zoom-Box (zuletzt, größter Aufwand).
- **B2 Zeichenhilfen und Messen:** Einrasten in 15°-Schritten beim Drehen, Geodreieck,
  Zirkel (Kreis/Bogen), Winkelmesser, Messwerkzeug mit Kalibrierung (Länge, Fläche, Winkel
  als Beschriftung), Legenden mit Zeigerlinie.
- **B3 PDF-Text und Anmerkungen:** Text im PDF auswählen/kopieren, markieren,
  unterstreichen, durchstreichen, wellig unterstreichen; Gesten (Unterstreichen/Einkreisen
  = markieren, Rechteck/L = Bereich als Bild kopieren) als umschaltbarer Modus;
  Annotationsliste in der Seitenleiste; Export der Anmerkungen als TXT/CSV/Markdown.
- **B5 Bedienung:** Stift- und Maustasten frei belegen, Farbpaletten als GPL
  importieren/exportieren, Anheften in der Bibliothek, benannte farbige Lesezeichen mit
  automatischem Inhaltsverzeichnis, Werkzeugleisten-Profile für Hoch-/Querformat.

**Welle 2**
- **B4 Vorlagen und Elemente:** Papier Hexagonal, isometrisch, logarithmisch,
  Smith-Diagramm (Notenlinien und Millimeter gibt es schon); eigene Papiervorlagen;
  Markup-Bibliothek auf mehrere Seiten; schnelles Diagramm (Pfeil-Knopf erzeugt
  verbundene Form); Bilder zuschneiden (frei), drehen, Hintergrund entfernen; SVG-Export.
- **B6 Lernen:** Abdeckstift mit Richtig/Falsch-Statistik je Dokument, Strich-Replay mit
  einstellbarer Geschwindigkeit.
- **B7 PDF-Ansicht:** 1/2/4 Seiten nebeneinander, Seitenschieber am Rand,
  Pop-up-Fenster mit zweitem Dokument.
- **B8 PDF-Export und Sicherheit:** Schwärzen (beim Export wirklich entfernt), Stempel und
  gespeicherte Unterschrift, externe Links, Export eingebrannt oder als echte
  PDF-Annotationen.

Begründung der Reihenfolge: B1/B2/B3 betreffen das tägliche Schreiben und Lernen mit PDFs
am meisten; B5 ist klein und unabhängig. B7/B8 greifen tief in PDF-Ansicht bzw.
-Export ein (höchstes Risiko) und kommen zuletzt. Was nach mehreren Versuchen nicht
sauber klappt, wird zurückgesetzt und in PROGRESS.md begründet.
