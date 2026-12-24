//! Schwebendes Dokument: ein zweites Dokument in einem verschieb- und
//! skalierbaren Fenster über dem aktuellen.
//!
//! Das Fenster zeigt einen offenen Tab oder eine nur zum Lesen geladene Datei
//! mit eigener Kamera (Lesen, Scrollen, Zoomen). Geschrieben wird in der
//! Hauptansicht; „Tauschen“ holt das schwebende Dokument dorthin und legt das
//! bisherige ins Fenster. Die Fensterfläche wird aus dem Stift-Capture
//! ausgespart (siehe `menus::capture_holes`), dort wirkt der Stift wie eine Maus.
//!
//! Die Tinte kommt über eine eigene Zeichenfläche (`SURFACE`) desselben
//! GPU-Renderers; Blöcke eines offenen Tabs werden mit der Hauptansicht geteilt.

use super::{DocTab, PageMesh, SchreibApp, menus};
use crate::canvas::{self, Camera, PageSlot};
use egui::{Color32, Id, Order, Pos2, Rect, Sense, Vec2};
use ink_core::document::Item;
use ink_core::id::PageId;
use ink_core::mesh_cache::Counter;
use ink_core::{Document, Point, Stroke};
use ink_render::{CanvasFrame, ChunkDraw, PageDraw, PageView};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Zeichenfläche des Renderers für das Fenster (Hauptansicht = 0).
const SURFACE: u64 = 0x5C4E_B0A7;
/// Kleinste Fenstergröße (Punkte).
const MIN_SIZE: Vec2 = Vec2::new(260.0, 220.0);
/// Zoomstufe der Knöpfe „−“/„+“.
const ZOOM_STEP: f32 = 1.25;

/// Was im Fenster gezeigt wird.
pub(super) enum Source {
    /// Ein offener Tab, erkannt an seinem Journal-Schlüssel (übersteht
    /// Umbenennen, Verschieben und „Speichern unter“).
    Tab(u64),
    /// Eine Datei, die nicht als Tab offen ist: nur zum Lesen geladen.
    File {
        path: PathBuf,
        doc: Box<Document>,
        meshes: HashMap<PageId, PageMesh>,
    },
}

/// Zustand des Fensters.
pub(super) struct FloatDoc {
    source: Source,
    view: View,
    /// Fensterfläche im letzten Frame (Aussparung im Stift-Capture).
    window: Option<Rect>,
}

impl FloatDoc {
    /// Der gezeigte Tab hat ein neues Journal (Datei neu geladen).
    pub(super) fn rebind(&mut self, old: u64, new: u64) {
        if let Source::Tab(key) = &mut self.source
            && *key == old
        {
            *key = new;
        }
    }
}

/// Eigene Kamera des Fensters.
struct View {
    camera: Camera,
    needs_fit: bool,
}

impl FloatDoc {
    fn new(source: Source) -> Self {
        Self {
            source,
            view: View {
                camera: Camera::default(),
                needs_fit: true,
            },
            window: None,
        }
    }
}

/// Aktion aus der Kopfzeile des Fensters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Swap,
}

/// Anfangslage des Fensters: rechts oben in der Schreibfläche, etwa 40 %
/// breit und 70 % hoch, nie kleiner als `MIN_SIZE` und nie größer als die Fläche.
#[must_use]
pub(super) fn default_window_rect(canvas: Rect) -> Rect {
    let margin = 24.0;
    let w = (canvas.width() * 0.4)
        .max(MIN_SIZE.x)
        .min((canvas.width() - 2.0 * margin).max(MIN_SIZE.x));
    let h = (canvas.height() * 0.7)
        .max(MIN_SIZE.y)
        .min((canvas.height() - 2.0 * margin).max(MIN_SIZE.y));
    let min = Pos2::new(
        (canvas.max.x - margin - w).max(canvas.min.x),
        canvas.min.y + margin,
    );
    Rect::from_min_size(min, Vec2::new(w, h))
}

