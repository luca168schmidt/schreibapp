//! Dateiformat `.snote` (Version 4).
//!
//! Ein `.snote` ist ein ZIP-Archiv:
//!
//! ```text
//! mimetype                   "application/x-schreibapp-note", unkomprimiert, erste Datei
//! manifest.json              Formatkennung, Version, Seitenreihenfolge
//! document.json              Titel, Seiten-Metadaten (Größe, Hintergrund, Ebenen ohne Inhalt)
//! pages/<page-id>.bin        Elemente einer Seite als MessagePack, Strichpunkte
//!                            kompakt kodiert (ab Version 4, siehe [`points`])
//! pages/<page-id>.msgpack    dasselbe bis Version 3 (Punkte als einzelne Felder)
//! assets/<sha256>.pdf        eingebettete Original-PDFs, unverändert (ab Version 2)
//! assets/<sha256>.png|jpg    eingefügte Bilder, unverändert (ab Version 3)
//! ```
//!
//! Siehe `docs/FILEFORMAT.md` für die vollständige Beschreibung.
//!
//! Das Absturz-Journal (Autosave-Wiederherstellung) liegt in [`journal`].

pub mod archive;
pub mod journal;
pub mod points;
#[doc(hidden)]
pub mod sample;

use ink_core::Document;
use ink_core::asset::{Asset, AssetId, AssetKind, AssetTable};
use ink_core::document::{Item, Layer, Page, PageSize};
use ink_core::id::{DocumentId, LayerId, PageId};
use ink_core::paper::Background;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Dateiendung ohne Punkt.
pub const EXTENSION: &str = "snote";
pub const MIMETYPE: &str = "application/x-schreibapp-note";
pub const FORMAT_NAME: &str = "schreibapp";
/// Aktuelle Formatversion. Ältere Versionen werden beim Laden migriert,
/// neuere abgelehnt.
///
/// - 1: Seiten, Ebenen, Striche, Papiervorlagen
/// - 2: eingebettete PDFs (`assets/`) und PDF-Seitenhintergründe
/// - 3: Bilder (Element `image`, Assets `png`/`jpg`) und Textfelder
/// - 4: Strichpunkte spaltenweise delta-kodiert (bitgenau), stärker komprimiert;
///   in eine PDF eingebettete Notizen verweisen auf die PDF selbst statt sie
///   ein zweites Mal zu enthalten
pub const FORMAT_VERSION: u32 = 4;

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("Ein-/Ausgabefehler: {0}")]
    Io(#[from] io::Error),
    #[error("Datei ist kein gültiges Archiv: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("Ungültige JSON-Daten in {file}: {source}")]
    Json {
        file: String,
        source: serde_json::Error,
    },
    #[error("Ungültige Seitendaten in {file}: {source}")]
    Decode {
        file: String,
        source: rmp_serde::decode::Error,
    },
    #[error("Seitendaten konnten nicht kodiert werden: {0}")]
    Encode(#[from] rmp_serde::encode::Error),
    #[error("Keine Schreibapp-Datei (Kennung {0:?})")]
    WrongFormat(String),
    #[error(
        "Die Datei wurde mit einer neueren Version erstellt (Format {found}, unterstützt bis {supported}). Bitte die App aktualisieren."
    )]
    TooNew { found: u32, supported: u32 },
    #[error("Pflichtdatei fehlt im Archiv: {0}")]
    Missing(String),
    #[error("Seite {0} ist im Manifest aufgeführt, aber nicht im Dokument beschrieben")]
    UnknownPage(PageId),
    #[error("Eingebettete Datei {0} ist beschädigt (Prüfsumme stimmt nicht)")]
    CorruptAsset(String),
}

pub type Result<T> = std::result::Result<T, FormatError>;

#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    #[serde(default)]
    app_version: String,
    page_order: Vec<PageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saved_by: Option<SaveMarker>,
}

/// Kennzeichnet, welcher Journal-Stand in einer gespeicherten Datei steckt:
/// App-Sitzung und laufende Nummer des letzten enthaltenen Journal-Eintrags.
/// Damit werden beim Wiederherstellen keine Änderungen doppelt angewendet.
/// Ältere App-Versionen ignorieren das Feld.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveMarker {
    pub session: String,
    pub seq: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct DocumentMeta {
    id: DocumentId,
    title: String,
    pages: Vec<PageMeta>,
    #[serde(default)]
    assets: Vec<AssetMeta>,
    /// Lernstatistik (ältere Dateien und Programme: keine).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    learn: Option<ink_core::learn::LearnStats>,
}

