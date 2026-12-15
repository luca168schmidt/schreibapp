//! Hauptfenster der Schreibapp.

use crate::canvas::{self, Camera, PageSlot};
use crate::settings::{PreviewMode, Settings};
use egui::{Color32, Pos2, Rect, Sense, Vec2};
use ink_core::document::Item;
use ink_core::edit;
use ink_core::erase_session::EraseStroke;
use ink_core::history::{Change, History, Transaction};
use ink_core::id::PageId;
use ink_core::mesh_cache::{ChunkedMesh, Counter, SyncStats};
use ink_core::pages;
use ink_core::smoothing::{self, Stabilizer};
use ink_core::tessellate::{self, LayeredMesh, TessOptions};
use ink_core::{Document, Point, Stroke, StrokePoint};
use ink_input::{PenCursor, PenInput, PenPhase, PenSample};
use ink_render::{CanvasFrame, CanvasRenderer, ChunkDraw, PageDraw, PageView};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Mindestabstand zweier Strichpunkte in Bildschirm-Punkten.
const MIN_POINT_DISTANCE_SCREEN: f32 = 0.35;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputSource {
    /// Windows Pointer API (Druck, Neigung, Radierer).
    NativePen,
    /// Maus/Touchpad bzw. Stift über egui (ohne Neigung).
    Pointer,
}

struct ActiveStroke {
    page: usize,
    stroke: Stroke,
    /// Ungeglättete Positionen für die Durchstreichen-Erkennung.
    raw: Vec<Point>,
    stabilizer: Stabilizer,
    last_raw: StrokePoint,
    source: InputSource,
    pointer_id: u32,
    start_ms: u32,
    started: Instant,
}

/// Laufende Radierbewegung. Änderungen werden live angewendet und beim
/// Absetzen als ein einziger Undo-Schritt aufgezeichnet.
struct EraseSession {
    page: usize,
    source: InputSource,
    pointer_id: u32,
    stroke: EraseStroke,
}

/// Netz einer Seite in Blöcken; `dirty` = beim nächsten Zeichnen abgleichen.
#[derive(Default)]
struct PageMesh {
    chunks: ChunkedMesh,
    dirty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PendingAction {
    New,
    Open,
    Close,
}

#[derive(Default)]
pub(crate) struct DebugInfo {
    pub(crate) last_sample: Option<PenSample>,
    pub(crate) sample_times: VecDeque<Instant>,
    last_frame: Option<Instant>,
    pub(crate) frame_ms: f32,
    /// Letzter Netz-Abgleich: Statistik und Dauer.
    pub(crate) last_sync: Option<(SyncStats, Duration)>,
    /// Dauer des letzten und längsten Radier-Ereignisses (seit Programmstart).
    pub(crate) erase_last: Duration,
    pub(crate) erase_max: Duration,
    /// Radierer-Vorschau läuft gerade über den Systemzeiger.
    pub(crate) native_cursor: bool,
}

impl DebugInfo {
    fn record_erase(&mut self, d: Duration) {
        self.erase_last = d;
        self.erase_max = self.erase_max.max(d);
    }

    fn record(&mut self, s: PenSample) {
        let now = Instant::now();
        self.last_sample = Some(s);
        self.sample_times.push_back(now);
        while self
            .sample_times
            .front()
            .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(1))
        {
            self.sample_times.pop_front();
        }
    }
}

pub struct SchreibApp {
    pub(crate) doc: Document,
    path: Option<PathBuf>,
    pub(crate) dirty: bool,
    pub(crate) history: History,
    pub(crate) camera: Camera,
    pub(crate) needs_fit: bool,
    pub(crate) settings: Settings,
    settings_path: Option<PathBuf>,
    settings_dirty: Option<Instant>,
    pen: Option<PenInput>,
    pub(crate) pen_backend: String,
    active: Option<ActiveStroke>,
    erasing: Option<EraseSession>,
    /// Radierer-Cursor: Bildschirmposition, falls sichtbar.
    pub(crate) eraser_hover: Option<Pos2>,
    meshes: HashMap<PageId, PageMesh>,
    mesh_counter: Counter,
    /// Seite in der Mitte der Ansicht (Ziel von Seiten-Menü und Vorlagenwechsel).
    pub(crate) current_page: usize,
    /// Vorlage/Format im Seiten-Menü auf alle Seiten anwenden.
    pub(crate) apply_to_all: bool,
    /// Eingabefelder „Eigenes Format“ (Breite, Höhe in mm).
    pub(crate) custom_size_mm: [f32; 2],
    /// Farbwähler im Seiten-Menü bearbeitet die Linienfarbe (sonst Papier).
    pub(crate) color_edit_lines: bool,
    /// Mehrfachauswahl in der Seitenleiste.
    pub(crate) page_selection: BTreeSet<PageId>,
    /// Auswahlmodus der Seitenleiste (Tippen wählt statt zu springen).
    pub(crate) select_mode: bool,
    /// Ausgangspunkt für Bereichsauswahl mit Umschalt.
    pub(crate) select_anchor: Option<usize>,
    /// Laufende Live-Vorschau des Hintergrunds (Farbwähler): Originale je Seite.
    live_bg: pages::BackgroundPreview,
    /// Beim nächsten Frame zu dieser Seite scrollen.
    scroll_target: Option<usize>,
    /// Eingangszeit des Stift-Events hinter `eraser_hover`.
    hover_recv: Option<Instant>,
    /// Letzte Stiftpositionen (Zeit in ms, physische Pixel) für die Vorhersage.
    pen_track: VecDeque<(u32, [f32; 2])>,
    /// Latenz-Protokoll (nur mit `SCHREIBAPP_LATENZ`).
    latency: Option<crate::latency::LatencyLog>,
    pub(crate) renderer_ok: bool,
    touch_active: bool,
    pending: Option<PendingAction>,
    allow_close: bool,
    pub(crate) status: Option<(String, bool, Instant)>,
    window_title: String,
    pub(crate) debug: DebugInfo,
    /// Eingabefelder der Werkzeugleiste (Hex-Farbe, Preset-Name).
    pub(crate) hex_input: String,
    pub(crate) preset_name: String,
    /// PDF-Hintergründe, Import/Export/Suche.
    pub(crate) pdf: crate::pdf_view::PdfView,
    /// Eingabefeld der PDF-Suche.
    pub(crate) search_input: String,
}