/// Aussparung im Stift-Capture (Client-Pixel) für die Fensterfläche.
#[must_use]
pub(super) fn capture_hole(window: Option<Rect>, canvas: Rect, ppp: f32) -> Vec<[f32; 4]> {
    menus::capture_holes(window.map(|r| (Order::Middle, r)), canvas, ppp)
}

/// Eingaben eines Frames auf die Kamera anwenden: Ziehen/Scrollen verschiebt,
/// `zoom` (Strg+Mausrad, Zwei-Finger-Zoom) zoomt um `anchor`. Danach begrenzen,
/// damit das Dokument nicht aus dem Fenster verschwindet.
pub(super) fn navigate(
    cam: &mut Camera,
    view: Rect,
    doc_size: Vec2,
    pan: Vec2,
    zoom: f32,
    anchor: Option<Pos2>,
) {
    if (zoom - 1.0).abs() > f32::EPSILON && zoom > 0.0 {
        cam.zoom_around(view, anchor.unwrap_or(view.center()), zoom);
    }
    cam.offset += pan;
    cam.clamp(view, doc_size);
}

/// Seitenplätze, die in der Ansicht sichtbar sind, mit ihrem Bildschirmrechteck.
#[must_use]
pub(super) fn visible_slots(cam: &Camera, view: Rect, slots: &[PageSlot]) -> Vec<(PageSlot, Rect)> {
    slots
        .iter()
        .filter_map(|s| {
            let screen = Rect::from_min_max(
                cam.doc_to_screen(view, s.rect.min),
                cam.doc_to_screen(view, s.rect.max),
            );
            screen.intersects(view).then_some((*s, screen))
        })
        .collect()
}

/// Index des Tabs mit dem Journal-Schlüssel `key`.
fn tab_with_key(app: &SchreibApp, key: u64) -> Option<usize> {
    (0..app.tab_count()).find(|&i| {
        app.tab_ref(i)
            .and_then(|t| t.journal.as_ref())
            .is_some_and(|j| j.key == key)
    })
}

