//! PDF-Dienst auf einem eigenen Thread: rendert Kacheln nach Wunschliste,
//! öffnet PDFs, exportiert und sucht, ohne die Oberfläche zu blockieren.

use crate::engine::{Engine, PdfInfo, PixelRegion, SearchHit};
use crate::export::ExportOptions;
use crate::{PdfError, Result};
use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use ink_core::Document;
use ink_core::asset::{Asset, AssetId};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

/// Kantenlänge einer Kachel in Pixeln.
pub const TILE_PX: u32 = 512;
/// Zoomstufen: Pixel pro Punkt = 2^level.
pub const MIN_LEVEL: i8 = -3;
pub const MAX_LEVEL: i8 = 3;

/// Eine Kachel: Seite eines PDFs, Zoomstufe, Spalte/Zeile.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileKey {
    pub asset: AssetId,
    pub page: u32,
    pub level: i8,
    pub tx: u32,
    pub ty: u32,
}

impl TileKey {
    /// Pixel pro Punkt.
    #[must_use]
    pub fn scale(&self) -> f32 {
        2f32.powi(i32::from(self.level))
    }

    /// Kantenlänge der Kachel in Punkt.
    #[must_use]
    pub fn size_pt(&self) -> f32 {
        TILE_PX as f32 / self.scale()
    }

    /// Bereich der Kachel auf der Seite in Punkt `(x0, y0, x1, y1)` (am Rand beschnitten).
    #[must_use]
    pub fn rect_pt(&self, page_w: f32, page_h: f32) -> [f32; 4] {
        let s = self.size_pt();
        let x0 = self.tx as f32 * s;
        let y0 = self.ty as f32 * s;
        [x0, y0, (x0 + s).min(page_w), (y0 + s).min(page_h)]
    }

    /// Pixelgröße der Kachel (am Seitenrand kleiner).
    #[must_use]
    pub fn size_px(&self, page_w: f32, page_h: f32) -> (u32, u32) {
        let [x0, y0, x1, y1] = self.rect_pt(page_w, page_h);
        let px = |v: f32| (v * self.scale()).ceil().clamp(1.0, TILE_PX as f32) as u32;
        (px(x1 - x0), px(y1 - y0))
    }
}

/// Passende Zoomstufe für `px_per_pt` (nächste höhere Zweierpotenz, damit scharf).
#[must_use]
pub fn level_for(px_per_pt: f32) -> i8 {
    if !px_per_pt.is_finite() || px_per_pt <= 0.0 {
        return 0;
    }
    let l = px_per_pt.log2().ceil();
    l.clamp(f32::from(MIN_LEVEL), f32::from(MAX_LEVEL)) as i8
}

/// Kacheln, die den sichtbaren Bereich `visible` (Punkt, `x0,y0,x1,y1`) einer
/// Seite der Größe `page_w`×`page_h` abdecken.
#[must_use]
pub fn tiles_for(
    asset: &AssetId,
    page: u32,
    page_w: f32,
    page_h: f32,
    level: i8,
    visible: [f32; 4],
) -> Vec<TileKey> {
    let s = TILE_PX as f32 / 2f32.powi(i32::from(level));
    let x0 = visible[0].max(0.0);
    let y0 = visible[1].max(0.0);
    let x1 = visible[2].min(page_w);
    let y1 = visible[3].min(page_h);
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    let idx = |v: f32| (v / s).floor().max(0.0) as u32;
    let (tx0, ty0) = (idx(x0), idx(y0));
    let (tx1, ty1) = (idx((x1 - 1e-3).max(x0)), idx((y1 - 1e-3).max(y0)));
    let mut out = Vec::new();
    for ty in ty0..=ty1 {
        for tx in tx0..=tx1 {
            out.push(TileKey {
                asset: asset.clone(),
                page,
                level,
                tx,
                ty,
            });
        }
    }
    out
}