impl SchreibApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open_path: Option<PathBuf>) -> Self {
        let renderer_ok = match cc.wgpu_render_state.as_ref() {
            Some(rs) => {
                CanvasRenderer::register(rs);
                tracing::info!(adapter = ?rs.adapter.get_info().name, format = ?rs.target_format, "wgpu bereit");
                true
            }
            None => {
                tracing::error!(
                    "Kein wgpu-Renderer verfügbar – Striche können nicht gezeichnet werden"
                );
                false
            }
        };

        let ctx = cc.egui_ctx.clone();
        let (pen, pen_backend) = match PenInput::attach(cc, Box::new(move || ctx.request_repaint()))
        {
            Ok(p) => (Some(p), "Windows Pointer API".to_owned()),
            Err(e) => {
                tracing::info!("Natives Stift-Backend nicht aktiv: {e}");
                (None, format!("egui-Zeiger ({e})"))
            }
        };

        let settings_path = Settings::default_path();
        let settings = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        tracing::info!(path = ?settings_path, "Einstellungen geladen");

        let mut app = Self {
            doc: Document::default(),
            path: None,
            dirty: false,
            history: History::default(),
            camera: Camera::default(),
            needs_fit: true,
            settings,
            settings_path,
            settings_dirty: None,
            pen,
            pen_backend,
            active: None,
            erasing: None,
            eraser_hover: None,
            meshes: HashMap::new(),
            mesh_counter: Counter::default(),
            current_page: 0,
            apply_to_all: false,
            custom_size_mm: [210.0, 297.0],
            color_edit_lines: false,
            page_selection: BTreeSet::new(),
            select_mode: false,
            select_anchor: None,
            live_bg: pages::BackgroundPreview::default(),
            scroll_target: None,
            hover_recv: None,
            pen_track: VecDeque::new(),
            latency: crate::latency::LatencyLog::from_env(),
            renderer_ok,
            touch_active: false,
            pending: None,
            allow_close: false,
            status: None,
            window_title: String::new(),
            debug: DebugInfo::default(),
            hex_input: String::new(),
            preset_name: String::new(),
            pdf: crate::pdf_view::PdfView::new(&cc.egui_ctx),
            search_input: String::new(),
        };
        if let Some(log) = &mut app.latency {
            log.header(&format!(
                "present={} ppp={:.2} stift={} vorschau={:?} vorhersage_ms={}",
                std::env::var("SCHREIBAPP_PRESENT").unwrap_or_else(|_| "autonovsync".into()),
                cc.egui_ctx.pixels_per_point(),
                app.pen_backend,
                app.settings.preview,
                app.settings.predict_ms
            ));
            let msg = format!("Latenz-Protokoll: {}", log.path.display());
            app.set_status(msg, false);
        }
        if let Some(path) = open_path {
            let is_pdf = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            if is_pdf {
                app.import_pdf(&path);
            } else {
                app.load(&path);
            }
        }
        app
    }

    // ---------------------------------------------------------------- Einstellungen

    /// Markiert die Einstellungen als geändert; gespeichert wird kurz danach gebündelt.
    pub(crate) fn settings_changed(&mut self) {
        self.settings_dirty.get_or_insert_with(Instant::now);
    }

    fn flush_settings(&mut self, force: bool) {
        let Some(since) = self.settings_dirty else {
            return;
        };
        if !force && since.elapsed() < Duration::from_millis(800) {
            return;
        }
        self.settings_dirty = None;
        if let Some(path) = &self.settings_path
            && let Err(e) = self.settings.save(path)
        {
            self.set_status(
                format!("Einstellungen konnten nicht gespeichert werden: {e}"),
                true,
            );
        }
    }

    // ---------------------------------------------------------------- Dateien

    pub(crate) fn set_status(&mut self, msg: impl Into<String>, error: bool) {
        let msg = msg.into();
        if error {
            tracing::error!("{msg}");
        } else {
            tracing::info!("{msg}");
        }
        self.status = Some((msg, error, Instant::now()));
    }

    fn reset_document(&mut self, doc: Document, path: Option<PathBuf>) {
        self.doc = doc;
        self.path = path;
        self.dirty = false;
        self.active = None;
        self.erasing = None;
        self.history.clear();
        self.meshes.clear();
        self.needs_fit = true;
        self.page_selection.clear();
        self.current_page = 0;
        self.pdf.document_changed();
    }

    /// Ist das Dokument leer und unverändert (eine leere Seite, nie gespeichert)?
    fn is_pristine(&self) -> bool {
        self.path.is_none()
            && !self.dirty
            && self.doc.pages.len() == 1
            && self.doc.pages.iter().all(|p| p.item_count() == 0)
    }

    /// „PDF importieren“: leeres Dokument → wird zur PDF; sonst werden die
    /// PDF-Seiten nach der aktuellen Seite eingefügt (ein Undo-Schritt).
    pub(crate) fn import_pdf_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .pick_file()
        else {
            return;
        };
        self.import_pdf(&path);
    }

    pub(crate) fn import_pdf(&mut self, path: &Path) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("PDF konnte nicht gelesen werden: {e}"), true);
                return;
            }
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Import.pdf")
            .to_owned();
        let stem = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("Import")
            .to_owned();
        let pristine = self.is_pristine();
        let new_pages = match crate::pdf_view::pages_for_pdf(&mut self.doc, &name, bytes) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(format!("PDF-Import fehlgeschlagen: {e}"), true);
                return;
            }
        };
        let n = new_pages.len();
        if pristine {
            let mut doc = std::mem::take(&mut self.doc);
            doc.pages = new_pages;
            doc.title = stem;
            self.reset_document(doc, None);
            self.dirty = true;
        } else {
            let at = (self.current_page + 1).min(self.doc.pages.len());
            let changes = new_pages
                .into_iter()
                .enumerate()
                .map(|(k, page)| Change::InsertPage {
                    at: at + k,
                    page: Box::new(page),
                })
                .collect();
            self.apply(Transaction::new(changes), "PDF importieren");
            self.scroll_to_page(at);
        }
        self.set_status(format!("PDF importiert: {name} ({n} Seiten)"), false);
    }

    /// Export als PDF oder PNG im Hintergrund.
    pub(crate) fn export_dialog(&mut self, kind: ink_pdf::ExportKind) {
        let (ext, filter) = match kind {
            ink_pdf::ExportKind::Pdf(_) => ("pdf", "PDF"),
            ink_pdf::ExportKind::Png { .. } => ("png", "PNG-Bild"),
        };
        let suffix = match &kind {
            ink_pdf::ExportKind::Png { page, .. } => format!(" – Seite {}", page + 1),
            ink_pdf::ExportKind::Pdf(_) => String::new(),
        };
        let Some(mut path) = rfd::FileDialog::new()
            .add_filter(filter, &[ext])
            .set_file_name(format!("{}{suffix}.{ext}", self.doc.title))
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        self.commit_stroke();
        self.end_erase();
        self.finish_background_preview();
        match self.pdf.export(self.doc.clone(), kind, path) {
            Ok(()) => self.set_status("Exportiere …", false),
            Err(e) => self.set_status(format!("Export nicht möglich: {e}"), true),
        }
    }

    /// Springt zum Suchtreffer `i`.
    pub(crate) fn show_hit(&mut self, i: usize) {
        if let Some(h) = self.pdf.hits.get(i) {
            self.pdf.hit_cursor = i;
            let page = h.page_index;
            self.scroll_to_page(page);
        }
    }

    fn load(&mut self, path: &Path) {
        match ink_format::load(path) {
            Ok(doc) => {
                let name = path.display().to_string();
                self.reset_document(doc, Some(path.to_path_buf()));
                self.set_status(format!("Geöffnet: {name}"), false);
            }
            Err(e) => self.set_status(format!("Öffnen fehlgeschlagen: {e}"), true),
        }
    }

    fn open_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter("Schreibapp-Notiz", &[ink_format::EXTENSION])
            .pick_file();
        if let Some(path) = picked {
            self.load(&path);
        }
    }

    /// Speichert; fragt nach einem Pfad, wenn noch keiner bekannt ist oder `ask` gesetzt ist.
    /// Gibt `true` zurück, wenn gespeichert wurde.
    pub(crate) fn save(&mut self, ask: bool) -> bool {
        let path = match (&self.path, ask) {
            (Some(p), false) => p.clone(),
            _ => {
                let file_name = format!("{}.{}", self.doc.title, ink_format::EXTENSION);
                let Some(mut p) = rfd::FileDialog::new()
                    .add_filter("Schreibapp-Notiz", &[ink_format::EXTENSION])
                    .set_file_name(file_name)
                    .save_file()
                else {
                    return false;
                };
                if p.extension().is_none() {
                    p.set_extension(ink_format::EXTENSION);
                }
                p
            }
        };
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            self.doc.title = stem.to_owned();
        }
        match ink_format::save(&self.doc, &path) {
            Ok(()) => {
                self.set_status(format!("Gespeichert: {}", path.display()), false);
                self.path = Some(path);
                self.dirty = false;
                true
            }
            Err(e) => {
                self.set_status(format!("Speichern fehlgeschlagen: {e}"), true);
                false
            }
        }
    }

    pub(crate) fn request(&mut self, ctx: &egui::Context, action: PendingAction) {
        if self.dirty {
            self.pending = Some(action);
        } else {
            self.perform(ctx, action);
        }
    }

    fn perform(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::New => self.reset_document(Document::default(), None),
            PendingAction::Open => self.open_dialog(),
            PendingAction::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    // ---------------------------------------------------------------- Rückgängig

    /// Führt eine Seiten- oder Dokumentaktion als Undo-Schritt aus.
    pub(crate) fn apply(&mut self, tx: Transaction, what: &str) {
        self.finish_background_preview();
        if tx.changes.is_empty() {
            return;
        }
        self.commit_stroke();
        self.end_erase();
        match self.history.execute(&mut self.doc, tx) {
            Ok(pages) => {
                self.invalidate(&pages);
                self.after_structure_change();
                self.dirty = true;
            }
            Err(e) => self.set_status(format!("{what} fehlgeschlagen: {e}"), true),
        }
    }

    /// Indizes der ausgewählten Seiten in Dokumentreihenfolge.
    pub(crate) fn selected_indices(&self) -> Vec<usize> {
        self.doc
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| self.page_selection.contains(&p.id))
            .map(|(i, _)| i)
            .collect()
    }

    /// Hintergrund live ändern (z. B. beim Ziehen im Farbwähler), ohne für jeden
    /// Zwischenschritt einen Undo-Eintrag anzulegen. Abschluss mit
    /// [`Self::finish_background_preview`].
    pub(crate) fn preview_background(&mut self, pages: &[usize], t: &ink_core::PaperTemplate) {
        self.live_bg.set(&mut self.doc, pages, t);
        self.dirty = true;
    }

    /// Schließt eine Live-Vorschau ab: ein einziger Undo-Schritt für die ganze Änderung.
    pub(crate) fn finish_background_preview(&mut self) {
        if self.live_bg.is_active() {
            let tx = self.live_bg.finish(&self.doc);
            self.history.record_applied(tx);
        }
    }

    /// Nach Einfügen/Löschen/Verschieben von Seiten: Zustände bereinigen.
    fn after_structure_change(&mut self) {
        let ids: std::collections::HashSet<PageId> = self.doc.pages.iter().map(|p| p.id).collect();
        self.meshes.retain(|id, _| ids.contains(id));
        self.page_selection.retain(|id| ids.contains(id));
        self.current_page = self
            .current_page
            .min(self.doc.pages.len().saturating_sub(1));
    }

    /// Scrollt so, dass die Seite oben in der Ansicht steht.
    pub(crate) fn scroll_to_page(&mut self, index: usize) {
        self.current_page = index.min(self.doc.pages.len().saturating_sub(1));
        self.scroll_target = Some(self.current_page);
    }

    /// Markiert Seiten zum Abgleich; neu aufgebaut werden dabei nur geänderte Blöcke.
    fn invalidate(&mut self, pages: &BTreeSet<PageId>) {
        for id in pages {
            self.mark_dirty(*id);
        }
    }

    fn mark_dirty(&mut self, page: PageId) {
        if let Some(m) = self.meshes.get_mut(&page) {
            m.dirty = true;
        }
    }

    pub(crate) fn undo(&mut self) {
        self.finish_background_preview();
        self.commit_stroke();
        self.end_erase();
        match self.history.undo(&mut self.doc) {
            Some(Ok(pages)) => {
                self.invalidate(&pages);
                self.after_structure_change();
                self.dirty = true;
            }
            Some(Err(e)) => self.set_status(format!("Rückgängig fehlgeschlagen: {e}"), true),
            None => {}
        }
    }

    pub(crate) fn redo(&mut self) {
        self.finish_background_preview();
        match self.history.redo(&mut self.doc) {
            Some(Ok(pages)) => {
                self.invalidate(&pages);
                self.after_structure_change();
                self.dirty = true;
            }
            Some(Err(e)) => self.set_status(format!("Wiederholen fehlgeschlagen: {e}"), true),
            None => {}
        }
    }

    // ---------------------------------------------------------------- Striche

    /// Blöcke der Seite für den Renderer; geänderte Blöcke werden hier (einmal pro Frame) neu aufgebaut.
    pub(crate) fn page_chunks(&mut self, index: usize) -> Vec<ChunkDraw> {
        let Some(page) = self.doc.pages.get(index) else {
            return Vec::new();
        };
        let entry = self.meshes.entry(page.id).or_insert_with(|| PageMesh {
            dirty: true,
            ..PageMesh::default()
        });
        if entry.dirty {
            let strokes: Vec<&Stroke> = page
                .visible_items()
                .map(|i| match i {
                    Item::Stroke(s) => s,
                })
                .collect();
            let started = Instant::now();
            let stats = entry.chunks.sync(&strokes, &mut self.mesh_counter);
            self.debug.last_sync = Some((stats, started.elapsed()));
            entry.dirty = false;
        }
        entry
            .chunks
            .chunks()
            .iter()
            .map(|c| ChunkDraw {
                key: c.key,
                revision: c.revision,
                mesh: Arc::clone(&c.mesh),
            })
            .collect()
    }

    fn units_per_screen_pt(&self) -> f32 {
        1.0 / self.camera.zoom.max(f32::EPSILON)
    }

    fn begin_stroke(
        &mut self,
        page: usize,
        source: InputSource,
        pointer_id: u32,
        start_ms: u32,
        p: StrokePoint,
    ) {
        self.commit_stroke();
        self.end_erase();
        let mut stabilizer = Stabilizer::new(self.settings.smoothing, self.units_per_screen_pt());
        let mut stroke = Stroke::new(self.settings.active_style());
        if let Some(first) = stabilizer.push(p) {
            stroke.push(first, 0.0);
        }
        self.active = Some(ActiveStroke {
            page,
            stroke,
            raw: vec![p.pos()],
            stabilizer,
            last_raw: p,
            source,
            pointer_id,
            start_ms,
            started: Instant::now(),
        });
    }

    fn extend_stroke(&mut self, p: StrokePoint) {
        let min = MIN_POINT_DISTANCE_SCREEN * self.units_per_screen_pt();
        if let Some(a) = &mut self.active {
            a.last_raw = p;
            a.raw.push(p.pos());
            if let Some(q) = a.stabilizer.push(p) {
                a.stroke.push(q, min);
            }
        }
    }

    fn commit_stroke(&mut self) {
        let Some(mut active) = self.active.take() else {
            return;
        };
        if let Some(end) = active.stabilizer.finish(active.last_raw) {
            active.stroke.push(end, 0.0);
        }
        if active.stroke.points.is_empty() {
            return;
        }
        active.stroke.points = smoothing::smooth_points(
            &active.stroke.points,
            self.settings.smoothing,
            self.units_per_screen_pt(),
        );

        // Durchstreichen-Geste: überdeckte Striche löschen, die Geste selbst verwerfen.
        if self.settings.scribble_enabled
            && active.stroke.style.pen != ink_core::PenKind::Highlighter
            && let Some(page) = self.doc.pages.get(active.page)
            && let Some(tx) =
                edit::scribble_delete(page, &active.raw, self.settings.scribble_sensitivity)
        {
            let removed = tx.changes.len();
            match self.history.execute(&mut self.doc, tx) {
                Ok(pages) => {
                    self.invalidate(&pages);
                    self.dirty = true;
                    self.set_status(
                        format!("Durchstreichen: {removed} Strich(e) gelöscht"),
                        false,
                    );
                }
                Err(e) => self.set_status(format!("Durchstreichen fehlgeschlagen: {e}"), true),
            }
            return;
        }

        let Some(page) = self.doc.pages.get_mut(active.page) else {
            return;
        };
        let page_id = page.id;
        let layer = page.active_layer_mut();
        let change = Change::InsertItems {
            page: page_id,
            layer: layer.id,
            at: layer.items.len(),
            items: vec![Item::Stroke(active.stroke.clone())],
        };
        // Endlos-Seite: wächst mit, sobald ins letzte Viertel geschrieben wird.
        let bottom = active.stroke.bounds().max.y;
        if pages::grow_endless(page, bottom, None) {
            self.dirty = true;
        }
        match self
            .history
            .execute(&mut self.doc, Transaction::new(vec![change]))
        {
            Ok(_) => {
                // Beim Abgleich wird nur der neue Strich an den letzten Block angehängt.
                self.mark_dirty(page_id);
                self.dirty = true;
            }
            Err(e) => self.set_status(format!("Strich konnte nicht übernommen werden: {e}"), true),
        }
    }

    // ---------------------------------------------------------------- Radieren

    fn begin_erase(&mut self, page: usize, source: InputSource, pointer_id: u32, at: Point) {
        self.commit_stroke();
        self.end_erase();
        let Some(p) = self.doc.pages.get(page) else {
            return;
        };
        let stroke = EraseStroke::begin(
            p,
            at,
            self.settings.eraser_size * 0.5,
            self.settings.eraser_mode,
        );
        self.erasing = Some(EraseSession {
            page,
            source,
            pointer_id,
            stroke,
        });
        self.erase_to(at);
    }

    /// Radiert von der letzten Position bis `to` (Seitenkoordinaten der Startseite).
    /// Der Weg wird als Kapsel geprüft; die Netze werden erst beim Zeichnen
    /// (einmal pro Frame) und nur für geänderte Blöcke neu aufgebaut.
    fn erase_to(&mut self, to: Point) {
        let Some(session) = &mut self.erasing else {
            return;
        };
        let Some(page) = self.doc.pages.get_mut(session.page) else {
            return;
        };
        let started = Instant::now();
        let changed = session.stroke.move_to(page, to).is_some();
        self.debug.record_erase(started.elapsed());
        if changed {
            let id = page.id;
            self.mark_dirty(id);
        }
    }

    fn end_erase(&mut self) {
        let Some(session) = self.erasing.take() else {
            return;
        };
        let Some(page) = self.doc.pages.get(session.page) else {
            return;
        };
        if let Some(tx) = session.stroke.finish(page) {
            self.history.record_applied(tx);
            self.dirty = true;
        }
    }

    /// Soll ein Kontakt radieren? Stift-Rückseite oder gewähltes Radierer-Werkzeug.
    fn wants_erase(&self, eraser_tip: bool) -> bool {
        eraser_tip || self.settings.eraser_active
    }

    // ---------------------------------------------------------------- Eingabe

    fn handle_native_pen(&mut self, ctx: &egui::Context, canvas_rect: Rect, slots: &[PageSlot]) {
        let Some(pen) = &self.pen else { return };
        let ppp = ctx.pixels_per_point();
        // Offene Menüs/Popups bekommen den Stift wie eine Maus; sonst schreibt er auf der Fläche.
        let capture = (!ctx.any_popup_open() && self.pending.is_none()).then_some([
            canvas_rect.min.x * ppp,
            canvas_rect.min.y * ppp,
            canvas_rect.max.x * ppp,
            canvas_rect.max.y * ppp,
        ]);
        pen.set_capture_rect(capture);
        let samples: Vec<PenSample> = pen.drain().collect();
        for s in samples {
            self.debug.record(s);
            if let Some(log) = &mut self.latency {
                log.event(&s);
            }
            match s.phase {
                PenPhase::Hover | PenPhase::Move => self.track_pen(s.time_ms, s.pos_px),
                PenPhase::Down | PenPhase::Leave | PenPhase::Up | PenPhase::Cancel => {
                    self.pen_track.clear();
                }
            }
            let screen = Pos2::new(s.pos_px[0] / ppp, s.pos_px[1] / ppp);
            let eraser_cursor = s.eraser || self.settings.eraser_active;
            match s.phase {
                PenPhase::Down => {
                    self.commit_stroke();
                    self.end_erase();
                    let Some((page, pt)) = self.camera.hit_page(canvas_rect, slots, screen) else {
                        continue;
                    };
                    if self.wants_erase(s.eraser) {
                        self.begin_erase(page, InputSource::NativePen, s.pointer_id, pt);
                    } else {
                        let p = to_stroke_point(pt, &s, 0);
                        self.begin_stroke(page, InputSource::NativePen, s.pointer_id, s.time_ms, p);
                    }
                }
                PenPhase::Move | PenPhase::Up | PenPhase::Cancel => {
                    if let Some(e) = &self.erasing
                        && e.source == InputSource::NativePen
                        && e.pointer_id == s.pointer_id
                    {
                        if let Some(slot) = slots.get(e.page) {
                            let pt = self.camera.page_point(canvas_rect, slot, screen);
                            if s.phase != PenPhase::Cancel {
                                self.erase_to(pt);
                            }
                        }
                        if s.phase != PenPhase::Move {
                            self.end_erase();
                        }
                        continue;
                    }
                    let Some(a) = &self.active else { continue };
                    if a.source != InputSource::NativePen || a.pointer_id != s.pointer_id {
                        continue;
                    }
                    if s.phase == PenPhase::Move
                        && let Some(slot) = slots.get(a.page)
                    {
                        let pt = self.camera.page_point(canvas_rect, slot, screen);
                        let p = to_stroke_point(pt, &s, s.time_ms.wrapping_sub(a.start_ms));
                        self.extend_stroke(p);
                    }
                    if s.phase != PenPhase::Move {
                        self.commit_stroke();
                    }
                }
                PenPhase::Hover | PenPhase::Leave => {}
            }
            self.eraser_hover =
                (eraser_cursor && s.phase != PenPhase::Leave && canvas_rect.contains(screen))
                    .then_some(screen);
            self.hover_recv = self.eraser_hover.map(|_| s.received);
        }
    }

    /// Maus, Touchpad und (auf anderen Systemen) Stift über egui.
    fn handle_pointer(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        slots: &[PageSlot],
        response: &egui::Response,
    ) {
        // Klicks, die ein Popup schließen, sollen nicht schreiben.
        let blocked = ctx.any_popup_open() || self.pending.is_some();
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Touch { phase, .. } => match phase {
                    egui::TouchPhase::Start | egui::TouchPhase::Move => self.touch_active = true,
                    egui::TouchPhase::End | egui::TouchPhase::Cancel => self.touch_active = false,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if pressed {
                        if blocked
                            || self.touch_active
                            || self.active.is_some()
                            || self.erasing.is_some()
                            || !response.hovered()
                        {
                            continue;
                        }
                        if let Some((page, pt)) = self.camera.hit_page(canvas_rect, slots, pos) {
                            if self.wants_erase(false) {
                                self.begin_erase(page, InputSource::Pointer, 0, pt);
                            } else {
                                self.begin_stroke(
                                    page,
                                    InputSource::Pointer,
                                    0,
                                    0,
                                    StrokePoint::new(pt.x, pt.y, 1.0),
                                );
                            }
                        }
                    } else if self
                        .active
                        .as_ref()
                        .is_some_and(|a| a.source == InputSource::Pointer)
                    {
                        self.commit_stroke();
                    } else if self
                        .erasing
                        .as_ref()
                        .is_some_and(|e| e.source == InputSource::Pointer)
                    {
                        self.end_erase();
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(e) = &self.erasing
                        && e.source == InputSource::Pointer
                    {
                        if let Some(slot) = slots.get(e.page) {
                            let pt = self.camera.page_point(canvas_rect, slot, pos);
                            self.erase_to(pt);
                        }
                        continue;
                    }
                    let Some(a) = &self.active else { continue };
                    if a.source != InputSource::Pointer {
                        continue;
                    }
                    if let Some(slot) = slots.get(a.page) {
                        let pt = self.camera.page_point(canvas_rect, slot, pos);
                        let mut p = StrokePoint::new(pt.x, pt.y, 1.0);
                        p.t_ms = u32::try_from(a.started.elapsed().as_millis()).unwrap_or(u32::MAX);
                        self.extend_stroke(p);
                    }
                }
                egui::Event::PointerGone => {
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|a| a.source == InputSource::Pointer)
                    {
                        self.commit_stroke();
                    }
                    if self
                        .erasing
                        .as_ref()
                        .is_some_and(|e| e.source == InputSource::Pointer)
                    {
                        self.end_erase();
                    }
                }
                _ => {}
            }
        }

        // Radierer-Cursor für die Maus.
        if self.pen.is_none() || !self.pen.as_ref().is_some_and(PenInput::pen_in_range) {
            self.eraser_hover = if self.settings.eraser_active {
                response.hover_pos()
            } else {
                None
            };
        }

        // Finger: verschieben statt schreiben.
        if self.touch_active && response.dragged() {
            self.camera.offset += response.drag_delta();
        }
    }

    fn handle_navigation(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        response: &egui::Response,
    ) {
        if !response.contains_pointer() && !self.touch_active {
            return;
        }
        let (zoom, scroll, hover, multi) = ctx.input(|i| {
            (
                i.zoom_delta(),
                i.smooth_scroll_delta(),
                i.pointer.hover_pos(),
                i.multi_touch(),
            )
        });
        if (zoom - 1.0).abs() > f32::EPSILON {
            let anchor = multi
                .map(|m| m.center_pos)
                .or(hover)
                .unwrap_or(canvas_rect.center());
            self.camera.zoom_around(canvas_rect, anchor, zoom);
        }
        if let Some(m) = multi {
            self.camera.offset += m.translation_delta;
        }
        self.camera.offset += scroll;
    }

    // ---------------------------------------------------------------- Darstellung

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let canvas_rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(canvas_rect, Sense::click_and_drag());
        let slots = canvas::layout_pages(&self.doc);
        let doc_size = canvas::document_size(&slots);

        if self.needs_fit && canvas_rect.width() > 0.0 {
            self.camera.fit_width(canvas_rect, doc_size);
            self.needs_fit = false;
        }

        self.handle_native_pen(&ctx, canvas_rect, &slots);
        self.handle_pointer(&ctx, canvas_rect, &slots, &response);
        self.handle_navigation(&ctx, canvas_rect, &response);
        if let Some(target) = self.scroll_target.take()
            && let Some(slot) = slots.get(target)
        {
            self.camera.offset.y =
                canvas::PAGE_GAP * 0.5 * self.camera.zoom - slot.rect.min.y * self.camera.zoom;
        }
        // Endlos-Seiten wachsen, wenn die Ansicht ihr Ende erreicht (unendliches Scrollen).
        let view_bottom = self.camera.screen_to_doc(canvas_rect, canvas_rect.max).y;
        let mut grown = false;
        for slot in &slots {
            if slot.rect.max.y < view_bottom - slot.rect.height() || slot.rect.min.y > view_bottom {
                continue;
            }
            if let Some(page) = self.doc.pages.get_mut(slot.index)
                && matches!(page.size, ink_core::PageSize::Endless { .. })
                && view_bottom - slot.rect.min.y >= page.size.dimensions().1 * 0.75
            {
                let bottom = pages::content_bottom(page);
                grown |= pages::grow_endless(page, bottom, Some(view_bottom - slot.rect.min.y));
            }
        }
        if grown {
            self.dirty = true;
            ctx.request_repaint();
        }
        self.camera.clamp(canvas_rect, doc_size);
        // Aktuelle Seite: die Seite in der Mitte der Ansicht (bzw. die nächstgelegene).
        let center = self.camera.screen_to_doc(canvas_rect, canvas_rect.center());
        if let Some(slot) = slots.iter().min_by(|a, b| {
            let da = (a.rect.center().y - center.y).abs() - a.rect.height() * 0.5;
            let db = (b.rect.center().y - center.y).abs() - b.rect.height() * 0.5;
            da.total_cmp(&db)
        }) {
            self.current_page = slot.index;
        }

        let painter = ui.painter_at(canvas_rect);
        painter.rect_filled(
            canvas_rect,
            0.0,
            Color32::from_gray(if ui.visuals().dark_mode { 40 } else { 200 }),
        );

        let mut pages = Vec::new();
        for slot in &slots {
            let screen = Rect::from_min_max(
                self.camera.doc_to_screen(canvas_rect, slot.rect.min),
                self.camera.doc_to_screen(canvas_rect, slot.rect.max),
            );
            if !screen.intersects(canvas_rect) {
                continue;
            }
            let Some(page) = self.doc.pages.get(slot.index) else {
                continue;
            };
            let paper = page.background.paper_color();
            painter.rect_filled(
                screen.translate(Vec2::new(2.0, 3.0)),
                2.0,
                Color32::from_black_alpha(60),
            );
            painter.rect_filled(screen, 0.0, Color32::from_rgb(paper.r, paper.g, paper.b));
            self.pdf.paint_page(
                &painter,
                &self.doc,
                page,
                crate::pdf_view::OnScreen {
                    screen,
                    clip: canvas_rect,
                    zoom: self.camera.zoom,
                    ppp: ctx.pixels_per_point(),
                    priority: 0,
                },
            );
            let visible = screen.intersect(canvas_rect);
            let (w, h) = page.size.dimensions();
            let to_page = |p: Pos2| {
                Point::new(
                    (p.x - screen.min.x) / self.camera.zoom,
                    (p.y - screen.min.y) / self.camera.zoom,
                )
            };
            crate::pages_ui::paint_paper(
                &painter,
                page.background.template(),
                (w, h),
                screen,
                ink_core::Rect::new(to_page(visible.min), to_page(visible.max)),
            );
            for (active, r) in self.pdf.hits_on(slot.index) {
                let z = self.camera.zoom;
                let rect = Rect::from_min_max(
                    Pos2::new(screen.min.x + r[0] * z, screen.min.y + r[1] * z),
                    Pos2::new(screen.min.x + r[2] * z, screen.min.y + r[3] * z),
                )
                .expand(1.5);
                let fill = if active {
                    Color32::from_rgba_unmultiplied(255, 140, 0, 110)
                } else {
                    Color32::from_rgba_unmultiplied(255, 220, 0, 90)
                };
                painter.rect_filled(rect, 2.0, fill);
            }
            let chunks = self.page_chunks(slot.index);
            pages.push(PageDraw {
                chunks,
                view: PageView {
                    origin: self.camera.page_origin_in_canvas(slot),
                    zoom: self.camera.zoom,
                },
            });
        }

        let wet = self.active.as_ref().and_then(|a| {
            let slot = slots.get(a.page)?;
            let mut mesh = LayeredMesh::default();
            tessellate::tessellate_stroke(&mut mesh, &a.stroke, TessOptions::default());
            // Abstand zwischen geglättetem Punkt und Stiftspitze sichtbar überbrücken.
            if let Some(last) = a.stroke.points.last() {
                tessellate::tessellate_points(
                    &mut mesh,
                    &[*last, a.last_raw],
                    &a.stroke.style,
                    TessOptions::default(),
                );
            }
            Some((
                Arc::new(mesh),
                PageView {
                    origin: self.camera.page_origin_in_canvas(slot),
                    zoom: self.camera.zoom,
                },
            ))
        });

        if self.renderer_ok {
            let frame = CanvasFrame {
                surface: 0,
                frame_nr: ctx.cumulative_pass_nr(),
                canvas_size: [canvas_rect.width(), canvas_rect.height()],
                pages,
                wet,
                prepared_at: self.latency.as_ref().map(|l| Arc::clone(&l.stamp)),
            };
            painter.add(frame.into_paint_callback(canvas_rect));
        } else {
            painter.text(
                canvas_rect.center(),
                egui::Align2::CENTER_CENTER,
                "GPU-Renderer nicht verfügbar",
                egui::FontId::proportional(18.0),
                ui.visuals().error_fg_color,
            );
        }
        self.eraser_preview(&ctx, canvas_rect);
    }

    /// Radierer-Vorschau, je nach Einstellung:
    /// - Systemzeiger: runder Mauszeiger, vom Betriebssystem gezeichnet.
    /// - Overlay: Kreis in eigener Ebene, mit der allerneuesten Stiftposition
    ///   (unmittelbar vor dem Zeichnen abgefragt, nicht nur die des Frame-Anfangs).
    /// - Overlay + Vorhersage: zusätzlich um die Stiftgeschwindigkeit × Vorlaufzeit
    ///   verschoben, um die Darstellungslatenz auszugleichen.
    ///
    /// Während der Stift radiert (Kontakt), wird immer das Overlay genutzt,
    /// ohne Vorhersage, damit Kreis und radierte Stelle übereinstimmen.
    fn eraser_preview(&mut self, ctx: &egui::Context, canvas_rect: Rect) {
        let ppp = ctx.pixels_per_point();
        let mut pos = self.eraser_hover.filter(|p| canvas_rect.contains(*p));
        let mut used_recv = self.hover_recv;
        let pen_contact = self
            .erasing
            .as_ref()
            .is_some_and(|e| e.source == InputSource::NativePen);
        // Allerneueste Stiftposition (kann nach dem Abholen am Frame-Anfang eingetroffen sein).
        if pos.is_some()
            && let Some(pen) = &self.pen
            && let Some(latest) = pen.latest()
            && matches!(latest.phase, PenPhase::Hover | PenPhase::Move)
            && used_recv.is_none_or(|r| latest.received > r)
        {
            let p = Pos2::new(latest.pos_px[0] / ppp, latest.pos_px[1] / ppp);
            if canvas_rect.contains(p) {
                pos = Some(p);
                used_recv = Some(latest.received);
                self.track_pen(latest.time_ms, latest.pos_px);
            }
        }
        let mode = self.settings.preview;
        // Vorhersage nur beim Schweben (beim Radieren soll der Kreis zur Lücke passen).
        if mode == PreviewMode::Prognose
            && !pen_contact
            && let Some(p) = pos
            && let Some(v) = self.pen_velocity()
        {
            let lead = self.settings.predict_ms.clamp(0.0, 60.0);
            let mut d = Vec2::new(v[0], v[1]) * lead / ppp;
            // Höchstens 80 physische Pixel voraus (aus der Messung: bester Kompromiss).
            let max = 80.0 / ppp;
            if d.length() > max {
                d = d.normalized() * max;
            }
            pos = Some(p + d).filter(|q| canvas_rect.contains(*q)).or(pos);
        }
        let diameter_pt = (self.settings.eraser_size * self.camera.zoom).max(4.0);
        let mut overlay = pos.is_some();
        if let Some(pen) = &self.pen {
            let cursor = match pos {
                None => PenCursor::Default,
                Some(_) if pen_contact || mode != PreviewMode::System => PenCursor::Hidden,
                Some(_) => {
                    let px = (diameter_pt * ppp).round();
                    PenCursor::Circle {
                        diameter_px: px.clamp(1.0, u32::MAX as f32) as u32,
                    }
                }
            };
            if pen.set_cursor(cursor) {
                overlay = pos.is_some() && cursor == PenCursor::Hidden;
            } else {
                // Kreis zu groß für einen Systemzeiger: ausblenden und selbst zeichnen.
                pen.set_cursor(PenCursor::Hidden);
            }
        }
        self.debug.native_cursor = pos.is_some() && !overlay;
        if let Some(log) = &mut self.latency {
            let (seen, applied, state) = self
                .pen
                .as_ref()
                .map_or((0, 0, None), PenInput::cursor_diagnostics);
            let cursor = match state {
                Some((show, suppressed)) => format!(
                    "zeiger:{}{} setcursor:{seen}/{applied}",
                    if show { "sichtbar" } else { "unsichtbar" },
                    if suppressed { ",unterdrückt" } else { "" }
                ),
                None => "zeiger:- ".to_owned(),
            };
            let label = if pos.is_none() {
                "keine"
            } else if overlay {
                if mode == PreviewMode::Prognose && !pen_contact {
                    "overlay+vorhersage"
                } else {
                    "overlay"
                }
            } else {
                "systemzeiger"
            };
            log.frame(
                used_recv,
                label,
                pos.map(|p| [p.x * ppp, p.y * ppp]),
                &cursor,
            );
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let Some(pos) = pos.filter(|_| overlay) else {
            return;
        };
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::unique("radierer-vorschau"),
            ))
            .with_clip_rect(canvas_rect);
        let r = diameter_pt * 0.5;
        painter.circle_filled(pos, r, Color32::from_white_alpha(40));
        painter.circle_stroke(pos, r, egui::Stroke::new(1.5, Color32::from_gray(60)));
        painter.circle_stroke(
            pos,
            (r - 1.5).max(0.5),
            egui::Stroke::new(1.0, Color32::from_white_alpha(200)),
        );
    }

    /// Merkt sich die letzten Stiftpositionen (für die Geschwindigkeit).
    fn track_pen(&mut self, time_ms: u32, pos_px: [f32; 2]) {
        if self
            .pen_track
            .back()
            .is_some_and(|&(t, p)| t == time_ms && p == pos_px)
        {
            return;
        }
        self.pen_track.push_back((time_ms, pos_px));
        while self
            .pen_track
            .front()
            .is_some_and(|&(t, _)| time_ms.wrapping_sub(t) > 50)
        {
            self.pen_track.pop_front();
        }
    }

    /// Geschwindigkeit in physischen Pixeln pro ms über die letzten ~50 ms.
    fn pen_velocity(&self) -> Option<[f32; 2]> {
        let &(t0, p0) = self.pen_track.front()?;
        let &(t1, p1) = self.pen_track.back()?;
        let dt = t1.wrapping_sub(t0);
        if !(8..=200).contains(&dt) {
            return None;
        }
        let dt = dt as f32;
        Some([(p1[0] - p0[0]) / dt, (p1[1] - p0[1]) / dt])
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let cmd_shift = |k| KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, k);
        // Längere Kombinationen zuerst prüfen, sonst gewinnt Strg+S vor Strg+Umschalt+S.
        if ctx.input_mut(|i| i.consume_shortcut(&cmd_shift(Key::S))) {
            self.save(true);
        }
        if ctx.input_mut(|i| {
            i.consume_shortcut(&cmd_shift(Key::Z)) || i.consume_shortcut(&cmd(Key::Y))
        }) {
            self.redo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Z))) {
            self.undo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::S))) {
            self.save(false);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::O))) {
            self.request(ctx, PendingAction::Open);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::N))) {
            self.request(ctx, PendingAction::New);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Num0))) {
            self.needs_fit = true;
        }
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending else { return };
        let title = self.doc.title.clone();
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("schreibapp-unsaved")).show(ctx, |ui| {
            ui.heading("Ungespeicherte Änderungen");
            ui.label(format!("Änderungen an „{title}“ speichern?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Speichern").clicked() {
                    choice = Some(0);
                }
                if ui.button("Nicht speichern").clicked() {
                    choice = Some(1);
                }
                if ui.button("Abbrechen").clicked() {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                self.pending = None;
                if self.save(false) {
                    self.perform(ctx, action);
                }
            }
            Some(1) => {
                self.pending = None;
                self.dirty = false;
                self.perform(ctx, action);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = format!(
            "{}{} – Schreibapp",
            if self.dirty { "• " } else { "" },
            self.doc.title
        );
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    pub(crate) fn active_points(&self) -> usize {
        self.active.as_ref().map_or(0, |a| a.stroke.points.len())
    }
}

fn to_stroke_point(pt: ink_core::Point, s: &PenSample, t_ms: u32) -> StrokePoint {
    StrokePoint {
        x: pt.x,
        y: pt.y,
        pressure: s.pressure,
        tilt_x: s.tilt_x,
        tilt_y: s.tilt_y,
        t_ms,
    }
}

impl eframe::App for SchreibApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        if let Some(prev) = self.debug.last_frame.replace(now) {
            self.debug.frame_ms = now.duration_since(prev).as_secs_f32() * 1000.0;
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            self.commit_stroke();
            self.end_erase();
            self.flush_settings(true);
            if self.dirty && !self.allow_close {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending = Some(PendingAction::Close);
            }
        }

        if !ctx.input(|i| i.pointer.any_down()) {
            self.finish_background_preview();
        }
        for n in self.pdf.begin_frame(&ctx, &self.doc) {
            match n {
                crate::pdf_view::PdfNotice::Info(m) => self.set_status(m, false),
                crate::pdf_view::PdfNotice::Error(m) => self.set_status(m, true),
            }
        }
        self.shortcuts(&ctx);
        // Dateien ins Fenster ziehen: PDF importieren, Notiz öffnen.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        for path in dropped {
            match path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
            {
                Some(e) if e == "pdf" => self.import_pdf(&path),
                Some(e) if e == ink_format::EXTENSION => {
                    if self.dirty {
                        self.set_status("Bitte erst speichern, dann die Notiz hineinziehen", true);
                    } else {
                        self.load(&path);
                    }
                }
                _ => self.set_status("Nur .pdf und .snote können hineingezogen werden", true),
            }
        }

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(2.0);
            crate::toolbar::file_row(self, ui);
            ui.separator();
            crate::toolbar::pen_row(self, ui);
            ui.add_space(2.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| crate::toolbar::status_bar(self, ui));
        if self.settings.show_sidebar {
            egui::Panel::left("seitenleiste")
                .resizable(false)
                .exact_size(crate::pages_ui::SIDEBAR_WIDTH)
                .show(ui, |ui| crate::pages_ui::sidebar(self, ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.canvas(ui));

        self.pdf.end_frame();
        self.unsaved_dialog(&ctx);
        self.update_title(&ctx);
        self.flush_settings(false);

        // Status-Meldung ausblenden bzw. gebündeltes Speichern der Einstellungen auslösen.
        if self.status.is_some() || self.settings_dirty.is_some() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn on_exit(&mut self) {
        self.flush_settings(true);
    }
}