/// Blöcke der Tinte einer Seite (aktualisiert nur geänderte Seiten).
fn page_chunks(
    meshes: &mut HashMap<PageId, PageMesh>,
    counter: &mut Counter,
    doc: &Document,
    index: usize,
) -> Vec<ChunkDraw> {
    let Some(page) = doc.pages.get(index) else {
        return Vec::new();
    };
    let entry = meshes.entry(page.id).or_insert_with(|| PageMesh {
        dirty: true,
        ..PageMesh::default()
    });
    if entry.dirty {
        let strokes: Vec<&Stroke> = page.visible_items().filter_map(Item::as_stroke).collect();
        entry.chunks.sync(&strokes, counter);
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

/// Alles, was zum Zeichnen des Fensterinhalts gebraucht wird (getrennte
/// Felder der App, damit sie gleichzeitig ausgeliehen werden können).
struct Paint<'a> {
    doc: &'a Document,
    meshes: &'a mut HashMap<PageId, PageMesh>,
    counter: &'a mut Counter,
    pdf: &'a mut crate::pdf_view::PdfView,
    images: &'a mut crate::images::ImageCache,
    renderer_ok: bool,
}

/// Inhalt des Fensters: Kopfzeile und Ansicht. Liefert eine Aktion der Kopfzeile.
fn window_contents(ui: &mut egui::Ui, float: &mut View, p: Paint<'_>) -> Option<Action> {
    let mut action = None;
    let slots = canvas::layout_pages_cols(p.doc, 1);
    let doc_size = canvas::document_size(&slots);
    let mut zoom_btn = 1.0;
    ui.horizontal(|ui| {
        if ui
            .button("Tauschen")
            .on_hover_text("Dieses Dokument in der Hauptansicht öffnen (dort schreiben), das aktuelle kommt ins Fenster")
            .clicked()
        {
            action = Some(Action::Swap);
        }
        if ui.button("Einpassen").on_hover_text("Seitenbreite einpassen (auch Doppeltippen)").clicked() {
            float.needs_fit = true;
        }
        if ui.button("−").on_hover_text("Verkleinern").clicked() {
            zoom_btn = 1.0 / ZOOM_STEP;
        }
        if ui.button("+").on_hover_text("Vergrößern").clicked() {
            zoom_btn = ZOOM_STEP;
        }
        ui.label(format!("{:.0} %", float.camera.zoom * 100.0));
    });
    let size = ui.available_size().max(Vec2::splat(1.0));
    let (view, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    if float.needs_fit && view.width() > 1.0 {
        float.camera.fit_width(view, doc_size);
        float.needs_fit = false;
    }
    if response.double_clicked() {
        float.camera.fit_width(view, doc_size);
    }
    let (zoom, scroll, hover) = if response.contains_pointer() {
        ui.input(|i| {
            (
                i.zoom_delta(),
                i.smooth_scroll_delta(),
                i.pointer.hover_pos(),
            )
        })
    } else {
        (1.0, Vec2::ZERO, None)
    };
    navigate(
        &mut float.camera,
        view,
        doc_size,
        response.drag_delta() + scroll,
        zoom * zoom_btn,
        hover,
    );

    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let painter = ui.painter_at(view);
    painter.rect_filled(view, 0.0, crate::theme::palette(&ctx).desk);
    let z = float.camera.zoom;
    let visible = visible_slots(&float.camera, view, &slots);
    let mut pages = Vec::with_capacity(visible.len());
    for (slot, screen) in &visible {
        let Some(page) = p.doc.pages.get(slot.index) else {
            continue;
        };
        let paper = page.background.paper_color();
        painter.rect_filled(*screen, 0.0, Color32::from_rgb(paper.r, paper.g, paper.b));
        p.pdf.paint_page(
            &painter,
            p.doc,
            page,
            crate::pdf_view::OnScreen {
                screen: *screen,
                clip: view,
                zoom: z,
                ppp,
                priority: 1,
            },
        );
        let shown = screen.intersect(view);
        let (w, h) = page.size.dimensions();
        let to_page = |q: Pos2| Point::new((q.x - screen.min.x) / z, (q.y - screen.min.y) / z);
        crate::pages_ui::paint_paper(
            &painter,
            page.background.template(),
            (w, h),
            *screen,
            ink_core::Rect::new(to_page(shown.min), to_page(shown.max)),
        );
        let origin = screen.min;
        let to_screen = |q: Point| Pos2::new(origin.x + q.x * z, origin.y + q.y * z);
        p.images.paint_page(&painter, p.doc, page, to_screen);
        pages.push(PageDraw {
            chunks: page_chunks(p.meshes, p.counter, p.doc, slot.index),
            view: PageView {
                origin: float.camera.page_origin_in_canvas(slot),
                zoom: z,
            },
        });
    }
    if p.renderer_ok {
        let frame = CanvasFrame {
            surface: SURFACE,
            frame_nr: ctx.cumulative_pass_nr(),
            canvas_size: [view.width(), view.height()],
            pages,
            wet: None,
            prepared_at: None,
        };
        painter.add(frame.into_paint_callback(view));
    }
    for (slot, screen) in &visible {
        let Some(page) = p.doc.pages.get(slot.index) else {
            continue;
        };
        let origin = screen.min;
        super::text::paint_page_text(&painter, page, z, None, None, |q: Point| {
            Pos2::new(origin.x + q.x * z, origin.y + q.y * z)
        });
    }
    // Seitenzahl unten rechts.
    let center = float.camera.screen_to_doc(view, view.center());
    if let Some(i) = canvas::nearest_page(&slots, center) {
        let pal = crate::theme::palette(&ctx);
        let text = format!("{} / {}", i + 1, slots.len());
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), pal.ink);
        let r = Rect::from_min_size(
            view.max - galley.size() - Vec2::new(16.0, 12.0),
            galley.size(),
        )
        .expand2(Vec2::new(7.0, 3.0));
        painter.rect_filled(r, r.height() * 0.5, pal.bar.gamma_multiply(0.92));
        painter.galley(r.min + Vec2::new(7.0, 3.0), galley, pal.ink);
    }
    action
}

