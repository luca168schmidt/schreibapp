//! Schwärzen: Bereiche, die beim Export dauerhaft entfernt werden.
//!
//! Eine Schwärzung ist ein schwarz gefülltes Rechteck (gewöhnlicher Strich mit
//! Füllung) mit der Zusatzangabe `redact`. In der App sieht man sie als schwarze
//! Fläche, die Arbeitsdatei behält das Original darunter (rückgängig machbar).
//! Beim PDF-Export wird jede Seite mit Schwärzung nur noch als Bild eingebettet:
//! Text, Vektoren und Anmerkungen des Originals sind auf dieser Seite weg.

use crate::color::Rgba;
use crate::document::{Item, Page};
use crate::fill::{FillPattern, ShapeFill};
use crate::geom::{Point, Rect};
use crate::id::ItemId;
use crate::stroke::{PenKind, Stroke, StrokePoint, StrokeStyle};
use std::collections::HashSet;

/// Schwärzung über `r` (Seitenpunkte).
#[must_use]
pub fn redaction(r: Rect) -> Stroke {
    let mut s = Stroke::new(StrokeStyle {
        pen: PenKind::Ballpoint,
        color: Rgba::BLACK,
        width: 1.0,
        pressure_sensitivity: 0.0,
        fill: Some(ShapeFill {
            color: Rgba::BLACK,
            pattern: FillPattern::Solid,
        }),
        ..StrokeStyle::default()
    });
    let (a, b) = (r.min, r.max);
    s.points = [(a.x, a.y), (b.x, a.y), (b.x, b.y), (a.x, b.y), (a.x, a.y)]
        .into_iter()
        .map(|(x, y)| StrokePoint::new(x, y, 1.0))
        .collect();
    s.extra.set_redact(true);
    s
}

/// Ist `item` eine Schwärzung?
#[must_use]
pub fn is_redaction(item: &Item) -> bool {
    matches!(item, Item::Stroke(s) if s.extra.redact() && !s.points.is_empty())
}

/// Hat die Seite eine sichtbare Schwärzung?
#[must_use]
pub fn page_has_redaction(page: &Page) -> bool {
    page.visible_items().any(is_redaction)
}

/// Rechtecke aller sichtbaren Schwärzungen der Seite.
#[must_use]
pub fn redaction_rects(page: &Page) -> Vec<Rect> {
    page.visible_items()
        .filter(|it| is_redaction(it))
        .map(Item::bounds)
        .collect()
}

/// Liegt eines der Elemente `ids` (selbst keine Schwärzung) ganz oder teilweise
/// unter einer Schwärzung? Dann darf es nicht einzeln exportiert werden.
#[must_use]
pub fn hides_any(page: &Page, ids: &HashSet<ItemId>) -> bool {
    let rects = redaction_rects(page);
    !rects.is_empty()
        && page
            .visible_items()
            .filter(|it| ids.contains(&it.id()) && !is_redaction(it))
            .any(|it| rects.iter().any(|r| r.intersects(&it.bounds())))
}

/// Rechteck um mehrere Elemente (leer: `None`).
#[must_use]
pub fn cover(items: &[Item]) -> Option<Rect> {
    let mut r = Rect::EMPTY;
    for it in items {
        let b = it.bounds();
        r.include_point(b.min);
        r.include_point(b.max);
    }
    (!items.is_empty() && r.width().is_finite() && r.height().is_finite()).then(|| {
        // Etwas Rand, damit Kanten von Buchstaben sicher bedeckt sind.
        Rect::new(
            Point::new(r.min.x - 1.0, r.min.y - 1.0),
            Point::new(r.max.x + 1.0, r.max.y + 1.0),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Page, PageSize};
    use crate::paper::{Background, PaperTemplate};

    #[test]
    fn redaction_is_black_filled_rect_and_flagged() {
        let r = Rect::new(Point::new(10.0, 20.0), Point::new(110.0, 40.0));
        let s = redaction(r);
        assert!(s.extra.redact());
        assert!(s.style.fill.is_some());
        let b = s.bounds();
        assert!(b.min.x <= 10.0 && b.max.x >= 110.0 && b.min.y <= 20.0 && b.max.y >= 40.0);
        // Die Fläche wird wirklich gefüllt (App, PNG und PDF nutzen dieselbe Geometrie).
        let g = crate::fill::geometry(&s.points, s.style.fill.as_ref().unwrap(), s.style.width);
        assert!(!g.triangles.is_empty());
        let mut page = Page::new(PageSize::A4, Background::Paper(PaperTemplate::blank()));
        assert!(!page_has_redaction(&page));
        page.active_layer_mut().items.push(Item::Stroke(s));
        assert!(page_has_redaction(&page));
    }

    #[test]
    fn plain_items_are_not_redactions_and_flag_is_optional() {
        let s = Stroke::new(StrokeStyle::default());
        assert!(!is_redaction(&Item::Stroke(s.clone())));
        // Ohne Schwärzung bleibt die Zusatzangabe leer (wird nicht geschrieben).
        assert!(s.extra.is_empty());
        let mut e = s.extra.clone();
        e.set_redact(true);
        assert!(!e.is_empty());
        e.set_redact(false);
        assert!(e.is_empty());
    }

    #[test]
    fn items_under_a_redaction_are_found() {
        let line = |y: f32| {
            let mut s = Stroke::new(StrokeStyle::default());
            s.push(StrokePoint::new(20.0, y, 1.0), 0.0);
            s.push(StrokePoint::new(90.0, y, 1.0), 1.0);
            Item::Stroke(s)
        };
        let (hidden, free) = (line(30.0), line(200.0));
        let black = Item::Stroke(redaction(Rect::new(
            Point::new(10.0, 20.0),
            Point::new(110.0, 40.0),
        )));
        let mut page = Page::new(PageSize::A4, Background::Paper(PaperTemplate::blank()));
        let ids = |it: &Item| HashSet::from([it.id()]);
        page.active_layer_mut().items.push(hidden.clone());
        assert!(!hides_any(&page, &ids(&hidden)), "noch keine Schwärzung");
        page.active_layer_mut().items.push(free.clone());
        page.active_layer_mut().items.push(black.clone());
        assert!(hides_any(&page, &ids(&hidden)));
        assert!(!hides_any(&page, &ids(&free)));
        assert!(!hides_any(&page, &ids(&black)));
    }

    #[test]
    fn cover_spans_all_items() {
        let a = redaction(Rect::new(Point::new(0.0, 0.0), Point::new(10.0, 10.0)));
        let b = redaction(Rect::new(Point::new(50.0, 5.0), Point::new(60.0, 30.0)));
        let r = cover(&[Item::Stroke(a), Item::Stroke(b)]).unwrap();
        assert!(r.min.x < 0.0 && r.max.x > 60.0 && r.max.y > 30.0);
        assert!(cover(&[]).is_none());
    }
}
