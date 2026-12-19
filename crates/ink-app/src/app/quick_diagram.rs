//! Schnelles Diagramm: aus einer ausgewählten Form per Pfeil-Knopf (→ ↓ ← ↑)
//! direkt eine gleiche nächste Form daneben anlegen, verbunden durch einen
//! Pfeil. Die neue Form ist danach ausgewählt, so lassen sich Ketten bauen.
//!
//! Kopiert wird die ganze Auswahl (z. B. Form mit Beschriftung), sobald sie
//! mindestens eine geschlossene Form enthält. Form und Pfeil entstehen in
//! einem Undo-Schritt.

use super::SchreibApp;
use ink_core::history::Change;
use ink_core::line_style::LineEnds;
use ink_core::selection;
use ink_core::{Item, ItemId, PenKind, Point, Rect, Stroke, StrokePoint, StrokeStyle};

/// Mindestabstand zwischen zwei Formen in Punkt.
const MIN_GAP: f32 = 28.0;
/// Abstand des Pfeils zu den Formen in Punkt.
const ARROW_MARGIN: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dir {
    Right,
    Down,
    Left,
    Up,
}

impl Dir {
    pub(crate) const ALL: [Self; 4] = [Self::Right, Self::Down, Self::Left, Self::Up];

    fn glyph(self) -> &'static str {
        match self {
            Self::Right => "→",
            Self::Down => "↓",
            Self::Left => "←",
            Self::Up => "↑",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Right => "rechts",
            Self::Down => "unten",
            Self::Left => "links",
            Self::Up => "oben",
        }
    }

    fn unit(self) -> Point {
        match self {
            Self::Right => Point::new(1.0, 0.0),
            Self::Down => Point::new(0.0, 1.0),
            Self::Left => Point::new(-1.0, 0.0),
            Self::Up => Point::new(0.0, -1.0),
        }
    }
}

/// Enthält die Auswahl eine geschlossene Form?
pub(crate) fn has_shape(items: &[Item]) -> bool {
    items.iter().any(|it| match it {
        Item::Stroke(s) => {
            s.style.pen != PenKind::Highlighter
                && ink_core::fill::is_closed(&s.points, s.style.width)
        }
        _ => false,
    })
}

fn bounds_of(items: &[Item]) -> Rect {
    let mut b = Rect::EMPTY;
    for it in items {
        let r = it.bounds();
        b.include_point(r.min);
        b.include_point(r.max);
    }
    b
}

/// Verschiebung für die nächste Form in Richtung `dir`.
pub(crate) fn offset_for(b: Rect, dir: Dir) -> Point {
    let size = match dir {
        Dir::Left | Dir::Right => b.width(),
        Dir::Up | Dir::Down => b.height(),
    };
    let step = size + (size * 0.6).max(MIN_GAP);
    dir.unit() * step
}

/// Pfeil von der Kante von `from` zur gegenüberliegenden Kante von `to`.
pub(crate) fn connector(from: Rect, to: Rect, dir: Dir, like: &StrokeStyle) -> Stroke {
    let c = |r: Rect| (r.min + r.max) * 0.5;
    let (a, b) = match dir {
        Dir::Right => (
            Point::new(from.max.x + ARROW_MARGIN, c(from).y),
            Point::new(to.min.x - ARROW_MARGIN, c(to).y),
        ),
        Dir::Left => (
            Point::new(from.min.x - ARROW_MARGIN, c(from).y),
            Point::new(to.max.x + ARROW_MARGIN, c(to).y),
        ),
        Dir::Down => (
            Point::new(c(from).x, from.max.y + ARROW_MARGIN),
            Point::new(c(to).x, to.min.y - ARROW_MARGIN),
        ),
        Dir::Up => (
            Point::new(c(from).x, from.min.y - ARROW_MARGIN),
            Point::new(c(to).x, to.max.y + ARROW_MARGIN),
        ),
    };
    let mut s = Stroke::new(StrokeStyle {
        pen: PenKind::Ballpoint,
        color: like.color,
        width: like.width.clamp(1.0, 6.0),
        pressure_sensitivity: 0.0,
        ends: LineEnds::Arrow,
        ..StrokeStyle::default()
    });
    // Zwischenpunkte, damit Glättung/Darstellung eine saubere Gerade sehen.
    for i in 0..=4 {
        let t = i as f32 / 4.0;
        s.push(
            StrokePoint::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, 1.0),
            0.0,
        );
    }
    s
}

