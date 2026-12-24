//! Ansicht der Schreibfläche: Seitenlayout, Zoom/Scroll und Koordinaten.
//!
//! Koordinatensysteme:
//! - **Seite**: PDF-Punkte relativ zur linken oberen Ecke einer Seite.
//! - **Dokument**: alle Seiten untereinander, in Punkten, mit Abstand.
//! - **Bildschirm**: egui-Punkte im Fenster.

use egui::{Pos2, Rect, Vec2};
use ink_core::{Document, Point};

/// Abstand zwischen Seiten und zum Rand in Dokument-Punkten.
pub const PAGE_GAP: f32 = 24.0;
pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 8.0;

/// Lage einer Seite im Dokument (Dokument-Punkte).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSlot {
    pub index: usize,
    pub rect: Rect,
}

/// Seiten untereinander, horizontal zentriert. Im Programm immer
/// `DocTab::slots` benutzen (berücksichtigt Seiten nebeneinander).
#[cfg(test)]
#[must_use]
pub fn layout_pages(doc: &Document) -> Vec<PageSlot> {
    layout_pages_cols(doc, 1)
}

/// Seiten in Zeilen zu je `cols` nebeneinander (1 = untereinander). Alle
/// Spalten sind so breit wie die breiteste Seite, jede Seite steht mittig in
/// ihrer Spalte und oben in ihrer Zeile; die Zeile ist so hoch wie ihre
/// höchste Seite.
#[must_use]
pub fn layout_pages_cols(doc: &Document, cols: usize) -> Vec<PageSlot> {
    let cols = cols.max(1);
    let max_w = doc
        .pages
        .iter()
        .map(|p| p.size.dimensions().0)
        .fold(0.0_f32, f32::max);
    let mut slots = Vec::with_capacity(doc.pages.len());
    let mut y = PAGE_GAP;
    let mut row_h = 0.0_f32;
    for (index, page) in doc.pages.iter().enumerate() {
        let col = index % cols;
        if col == 0 && index > 0 {
            y += row_h + PAGE_GAP;
            row_h = 0.0;
        }
        let (w, h) = page.size.dimensions();
        let x = PAGE_GAP + col as f32 * (max_w + PAGE_GAP) + (max_w - w) * 0.5;
        slots.push(PageSlot {
            index,
            rect: Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)),
        });
        row_h = row_h.max(h);
    }
    slots
}

/// Gesamtgröße des Dokuments inklusive Rändern.
#[must_use]
pub fn document_size(slots: &[PageSlot]) -> Vec2 {
    let w = slots.iter().map(|s| s.rect.max.x).fold(0.0_f32, f32::max) + PAGE_GAP;
    // Im Raster ist die letzte Seite nicht unbedingt die tiefste ihrer Zeile.
    let h = slots
        .iter()
        .rev()
        .take(8)
        .map(|s| s.rect.max.y)
        .fold(0.0_f32, f32::max)
        + PAGE_GAP;
    Vec2::new(w, h)
}

/// Seite, die dem Dokumentpunkt `p` am nächsten liegt: zuerst die Zeile
/// (senkrechter Abstand), darin die Spalte (waagerechter Abstand).
#[must_use]
pub fn nearest_page(slots: &[PageSlot], p: Pos2) -> Option<usize> {
    let key = |s: &PageSlot| {
        let dy = ((s.rect.center().y - p.y).abs() - s.rect.height() * 0.5).max(0.0);
        let dx = ((s.rect.center().x - p.x).abs() - s.rect.width() * 0.5).max(0.0);
        (dy, dx)
    };
    slots
        .iter()
        .min_by(|a, b| {
            let (ka, kb) = (key(a), key(b));
            ka.0.total_cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
        })
        .map(|s| s.index)
}

/// Seite, deren senkrechter Bereich der Dokumenthöhe `y` am nächsten liegt.
#[must_use]
pub fn nearest_page_y(slots: &[PageSlot], y: f32) -> Option<usize> {
    slots
        .iter()
        .min_by(|a, b| {
            let da = (a.rect.center().y - y).abs() - a.rect.height() * 0.5;
            let db = (b.rect.center().y - y).abs() - b.rect.height() * 0.5;
            da.total_cmp(&db)
        })
        .map(|s| s.index)
}

/// Kamera: welcher Dokumentpunkt liegt wo auf dem Bildschirm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Bildschirmposition des Dokument-Ursprungs relativ zur linken oberen Ecke der Fläche.
    pub offset: Vec2,
    /// Bildschirm-Punkte pro Dokument-Punkt.
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            zoom: 1.0,
        }
    }
}

