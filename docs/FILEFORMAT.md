# Dateiformat `.snote` – Version 3

Eine `.snote`-Datei ist ein ZIP-Archiv. Es lässt sich mit jedem ZIP-Programm öffnen.

## Inhalt

| Pfad | Kompression | Inhalt |
|---|---|---|
| `mimetype` | keine, **erste Datei** | ASCII `application/x-schreibapp-note` |
| `manifest.json` | Deflate | Formatkennung, Version, Seitenreihenfolge |
| `document.json` | Deflate | Titel und Seiten-Metadaten (Größe, Hintergrund, Ebenen) |
| `pages/<page-id>.msgpack` | Deflate | Elemente einer Seite, MessagePack |
| `assets/<sha256>.pdf` | keine | eingebettete Original-PDFs, unverändert (ab Version 2) |
| `assets/<sha256>.png` / `.jpg` | keine | eingefügte Bilder, unverändert (ab Version 3) |

Versionen: **1** Seiten, Ebenen, Striche, Vorlagen. **2** zusätzlich eingebettete PDFs und
PDF-Hintergründe. **3** Bilder und Textfelder. Ältere Dateien werden ohne Änderung gelesen;
ältere App-Versionen lehnen neuere Dateien ab.

### `manifest.json`

```json
{
  "format": "schreibapp",
  "version": 2,
  "app_version": "0.1.0",
  "page_order": ["019b2…", "019b2…"]
}
```

- `version` ist eine Ganzzahl. Ältere Versionen werden beim Laden migriert, neuere werden mit einer
  verständlichen Meldung abgelehnt.
- Unbekannte Felder werden ignoriert (Vorwärtskompatibilität innerhalb einer Version).
- Optional `"saved_by": { "session": "…", "seq": 17 }`: welcher Stand des Absturz-Journals in der
  Datei steckt (App-Sitzung und Nummer des letzten enthaltenen Eintrags). Wird nur für die
  Wiederherstellung gebraucht; ältere App-Versionen ignorieren das Feld.

### `document.json`

```json
{
  "id": "<uuid>",
  "title": "Mathe – Übung 3",
  "pages": [
    {
      "id": "<uuid>",
      "size": { "type": "a4" },
      "background": { "type": "paper", "kind": "grid", "spacing_mm": 5.0,
                      "line_color": {"r":200,"g":211,"b":224,"a":255},
                      "paper_color": {"r":255,"g":255,"b":255,"a":255} },
      "layers": [ { "id": "<uuid>", "name": "Ebene 1", "visible": true } ]
    }
  ],
  "assets": [ { "id": "<sha256 hex>", "kind": "pdf", "name": "Skript.pdf" } ]
}
```

`background.type`: `paper` (Vorlage, siehe oben) oder `pdf`:

```json
{ "type": "pdf", "asset": "<sha256 hex>", "page": 0,
  "paper": { "kind": "blank", … } }
```

`page` zählt ab 0. `paper` ist ein optionales Muster über dem PDF. Der Asset-Name ist der
SHA-256 des Inhalts; beim Laden wird er geprüft, eine Abweichung gilt als beschädigte Datei.
Gespeichert werden nur Assets, auf die noch eine Seite (Hintergrund oder Bild) verweist.
`kind`: `pdf`, `png` oder `jpeg` (Dateiendung `.jpg`).

`size.type`: `a4`, `a5`, `letter`, `custom` (mit `width`/`height` in Punkt) oder `endless`
(Endlos-Seite; `width`/`height` in Punkt, die Höhe wächst beim Schreiben).

### `pages/<page-id>.msgpack`

MessagePack mit benannten Feldern (`rmp_serde::encode::write_named`):

```text
{ layers: [ [Item, …], … ] }      // gleiche Reihenfolge wie layers in document.json
Item   = { type: "stroke", id, style, points }
       | { type: "image", id, asset, px: [w, h], crop: [u0, v0, u1, v1], placement }
       | { type: "text", id, text, lines: [String], font_size, color: {r,g,b,a}, width, placement }
style  = { pen: "fountain"|"ballpoint"|"pencil"|"highlighter", color: {r,g,b,a}, width, pressure_sensitivity }
points = [ { x, y, pressure, tilt_x, tilt_y, t_ms }, … ]
placement = { a, b, c, d, tx, ty }   // x' = a·x + c·y + tx, y' = b·x + d·y + ty
```

Bilder: `crop` ist der sichtbare Ausschnitt in Bildkoordinaten (0…1, y nach unten).
`placement` bildet das Einheitsquadrat (also den Ausschnitt) auf die Seite ab; damit sind
Verschieben, Skalieren und Drehen ohne Neuberechnung des Bildes möglich. Bilder liegen in der
Anzeige und im Export immer unter der Handschrift.

Textfelder: `text` ist der eingegebene Text, `lines` die von der App umbrochenen Zeilen
(Anzeige und Export verwenden sie, damit beide gleich umbrechen). `width` ist die
Umbruchbreite, `font_size` die Schriftgröße, beides in lokalen Punkten; `placement` bildet
lokale Koordinaten (Ursprung oben links, y nach unten) auf die Seite ab. Zeilenabstand
1,3 × Schriftgröße. Schrift: Ubuntu Light (im PDF-Export eingebettet). Text liegt über der
Handschrift.

## Einheiten

- Koordinaten in **PDF-Punkten** (1/72 Zoll) relativ zur linken oberen Ecke der Seite, y nach unten.
- `pressure` normiert `0..=1`, `tilt_x`/`tilt_y` in Grad `-90..=90`, `t_ms` Millisekunden seit Strichbeginn.
- IDs sind UUID v7.

## Speichern

Es wird immer zuerst `<datei>.snote.tmp` geschrieben und mit `fsync` gesichert, dann umbenannt.
Ein Absturz während des Speicherns beschädigt die vorhandene Datei daher nicht.

## Absturz-Journal (`*.journal`)

Solange eine Notiz offen ist, hält die App jede Änderung zusätzlich in einem Journal fest
(`%LOCALAPPDATA%\Schreibapp\Schreibapp\data\recovery\<sitzung>-<n>.journal`):

```text
"SNJ1"                          Kennung
Rahmen 0: Kopf                  Sitzung, Dokument-ID, Pfad der .snote, Titel, Stand der Datei (saved_by)
Rahmen 1…: Eintrag              Tx { seq, tx } (Änderung) oder Asset { seq, kind, name, data }
Rahmen = [Länge u32 LE][CRC32 u32 LE][MessagePack]
```

Ein unvollständiger letzter Rahmen (App mitten im Schreiben beendet) wird beim Lesen erkannt und
verworfen. Beim Start werden Journale abgestürzter Sitzungen auf die Datei angewendet: bei gleicher
Sitzung alle Einträge mit `seq` > `saved_by.seq`, sonst alle, sofern die Datei noch den Stand aus dem
Kopf hat. Nach jedem Speichern wird das Journal gekürzt, beim regulären Schließen gelöscht.
