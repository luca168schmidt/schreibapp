//! Legenden (Callouts): Textfeld mit Zeigerlinie auf eine Stelle der Seite.
//! Zeigerlinie (Strich mit Pfeilspitze) und Textfeld werden als Gruppe
//! eingefügt und bewegen sich deshalb gemeinsam.

use super::SchreibApp;
use crate::settings::Tool;
use ink_core::document::TextItem;
use ink_core::history::{Change, Transaction};
use ink_core::{Item, ItemId, Point, Rgba, StrokePoint};

/// Abstand des Textfelds von der Zielstelle (Punkt).
const OFFSET: f32 = 40.0;
/// Breite des Textfelds (Punkt).
const WIDTH: f32 = 140.0;
/// Länge der Pfeilspitze (Punkt).
const HEAD: f32 = 7.0;
/// Hintergrund des Textfelds (helles Blaugrau, auf weißem Papier sichtbar).
const FILL: Rgba = Rgba::rgb(0xEC, 0xF1, 0xF8);

/// Lage des Textfelds zur Zielstelle `target` auf einer Seite der Größe
/// `page`: Ursprung des Textes (oben links) und Anfang der Zeigerlinie am
/// Rand des Feldes. `size` = Textgröße, `pad` = Innenabstand des Feldes.
#[must_use]
pub(super) fn layout(
    target: Point,
    page: (f32, f32),
    size: (f32, f32),
    pad: f32,
) -> (Point, Point) {
    let (pw, ph) = page;
    let (w, h) = size;
    // Bevorzugt rechts oben, sonst links bzw. unten.
    let mut x = target.x + OFFSET;
    if x + w + pad > pw {
        x = target.x - OFFSET - w;
    }
    let mut y = target.y - OFFSET - h;
    if y - pad < 0.0 {
        y = target.y + OFFSET;
    }
    let x = x.clamp(pad, (pw - w - pad).max(pad));
    let y = y.clamp(pad, (ph - h - pad).max(pad));
    // Nächster Punkt des Feldrands zur Zielstelle.
    let start = Point::new(
        target.x.clamp(x - pad, x + w + pad),
        target.y.clamp(y - pad, y + h + pad),
    );
    (Point::new(x, y), start)
}

/// Zeigerlinie von `from` nach `to` mit Pfeilspitze bei `to`.
#[must_use]
pub(super) fn pointer(from: Point, to: Point) -> Vec<Point> {
    let d = to - from;
    let len = (d.x * d.x + d.y * d.y).sqrt();
    if len < f32::EPSILON {
        return vec![from, to];
    }
    let back = Point::new(-d.x / len, -d.y / len);
    let wing = |a: f32| {
        let (s, c) = a.sin_cos();
        to + Point::new(back.x * c - back.y * s, back.x * s + back.y * c) * HEAD
    };
    let a = 25f32.to_radians();
    vec![from, to, wing(a), to, wing(-a)]
}

impl SchreibApp {
    /// Legende an der Stelle `at` (Seite, Seitenpunkt) einfügen und den Text
    /// gleich bearbeiten. Ohne Stelle: Mitte der aktuellen Ansicht.
    pub(crate) fn insert_callout(&mut self, at: Option<(usize, Point)>) {
        self.commit_stroke();
        self.end_erase();
        self.commit_text();
        let (page_idx, target) = match at {
            Some(a) => a,
            None => {
                let page = self
                    .tab
                    .current_page
                    .min(self.tab.doc.pages.len().saturating_sub(1));
                let slots = crate::canvas::layout_pages(&self.tab.doc);
                let canvas = self.last_canvas;
                let Some(slot) = slots.get(page) else {
                    return;
                };
                (
                    page,
                    self.tab.camera.page_point(canvas, slot, canvas.center()),
                )
            }
        };
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let Some(layer) = page.layers.last() else {
            return;
        };
        let font = self.settings.text_size;
        let height = font * TextItem::LINE_HEIGHT;
        let pad = TextItem::NOTE_PADDING;
        let (origin, start) = layout(target, page.size.dimensions(), (WIDTH, height), pad);
        let group = ItemId::new();
        let mut text = TextItem::new(
            "Legende".to_owned(),
            vec!["Legende".to_owned()],
            font,
            self.settings.text_color,
            WIDTH,
            origin,
        );
        text.fill = Some(FILL);
        text.extra.set_group(Some(group));
        let mut line = ink_core::Stroke::new(self.settings.active_style());
        line.points = pointer(start, target)
            .into_iter()
            .map(|p| StrokePoint::new(p.x, p.y, 0.5))
            .collect();
        line.extra.set_group(Some(group));
        let tx = Transaction::new(vec![Change::InsertItems {
            page: page.id,
            layer: layer.id,
            at: layer.items.len(),
            items: vec![Item::Stroke(line), Item::Text(text.clone())],
        }]);
        self.apply(tx, "Legende");
        // Gleich schreiben: der Platzhalter wird durch die Eingabe ersetzt.
        if self.settings.tool != Tool::Text {
            self.set_tool(Tool::Text);
        }
        self.edit_text_cleared(page_idx, text);
        self.set_status(
            "Legende eingefügt – Text eingeben; mit dem Lasso lässt sie sich verschieben",
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_goes_up_right_or_flips_at_page_edges() {
        let page = (600.0, 800.0);
        let (o, s) = layout(Point::new(100.0, 400.0), page, (140.0, 20.0), 8.0);
        assert_eq!(o, Point::new(140.0, 340.0));
        // Linie beginnt an der linken unteren Ecke des Feldes (mit Rand).
        assert_eq!(s, Point::new(132.0, 368.0));
        // Rechts am Rand: Feld links der Stelle.
        let (o, _) = layout(Point::new(550.0, 400.0), page, (140.0, 20.0), 8.0);
        assert!(o.x + 140.0 < 550.0);
        // Oben am Rand: Feld unterhalb.
        let (o, s) = layout(Point::new(100.0, 30.0), page, (140.0, 20.0), 8.0);
        assert!(o.y > 30.0);
        assert!((s.y - (o.y - 8.0)).abs() < 1e-4);
    }

    #[test]
    fn pointer_has_arrow_head_at_target() {
        let p = pointer(Point::new(0.0, 0.0), Point::new(100.0, 0.0));
        assert_eq!(p.len(), 5);
        assert_eq!(p[1], Point::new(100.0, 0.0));
        // Flügel liegen hinter der Spitze, symmetrisch.
        assert!(p[2].x < 100.0 && p[4].x < 100.0);
        assert!((p[2].y + p[4].y).abs() < 1e-4);
        assert!((p[2].distance(p[1]) - HEAD).abs() < 1e-3);
        assert_eq!(pointer(Point::ZERO, Point::ZERO).len(), 2);
    }
}