impl SchreibApp {
    /// Offenen Tab `i` schwebend zeigen.
    pub(crate) fn open_float_tab(&mut self, i: usize) {
        let Some(key) = self
            .tab_ref(i)
            .and_then(|t| t.journal.as_ref())
            .map(|j| j.key)
        else {
            self.set_status("Dieses Dokument kann nicht schwebend geöffnet werden", true);
            return;
        };
        self.float_doc = Some(FloatDoc::new(Source::Tab(key)));
    }

    /// Datei wählen und schwebend zeigen.
    pub(crate) fn open_float_file_dialog(&mut self) {
        let dialog = self
            .file_dialog()
            .add_filter("Notizen und PDFs", &[ink_format::EXTENSION, "pdf"])
            .add_filter("Schreibapp-Notiz", &[ink_format::EXTENSION])
            .add_filter("PDF", &["pdf"]);
        if let Some(path) = dialog.pick_file() {
            self.remember_dir(&path);
            self.open_float_file(path);
        }
    }

    /// Datei schwebend zeigen: ist sie als Tab offen, diesen, sonst nur lesend geladen.
    pub(crate) fn open_float_file(&mut self, path: PathBuf) {
        if let Some(i) = self.tab_index_of(&path) {
            self.open_float_tab(i);
            return;
        }
        if crate::docfile::kind_of(&path) == crate::docfile::FileKind::Pdf
            && let Some(why) = self.pdf.unavailable.clone()
        {
            self.set_status(why, true);
            return;
        }
        self.begin_open(&path, super::loading::OpenAs::Float);
    }

    /// Geladene Datei schwebend zeigen.
    pub(super) fn show_float_file(&mut self, path: PathBuf, doc: Document) {
        self.float_doc = Some(FloatDoc::new(Source::File {
            path,
            doc: Box::new(doc),
            meshes: HashMap::new(),
        }));
    }

