//! Seitenansicht: 1, 2 oder 4 Seiten nebeneinander.
//!
//! Die Spaltenzahl gehört zum Tab (Ansicht, nicht Dokument) und fließt nur in
//! das Seitenlayout ([`crate::canvas::layout_pages_cols`]). Alles Weitere –
//! Schreiben, Lasso, Zoom, PDF-Kacheln, Text – arbeitet über die Seitenplätze
//! und funktioniert damit in jedem Layout ohne Sonderfall.

use super::{DocTab, SchreibApp};
use crate::canvas::{self, PageSlot};
use egui::Rect;

/// Wählbare Spaltenzahlen.
pub(crate) const COLUMN_CHOICES: [usize; 3] = [1, 2, 4];

/// Auf eine erlaubte Spaltenzahl runden (unbekannte Werte = 1).
#[must_use]
pub(crate) fn sanitize_columns(cols: usize) -> usize {
    if COLUMN_CHOICES.contains(&cols) {
        cols
    } else {
        1
    }
}

/// Waagerechter Kameraversatz, damit `slot` sichtbar ist: unverändert, wenn
/// die Seite schon ganz (bzw. bei Übergröße teilweise) im Bild ist, sonst so,
/// dass sie mittig steht.
#[must_use]
pub(crate) fn offset_x_showing(offset_x: f32, zoom: f32, view_w: f32, slot: &PageSlot) -> f32 {
    let left = offset_x + slot.rect.min.x * zoom;
    let right = offset_x + slot.rect.max.x * zoom;
    let fits = slot.rect.width() * zoom <= view_w;
    let visible = if fits {
        left >= 0.0 && right <= view_w
    } else {
        left <= 0.0 && right >= view_w
    };
    if visible {
        offset_x
    } else {
        view_w * 0.5 - slot.rect.center().x * zoom
    }
}

impl DocTab {
    /// Lage aller Seiten in der aktuellen Ansicht.
    pub(crate) fn slots(&self) -> Vec<PageSlot> {
        canvas::layout_pages_cols(&self.doc, self.columns)
    }
}

impl SchreibApp {
    /// Spaltenzahl umschalten: auf Breite einpassen und bei der aktuellen
    /// Seite bleiben.
    pub(crate) fn set_page_columns(&mut self, cols: usize) {
        let cols = sanitize_columns(cols);
        if self.tab.columns == cols {
            return;
        }
        self.tab.columns = cols;
        self.tab.needs_fit = true;
        self.tab.scroll_target = Some(self.tab.current_page);
    }

    /// Nach einem Sprung zu einer Seite (Seitenleiste, Suche …) im Raster auch
    /// waagerecht zu ihr scrollen.
    pub(super) fn reveal_slot_x(&mut self, canvas_rect: Rect, slot: &PageSlot) {
        if self.tab.columns <= 1 {
            return;
        }
        let cam = &mut self.tab.camera;
        cam.offset.x = offset_x_showing(cam.offset.x, cam.zoom, canvas_rect.width(), slot);
    }