#[derive(Debug, Serialize, Deserialize)]
struct AssetMeta {
    id: AssetId,
    kind: AssetKind,
    #[serde(default)]
    name: String,
    /// Ab Version 4: Die Daten stehen nicht im Archiv, sondern sind die ersten
    /// `host_len` Bytes der Datei, in die die Notiz eingebettet ist (PDF mit
    /// Notizen als inkrementelle Erweiterung der Original-PDF).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    host_len: Option<u64>,
}

fn asset_path(id: &AssetId, kind: AssetKind) -> String {
    format!("assets/{id}.{}", kind.extension())
}

#[derive(Debug, Serialize, Deserialize)]
struct PageMeta {
    id: PageId,
    size: PageSize,
    #[serde(default)]
    background: Background,
    layers: Vec<LayerMeta>,
    /// Lern-Markierungen (ältere Dateien: keine; ältere Programme ignorieren das Feld).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    marks: Vec<ink_core::document::PageMark>,
    /// Seitentitel (Inhaltsverzeichnis); ältere Programme ignorieren das Feld.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    title: String,
    /// Lesezeichenfarbe; ältere Dateien: keine, ältere Programme ignorieren das Feld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bookmark_color: Option<ink_core::Rgba>,
    /// Maßstab fürs Messwerkzeug; ältere Programme ignorieren das Feld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scale: Option<ink_core::measure::MeasureScale>,
}

#[derive(Debug, Serialize, Deserialize)]
struct LayerMeta {
    id: LayerId,
    name: String,
    #[serde(default = "yes")]
    visible: bool,
}

fn yes() -> bool {
    true
}

/// Inhalt einer Seitendatei: Elemente je Ebene, in derselben Reihenfolge wie in `document.json`.
#[derive(Debug, Serialize, Deserialize)]
struct PageContent {
    layers: Vec<Vec<Item>>,
}

fn page_path_v3(id: PageId) -> String {
    format!("pages/{id}.msgpack")
}

fn page_path(id: PageId) -> String {
    format!("pages/{id}.bin")
}

/// Seiteninhalt ab Version 4: wie [`PageContent`], Strichpunkte als Bytes.
#[derive(Debug, Serialize, Deserialize)]
struct PageContentV4 {
    layers: Vec<Vec<ItemV4>>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ItemV4 {
    Stroke(StrokeV4),
    Image(ink_core::document::ImageItem),
    Text(ink_core::document::TextItem),
}

#[derive(Debug, Serialize, Deserialize)]
struct StrokeV4 {
    id: ink_core::id::ItemId,
    style: ink_core::stroke::StrokeStyle,
    #[serde(with = "serde_bytes")]
    points: Vec<u8>,
    /// Gruppe und Link; ältere Programme ignorieren das Feld.
    #[serde(
        default,
        skip_serializing_if = "ink_core::document::ItemExtra::is_empty"
    )]
    extra: ink_core::document::ItemExtra,
    /// Stützpunkte einer Kurve; ältere Programme ignorieren das Feld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    curve: Option<Vec<ink_core::geom::Point>>,
}

impl ItemV4 {
    fn from_item(item: &Item) -> Self {
        match item {
            Item::Stroke(s) => Self::Stroke(StrokeV4 {
                id: s.id,
                style: s.style.clone(),
                points: points::encode(&s.points),
                extra: s.extra.clone(),
                curve: s.curve.clone(),
            }),
            Item::Image(i) => Self::Image(i.clone()),
            Item::Text(t) => Self::Text(t.clone()),
        }
    }

    fn into_item(self, file: &str) -> Result<Item> {
        Ok(match self {
            Self::Stroke(s) => Item::Stroke(ink_core::stroke::Stroke {
                id: s.id,
                style: s.style,
                points: points::decode(&s.points)
                    .map_err(|_| FormatError::CorruptAsset(file.to_owned()))?,
                extra: s.extra,
                curve: s.curve,
            }),
            Self::Image(i) => Item::Image(i),
            Self::Text(t) => Item::Text(t),
        })
    }
}

/// Kompression der Seiteneinträge: Deflate mit höchster Stufe (läuft im
/// Hintergrund beim Speichern). zstd (Stufe 19) war in der Messung nur 4 %
/// kleiner, aber zehnmal langsamer und bräuchte eine C-Bibliothek.
fn page_options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(9))
}

