//! Kurven (Splines) nachträglich anpassen: Ist genau eine Kurve ausgewählt,
//! erscheinen ihre Stützpunkte als Anfasser; Ziehen formt die Kurve um
//! (ein Undo-Schritt pro Ziehen, über die normale Lasso-Logik).

use super::SchreibApp;
use crate::canvas::PageSlot;
use egui::{Color32, Pos2, Rect, vec2};
use ink_core::document::Item;
use ink_core::{Point, Stroke};

/// Trefferradius der Anfasser in Bildschirmpunkten.
const HIT: f32 = 14.0;

impl SchreibApp {
    /// Die einzige ausgewählte Kurve (Seite, Strich).
    fn single_curve(&self) -> Option<(usize, &Stroke)> {
        let sel = self.tab.selection.as_ref()?;
        if sel.ids.len() != 1 {
            return None;
        }
        let page = self.tab.doc.pages.get(sel.page)?;
        page.visible_items()
            .filter_map(Item::as_stroke)
            .find(|s| sel.ids.contains(&s.id) && s.curve.is_some())
            .map(|s| (sel.page, s))
    }

    fn curve_handle_points(&self, canvas: Rect, slots: &[PageSlot]) -> Vec<Pos2> {
        let Some((page, s)) = self.single_curve() else {
            return Vec::new();
        };
        let (Some(slot), Some(ctrl)) = (slots.get(page), s.curve.as_deref()) else {
            return Vec::new();
        };
        ink_core::curve::handles(ctrl)
            .iter()
            .map(|p| {
                self.tab
                    .camera
                    .doc_to_screen(canvas, slot.rect.min + vec2(p.x, p.y))
            })
            .collect()
    }

    /// Index des getroffenen Stützpunkts.
    pub(super) fn hit_curve_handle(
        &self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
    ) -> Option<usize> {
        self.curve_handle_points(canvas, slots)
            .iter()
            .enumerate()
            .map(|(i, h)| (i, h.distance(screen)))
            .filter(|(_, d)| *d <= HIT)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Anfasser zeichnen (Kreise, Verbindungslinien gestrichelt).
    pub(super) fn curve_overlay(&self, painter: &egui::Painter, canvas: Rect, slots: &[PageSlot]) {
        let pts = self.curve_handle_points(canvas, slots);
        if pts.is_empty() {
            return;
        }
        let accent = crate::theme::accent();
        painter.extend(egui::Shape::dashed_line(
            &pts,
            egui::Stroke::new(1.0, accent.gamma_multiply(0.5)),
            4.0,
            4.0,
        ));
        for p in pts {
            painter.circle_filled(p, 6.0, Color32::WHITE);
            painter.circle_stroke(p, 6.0, egui::Stroke::new(2.0, accent));
        }
    }
}

/// Element mit verschobenem Stützpunkt (andere Elemente unverändert).
pub(super) fn moved(orig: &Item, index: usize, to: Point) -> Item {
    match orig {
        Item::Stroke(s) => {
            ink_core::curve::move_control(s, index, to).map_or_else(|| orig.clone(), Item::Stroke)
        }
        _ => orig.clone(),
    }
}
