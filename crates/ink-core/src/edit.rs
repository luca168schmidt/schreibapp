//! Bearbeitungsoperationen, die als rückgängig machbare Transaktionen entstehen.

use crate::document::{Item, Page};
use crate::eraser::{self, EraseResult, EraserMode};
use crate::geom::Point;
use crate::history::{Change, Transaction};
use crate::id::{ItemId, LayerId, PageId};
use std::collections::HashSet;

/// Radiert mit der Kreisscheibe (c, r) in einer Elementliste.
/// Gibt die neue Liste zurück, falls sich etwas geändert hat.
#[must_use]
pub fn erase_items(items: &[Item], c: Point, r: f32, mode: EraserMode) -> Option<Vec<Item>> {
    let mut changed = false;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Item::Stroke(s) => match eraser::erase(s, c, r, mode) {
                EraseResult::Untouched => out.push(item.clone()),
                EraseResult::Replaced(parts) => {
                    changed = true;
                    out.extend(parts.into_iter().map(Item::Stroke));
                }
            },
            // Bilder und Text radiert der Radierer nicht (dafür: Lasso → Löschen).
            Item::Image(_) | Item::Text(_) => out.push(item.clone()),
        }
    }
    changed.then_some(out)
}

/// Radiert entlang der Strecke a → b (Zwischenschritte von höchstens r/2),
/// damit schnelle Radierbewegungen keine Lücken lassen.
#[must_use]
pub fn erase_items_along(
    items: &[Item],
    a: Point,
    b: Point,
    r: f32,
    mode: EraserMode,
) -> Option<Vec<Item>> {
    let steps = ((a.distance(b) / (r * 0.5).max(0.1)).ceil() as usize).clamp(1, 512);
    let mut current: Option<Vec<Item>> = None;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let c = a + (b - a) * t;
        let base = current.as_deref().unwrap_or(items);
        if let Some(next) = erase_items(base, c, r, mode) {
            current = Some(next);
        }
    }
    current
}

/// Transaktion, die den Inhalt einer Ebene vollständig ersetzt.
#[must_use]
pub fn replace_layer(page: PageId, layer: LayerId, old: Vec<Item>, new: Vec<Item>) -> Transaction {
    let mut changes = Vec::with_capacity(2);
    if !old.is_empty() {
        changes.push(Change::RemoveItems {
            page,
            layer,
            at: 0,
            items: old,
        });
    }
    if !new.is_empty() {
        changes.push(Change::InsertItems {
            page,
            layer,
            at: 0,
            items: new,
        });
    }
    Transaction::new(changes)
}

/// Transaktion, die die Elemente mit den gegebenen IDs von der Seite entfernt.
#[must_use]
pub fn remove_items(page: &Page, ids: &HashSet<ItemId>) -> Transaction {
    let mut changes = Vec::new();
    for layer in &page.layers {
        // Von hinten nach vorne, damit die Indizes beim Ausführen gültig bleiben.
        for (at, item) in layer.items.iter().enumerate().rev() {
            if ids.contains(&item.id()) {
                changes.push(Change::RemoveItems {
                    page: page.id,
                    layer: layer.id,
                    at,
                    items: vec![item.clone()],
                });
            }
        }
    }
    Transaction::new(changes)
}

/// Mindestanteil der Punkte eines Strichs, die unter der Geste liegen müssen.
const SCRIBBLE_MIN_COVERAGE: f32 = 0.5;

