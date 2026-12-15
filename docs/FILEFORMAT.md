# Dateiformat `.snote` – Version 1

Eine `.snote`-Datei ist ein ZIP-Archiv. Es lässt sich mit jedem ZIP-Programm öffnen.

## Inhalt

| Pfad | Kompression | Inhalt |
|---|---|---|
| `mimetype` | keine, **erste Datei** | ASCII `application/x-schreibapp-note` |
| `manifest.json` | Deflate | Formatkennung, Version, Seitenreihenfolge |
| `document.json` | Deflate | Titel und Seiten-Metadaten (Größe, Hintergrund, Ebenen) |
| `pages/<page-id>.msgpack` | Deflate | Elemente einer Seite, MessagePack |

Künftige Versionen ergänzen `assets/` (Original-PDFs, Bilder, per SHA-256 benannt) und `thumbnails/`.

### `manifest.json`

```json
{
  "format": "schreibapp",
  "version": 1,
  "app_version": "0.1.0",
  "page_order": ["019b2…", "019b2…"]
}
```

- `version` ist eine Ganzzahl. Ältere Versionen werden beim Laden migriert, neuere werden mit einer
  verständlichen Meldung abgelehnt.
- Unbekannte Felder werden ignoriert (Vorwärtskompatibilität innerhalb einer Version).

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
  ]
}
```

`size.type`: `a4`, `a5`, `letter`, `custom` (mit `width`/`height` in Punkt) oder `endless`
(Endlos-Seite; `width`/`height` in Punkt, die Höhe wächst beim Schreiben).

### `pages/<page-id>.msgpack`

MessagePack mit benannten Feldern (`rmp_serde::encode::write_named`):

```text
{ layers: [ [Item, …], … ] }      // gleiche Reihenfolge wie layers in document.json
Item   = { type: "stroke", id, style, points }
style  = { pen: "fountain"|"ballpoint"|"pencil"|"highlighter", color: {r,g,b,a}, width, pressure_sensitivity }
points = [ { x, y, pressure, tilt_x, tilt_y, t_ms }, … ]
```

## Einheiten

- Koordinaten in **PDF-Punkten** (1/72 Zoll) relativ zur linken oberen Ecke der Seite, y nach unten.
- `pressure` normiert `0..=1`, `tilt_x`/`tilt_y` in Grad `-90..=90`, `t_ms` Millisekunden seit Strichbeginn.
- IDs sind UUID v7.

## Speichern

Es wird immer zuerst `<datei>.snote.tmp` geschrieben und mit `fsync` gesichert, dann umbenannt.
Ein Absturz während des Speicherns beschädigt die vorhandene Datei daher nicht.