/// Zoomstufe, die in der Leiste gewählt wurde.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ZoomTo {
    /// Seitenbreite einpassen.
    Width,
    /// Die ganze aktuelle Seite zeigen.
    Page,
    /// Fester Faktor (1.0 = 100 %).
    Factor(f32),
}

impl Camera {
    #[must_use]
    pub fn doc_to_screen(&self, canvas: Rect, p: Pos2) -> Pos2 {
        canvas.min + self.offset + p.to_vec2() * self.zoom
    }

    #[must_use]
    pub fn screen_to_doc(&self, canvas: Rect, p: Pos2) -> Pos2 {
        ((p - canvas.min - self.offset) / self.zoom).to_pos2()
    }

    /// Zoomt so, dass der Bildschirmpunkt `anchor` an derselben Dokumentstelle bleibt.
    pub fn zoom_around(&mut self, canvas: Rect, anchor: Pos2, factor: f32) {
        let before = self.screen_to_doc(canvas, anchor);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.doc_to_screen(canvas, before);
        self.offset += anchor - after;
    }

    /// Passt die Seitenbreite in die Fläche ein und scrollt nach oben.
    pub fn fit_width(&mut self, canvas: Rect, doc_size: Vec2) {
        if doc_size.x <= 0.0 || canvas.width() <= 0.0 {
            return;
        }
        self.zoom = (canvas.width() / doc_size.x).clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset = Vec2::ZERO;
        self.clamp(canvas, doc_size);
    }

    /// Zoomt auf Wunsch aus der Leiste; die Mitte der Ansicht bleibt dabei stehen.
    pub fn zoom_to(&mut self, canvas: Rect, doc_size: Vec2, page: Vec2, to: ZoomTo) {
        if doc_size.x <= 0.0 || page.y <= 0.0 || canvas.width() <= 0.0 || self.zoom <= 0.0 {
            return;
        }
        let width = canvas.width() / doc_size.x;
        let zoom = match to {
            ZoomTo::Width => width,
            ZoomTo::Page => width.min(canvas.height() / (page.y + PAGE_GAP)),
            ZoomTo::Factor(f) => f,
        };
        self.zoom_around(canvas, canvas.center(), zoom / self.zoom);
        self.clamp(canvas, doc_size);
    }

    /// Verhindert, dass das Dokument ganz aus dem Bild gescrollt wird.
    pub fn clamp(&mut self, canvas: Rect, doc_size: Vec2) {
        let (lo, hi) = self.offset_bounds(canvas, doc_size);
        self.offset = self.offset.clamp(lo, hi);
    }

    /// Erlaubter Bereich des Versatzes (je Achse kleinster und größter Wert).
    /// Ist das Dokument kleiner als die Fläche, wird es zentriert (lo = hi).
    #[must_use]
    pub fn offset_bounds(&self, canvas: Rect, doc_size: Vec2) -> (Vec2, Vec2) {
        let scaled = doc_size * self.zoom;
        let mut lo = Vec2::ZERO;
        let mut hi = Vec2::ZERO;
        for axis in 0..2 {
            let view = canvas.size()[axis];
            let content = scaled[axis];
            if content <= view {
                // Kleiner als die Fläche: zentrieren.
                lo[axis] = (view - content) * 0.5;
                hi[axis] = lo[axis];
            } else {
                lo[axis] = view - content;
                hi[axis] = 0.0;
            }
        }
        (lo, hi)
    }

    /// Zuordnung eines Bildschirmpunkts zu Seite und Seitenkoordinate.
    #[must_use]
    pub fn hit_page(
        &self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
    ) -> Option<(usize, Point)> {
        let d = self.screen_to_doc(canvas, screen);
        slots
            .iter()
            .find(|s| s.rect.contains(d))
            .map(|s| (s.index, Point::new(d.x - s.rect.min.x, d.y - s.rect.min.y)))
    }

    /// Seitenkoordinate eines Bildschirmpunkts bezogen auf eine bestimmte Seite
    /// (auch außerhalb der Seite, z. B. wenn ein Strich über den Rand läuft).
    #[must_use]
    pub fn page_point(&self, canvas: Rect, slot: &PageSlot, screen: Pos2) -> Point {
        let d = self.screen_to_doc(canvas, screen);
        Point::new(d.x - slot.rect.min.x, d.y - slot.rect.min.y)
    }