/// Schreibt ein Dokument in einen beliebigen Schreiber.
pub fn write_to<W: Write + Seek>(doc: &Document, writer: W) -> Result<W> {
    write_marked(doc, writer, None)
}

/// Wie [`write_to`], mit Journal-Kennzeichnung im Manifest.
pub fn write_marked<W: Write + Seek>(
    doc: &Document,
    writer: W,
    marker: Option<&SaveMarker>,
) -> Result<W> {
    write_full(doc, writer, marker, None)
}

fn write_full<W: Write + Seek>(
    doc: &Document,
    writer: W,
    marker: Option<&SaveMarker>,
    host: Option<&AssetId>,
) -> Result<W> {
    let mut zip = ZipWriter::new(writer);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("mimetype", stored)?;
    zip.write_all(MIMETYPE.as_bytes())?;

    let manifest = Manifest {
        format: FORMAT_NAME.to_owned(),
        version: FORMAT_VERSION,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        page_order: doc.pages.iter().map(|p| p.id).collect(),
        saved_by: marker.cloned(),
    };
    zip.start_file("manifest.json", deflated)?;
    serde_json::to_writer_pretty(&mut zip, &manifest).map_err(|source| FormatError::Json {
        file: "manifest.json".into(),
        source,
    })?;

    let used = doc.used_assets();
    let meta = DocumentMeta {
        id: doc.id,
        title: doc.title.clone(),
        learn: doc.learn.clone(),
        assets: used
            .iter()
            .map(|a| AssetMeta {
                id: a.id.clone(),
                kind: a.kind,
                name: a.name.clone(),
                host_len: (Some(&a.id) == host).then_some(a.data.len() as u64),
            })
            .collect(),
        pages: doc
            .pages
            .iter()
            .map(|p| PageMeta {
                id: p.id,
                size: p.size,
                background: p.background.clone(),
                marks: p.marks.clone(),
                title: p.title.clone(),
                bookmark_color: p.bookmark_color,
                scale: p.scale.clone(),
                layers: p
                    .layers
                    .iter()
                    .map(|l| LayerMeta {
                        id: l.id,
                        name: l.name.clone(),
                        visible: l.visible,
                    })
                    .collect(),
            })
            .collect(),
    };
    zip.start_file("document.json", deflated)?;
    serde_json::to_writer_pretty(&mut zip, &meta).map_err(|source| FormatError::Json {
        file: "document.json".into(),
        source,
    })?;

    for page in &doc.pages {
        let content = PageContentV4 {
            layers: page
                .layers
                .iter()
                .map(|l| l.items.iter().map(ItemV4::from_item).collect())
                .collect(),
        };
        zip.start_file(page_path(page.id), page_options())?;
        rmp_serde::encode::write_named(&mut zip, &content)?;
    }

    for asset in used {
        if Some(&asset.id) == host {
            continue;
        }
        zip.start_file(asset_path(&asset.id, asset.kind), stored)?;
        zip.write_all(&asset.data)?;
    }

    Ok(zip.finish()?)
}

fn read_entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Result<Vec<u8>> {
    let mut f = match zip.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => {
            return Err(FormatError::Missing(name.to_owned()));
        }
        Err(e) => return Err(e.into()),
    };
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(buf)
}

fn parse_json<T: for<'de> Deserialize<'de>>(bytes: &[u8], file: &str) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|source| FormatError::Json {
        file: file.to_owned(),
        source,
    })
}

fn read_manifest<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<Manifest> {
    let mime = read_entry(zip, "mimetype")?;
    if mime != MIMETYPE.as_bytes() {
        return Err(FormatError::WrongFormat(
            String::from_utf8_lossy(&mime).into_owned(),
        ));
    }

    let manifest: Manifest = parse_json(&read_entry(zip, "manifest.json")?, "manifest.json")?;
    if manifest.format != FORMAT_NAME {
        return Err(FormatError::WrongFormat(manifest.format));
    }
    if manifest.version > FORMAT_VERSION {
        return Err(FormatError::TooNew {
            found: manifest.version,
            supported: FORMAT_VERSION,
        });
    }
    Ok(manifest)
}

/// Liest ein Dokument aus einem beliebigen Leser.
pub fn read_from<R: Read + Seek>(reader: R) -> Result<Document> {
    read_full(reader, Host::None).map(|d| d.doc)
}

/// Kurzinfo einer Datei für die Bibliothek (ohne Seiteninhalte zu laden).
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub id: DocumentId,
    pub title: String,
    pub pages: usize,
}