/// Fertige Kachel (RGBA, Zeile für Zeile).
#[derive(Debug, Clone)]
pub struct TileImage {
    pub key: TileKey,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Was der Dienst zurückmeldet.
#[derive(Debug)]
pub enum ServiceEvent {
    Opened {
        asset: AssetId,
        result: std::result::Result<PdfInfo, String>,
    },
    Tile(TileImage),
    TileFailed(TileKey, String),
    Exported {
        path: PathBuf,
        result: std::result::Result<(), String>,
    },
    Searched {
        query: String,
        hits: Vec<(AssetId, SearchHit)>,
    },
    /// Zeichen einer PDF-Seite mit Boxen (Textauswahl).
    PageText {
        asset: AssetId,
        page: u32,
        result: std::result::Result<Vec<crate::text::PageChar>, String>,
    },
    /// Bereich einer Seite als Bild (Geste „Bereich kopieren“).
    Area {
        result: std::result::Result<Thumbnail, String>,
    },
    /// Vorschaubild der ersten Seite einer Notiz (Bibliothek).
    Thumbnail {
        file: PathBuf,
        result: std::result::Result<Thumbnail, String>,
    },
}

/// Vorschaubild als RGBA-Pixel.
#[derive(Debug, Clone)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Was exportiert werden soll.
#[derive(Debug, Clone)]
pub enum ExportKind {
    Pdf(ExportOptions),
    Png {
        page: usize,
        dpi: f32,
    },
    Jpg {
        page: usize,
        dpi: f32,
        quality: u8,
    },
    /// Seite als SVG; mit `items` nur diese Elemente (Auswahl).
    Svg {
        page: usize,
        items: Option<Vec<ink_core::id::ItemId>>,
    },
}

enum Cmd {
    Open(Asset),
    Wake,
    Export {
        doc: Box<Document>,
        kind: ExportKind,
        path: PathBuf,
    },
    Search {
        assets: Vec<Asset>,
        query: String,
    },
    Thumbnail {
        file: PathBuf,
        cache: Option<PathBuf>,
        width: u32,
    },
    PageText {
        asset: Asset,
        page: u32,
    },
    Area {
        doc: Box<Document>,
        page: usize,
        rect: [f32; 4],
        max_px: u32,
    },
}

type Notify = Arc<dyn Fn() + Send + Sync>;
/// Wunschliste: Kachel und Seitengröße in Punkt.
type TileList = Vec<(TileKey, (f32, f32))>;

/// Offene Kachelwünsche und die Kachel, die gerade gerendert wird.
#[derive(Default)]
struct Wanted {
    list: TileList,
    /// Die Oberfläche wünscht sich diese Kachel in jedem Frame weiter, bis sie
    /// ankommt; ohne diesen Merker würde jede langsame Kachel doppelt gerendert.
    rendering: Option<TileKey>,
}

impl Wanted {
    /// Neue Wunschliste; `false`, wenn sich nichts geändert hat.
    fn replace(&mut self, mut tiles: TileList) -> bool {
        tiles.retain(|(k, _)| self.rendering.as_ref() != Some(k));
        if self.list == tiles {
            return false;
        }
        self.list = tiles;
        true
    }

    /// Nächste Kachel zum Rendern (gilt bis [`Self::finished`] als in Arbeit).
    fn start_next(&mut self) -> Option<(TileKey, (f32, f32))> {
        if self.list.is_empty() {
            return None;
        }
        let next = self.list.remove(0);
        self.rendering = Some(next.0.clone());
        Some(next)
    }

    fn finished(&mut self) {
        self.rendering = None;
    }
}

/// Griff auf den Dienst-Thread. Beim Fallenlassen endet der Thread.
pub struct PdfService {
    cmd: Option<Sender<Cmd>>,
    events: Receiver<ServiceEvent>,
    wanted: Arc<Mutex<Wanted>>,
    thread: Option<JoinHandle<()>>,
}

impl PdfService {
    /// Startet den Dienst. `notify` wird nach jedem Ergebnis aufgerufen
    /// (z. B. um die Oberfläche neu zeichnen zu lassen).
    pub fn start(notify: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        // Früh prüfen, ob pdfium da ist, damit die App das melden kann.
        crate::pdfium()?;
        let (cmd_tx, cmd_rx) = unbounded::<Cmd>();
        let (ev_tx, ev_rx) = unbounded::<ServiceEvent>();
        let wanted: Arc<Mutex<Wanted>> = Arc::default();
        let notify: Notify = Arc::new(notify);
        let w = Arc::clone(&wanted);
        let thread = std::thread::Builder::new()
            .name("pdf".into())
            .spawn(move || worker(&cmd_rx, &ev_tx, &w, &notify))?;
        Ok(Self {
            cmd: Some(cmd_tx),
            events: ev_rx,
            wanted,
            thread: Some(thread),
        })
    }

    fn send(&self, c: Cmd) -> Result<()> {
        self.cmd
            .as_ref()
            .ok_or(PdfError::ServiceGone)?
            .send(c)
            .map_err(|_| PdfError::ServiceGone)
    }

    /// PDF öffnen (Antwort: `ServiceEvent::Opened`).
    pub fn open(&self, asset: Asset) -> Result<()> {
        self.send(Cmd::Open(asset))
    }

