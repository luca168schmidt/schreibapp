# Dateiformat `.snote` – Version 4

Eine `.snote`-Datei ist ein ZIP-Archiv. Es lässt sich mit jedem ZIP-Programm öffnen.

## Inhalt

| Pfad | Kompression | Inhalt |
|---|---|---|
| `mimetype` | keine, **erste Datei** | ASCII `application/x-schreibapp-note` |
| `manifest.json` | Deflate | Formatkennung, Version, Seitenreihenfolge |
| `document.json` | Deflate | Titel und Seiten-Metadaten (Größe, Hintergrund, Ebenen) |
| `pages/<page-id>.bin` | Deflate (Stufe 9) | Elemente einer Seite, MessagePack, Strichpunkte kompakt (ab Version 4) |
| `pages/<page-id>.msgpack` | Deflate | dasselbe bis Version 3, Punkte als einzelne Felder |
| `assets/<sha256>.pdf` | keine | eingebettete Original-PDFs, unverändert (ab Version 2) |
| `assets/<sha256>.png` / `.jpg` | keine | eingefügte Bilder, unverändert (ab Version 3) |

Versionen: **1** Seiten, Ebenen, Striche, Vorlagen. **2** zusätzlich eingebettete PDFs und
PDF-Hintergründe. **3** Bilder und Textfelder. **4** Strichpunkte kompakt und verlustfrei
(siehe unten), Verweis auf die umgebende PDF statt einer Kopie. Ältere Dateien werden ohne
Änderung gelesen; ältere App-Versionen lehnen neuere Dateien ab.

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

Ab Version 4 kann ein Asset-Eintrag `"host_len": n` tragen. Dann fehlt die Datei unter
`assets/`: Die Daten sind die ersten `n` Bytes der Datei, in die die Notiz eingebettet ist
(PDF mit Notizen, siehe unten). Auch hier wird der SHA-256 geprüft.

`size.type`: `a4`, `a5`, `letter`, `custom` (mit `width`/`height` in Punkt) oder `endless`
(Endlos-Seite; `width`/`height` in Punkt, die Höhe wächst beim Schreiben).

### `pages/<page-id>.bin` (ab Version 4)

Wie `.msgpack` (unten), nur hat ein Strich `points` als Byte-Folge (MessagePack `bin`):

```text
varint n                                  // Anzahl Punkte
n × varint  x        Differenzen, ZigZag  // Spalte für Spalte
n × varint  y
n × varint  pressure
n × varint  tilt_x
n × varint  tilt_y
n × varint  t_ms
```

`x`, `y`, `pressure` (`f32`) werden bitgenau auf eine monotone Ganzzahl abgebildet
(positiv: Bits | 0x8000_0000, negativ: alle Bits invertiert); kodiert wird die Differenz
zum vorigen Punkt (erster Punkt: zu 0), ZigZag, als LEB128-Varint. Nach dem Laden sind alle
Werte **bitidentisch** (Toleranz 0) – Speichern und Laden verändert nichts, auch nicht
wiederholt.

### `pages/<page-id>.msgpack` (bis Version 3)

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

## PDF mit Notizen

Eine geöffnete PDF wird wieder als PDF gespeichert. Zeigt das Dokument die Seiten der
Original-PDF 1:1, beginnt die Datei mit der Original-PDF **Byte für Byte**; dahinter folgt eine
PDF-Erweiterung (inkrementelle Aktualisierung) mit je beschrifteter Seite einem Form-XObject
`/SchreibappNotizen<Seite>` (ältere Dateien: ohne Seitenzahl), den geänderten Seitenobjekten (Originalinhalt in `q … Q`, nicht neu
kodiert) und der eingebetteten Datei `schreibapp-notizen.snote`, deren PDF-Asset per
`host_len` auf den Dateianfang verweist.

Ändert ein anderes Programm die PDF (angehängt oder komplett neu geschrieben), entfernt die App
beim Laden ihre Aufrufe `/SchreibappNotizen… Do` und die eingebettete Datei; das Ergebnis ersetzt
das PDF-Asset, die Striche kommen aus der eingebetteten Notiz. Nur wenn das nicht geht (Seiten
umsortiert, Notizen eingebrannt), sind sie nicht mehr als Striche bearbeitbar (die App meldet das).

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