/// Liest nur Manifest und Dokument-Metadaten.
pub fn summary(path: &Path) -> Result<Summary> {
    let mut zip = ZipArchive::new(io::BufReader::new(File::open(path)?))?;
    let manifest = read_manifest(&mut zip)?;
    let meta: DocumentMeta = parse_json(&read_entry(&mut zip, "document.json")?, "document.json")?;
    Ok(Summary {
        id: meta.id,
        title: meta.title,
        pages: manifest.page_order.len(),
    })
}

/// Journal-Kennzeichnung einer gespeicherten Datei (siehe [`SaveMarker`]).
pub fn read_marker(path: &Path) -> Result<Option<SaveMarker>> {
    let mut zip = ZipArchive::new(io::BufReader::new(File::open(path)?))?;
    Ok(read_manifest(&mut zip)?.saved_by)
}

/// Elemente einer Seite lesen: Version 4 (`.bin`) oder älter (`.msgpack`).
fn read_page_items<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    id: PageId,
    version: u32,
) -> Result<Vec<Vec<Item>>> {
    if version >= 4 {
        let file = page_path(id);
        let bytes = read_entry(zip, &file)?;
        let content: PageContentV4 =
            rmp_serde::from_slice(&bytes).map_err(|source| FormatError::Decode {
                file: file.clone(),
                source,
            })?;
        content
            .layers
            .into_iter()
            .map(|items| items.into_iter().map(|i| i.into_item(&file)).collect())
            .collect()
    } else {
        let file = page_path_v3(id);
        let bytes = read_entry(zip, &file)?;
        let content: PageContent =
            rmp_serde::from_slice(&bytes).map_err(|source| FormatError::Decode { file, source })?;
        Ok(content.layers)
    }
}

/// Woher das Hintergrund-Asset einer eingebetteten Notiz kommt.
#[derive(Clone, Copy)]
enum Host<'a> {
    /// Eigenständige Notiz.
    None,
    /// Anfang dieser Bytes (Prüfsumme muss stimmen).
    Prefix(&'a [u8]),
    /// Weglassen: Der Aufrufer ersetzt es (siehe [`read_detached`]).
    Detached,
}

/// Eine eingebettete Notiz ohne ihr Hintergrund-Asset.
#[derive(Debug)]
pub struct Detached {
    pub doc: Document,
    pub marker: Option<SaveMarker>,
    /// Kennung des fehlenden Assets; `None`, wenn die Notiz alles enthält.
    pub host: Option<AssetId>,
}

fn read_full<R: Read + Seek>(reader: R, host: Host<'_>) -> Result<Detached> {
    let mut zip = ZipArchive::new(reader)?;
    let manifest = read_manifest(&mut zip)?;
    // Hier werden künftig Migrationen v1 → v2 → … eingehängt.

    let meta: DocumentMeta = parse_json(&read_entry(&mut zip, "document.json")?, "document.json")?;
    let mut metas: HashMap<PageId, PageMeta> = meta.pages.into_iter().map(|p| (p.id, p)).collect();

    let mut pages = Vec::with_capacity(manifest.page_order.len());
    for id in manifest.page_order {
        let pm = metas.remove(&id).ok_or(FormatError::UnknownPage(id))?;
        let layers = read_page_items(&mut zip, id, manifest.version)?;
        let mut items_per_layer = layers.into_iter();
        let layers = pm
            .layers
            .into_iter()
            .map(|lm| Layer {
                id: lm.id,
                name: lm.name,
                visible: lm.visible,
                items: items_per_layer.next().unwrap_or_default(),
            })
            .collect();
        pages.push(Page {
            id: pm.id,
            size: pm.size,
            background: pm.background,
            layers,
            marks: pm.marks,
            title: pm.title,
            bookmark_color: pm.bookmark_color,
            scale: pm.scale,
        });
    }

    let mut assets = AssetTable::new();
    let mut detached = None;
    for am in meta.assets {
        // Nur gültige Hash-Namen akzeptieren (sie werden Teil des Archivpfads).
        let Some(id) = AssetId::parse(am.id.as_str()) else {
            return Err(FormatError::CorruptAsset(am.id.to_string()));
        };
        let data = match am.host_len {
            Some(len) => {
                let bytes = match host {
                    Host::Detached => {
                        detached = Some(id);
                        continue;
                    }
                    Host::Prefix(h) => usize::try_from(len).ok().and_then(|len| h.get(..len)),
                    Host::None => None,
                };
                bytes
                    .ok_or_else(|| FormatError::CorruptAsset(id.to_string()))?
                    .to_vec()
            }
            None => read_entry(&mut zip, &asset_path(&id, am.kind))?,
        };
        let asset = Asset::new(am.kind, am.name, data);
        if asset.id != id {
            return Err(FormatError::CorruptAsset(id.to_string()));
        }
        assets.insert(id, asset);
    }

    Ok(Detached {
        doc: Document {
            id: meta.id,
            title: meta.title,
            pages: pages.into_iter().map(Into::into).collect(),
            assets,
            learn: meta.learn,
        },
        marker: manifest.saved_by,
        host: detached,
    })
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(".tmp");
    PathBuf::from(s)
}