    /// Ersetzt die Wunschliste der Kacheln (wichtigste zuerst) mit Seitengröße
    /// in Punkt. Veraltete Wünsche verfallen dadurch automatisch.
    pub fn want_tiles(&self, tiles: Vec<(TileKey, (f32, f32))>) -> Result<()> {
        {
            let mut w = self.wanted.lock().unwrap_or_else(PoisonError::into_inner);
            if !w.replace(tiles) {
                return Ok(());
            }
        }
        self.send(Cmd::Wake)
    }

    pub fn export(&self, doc: Document, kind: ExportKind, path: PathBuf) -> Result<()> {
        self.send(Cmd::Export {
            doc: Box::new(doc),
            kind,
            path,
        })
    }

    pub fn search(&self, assets: Vec<Asset>, query: String) -> Result<()> {
        self.send(Cmd::Search { assets, query })
    }

    /// Vorschaubild der ersten Seite einer `.snote`-Datei. Liegt `cache` schon
    /// vor, wird es nur gelesen; sonst gerendert und dort als PNG abgelegt.
    pub fn thumbnail(&self, file: PathBuf, cache: Option<PathBuf>, width: u32) -> Result<()> {
        self.send(Cmd::Thumbnail { file, cache, width })
    }

    /// Zeichen einer PDF-Seite anfordern (Antwort: `ServiceEvent::PageText`).
    pub fn page_text(&self, asset: Asset, page: u32) -> Result<()> {
        self.send(Cmd::PageText { asset, page })
    }

    /// Bereich `rect` (Seitenpunkte) der Seite `page` als Bild rendern
    /// (Antwort: `ServiceEvent::Area`).
    pub fn area(&self, doc: Document, page: usize, rect: [f32; 4], max_px: u32) -> Result<()> {
        self.send(Cmd::Area {
            doc: Box::new(doc),
            page,
            rect,
            max_px,
        })
    }