    /// Eintrag „Schwebendes Dokument“ im „⋯“-Menü. `true`, wenn etwas gewählt wurde.
    pub(crate) fn float_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let mut chosen = false;
        crate::menu_ui::menu_button(ui, "Schwebendes Dokument", |ui| {
            let mut tab = None;
            for i in 0..self.tab_count() {
                if Some(i) == self.active_tab {
                    continue;
                }
                if let Some((title, _, _)) = self.tab_info(i)
                    && ui.button(title).clicked()
                {
                    tab = Some(i);
                }
            }
            if tab.is_none() && self.tab_count() > 1 {
                ui.separator();
            }
            let file = ui
                .button("Datei …")
                .on_hover_text("Notiz oder PDF nur zum Lesen über dem aktuellen Dokument zeigen")
                .clicked();
            if self.float_doc.is_some() {
                ui.separator();
                if ui.button("Schließen").clicked() {
                    self.float_doc = None;
                    chosen = true;
                }
            }
            if let Some(i) = tab {
                self.open_float_tab(i);
                chosen = true;
            } else if file {
                chosen = true;
                self.open_float_file_dialog();
            }
        });
        chosen
    }

    /// Aussparung des Fensters im Stift-Capture.
    pub(super) fn float_capture_hole(&self, canvas_rect: Rect, ppp: f32) -> Vec<[f32; 4]> {
        capture_hole(
            self.float_doc.as_ref().and_then(|f| f.window),
            canvas_rect,
            ppp,
        )
    }

    /// Fenster zeichnen und bedienen; einmal pro Frame aus `canvas`.
    pub(super) fn float_doc_ui(&mut self, ctx: &egui::Context, canvas_rect: Rect) {
        let Some(mut float) = self.float_doc.take() else {
            return;
        };
        // Quelle auflösen: offener Tab (aktiv oder im Hintergrund) bzw. geladene Datei.
        let tab_index = match &float.source {
            Source::Tab(key) => match tab_with_key(self, *key) {
                Some(i) => Some(i),
                // Tab wurde geschlossen: Fenster schließt mit.
                None => return,
            },
            Source::File { .. } => None,
        };
        let renderer_ok = self.renderer_ok;
        let (title, paint) = match (&mut float.source, tab_index) {
            (Source::File { path, doc, meshes }, _) => (
                format!("{} (nur lesen)", super::file_name_of(path, "Dokument")),
                Paint {
                    doc,
                    meshes,
                    counter: &mut self.mesh_counter,
                    pdf: &mut self.pdf,
                    images: &mut self.images,
                    renderer_ok,
                },
            ),
            (Source::Tab(_), Some(i)) => {
                let tab: &mut DocTab = if Some(i) == self.active_tab {
                    &mut self.tab
                } else {
                    match self.tabs.get_mut(i).and_then(|t| t.as_deref_mut()) {
                        Some(t) => t,
                        None => return,
                    }
                };
                (
                    tab.title(),
                    Paint {
                        doc: &tab.doc,
                        meshes: &mut tab.meshes,
                        counter: &mut self.mesh_counter,
                        pdf: &mut self.pdf,
                        images: &mut self.images,
                        renderer_ok,
                    },
                )
            }
            (Source::Tab(_), None) => return,
        };
        let pal = crate::theme::palette(ctx);
        let mut open = true;
        let shown = egui::Window::new(title)
            .id(Id::unique("schwebendes-dokument"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            // Auf Touch-Geräten sonst überall verschiebbar – hier wird im Inhalt gescrollt.
            .drag_area(egui::WindowDrag::TitleBar)
            .min_size(MIN_SIZE)
            .default_rect(default_window_rect(canvas_rect))
            .constrain_to(canvas_rect)
            .frame(crate::theme::float_frame(pal).inner_margin(egui::Margin::same(8)))
            .show(ctx, |ui| window_contents(ui, &mut float.view, paint));
        float.window = shown.as_ref().map(|r| r.response.rect);
        let action = shown.and_then(|r| r.inner).flatten();
        if !open {
            return;
        }
        if action == Some(Action::Swap) && !self.swap_float(&mut float) {
            return;
        }
        self.float_doc = Some(float);
    }

    /// Schwebendes Dokument in die Hauptansicht holen, das aktuelle ins Fenster
    /// legen. `false`: kein anderes Dokument fürs Fenster, es schließt.
    fn swap_float(&mut self, float: &mut FloatDoc) -> bool {
        let previous = if self.show_library || self.tab.is_placeholder() {
            None
        } else {
            self.tab.journal.as_ref().map(|j| j.key)
        };
        match &float.source {
            Source::Tab(key) => {
                let Some(i) = tab_with_key(self, *key) else {
                    return false;
                };
                self.activate(i);
            }
            Source::File { path, .. } => {
                let path = path.clone();
                self.open_file_now(&path);
                // Gesperrt oder fehlgeschlagen: das Fenster bleibt, wie es ist.
                if self.tab.path.as_deref() != Some(path.as_path()) {
                    return true;
                }
            }
        }
        match previous {
            Some(key) if self.tab.journal.as_ref().is_none_or(|j| j.key != key) => {
                float.source = Source::Tab(key);
                float.view.needs_fit = true;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};
    use ink_core::document::Page;

    fn canvas() -> Rect {
        Rect::from_min_size(pos2(0.0, 60.0), vec2(1200.0, 800.0))
    }

    fn doc(n: usize) -> Document {
        let mut d = Document::new("t");
        for _ in 1..n {
            d.pages.push(Page::default().into());
        }
        d
    }

    #[test]
    fn default_window_sits_top_right_inside_canvas() {
        let r = default_window_rect(canvas());
        assert!(canvas().contains_rect(r));
        assert!((r.width() - 480.0).abs() < 0.01);
        assert!((r.height() - 560.0).abs() < 0.01);
        assert!((r.max.x - (1200.0 - 24.0)).abs() < 0.01);
        assert!((r.min.y - (60.0 + 24.0)).abs() < 0.01);
    }

    #[test]
    fn default_window_never_below_minimum_size() {
        let small = Rect::from_min_size(pos2(10.0, 10.0), vec2(300.0, 200.0));
        let r = default_window_rect(small);
        assert!(r.width() >= MIN_SIZE.x - 0.01);
        assert!(r.height() >= MIN_SIZE.y - 0.01);
        assert!(r.min.x >= small.min.x);
    }

    #[test]
    fn window_is_left_out_of_pen_capture() {
        let win = Rect::from_min_size(pos2(700.0, 100.0), vec2(400.0, 300.0));
        let holes = capture_hole(Some(win), canvas(), 2.0);
        assert_eq!(holes, vec![[1396.0, 196.0, 2204.0, 804.0]]);
        assert!(capture_hole(None, canvas(), 2.0).is_empty());
        // Ganz außerhalb der Fläche: keine Aussparung.
        let off = Rect::from_min_size(pos2(1300.0, 0.0), vec2(50.0, 50.0));
        assert!(capture_hole(Some(off), canvas(), 1.0).is_empty());
    }

    #[test]
    fn zoom_keeps_anchor_and_pan_is_clamped() {
        let d = doc(3);
        let slots = canvas::layout_pages_cols(&d, 1);
        let size = canvas::document_size(&slots);
        let view = Rect::from_min_size(pos2(500.0, 100.0), vec2(400.0, 500.0));
        let mut cam = Camera::default();
        cam.fit_width(view, size);
        let anchor = pos2(650.0, 300.0);
        let before = cam.screen_to_doc(view, anchor);
        navigate(&mut cam, view, size, Vec2::ZERO, 2.0, Some(anchor));
        let after = cam.screen_to_doc(view, anchor);
        assert!((before - after).length() < 0.01);
        // Weit nach oben ziehen: Dokumentanfang bleibt am oberen Rand.
        navigate(&mut cam, view, size, vec2(0.0, 1.0e5), 1.0, None);
        assert!(cam.offset.y.abs() < 0.01);
        // Weit nach unten: Dokumentende am unteren Rand.
        navigate(&mut cam, view, size, vec2(0.0, -1.0e6), 1.0, None);
        let bottom = cam.doc_to_screen(view, pos2(0.0, size.y)).y;
        assert!((bottom - view.max.y).abs() < 0.01);
    }

    #[test]
    fn only_pages_in_view_are_drawn() {
        let d = doc(5);
        let slots = canvas::layout_pages_cols(&d, 1);
        let size = canvas::document_size(&slots);
        let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 400.0));
        let mut cam = Camera::default();
        cam.fit_width(view, size);
        let vis = visible_slots(&cam, view, &slots);
        assert!(!vis.is_empty() && vis.len() < 5);
        assert_eq!(vis.first().map(|(s, _)| s.index), Some(0));
        for (s, r) in &vis {
            assert!(r.intersects(view));
            let expected = cam.doc_to_screen(view, s.rect.min);
            assert!((r.min - expected).length() < 0.01);
        }
        // Ans Ende scrollen: die letzte Seite ist sichtbar, die erste nicht.
        navigate(&mut cam, view, size, vec2(0.0, -1.0e6), 1.0, None);
        let vis = visible_slots(&cam, view, &slots);
        assert_eq!(vis.last().map(|(s, _)| s.index), Some(4));
        assert!(vis.iter().all(|(s, _)| s.index != 0));
    }

    #[test]
    fn page_chunks_follow_changes() {
        let mut d = doc(2);
        let mut meshes = HashMap::new();
        let mut counter = Counter::default();
        assert!(page_chunks(&mut meshes, &mut counter, &d, 0).is_empty());
        assert!(page_chunks(&mut meshes, &mut counter, &d, 9).is_empty());
        let mut s = Stroke::new(ink_core::StrokeStyle::default());
        for i in 0..10 {
            s.points
                .push(ink_core::StrokePoint::new(10.0 + i as f32 * 5.0, 20.0, 0.5));
        }
        if let Some(p) = d.pages.first_mut() {
            let page: &mut Page = p;
            if let Some(layer) = page.layers.first_mut() {
                layer.items.push(Item::Stroke(s));
            }
        }
        // Zwischengespeicherte Seite bleibt, bis sie als geändert markiert wird.
        if let Some(id) = d.pages.first().map(|p| p.id)
            && let Some(m) = meshes.get_mut(&id)
        {
            m.dirty = true;
        }
        assert_eq!(page_chunks(&mut meshes, &mut counter, &d, 0).len(), 1);
    }
}