/// Liest ein Dokument samt Journal-Kennzeichnung aus beliebiger Quelle
/// (z. B. aus einer in eine PDF eingebetteten Notiz).
pub fn read_marked_from<R: Read + Seek>(reader: R) -> Result<(Document, Option<SaveMarker>)> {
    read_full(reader, Host::None).map(|d| (d.doc, d.marker))
}

/// Wie [`read_marked_from`] für eine in `host` eingebettete Notiz, deren
/// Hintergrund-Asset auf den Anfang von `host` verweist (siehe [`to_bytes_in_host`]).
/// Stimmt der Anfang nicht mehr (Prüfsumme), schlägt das Laden fehl.
pub fn read_marked_from_host<R: Read + Seek>(
    reader: R,
    host: &[u8],
) -> Result<(Document, Option<SaveMarker>)> {
    read_full(reader, Host::Prefix(host)).map(|d| (d.doc, d.marker))
}

/// Liest eine eingebettete Notiz, ohne ihr Hintergrund-Asset zu verlangen: Die
/// umgebende Datei wurde von einem anderen Programm geändert, und der Aufrufer
/// setzt den neuen Hintergrund selbst ein.
pub fn read_detached<R: Read + Seek>(reader: R) -> Result<Detached> {
    read_full(reader, Host::Detached)
}

/// Schreibt das Dokument (mit Kennzeichnung) in einen Puffer.
pub fn to_bytes(doc: &Document, marker: Option<&SaveMarker>) -> Result<Vec<u8>> {
    let cursor = write_marked(doc, io::Cursor::new(Vec::new()), marker)?;
    Ok(cursor.into_inner())
}

/// Wie [`to_bytes`] für eine Notiz, die in eine Datei eingebettet wird, die
/// mit den Bytes des Assets `host` beginnt: Dieses Asset wird nicht
/// gespeichert, sondern beim Laden aus der Datei selbst genommen.
pub fn to_bytes_in_host(
    doc: &Document,
    marker: Option<&SaveMarker>,
    host: &AssetId,
) -> Result<Vec<u8>> {
    let cursor = write_full(doc, io::Cursor::new(Vec::new()), marker, Some(host))?;
    Ok(cursor.into_inner())
}