    /// Alle angekommenen Ergebnisse abholen.
    pub fn poll(&self) -> Vec<ServiceEvent> {
        self.events.try_iter().collect()
    }
}

impl Drop for PdfService {
    fn drop(&mut self) {
        self.cmd = None; // Kanal schließen → Thread endet.
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn worker(
    cmds: &Receiver<Cmd>,
    events: &Sender<ServiceEvent>,
    wanted: &Mutex<Wanted>,
    notify: &Notify,
) {
    let mut engine = match Engine::new() {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("PDF-Dienst ohne pdfium: {e}");
            return;
        }
    };
    let emit = |e: ServiceEvent| {
        let _ = events.send(e);
        notify();
    };
    loop {
        // Erst alle Befehle abarbeiten, dann eine Kachel, dann wieder Befehle.
        let lock = || wanted.lock().unwrap_or_else(PoisonError::into_inner);
        match cmds.try_recv() {
            Ok(cmd) => {
                handle(&mut engine, cmd, &emit);
                continue;
            }
            Err(TryRecvError::Disconnected) => return,
            Err(TryRecvError::Empty) => {}
        }
        let next_tile = lock().start_next();
        if next_tile.is_none() {
            // Nichts zu tun: auf den nächsten Befehl warten.
            match cmds.recv() {
                Ok(cmd) => handle(&mut engine, cmd, &emit),
                Err(_) => return,
            }
            continue;
        }
        if let Some((key, (pw, ph))) = next_tile {
            let (w, h) = key.size_px(pw, ph);
            let x = (key.tx * TILE_PX) as i32;
            let y = (key.ty * TILE_PX) as i32;
            let region = PixelRegion { x, y, w, h };
            match engine.render_region(&key.asset, key.page, key.scale(), region) {
                Ok(rgba) => emit(ServiceEvent::Tile(TileImage {
                    key,
                    width: w,
                    height: h,
                    rgba,
                })),
                Err(e) => emit(ServiceEvent::TileFailed(key, e.to_string())),
            }
            lock().finished();
        }
    }
}

fn handle(engine: &mut Engine, cmd: Cmd, emit: &dyn Fn(ServiceEvent)) {
    match cmd {
        Cmd::Wake => {}
        Cmd::Open(asset) => {
            let result = engine.open(&asset).map_err(|e| e.to_string());
            emit(ServiceEvent::Opened {
                asset: asset.id,
                result,
            });
        }
        Cmd::Export { doc, kind, path } => {
            let result = (|| -> Result<()> {
                let bytes = match &kind {
                    ExportKind::Pdf(o) => engine.export_pdf(&doc, o)?,
                    ExportKind::Png { page, dpi } => engine.export_png(&doc, *page, *dpi)?,
                    ExportKind::Jpg { page, dpi, quality } => {
                        engine.export_jpg(&doc, *page, *dpi, *quality)?
                    }
                    ExportKind::Svg { page, items } => {
                        engine.export_svg(&doc, *page, items.as_deref())?
                    }
                };
                write_atomic(&path, &bytes)?;
                Ok(())
            })()
            .map_err(|e| e.to_string());
            emit(ServiceEvent::Exported { path, result });
        }
        Cmd::Thumbnail { file, cache, width } => {
            let result =
                thumbnail(engine, &file, cache.as_deref(), width).map_err(|e| e.to_string());
            emit(ServiceEvent::Thumbnail { file, result });
        }
        Cmd::PageText { asset, page } => {
            let result = engine
                .open(&asset)
                .and_then(|_| engine.page_chars(&asset.id, page))
                .map_err(|e| e.to_string());
            emit(ServiceEvent::PageText {
                asset: asset.id,
                page,
                result,
            });
        }
        Cmd::Area {
            doc,
            page,
            rect,
            max_px,
        } => {
            let result = engine
                .render_area(&doc, page, rect, max_px)
                .map(|img| Thumbnail {
                    width: img.width(),
                    height: img.height(),
                    rgba: img.into_raw(),
                })
                .map_err(|e| e.to_string());
            emit(ServiceEvent::Area { result });
        }
        Cmd::Search { assets, query } => {
            let mut hits = Vec::new();
            for a in &assets {
                if engine.open(a).is_err() {
                    continue;
                }
                if let Ok(h) = engine.search(&a.id, &query) {
                    hits.extend(h.into_iter().map(|h| (a.id.clone(), h)));
                }
            }
            emit(ServiceEvent::Searched { query, hits });
        }
    }
}

fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

fn thumbnail(
    engine: &mut Engine,
    file: &std::path::Path,
    cache: Option<&std::path::Path>,
    width: u32,
) -> Result<Thumbnail> {
    if let Some(c) = cache
        && let Ok(img) = image::open(c)
    {
        let img = img.to_rgba8();
        return Ok(Thumbnail {
            width: img.width(),
            height: img.height(),
            rgba: img.into_raw(),
        });
    }
    let mut doc = ink_format::load(file).map_err(|e| PdfError::Open(e.to_string()))?;
    doc.pages.truncate(1);
    let img = engine.thumbnail(&doc, 0, width)?;
    if let Some(c) = cache {
        if let Some(dir) = c.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = img.save_with_format(c, image::ImageFormat::Png) {
            tracing::warn!("Vorschaubild nicht zwischengespeichert: {e}");
        }
    }
    Ok(Thumbnail {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_in_progress_is_not_queued_again() {
        let id = AssetId::of(b"x");
        let all: TileList = tiles_for(&id, 0, 595.0, 842.0, 0, [0.0, 0.0, 595.0, 842.0])
            .into_iter()
            .map(|k| (k, (595.0, 842.0)))
            .collect();
        let mut w = Wanted::default();
        assert!(w.replace(all.clone()));
        let (first, _) = w.start_next().unwrap();
        // Nächster Frame: Oberfläche wünscht sich noch alle vier Kacheln.
        assert!(!w.replace(all.clone()), "nichts Neues");
        assert_eq!(w.list.len(), 3);
        assert!(w.list.iter().all(|(k, _)| *k != first));
        w.finished();
        assert!(w.replace(all), "danach darf sie wieder angefordert werden");
        assert_eq!(w.list.len(), 4);
    }

    #[test]
    fn tiles_cover_visible_area() {
        let id = AssetId::of(b"x");
        // A4 bei Stufe 0 (1 px/pt): 595×842 → 2×2 Kacheln.
        let all = tiles_for(&id, 0, 595.0, 842.0, 0, [0.0, 0.0, 595.0, 842.0]);
        assert_eq!(all.len(), 4);
        let last = &all[3];
        assert_eq!(last.size_px(595.0, 842.0), (83, 330));
        // Nur die linke obere Ecke sichtbar.
        let some = tiles_for(&id, 0, 595.0, 842.0, 1, [0.0, 0.0, 100.0, 100.0]);
        assert_eq!(some.len(), 1);
        assert!(tiles_for(&id, 0, 595.0, 842.0, 0, [700.0, 0.0, 800.0, 10.0]).is_empty());
        assert_eq!(level_for(1.0), 0);
        assert_eq!(level_for(1.3), 1);
        assert_eq!(level_for(0.3), -1);
        assert_eq!(level_for(100.0), MAX_LEVEL);
    }
}
