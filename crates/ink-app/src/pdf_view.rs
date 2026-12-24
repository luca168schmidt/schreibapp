//! PDF-Hintergründe in der App: Kacheln anfordern, als Texturen cachen und
//! unter der Tinte zeichnen; Import, Export und Suche anstoßen.
//!
//! Pro sichtbarer PDF-Seite wird zuerst eine grobe Vorschau-Kachel (ganze
//! Seite, wenige Pixel) gezeichnet, darüber scharfe Kacheln passend zum Zoom.
//! Gerendert wird im PDF-Dienst-Thread; die Oberfläche wartet nie.

use egui::{Color32, Painter, Pos2, Rect, TextureHandle, TextureOptions};
use ink_core::Document;
use ink_core::asset::{Asset, AssetId};
use ink_core::document::Page;
use ink_pdf::{
    ExportKind, MIN_LEVEL, PdfInfo, PdfService, SearchHit, ServiceEvent, TILE_PX, TileKey,
    level_for, tiles_for,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// Speichergrenze für Kachel-Texturen (RGBA-Bytes).
const TEXTURE_BUDGET: usize = 384 * 1024 * 1024;

struct CachedTile {
    tex: TextureHandle,
    bytes: usize,
    last_used: u64,
}

/// Suchergebnis, auf Dokumentseiten abgebildet.
#[derive(Debug, Clone, PartialEq)]
pub struct DocHit {
    pub page_index: usize,
    pub rects: Vec<[f32; 4]>,
}

/// Lage einer Seite auf dem Bildschirm.
#[derive(Debug, Clone, Copy)]
pub struct OnScreen {
    /// Seitenrechteck auf dem Bildschirm.
    pub screen: Rect,
    /// Sichtbarer Bereich (Ausschnitt des Fensters bzw. der Leiste).
    pub clip: Rect,
    /// egui-Punkte je Seitenpunkt.
    pub zoom: f32,
    /// Physische Pixel je egui-Punkt.
    pub ppp: f32,
    /// 0 = Hauptansicht, höher = weniger wichtig (Miniaturen).
    pub priority: u8,
}

/// Rückmeldungen für die Statusleiste.
pub enum PdfNotice {
    Info(String),
    Error(String),
    /// Export erfolgreich geschrieben.
    Exported(std::path::PathBuf),
    /// Vorschaubild für die Bibliothek.
    Thumbnail(std::path::PathBuf, Result<ink_pdf::Thumbnail, String>),
    /// Bereich einer Seite als Bild (Geste „Bereich kopieren“).
    Area(Result<ink_pdf::Thumbnail, String>),
}

/// Zeichen einer PDF-Seite (Asset, Seite im PDF).
type PageTextKey = (AssetId, u32);

struct TileCtx {
    screen: Rect,
    zoom: f32,
    size: (f32, f32),
}

pub struct PdfView {
    service: Option<PdfService>,
    /// Grund, warum PDF nicht verfügbar ist.
    pub unavailable: Option<String>,
    opened: HashMap<AssetId, PdfInfo>,
    failed: HashMap<AssetId, String>,
    requested_open: HashSet<AssetId>,
    tiles: HashMap<TileKey, CachedTile>,
    /// Nicht renderbare Kacheln: nicht in jedem Frame erneut anfordern.
    failed_tiles: HashSet<TileKey>,
    /// Wünsche dieses Frames: (Priorität, Kachel, Seitengröße).
    wanted: Vec<(u8, f32, TileKey, (f32, f32))>,
    frame: u64,
    texture_bytes: usize,
    /// Laufende Exporte (für die Anzeige).
    pub exporting: usize,
    /// Letzte Suche.
    pub query: String,
    pub hits: Vec<DocHit>,
    pub hit_cursor: usize,
    pub searching: bool,
    /// Zeichen mit Boxen je PDF-Seite (Textauswahl, Markieren), einmal geholt.
    page_texts: HashMap<PageTextKey, std::sync::Arc<Vec<ink_pdf::text::PageChar>>>,
    text_requested: HashSet<PageTextKey>,
}

impl PdfView {
    pub fn new(ctx: &egui::Context) -> Self {
        let c = ctx.clone();
        let (service, unavailable) = match PdfService::start(move || c.request_repaint()) {
            Ok(s) => (Some(s), None),
            Err(e) => {
                tracing::warn!("PDF nicht verfügbar: {e}");
                (None, Some(e.to_string()))
            }
        };
        Self {
            service,
            unavailable,
            opened: HashMap::new(),
            failed: HashMap::new(),
            requested_open: HashSet::new(),
            tiles: HashMap::new(),
            failed_tiles: HashSet::new(),
            wanted: Vec::new(),
            frame: 0,
            texture_bytes: 0,
            exporting: 0,
            query: String::new(),
            hits: Vec::new(),
            hit_cursor: 0,
            searching: false,
            page_texts: HashMap::new(),
            text_requested: HashSet::new(),
        }
    }

    #[must_use]
    pub fn available(&self) -> bool {
        self.service.is_some()
    }

    /// Fordert ein Vorschaubild an; `false`, wenn PDF nicht verfügbar ist.
    pub fn request_thumbnail(
        &self,
        file: std::path::PathBuf,
        cache: Option<std::path::PathBuf>,
        width: u32,
    ) -> bool {
        self.service
            .as_ref()
            .is_some_and(|s| s.thumbnail(file, cache, width).is_ok())
    }

    /// Beim Wechsel des Dokuments: Kacheln bleiben (Assets sind per Hash
    /// eindeutig), nur die Suche wird zurückgesetzt.
    pub fn document_changed(&mut self) {
        self.hits.clear();
        self.hit_cursor = 0;
        self.failed_tiles.clear();
    }

    /// Ergebnisse des Dienstes abholen. Zu Beginn jedes Frames aufrufen.
    pub fn begin_frame(&mut self, ctx: &egui::Context, doc: &Document) -> Vec<PdfNotice> {
        self.frame += 1;
        self.wanted.clear();
        let mut notices = Vec::new();
        let Some(service) = &self.service else {
            return notices;
        };
        for ev in service.poll() {
            match ev {
                ServiceEvent::Opened { asset, result } => match result {
                    Ok(info) => {
                        self.opened.insert(asset, info);
                    }
                    Err(e) => {
                        notices.push(PdfNotice::Error(format!(
                            "PDF konnte nicht geöffnet werden: {e}"
                        )));
                        self.failed.insert(asset, e);
                    }
                },
                ServiceEvent::Tile(img) => {
                    let size = [img.width as usize, img.height as usize];
                    if img.rgba.len() != size[0] * size[1] * 4 {
                        continue;
                    }
                    let image = egui::ColorImage::from_rgba_unmultiplied(size, &img.rgba);
                    let tex = ctx.load_texture(
                        format!(
                            "pdf-{}-{}-{}-{}",
                            img.key.page, img.key.level, img.key.tx, img.key.ty
                        ),
                        image,
                        TextureOptions::LINEAR,
                    );
                    let bytes = img.rgba.len();
                    self.texture_bytes += bytes;
                    if let Some(old) = self.tiles.insert(
                        img.key,
                        CachedTile {
                            tex,
                            bytes,
                            last_used: self.frame,
                        },
                    ) {
                        self.texture_bytes = self.texture_bytes.saturating_sub(old.bytes);
                    }
                }
                ServiceEvent::TileFailed(key, e) => {
                    tracing::warn!("Kachel fehlgeschlagen: {e}");
                    self.failed_tiles.insert(key);
                }
                ServiceEvent::Exported { path, result } => {
                    self.exporting = self.exporting.saturating_sub(1);
                    notices.push(match result {
                        Ok(()) => PdfNotice::Info(format!("Exportiert: {}", path.display())),
                        Err(e) => PdfNotice::Error(format!("Export fehlgeschlagen: {e}")),
                    });
                    notices.push(PdfNotice::Exported(path));
                }
                ServiceEvent::Searched { query, hits } => {
                    if query != self.query {
                        continue;
                    }
                    self.searching = false;
                    self.hits = map_hits(doc, &hits);
                    self.hit_cursor = 0;
                    notices.push(PdfNotice::Info(match self.hits.len() {
                        0 => format!("„{query}“ nicht gefunden"),
                        n => format!("„{query}“: {n} Treffer"),
                    }));
                }
                ServiceEvent::Thumbnail { file, result } => {
                    notices.push(PdfNotice::Thumbnail(file, result));
                }
                ServiceEvent::PageText {
                    asset,
                    page,
                    result,
                } => {
                    let chars = result.unwrap_or_else(|e| {
                        tracing::warn!("PDF-Text nicht lesbar: {e}");
                        Vec::new()
                    });
                    self.page_texts
                        .insert((asset, page), std::sync::Arc::new(chars));
                }
                ServiceEvent::Area { result } => notices.push(PdfNotice::Area(result)),
            }
        }
        notices
    }

    /// Zeichnet den PDF-Hintergrund einer Seite (nichts bei Papierseiten).
    pub fn paint_page(&mut self, painter: &Painter, doc: &Document, page: &Page, at: OnScreen) {
        let Some((id, pdf_page)) = page.background.pdf() else {
            return;
        };
        let screen = at.screen;
        let Some(asset) = doc.assets.get(id) else {
            self.placeholder(painter, screen, "Eingebettete PDF fehlt");
            return;
        };
        if self.service.is_none() {
            self.placeholder(
                painter,
                screen,
                "PDF-Anzeige nicht verfügbar (pdfium fehlt)",
            );
            return;
        }
        if let Some(e) = self.failed.get(id) {
            let msg = format!("PDF-Fehler: {e}");
            self.placeholder(painter, screen, &msg);
            return;
        }
        if !self.opened.contains_key(id) {
            self.request_open(asset);
            return;
        }
        let (w, h) = page.size.dimensions();
        let visible = at.clip.intersect(screen);
        if visible.width() <= 0.0 || visible.height() <= 0.0 {
            return;
        }
        let zoom = at.zoom;
        let to_pt = |p: Pos2| [(p.x - screen.min.x) / zoom, (p.y - screen.min.y) / zoom];
        let [vx0, vy0] = to_pt(visible.min);
        let [vx1, vy1] = to_pt(visible.max);
        let center = [(vx0 + vx1) * 0.5, (vy0 + vy1) * 0.5];
        let device = zoom * at.ppp;

        // Grobe Vorschau der ganzen Seite in einer Kachel.
        let mut base_level = level_for(TILE_PX as f32 / w.max(h).max(1.0)).min(level_for(device));
        while base_level > MIN_LEVEL && 2f32.powi(i32::from(base_level)) * w.max(h) > TILE_PX as f32
        {
            base_level -= 1;
        }
        let ctx = TileCtx {
            screen,
            zoom,
            size: (w, h),
        };
        for key in tiles_for(id, pdf_page, w, h, base_level, [0.0, 0.0, w, h]) {
            self.draw_or_want(painter, &key, &ctx, at.priority, 0.0);
        }
        // Scharfe Kacheln für den sichtbaren Bereich, nahe der Mitte zuerst.
        let level = level_for(device);
        if level > base_level {
            for key in tiles_for(id, pdf_page, w, h, level, [vx0, vy0, vx1, vy1]) {
                let r = key.rect_pt(w, h);
                let d = ((r[0] + r[2]) * 0.5 - center[0]).hypot((r[1] + r[3]) * 0.5 - center[1]);
                self.draw_or_want(painter, &key, &ctx, at.priority.saturating_add(1), d);
            }
        }
    }

    fn draw_or_want(
        &mut self,
        painter: &Painter,
        key: &TileKey,
        ctx: &TileCtx,
        priority: u8,
        distance: f32,
    ) {
        let [x0, y0, x1, y1] = key.rect_pt(ctx.size.0, ctx.size.1);
        let (o, z) = (ctx.screen.min, ctx.zoom);
        let rect = Rect::from_min_max(
            Pos2::new(o.x + x0 * z, o.y + y0 * z),
            Pos2::new(o.x + x1 * z, o.y + y1 * z),
        );
        match self.tiles.get_mut(key) {
            Some(t) => {
                t.last_used = self.frame;
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                painter.image(t.tex.id(), rect, uv, Color32::WHITE);
            }
            None => {
                if !self.failed_tiles.contains(key) {
                    self.wanted
                        .push((priority, distance, key.clone(), ctx.size));
                }
            }
        }
    }

    fn placeholder(&self, painter: &Painter, screen: Rect, text: &str) {
        painter.text(
            screen.center_top() + egui::vec2(0.0, 24.0),
            egui::Align2::CENTER_TOP,
            text,
            egui::FontId::proportional(14.0),
            Color32::from_rgb(160, 60, 60),
        );
    }

    fn request_open(&mut self, asset: &Asset) {
        if self.requested_open.insert(asset.id.clone())
            && let Some(s) = &self.service
            && let Err(e) = s.open(asset.clone())
        {
            self.failed.insert(asset.id.clone(), e.to_string());
        }
    }

    /// Wünsche an den Dienst schicken und alte Texturen verdrängen.
    pub fn end_frame(&mut self) {
        let Some(service) = &self.service else {
            return;
        };
        let mut wanted = std::mem::take(&mut self.wanted);
        wanted.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        wanted.dedup_by(|a, b| a.2 == b.2);
        // Höchstens einige Kacheln gleichzeitig unterwegs, damit Wünsche aktuell bleiben.
        let list: Vec<(TileKey, (f32, f32))> = wanted
            .into_iter()
            .take(64)
            .map(|(_, _, k, s)| (k, s))
            .collect();
        if service.want_tiles(list).is_err() {
            self.unavailable = Some("PDF-Dienst beendet".into());
        }
        // Verdrängen: am längsten unbenutzte Kacheln zuerst, nie die dieses Frames.
        if self.texture_bytes > TEXTURE_BUDGET {
            let mut keys: Vec<(u64, TileKey)> = self
                .tiles
                .iter()
                .filter(|(_, t)| t.last_used < self.frame)
                .map(|(k, t)| (t.last_used, k.clone()))
                .collect();
            keys.sort_by_key(|(u, _)| *u);
            for (_, k) in keys {
                if self.texture_bytes <= TEXTURE_BUDGET * 3 / 4 {
                    break;
                }
                if let Some(t) = self.tiles.remove(&k) {
                    self.texture_bytes = self.texture_bytes.saturating_sub(t.bytes);
                }
            }
        }
    }

    /// Export im Hintergrund starten.
    pub fn export(&mut self, doc: Document, kind: ExportKind, path: PathBuf) -> Result<(), String> {
        let s = self.service.as_ref().ok_or_else(|| self.why())?;
        s.export(doc, kind, path).map_err(|e| e.to_string())?;
        self.exporting += 1;
        Ok(())
    }

    /// Zeichen der PDF-Seite hinter der Dokumentseite `page`; fordert sie
    /// beim ersten Mal im Hintergrund an (`None`, solange sie unterwegs sind
    /// oder die Seite kein PDF zeigt). Billig genug für jeden Frame.
    pub fn page_chars(
        &mut self,
        doc: &Document,
        page: usize,
    ) -> Option<std::sync::Arc<Vec<ink_pdf::text::PageChar>>> {
        let (id, pdf_page) = doc.pages.get(page)?.background.pdf()?;
        let key = (id.clone(), pdf_page);
        if let Some(t) = self.page_texts.get(&key) {
            return Some(std::sync::Arc::clone(t));
        }
        if !self.text_requested.contains(&key)
            && let Some(asset) = doc.assets.get(id)
            && let Some(s) = &self.service
        {
            self.text_requested.insert(key.clone());
            if let Err(e) = s.page_text(asset.clone(), pdf_page) {
                tracing::warn!("PDF-Text nicht angefordert: {e}");
            }
        }
        None
    }

    /// Bereich `rect` (Seitenpunkte) der Seite `page` im Hintergrund als Bild
    /// rendern (Antwort: `PdfNotice::Area`).
    pub fn render_area(
        &self,
        doc: Document,
        page: usize,
        rect: [f32; 4],
        max_px: u32,
    ) -> Result<(), String> {
        let s = self.service.as_ref().ok_or_else(|| self.why())?;
        s.area(doc, page, rect, max_px).map_err(|e| e.to_string())
    }

    /// Suche in allen PDFs des Dokuments starten.
    pub fn search(&mut self, doc: &Document, query: &str) -> Result<(), String> {
        let s = self.service.as_ref().ok_or_else(|| self.why())?;
        self.query = query.trim().to_owned();
        self.hits.clear();
        if self.query.is_empty() {
            return Ok(());
        }
        let assets: Vec<Asset> = doc.used_assets().into_iter().cloned().collect();
        if assets.is_empty() {
            return Err("Dieses Dokument enthält kein PDF zum Durchsuchen".into());
        }
        s.search(assets, self.query.clone())
            .map_err(|e| e.to_string())?;
        self.searching = true;
        Ok(())
    }

    /// Suche beenden; ein noch laufendes Ergebnis wird verworfen.
    pub fn clear_search(&mut self) {
        self.query.clear();
        self.hits.clear();
        self.hit_cursor = 0;
        self.searching = false;
    }

    fn why(&self) -> String {
        self.unavailable
            .clone()
            .unwrap_or_else(|| "PDF-Funktionen nicht verfügbar".into())
    }

    /// Treffer auf einer Dokumentseite (für die Hervorhebung).
    pub fn hits_on(&self, page_index: usize) -> impl Iterator<Item = (bool, &[f32; 4])> {
        let cur = self.hits.get(self.hit_cursor).map(|h| h.page_index);
        self.hits
            .iter()
            .enumerate()
            .filter(move |(_, h)| h.page_index == page_index)
            .flat_map(move |(i, h)| {
                let active = cur == Some(page_index) && i == self.hit_cursor;
                h.rects.iter().map(move |r| (active, r))
            })
    }
}

/// PDF-Treffer (Asset, PDF-Seite) auf alle Dokumentseiten abbilden, die diese
/// PDF-Seite zeigen, in Dokumentreihenfolge.
#[must_use]
pub fn map_hits(doc: &Document, hits: &[(AssetId, SearchHit)]) -> Vec<DocHit> {
    let mut out = Vec::new();
    for (i, page) in doc.pages.iter().enumerate() {
        let Some((id, p)) = page.background.pdf() else {
            continue;
        };
        for (aid, h) in hits {
            if aid == id && h.page == p {
                out.push(DocHit {
                    page_index: i,
                    rects: h.rects.clone(),
                });
            }
        }
    }
    out
}

/// Importiert PDF-Bytes: legt das Asset an und liefert die neuen Seiten.
pub fn pages_for_pdf(doc: &mut Document, name: &str, bytes: Vec<u8>) -> Result<Vec<Page>, String> {
    let engine = ink_pdf::Engine::new().map_err(|e| e.to_string())?;
    let info = engine.inspect(&bytes).map_err(|e| e.to_string())?;
    if info.page_count() == 0 {
        return Err("Die PDF hat keine Seiten".into());
    }
    let id = doc.add_asset(Asset::new(ink_core::asset::AssetKind::Pdf, name, bytes));
    Ok(info
        .page_sizes
        .iter()
        .enumerate()
        .map(|(i, &(w, h))| {
            Page::new(
                ink_core::PageSize::from_dimensions(w, h),
                ink_core::Background::Pdf {
                    asset: id.clone(),
                    page: u32::try_from(i).unwrap_or(u32::MAX),
                    paper: ink_core::PaperTemplate::blank(),
                },
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::PageSize;
    use ink_core::paper::{Background, PaperTemplate};

    #[test]
    fn hits_map_to_all_pages_showing_that_pdf_page() {
        let mut doc = Document::new("x");
        let id = AssetId::of(b"pdf");
        let pdf = |p| Background::Pdf {
            asset: id.clone(),
            page: p,
            paper: PaperTemplate::blank(),
        };
        doc.pages[0].background = pdf(0);
        doc.pages.push(Page::default().into());
        doc.pages.push(Page::new(PageSize::A4, pdf(1)).into());
        doc.pages.push(Page::new(PageSize::A4, pdf(1)).into());
        let hits = vec![(
            id.clone(),
            SearchHit {
                page: 1,
                rects: vec![[1.0, 2.0, 3.0, 4.0]],
            },
        )];
        let mapped = map_hits(&doc, &hits);
        assert_eq!(
            mapped.iter().map(|h| h.page_index).collect::<Vec<_>>(),
            vec![2, 3]
        );
    }
}