/// Schreibt `bytes` atomar nach `path`: erst eine Temp-Datei im selben
/// Ordner schreiben und synchronisieren, dann umbenennen. Schlägt etwas
/// fehl, bleibt die alte Datei unversehrt und die Temp-Datei wird entfernt.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = tmp_path(path);
    let result = (|| -> io::Result<()> {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Speichert atomar: erst in `<datei>.tmp` schreiben und synchronisieren,
/// dann umbenennen. Bei einem Absturz bleibt die alte Datei unversehrt.
pub fn save(doc: &Document, path: &Path) -> Result<()> {
    save_marked(doc, path, None)
}

/// Wie [`save`], mit Journal-Kennzeichnung (siehe [`SaveMarker`]).
pub fn save_marked(doc: &Document, path: &Path, marker: Option<&SaveMarker>) -> Result<()> {
    let tmp = tmp_path(path);
    let result = (|| -> Result<()> {
        let file = File::create(&tmp)?;
        let file = write_marked(doc, io::BufWriter::new(file), marker)?;
        let file = file.into_inner().map_err(io::IntoInnerError::into_error)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub fn load(path: &Path) -> Result<Document> {
    let file = File::open(path)?;
    read_from(io::BufReader::new(file))
}

/// Lädt ein Dokument samt Journal-Kennzeichnung.
pub fn load_marked(path: &Path) -> Result<(Document, Option<SaveMarker>)> {
    let file = File::open(path)?;
    read_marked_from(io::BufReader::new(file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::Rgba;
    use ink_core::paper::{PaperKind, PaperTemplate};
    use ink_core::stroke::{PenKind, Stroke, StrokePoint, StrokeStyle};
    use std::io::Cursor;

    fn sample_doc() -> Document {
        let mut doc = Document::new("Mathe – Übung 3");
        let mut s = Stroke::new(StrokeStyle {
            pen: PenKind::Ballpoint,
            color: Rgba::rgb(200, 10, 10),
            width: 1.5,
            pressure_sensitivity: 0.3,
            ..StrokeStyle::default()
        });
        for i in 0..50 {
            let mut p = StrokePoint::new(i as f32, (i as f32 * 0.3).sin() * 10.0, 0.5);
            p.tilt_x = -30;
            p.t_ms = i * 4;
            s.push(p, 0.0);
        }
        doc.pages[0].active_layer_mut().items.push(Item::Stroke(s));
        let mut second = Page::new(
            PageSize::A5,
            Background::Paper(PaperTemplate {
                kind: PaperKind::Grid,
                spacing_mm: 5.0,
                ..Default::default()
            }),
        );
        second.layers.push(Layer {
            name: "Notizen".into(),
            visible: false,
            ..Default::default()
        });
        doc.pages.push(second.into());
        doc
    }

    fn roundtrip(doc: &Document) -> Document {
        let buf = write_to(doc, Cursor::new(Vec::new())).unwrap();
        read_from(Cursor::new(buf.into_inner())).unwrap()
    }

    #[test]
    fn marker_and_summary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.snote");
        let doc = sample_doc();
        save(&doc, &path).unwrap();
        assert_eq!(read_marker(&path).unwrap(), None);
        let m = SaveMarker {
            session: "abc".into(),
            seq: 42,
        };
        save_marked(&doc, &path, Some(&m)).unwrap();
        assert_eq!(read_marker(&path).unwrap(), Some(m.clone()));
        let (back, marker) = load_marked(&path).unwrap();
        assert_eq!(back, doc);
        assert_eq!(marker, Some(m));
        let s = summary(&path).unwrap();
        assert_eq!(s.id, doc.id);
        assert_eq!(s.title, doc.title);
        assert_eq!(s.pages, 2);
    }

    #[test]
    fn roundtrip_in_memory() {
        let doc = sample_doc();
        assert_eq!(roundtrip(&doc), doc);
    }

    #[test]
    fn roundtrip_keeps_page_marks() {
        use ink_core::document::PageMark;
        let mut doc = sample_doc();
        doc.pages[0].marks = vec![PageMark::Important, PageMark::Exam];
        doc.pages[0].title = "Kapitel 1: Ohm".to_owned();
        assert_eq!(roundtrip(&doc), doc);
    }

    #[test]
    fn roundtrip_keeps_bookmark_color() {
        let mut doc = sample_doc();
        doc.pages[0].title = "Kapitel 1".to_owned();
        doc.pages[0].bookmark_color = Some(Rgba::rgb(0xE5, 0x39, 0x35));
        assert_eq!(roundtrip(&doc), doc);
    }

    #[test]
    fn roundtrip_keeps_learn_stats() {
        let mut doc = sample_doc();
        let mut stats = ink_core::learn::LearnStats::default();
        stats.record(ink_core::ItemId::new(), true);
        stats.record(ink_core::ItemId::new(), false);
        doc.learn = Some(stats);
        let back = roundtrip(&doc);
        assert_eq!(back, doc);
        assert_eq!(back.learn.as_ref().map(|s| s.total()), Some(2));
    }

    #[test]
    fn roundtrip_keeps_measure_scale() {
        use ink_core::measure::MeasureScale;
        let mut doc = sample_doc();
        doc.pages[0].scale = MeasureScale::from_ratio(100.0, "m");
        let back = roundtrip(&doc);
        assert_eq!(back, doc);
        assert!(back.pages[0].scale.is_some());
        assert!(back.pages.iter().skip(1).all(|p| p.scale.is_none()));
    }

    #[test]
    fn roundtrip_keeps_group_and_link() {
        use ink_core::document::{ItemExtra, TextItem};
        let mut doc = sample_doc();
        let g = ink_core::id::ItemId::new();
        let extra = ItemExtra::new(Some(g), Some("https://example.org".into()));
        doc.pages[0].layers[0].items[0]
            .extra_mut()
            .clone_from(&extra);
        let mut t = TextItem::new(
            "Hallo".into(),
            vec!["Hallo".into()],
            12.0,
            Rgba::BLACK,
            100.0,
            ink_core::Point::ZERO,
        );
        t.extra.set_group(Some(g));
        doc.pages[0].layers[0].items.push(Item::Text(t));
        let back = roundtrip(&doc);
        assert_eq!(back, doc);
        assert_eq!(back.pages[0].layers[0].items[0].extra(), &extra);
    }

    #[test]
    fn roundtrip_keeps_pdf_assets_and_drops_unused() {
        use ink_core::asset::{Asset, AssetKind};
        let mut doc = sample_doc();
        let used = doc.add_asset(Asset::new(
            AssetKind::Pdf,
            "skript.pdf",
            b"%PDF-1.7 A".to_vec(),
        ));
        let _unused = doc.add_asset(Asset::new(
            AssetKind::Pdf,
            "alt.pdf",
            b"%PDF-1.7 B".to_vec(),
        ));
        doc.pages[0].background = Background::Pdf {
            asset: used.clone(),
            page: 2,
            paper: PaperTemplate::of_kind(PaperKind::Grid),
        };
        let back = roundtrip(&doc);
        assert_eq!(back.pages, doc.pages);
        assert_eq!(back.assets.len(), 1);
        let a = &back.assets[&used];
        assert_eq!(&*a.data, b"%PDF-1.7 A");
        assert_eq!(a.name, "skript.pdf");
    }

    #[test]
    fn roundtrip_keeps_images() {
        use ink_core::asset::{Asset, AssetKind};
        use ink_core::document::ImageItem;
        let mut doc = sample_doc();
        let data = b"\x89PNG\r\n\x1a\nrest".to_vec();
        assert_eq!(AssetKind::sniff_image(&data), Some(AssetKind::Png));
        let id = doc.add_asset(Asset::new(AssetKind::Png, "foto.png", data));
        let img = ImageItem::new(
            id.clone(),
            [640, 480],
            ink_core::Point::new(200.0, 300.0),
            160.0,
        )
        .with_crop([0.1, 0.0, 0.9, 1.0]);
        doc.pages[0].active_layer_mut().items.push(Item::Image(img));
        let back = roundtrip(&doc);
        assert_eq!(back.pages, doc.pages);
        assert_eq!(back.assets.len(), 1);
        assert_eq!(back.assets[&id].kind, AssetKind::Png);
    }

    #[test]
    fn corrupt_asset_is_rejected() {
        use ink_core::asset::AssetId;
        let doc = sample_doc();
        let pid = doc.pages[0].id;
        // Manifest verweist auf den Hash von "A", im Archiv liegt aber "B".
        let id = AssetId::of(b"A");
        let manifest = format!(r#"{{"format":"schreibapp","version":2,"page_order":["{pid}"]}}"#);
        let document = format!(
            r#"{{"id":"{}","title":"x","pages":[{{"id":"{pid}","size":{{"type":"a4"}},"layers":[]}}],"assets":[{{"id":"{id}","kind":"pdf"}}]}}"#,
            doc.id
        );
        let page = rmp_serde::to_vec_named(&PageContent { layers: vec![] }).unwrap();
        let asset = format!("assets/{id}.pdf");
        let pp = page_path_v3(pid);
        let buf = archive_bytes(&[
            ("mimetype", MIMETYPE.as_bytes()),
            ("manifest.json", manifest.as_bytes()),
            ("document.json", document.as_bytes()),
            (&pp, &page),
            (&asset, b"B"),
        ]);
        match read_from(Cursor::new(buf)) {
            Err(FormatError::CorruptAsset(name)) => assert_eq!(name, id.to_string()),
            other => panic!("unerwartet: {other:?}"),
        }
        // Ungültige Asset-Namen (Pfad-Tricks) werden abgelehnt.
        let evil = document.replace(id.as_str(), "../../x");
        let buf = archive_bytes(&[
            ("mimetype", MIMETYPE.as_bytes()),
            ("manifest.json", manifest.as_bytes()),
            ("document.json", evil.as_bytes()),
            (&pp, &page),
        ]);
        assert!(matches!(
            read_from(Cursor::new(buf)),
            Err(FormatError::CorruptAsset(_))
        ));
    }

    #[test]
    fn roundtrip_keeps_endless_format_and_length() {
        let mut doc = sample_doc();
        let mut page = Page::new(
            PageSize::Endless {
                width: 595.28,
                height: 2526.0,
            },
            Background::Paper(PaperTemplate::of_kind(PaperKind::Lined)),
        );
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(10.0, 2000.0, 0.5), 0.0);
        s.push(StrokePoint::new(50.0, 2010.0, 0.5), 0.0);
        page.active_layer_mut().items.push(Item::Stroke(s));
        doc.pages.push(page.into());
        let back = roundtrip(&doc);
        assert_eq!(back, doc);
        assert_eq!(
            back.pages[2].size,
            PageSize::Endless {
                width: 595.28,
                height: 2526.0
            }
        );
    }

    #[test]
    fn roundtrip_empty_document() {
        let mut doc = Document::new("leer");
        doc.pages.clear();
        assert_eq!(roundtrip(&doc), doc);
    }

    #[test]
    fn roundtrip_file_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.snote");
        let doc = sample_doc();
        save(&doc, &path).unwrap();
        assert!(!tmp_path(&path).exists());
        assert_eq!(load(&path).unwrap(), doc);
        // Überschreiben funktioniert ebenfalls.
        let mut doc2 = doc.clone();
        doc2.title = "neu".into();
        save(&doc2, &path).unwrap();
        assert_eq!(load(&path).unwrap().title, "neu");
    }

    #[test]
    fn mimetype_is_first_and_stored() {
        let buf = write_to(&sample_doc(), Cursor::new(Vec::new()))
            .unwrap()
            .into_inner();
        let mut zip = ZipArchive::new(Cursor::new(buf)).unwrap();
        let f = zip.by_index(0).unwrap();
        assert_eq!(f.name().unwrap(), "mimetype");
        assert_eq!(f.compression(), CompressionMethod::Stored);
    }

    /// Baut ein Archiv mit frei wählbarem Inhalt für Fehlerfälle.
    fn archive_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn archive(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn rejects_newer_version() {
        let buf = archive(&[
            ("mimetype", MIMETYPE),
            (
                "manifest.json",
                r#"{"format":"schreibapp","version":99,"page_order":[]}"#,
            ),
        ]);
        match read_from(Cursor::new(buf)) {
            Err(FormatError::TooNew {
                found: 99,
                supported,
            }) => assert_eq!(supported, FORMAT_VERSION),
            other => panic!("unerwartet: {other:?}"),
        }
    }

    #[test]
    fn rejects_foreign_files() {
        let buf = archive(&[("mimetype", "application/epub+zip")]);
        assert!(matches!(
            read_from(Cursor::new(buf)),
            Err(FormatError::WrongFormat(_))
        ));
        assert!(matches!(
            read_from(Cursor::new(b"kein zip".to_vec())),
            Err(FormatError::Zip(_))
        ));
    }

    #[test]
    fn reports_missing_page_file() {
        let doc = sample_doc();
        let id = doc.pages[0].id;
        let manifest = format!(r#"{{"format":"schreibapp","version":1,"page_order":["{id}"]}}"#);
        let document = format!(
            r#"{{"id":"{}","title":"x","pages":[{{"id":"{id}","size":{{"type":"a4"}},"layers":[]}}]}}"#,
            doc.id
        );
        let buf = archive(&[
            ("mimetype", MIMETYPE),
            ("manifest.json", &manifest),
            ("document.json", &document),
        ]);
        match read_from(Cursor::new(buf)) {
            Err(FormatError::Missing(name)) => assert_eq!(name, page_path_v3(id)),
            other => panic!("unerwartet: {other:?}"),
        }
    }

    #[test]
    fn ignores_unknown_fields_for_forward_compat() {
        let doc = Document::new("x");
        let buf = write_to(&doc, Cursor::new(Vec::new()))
            .unwrap()
            .into_inner();
        // Manifest mit zusätzlichem Feld neu schreiben.
        let mut src = ZipArchive::new(Cursor::new(buf)).unwrap();
        let mut entries = Vec::new();
        for i in 0..src.len() {
            let mut f = src.by_index(i).unwrap();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            entries.push((f.name().unwrap().into_owned(), data));
        }
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, mut data) in entries {
            if name == "manifest.json" {
                let mut v: serde_json::Value = serde_json::from_slice(&data).unwrap();
                v["zukunft"] = serde_json::json!(true);
                data = serde_json::to_vec(&v).unwrap();
            }
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(&data).unwrap();
        }
        let buf = zip.finish().unwrap().into_inner();
        assert_eq!(read_from(Cursor::new(buf)).unwrap(), doc);
    }
}