    /// Position der Seitenecke relativ zur Fläche (für den Renderer).
    #[must_use]
    pub fn page_origin_in_canvas(&self, slot: &PageSlot) -> [f32; 2] {
        let o = self.offset + slot.rect.min.to_vec2() * self.zoom;
        [o.x, o.y]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::document::{Page, PageSize};
    use ink_core::paper::Background;

    fn canvas() -> Rect {
        Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(800.0, 600.0))
    }

    #[test]
    fn roundtrip_screen_doc() {
        let mut cam = Camera {
            offset: Vec2::new(10.0, -40.0),
            zoom: 1.7,
        };
        let p = Pos2::new(345.0, 222.0);
        let back = cam.doc_to_screen(canvas(), cam.screen_to_doc(canvas(), p));
        assert!((back - p).length() < 1e-3);
        cam.zoom_around(canvas(), p, 2.0);
        let back = cam.doc_to_screen(canvas(), cam.screen_to_doc(canvas(), p));
        assert!((back - p).length() < 1e-3);
    }

    #[test]
    fn zoom_keeps_anchor_fixed() {
        let mut cam = Camera::default();
        let anchor = Pos2::new(400.0, 300.0);
        let before = cam.screen_to_doc(canvas(), anchor);
        cam.zoom_around(canvas(), anchor, 3.0);
        let after = cam.screen_to_doc(canvas(), anchor);
        assert!((before - after).length() < 1e-3);
        cam.zoom_around(canvas(), anchor, 1000.0);
        assert!((cam.zoom - MAX_ZOOM).abs() < 1e-6);
    }

    /// Einpassen mitten im Dokument springt nicht an den Anfang zurück.
    #[test]
    fn zooming_from_the_toolbar_stays_at_the_same_place() {
        let mut doc = Document::new("t");
        for _ in 0..20 {
            doc.pages.push(Page::default().into());
        }
        let slots = layout_pages(&doc);
        let size = document_size(&slots);
        let page = slots[10].rect.size();
        for to in [ZoomTo::Width, ZoomTo::Page, ZoomTo::Factor(2.0)] {
            let mut cam = Camera {
                offset: Vec2::new(0.0, -slots[10].rect.min.y * 0.9),
                zoom: 0.9,
            };
            cam.clamp(canvas(), size);
            let before = cam.screen_to_doc(canvas(), canvas().center());
            cam.zoom_to(canvas(), size, page, to);
            let after = cam.screen_to_doc(canvas(), canvas().center());
            assert!((before.y - after.y).abs() < 1.0, "{to:?}");
            let shown = page * cam.zoom;
            match to {
                ZoomTo::Width => assert!((size.x * cam.zoom - 800.0).abs() < 0.1),
                ZoomTo::Page => assert!(shown.y <= 600.0 && shown.y > 540.0, "{shown:?}"),
                ZoomTo::Factor(f) => assert!((cam.zoom - f).abs() < 1e-4),
            }
        }
    }

    #[test]
    fn pages_stack_vertically_and_hit() {
        let mut doc = Document::new("t");
        doc.pages
            .push(Page::new(PageSize::A5, Background::default()).into());
        let slots = layout_pages(&doc);
        assert_eq!(slots.len(), 2);
        assert!(slots[1].rect.min.y > slots[0].rect.max.y);
        // A5 ist schmaler und wird zentriert.
        assert!(slots[1].rect.min.x > slots[0].rect.min.x);
        let cam = Camera::default();
        let c = canvas();
        let inside = cam.doc_to_screen(c, slots[1].rect.min + Vec2::new(10.0, 20.0));
        let (idx, pt) = cam.hit_page(c, &slots, inside).unwrap();
        assert_eq!(idx, 1);
        assert!((pt.x - 10.0).abs() < 1e-3 && (pt.y - 20.0).abs() < 1e-3);
        let gap = cam.doc_to_screen(c, Pos2::new(1.0, 1.0));
        assert!(cam.hit_page(c, &slots, gap).is_none());
    }

    #[test]
    fn fit_width_and_clamp() {
        let doc = Document::new("t");
        let slots = layout_pages(&doc);
        let size = document_size(&slots);
        let mut cam = Camera::default();
        cam.fit_width(canvas(), size);
        assert!((size.x * cam.zoom - canvas().width()).abs() < 1e-2);
        cam.offset.y = 10_000.0;
        cam.clamp(canvas(), size);
        assert!(cam.offset.y <= 0.0);
    }
}