    /// Zeile „Nebeneinander: 1 2 4“ im Seiten-Menü.
    pub(crate) fn page_columns_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Seiten nebeneinander");
            for n in COLUMN_CHOICES {
                let r = ui
                    .selectable_label(self.tab.columns == n, n.to_string())
                    .on_hover_text(match n {
                        1 => "Eine Seite je Zeile",
                        2 => "Zwei Seiten nebeneinander",
                        _ => "Vier Seiten nebeneinander",
                    });
                if r.clicked() {
                    self.set_page_columns(n);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{Camera, document_size, layout_pages_cols, nearest_page};
    use egui::{Pos2, pos2, vec2};
    use ink_core::Document;
    use ink_core::document::{Page, PageSize};
    use ink_core::paper::Background;

    fn doc(n: usize) -> Document {
        let mut d = Document::new("t");
        for _ in 1..n {
            d.pages.push(Page::default().into());
        }
        d
    }

    #[test]
    fn sanitize_only_allows_1_2_4() {
        assert_eq!(sanitize_columns(1), 1);
        assert_eq!(sanitize_columns(2), 2);
        assert_eq!(sanitize_columns(4), 4);
        assert_eq!(sanitize_columns(0), 1);
        assert_eq!(sanitize_columns(3), 1);
    }

    #[test]
    fn grid_layout_rows_and_columns() {
        for cols in COLUMN_CHOICES {
            let d = doc(9);
            let slots = layout_pages_cols(&d, cols);
            assert_eq!(slots.len(), 9);
            for (i, s) in slots.iter().enumerate() {
                assert_eq!(s.index, i);
                // Gleiche Zeile = gleiche Oberkante, Spalten von links nach rechts.
                let first = &slots[i - i % cols];
                assert!((s.rect.min.y - first.rect.min.y).abs() < 1e-3);
                if i % cols > 0 {
                    assert!(s.rect.min.x > slots[i - 1].rect.max.x);
                }
                if i >= cols {
                    assert!(s.rect.min.y > slots[i - cols].rect.max.y);
                }
            }
            // Keine Überlappungen.
            for a in &slots {
                for b in &slots {
                    if a.index != b.index {
                        assert!(!a.rect.intersects(b.rect), "{cols}: {a:?} {b:?}");
                    }
                }
            }
            let size = document_size(&slots);
            assert!(
                slots
                    .iter()
                    .all(|s| s.rect.max.x < size.x && s.rect.max.y < size.y)
            );
        }
        // 1 Spalte = bisheriges Layout.
        let d = doc(5);
        assert_eq!(layout_pages_cols(&d, 1), crate::canvas::layout_pages(&d));
    }

    #[test]
    fn mixed_sizes_in_grid_are_centered_and_size_covers_tall_rows() {
        let mut d = Document::new("t");
        d.pages
            .push(Page::new(PageSize::A5, Background::default()).into());
        d.pages
            .push(Page::new(PageSize::A5, Background::default()).into());
        // Letzte Seite (A5, kurz) liegt neben keiner, Zeile davor: A4 + A5.
        let slots = layout_pages_cols(&d, 2);
        let size = document_size(&slots);
        assert!(size.y >= slots.iter().map(|s| s.rect.max.y).fold(0.0, f32::max));
        // A5 steht mittig in der Spalte der Breite A4.
        let col_w = slots[0].rect.width();
        let cell_left = slots[0].rect.max.x + crate::canvas::PAGE_GAP;
        assert!((slots[1].rect.center().x - (cell_left + col_w * 0.5)).abs() < 1e-3);
    }

    #[test]
    fn hit_and_nearest_page_in_grid() {
        let d = doc(8);
        let slots = layout_pages_cols(&d, 4);
        let cam = Camera {
            offset: vec2(-30.0, -10.0),
            zoom: 0.6,
        };
        let c = Rect::from_min_size(pos2(50.0, 40.0), vec2(1600.0, 900.0));
        for s in &slots {
            let inside = cam.doc_to_screen(c, s.rect.min + vec2(15.0, 25.0));
            let (idx, pt) = cam
                .hit_page(c, &slots, inside)
                .unwrap_or((99, ink_core::Point::new(0.0, 0.0)));
            assert_eq!(idx, s.index);
            assert!((pt.x - 15.0).abs() < 1e-2 && (pt.y - 25.0).abs() < 1e-2);
            assert_eq!(nearest_page(&slots, s.rect.center()), Some(s.index));
        }
        // Zwischen zwei Spalten gewinnt die nähere.
        let between = Pos2::new(slots[1].rect.max.x + 2.0, slots[1].rect.center().y);
        assert_eq!(nearest_page(&slots, between), Some(1));
    }

    #[test]
    fn long_document_layout_is_fast_enough() {
        let d = doc(2000);
        let t = std::time::Instant::now();
        for _ in 0..20 {
            let s = layout_pages_cols(&d, 4);
            assert_eq!(s.len(), 2000);
        }
        // 20 Layouts von 2000 Seiten: großzügige Grenze, auch im Debug-Build.
        assert!(t.elapsed().as_millis() < 2000);
    }

    #[test]
    fn reveal_moves_only_when_page_is_off_screen() {
        let d = doc(4);
        let slots = layout_pages_cols(&d, 4);
        let zoom = 1.0;
        let view = 800.0;
        // Seite 0 ist sichtbar: nichts ändern.
        assert!((offset_x_showing(0.0, zoom, view, &slots[0])).abs() < 1e-6);
        // Seite 3 liegt rechts außerhalb: danach mittig.
        let x = offset_x_showing(0.0, zoom, view, &slots[3]);
        let center = x + slots[3].rect.center().x * zoom;
        assert!((center - view * 0.5).abs() < 1e-3);
    }
}