/// Prüft, ob `gesture` eine Durchstreich-Geste über vorhandenen Strichen ist.
/// Liefert dann die Transaktion, die die überdeckten Striche löscht
/// (die Geste selbst wird nicht eingefügt). `None` → normaler Strich.
#[must_use]
pub fn scribble_delete(page: &Page, gesture: &[Point], sensitivity: f32) -> Option<Transaction> {
    if !crate::scribble::is_scribble(gesture, sensitivity) {
        return None;
    }
    let strokes = page
        .layers
        .iter()
        .filter(|l| l.visible)
        .flat_map(|l| l.items.iter())
        .filter_map(|i| match i {
            Item::Stroke(s) => Some(s),
            Item::Image(_) | Item::Text(_) => None,
        });
    let ids: HashSet<ItemId> =
        crate::scribble::covered_strokes(gesture, strokes, SCRIBBLE_MIN_COVERAGE)
            .iter()
            .map(|s| s.id)
            .collect();
    if ids.is_empty() {
        return None;
    }
    Some(remove_items(page, &ids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;
    use crate::history::History;
    use crate::stroke::{Stroke, StrokePoint, StrokeStyle};

    fn line(y: f32) -> Item {
        let mut s = Stroke::new(StrokeStyle {
            width: 2.0,
            pressure_sensitivity: 0.0,
            ..Default::default()
        });
        for i in 0..=10 {
            s.push(StrokePoint::new(i as f32 * 10.0, y, 0.5), 0.0);
        }
        Item::Stroke(s)
    }

    fn doc_with_lines() -> Document {
        let mut doc = Document::new("t");
        let layer = doc.pages[0].active_layer_mut();
        layer.items = vec![line(0.0), line(50.0), line(100.0)];
        doc
    }

    #[test]
    fn partial_erase_then_undo_redo_restores_exact_state() {
        let mut doc = doc_with_lines();
        let before = doc.clone();
        let (page, layer) = (doc.pages[0].id, doc.pages[0].layers[0].id);
        let old = doc.pages[0].layers[0].items.clone();
        // Radierbewegung quer durch die mittlere Linie.
        let new = erase_items_along(
            &old,
            Point::new(50.0, 40.0),
            Point::new(50.0, 60.0),
            3.0,
            EraserMode::Partial,
        )
        .expect("Linie sollte getroffen werden");
        assert_eq!(
            new.len(),
            4,
            "mittlere Linie in zwei Teile, die anderen unverändert"
        );
        assert_eq!(new[0], old[0]);
        assert_eq!(new[3], old[2]);

        // Live angewendet, danach als ein Undo-Schritt aufgezeichnet.
        doc.pages[0].layers[0].items = new.clone();
        let after = doc.clone();
        let mut h = History::default();
        h.record_applied(replace_layer(page, layer, old, new));
        h.undo(&mut doc).unwrap().unwrap();
        assert_eq!(doc, before);
        h.redo(&mut doc).unwrap().unwrap();
        assert_eq!(doc, after);
    }

    #[test]
    fn whole_stroke_erase_removes_only_touched() {
        let doc = doc_with_lines();
        let items = &doc.pages[0].layers[0].items;
        let new =
            erase_items(items, Point::new(30.0, 101.0), 2.0, EraserMode::WholeStroke).unwrap();
        assert_eq!(new, items[..2].to_vec());
        assert!(erase_items(items, Point::new(30.0, 25.0), 2.0, EraserMode::WholeStroke).is_none());
    }

    fn zigzag(x0: f32, y0: f32, passes: usize) -> Vec<Point> {
        let mut out = Vec::new();
        for i in 0..passes {
            let (a, b) = if i % 2 == 0 {
                (y0 - 8.0, y0 + 8.0)
            } else {
                (y0 + 8.0, y0 - 8.0)
            };
            let x = x0 + i as f32 * 2.0;
            for k in 0..=20 {
                out.push(Point::new(
                    x + k as f32 * 0.1,
                    a + (b - a) * k as f32 / 20.0,
                ));
            }
        }
        out
    }

    #[test]
    fn scribble_deletes_covered_strokes_and_is_undoable() {
        let mut doc = Document::new("t");
        // Ein kurzes „Wort“ bei y=50 und eine Linie weiter unten.
        let mut word = Stroke::new(StrokeStyle::default());
        for i in 0..12 {
            word.push(
                StrokePoint::new(10.0 + i as f32 * 2.0, 50.0 + (i % 3) as f32, 0.5),
                0.0,
            );
        }
        doc.pages[0].active_layer_mut().items = vec![Item::Stroke(word), line(100.0)];
        let before = doc.clone();

        let tx =
            scribble_delete(&doc.pages[0], &zigzag(8.0, 51.0, 12), 0.5).expect("Geste erwartet");
        let mut h = History::default();
        h.execute(&mut doc, tx).unwrap();
        assert_eq!(
            doc.pages[0].layers[0].items,
            vec![before.pages[0].layers[0].items[1].clone()]
        );
        h.undo(&mut doc).unwrap().unwrap();
        assert_eq!(doc, before);
    }

    #[test]
    fn scribble_on_empty_area_is_a_normal_stroke() {
        let doc = doc_with_lines();
        assert!(scribble_delete(&doc.pages[0], &zigzag(300.0, 300.0, 12), 0.5).is_none());
        // Keine Geste (gerade Linie) über einem Strich löscht ebenfalls nicht.
        let straight: Vec<_> = (0..50).map(|i| Point::new(i as f32 * 2.0, 50.0)).collect();
        assert!(scribble_delete(&doc.pages[0], &straight, 1.0).is_none());
    }

    #[test]
    fn remove_items_by_id_and_undo() {
        let mut doc = doc_with_lines();
        let before = doc.clone();
        let ids: HashSet<_> = [
            doc.pages[0].layers[0].items[0].id(),
            doc.pages[0].layers[0].items[2].id(),
        ]
        .into();
        let tx = remove_items(&doc.pages[0], &ids);
        let mut h = History::default();
        h.execute(&mut doc, tx).unwrap();
        assert_eq!(
            doc.pages[0].layers[0].items,
            vec![before.pages[0].layers[0].items[1].clone()]
        );
        h.undo(&mut doc).unwrap().unwrap();
        assert_eq!(doc, before);
    }
}