impl SchreibApp {
    /// Pfeil-Knöpfe in der Auswahlleiste (nur wenn eine Form ausgewählt ist).
    pub(crate) fn quick_diagram_ui(&mut self, ui: &mut egui::Ui) {
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        if !has_shape(&selection::collect_items(page, &sel.ids)) {
            return;
        }
        for dir in Dir::ALL {
            if ui
                .small_button(dir.glyph())
                .on_hover_text(format!("Verbundene Form {} anlegen", dir.label()))
                .clicked()
            {
                self.next_shape(dir);
            }
        }
    }

    /// Legt die nächste Form in Richtung `dir` an und wählt sie aus.
    pub(crate) fn next_shape(&mut self, dir: Dir) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let page_idx = sel.page;
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let items = selection::collect_items(page, &sel.ids);
        if !has_shape(&items) {
            return;
        }
        let b = bounds_of(&items);
        let off = offset_for(b, dir);
        let moved = Rect::new(b.min + off, b.max + off);
        let pr = page.rect();
        if moved.min.x < pr.min.x - 1.0
            || moved.min.y < pr.min.y - 1.0
            || moved.max.x > pr.max.x + 1.0
            || moved.max.y > pr.max.y + 1.0
        {
            self.set_status("Kein Platz mehr auf der Seite in dieser Richtung", true);
            return;
        }
        let Some((mut tx, ids)) = selection::paste_items(page, &items, off) else {
            return;
        };
        let like = items
            .iter()
            .find_map(|it| match it {
                Item::Stroke(s) => Some(s.style.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let arrow = connector(b, moved, dir, &like);
        if let Some(Change::InsertItems { items, .. }) = tx.changes.first_mut() {
            items.push(Item::Stroke(arrow));
        }
        let ids: std::collections::HashSet<ItemId> = ids.into_iter().collect();
        self.execute_with_selection(tx, page_idx, ids, "Nächste Form");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_stroke(x: f32, y: f32, w: f32, h: f32) -> Item {
        let mut s = Stroke::new(StrokeStyle::default());
        for (px, py) in [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)] {
            s.push(StrokePoint::new(px, py, 1.0), 0.0);
        }
        Item::Stroke(s)
    }

    #[test]
    fn closed_shapes_are_recognised() {
        assert!(has_shape(&[rect_stroke(10.0, 10.0, 80.0, 40.0)]));
        let mut line = Stroke::new(StrokeStyle::default());
        line.push(StrokePoint::new(0.0, 0.0, 1.0), 0.0);
        line.push(StrokePoint::new(100.0, 0.0, 1.0), 0.0);
        assert!(!has_shape(&[Item::Stroke(line)]));
        assert!(!has_shape(&[]));
    }

    #[test]
    fn next_shape_sits_beside_with_arrow_between() {
        let b = Rect::new(Point::new(100.0, 100.0), Point::new(180.0, 140.0));
        for dir in Dir::ALL {
            let off = offset_for(b, dir);
            let to = Rect::new(b.min + off, b.max + off);
            // Keine Überlappung, Abstand mindestens MIN_GAP.
            let gap = match dir {
                Dir::Right => to.min.x - b.max.x,
                Dir::Left => b.min.x - to.max.x,
                Dir::Down => to.min.y - b.max.y,
                Dir::Up => b.min.y - to.max.y,
            };
            assert!(gap >= MIN_GAP - 1e-3, "{dir:?}: {gap}");
            let s = connector(b, to, dir, &StrokeStyle::default());
            assert_eq!(s.style.ends, LineEnds::Arrow);
            let (first, last) = (s.points[0].pos(), s.points[s.points.len() - 1].pos());
            // Pfeil zeigt in Richtung der neuen Form und liegt zwischen beiden.
            let d = last - first;
            let u = dir.unit();
            assert!(d.x * u.x + d.y * u.y > 0.0);
            assert!(!b.contains(first) && !to.contains(last));
        }
    }
}
