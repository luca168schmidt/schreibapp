//! Radierbewegung (Stift runter bis hoch) mit zwischengespeicherten
//! Bounding-Boxes und minimalem Undo-Schritt.
//!
//! Ablauf pro Stift-Ereignis:
//! 1. Der Weg seit dem letzten Ereignis wird als [`Capsule`] behandelt
//!    (statt vieler Einzelkreise).
//! 2. Grobtest gegen die zwischengespeicherten Rechtecke aller Striche
//!    (ein linearer Durchlauf über ein kompaktes `Vec<Rect>`; bei ~2 000
//!    Strichen wenige Mikrosekunden), dann der genaue Kapsel-Test nur für
//!    die Kandidaten.
//! 3. Nur getroffene Striche werden geteilt bzw. entfernt; die Liste wird
//!    dabei verschoben, nicht kopiert.
//!
//! Am Ende entsteht eine einzige [`Transaction`], die nur die entfernten
//! Original-Striche und die neu entstandenen Teilstücke enthält.

use crate::document::{Item, Layer, Page};
use crate::eraser::{self, Capsule, EraseResult, EraserFilter, EraserMode};
use crate::geom::{Point, Rect};
use crate::history::{Change, Transaction};
use crate::id::{ItemId, LayerId, PageId};
use std::collections::{HashMap, HashSet};

/// Zustand einer Ebene während der Radierbewegung.
#[derive(Debug)]
struct LayerState {
    layer: LayerId,
    /// Rechteck je Element, parallel zu `layer.items`.
    bounds: Vec<Rect>,
    /// Reihenfolge der Elemente beim Start (für die Undo-Indizes).
    original_ids: Vec<ItemId>,
    original_set: HashSet<ItemId>,
    /// Entfernte Original-Elemente (für Rückgängig).
    removed: HashMap<ItemId, Item>,
}

impl LayerState {
    fn new(layer: &Layer) -> Self {
        let original_ids: Vec<ItemId> = layer.items.iter().map(Item::id).collect();
        Self {
            layer: layer.id,
            bounds: layer.items.iter().map(Item::bounds).collect(),
            original_set: original_ids.iter().copied().collect(),
            original_ids,
            removed: HashMap::new(),
        }
    }

    /// Radiert mit der Kapsel in der Ebene. Gibt das Rechteck des geänderten Bereichs zurück.
    fn erase(
        &mut self,
        layer: &mut Layer,
        cap: Capsule,
        mode: EraserMode,
        filter: EraserFilter,
    ) -> Option<Rect> {
        if self.bounds.len() != layer.items.len() {
            // Sollte nicht vorkommen (Ebene außerhalb der Sitzung verändert) – neu aufbauen.
            self.bounds = layer.items.iter().map(Item::bounds).collect();
        }
        let query = cap.bounds();
        let mut hits: Vec<(usize, Vec<crate::stroke::Stroke>)> = Vec::new();
        for (i, b) in self.bounds.iter().enumerate() {
            if !b.intersects(&query) {
                continue;
            }
            let Some(Item::Stroke(s)) = layer.items.get(i) else {
                continue;
            };
            if !filter.accepts(s) {
                continue;
            }
            if let EraseResult::Replaced(parts) = eraser::erase_capsule(s, b, cap, mode) {
                hits.push((i, parts));
            }
        }
        if hits.is_empty() {
            return None;
        }

        // Liste einmal umbauen: unberührte Elemente werden verschoben, nicht geklont.
        let mut dirty = Rect::EMPTY;
        let old_items = std::mem::take(&mut layer.items);
        let old_bounds = std::mem::take(&mut self.bounds);
        let extra: usize = hits.iter().map(|(_, p)| p.len()).sum();
        let mut items = Vec::with_capacity(old_items.len() + extra);
        let mut bounds = Vec::with_capacity(old_items.len() + extra);
        let mut hits = hits.into_iter().peekable();
        for (i, (item, b)) in old_items.into_iter().zip(old_bounds).enumerate() {
            match hits.next_if(|(h, _)| *h == i) {
                None => {
                    items.push(item);
                    bounds.push(b);
                }
                Some((_, parts)) => {
                    include_rect(&mut dirty, &b);
                    for p in parts {
                        bounds.push(p.bounds());
                        items.push(Item::Stroke(p));
                    }
                    let id = item.id();
                    if self.original_set.contains(&id) {
                        self.removed.entry(id).or_insert(item);
                    }
                }
            }
        }
        layer.items = items;
        self.bounds = bounds;
        Some(dirty)
    }

    /// Minimaler Undo-Schritt: Originale von hinten nach vorne entfernen,
    /// danach neue Teilstücke von vorne nach hinten an ihrer Endposition einfügen.
    fn transaction(self, page: PageId, layer: &Layer) -> Vec<Change> {
        let mut changes = Vec::new();
        if self.removed.is_empty() {
            return changes;
        }
        let mut removed = self.removed;
        let removed_at: Vec<(usize, Item)> = self
            .original_ids
            .iter()
            .enumerate()
            .filter_map(|(i, id)| removed.remove(id).map(|item| (i, item)))
            .collect();
        for run in runs(removed_at).into_iter().rev() {
            changes.push(Change::RemoveItems {
                page,
                layer: self.layer,
                at: run.0,
                items: run.1,
            });
        }
        let added: Vec<(usize, Item)> = layer
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| !self.original_set.contains(&it.id()))
            .map(|(i, it)| (i, it.clone()))
            .collect();
        for run in runs(added) {
            changes.push(Change::InsertItems {
                page,
                layer: self.layer,
                at: run.0,
                items: run.1,
            });
        }
        changes
    }
}

fn include_rect(acc: &mut Rect, r: &Rect) {
    if !r.is_empty() {
        acc.include_point(r.min);
        acc.include_point(r.max);
    }
}

/// Fasst aufeinanderfolgende Indizes zu Läufen (Startindex, Elemente) zusammen.
fn runs(items: Vec<(usize, Item)>) -> Vec<(usize, Vec<Item>)> {
    let mut out: Vec<(usize, Vec<Item>)> = Vec::new();
    for (i, item) in items {
        match out.last_mut() {
            Some((start, run)) if *start + run.len() == i => run.push(item),
            _ => out.push((i, vec![item])),
        }
    }
    out
}

/// Eine laufende Radierbewegung auf einer Seite.
#[derive(Debug)]
pub struct EraseStroke {
    page: PageId,
    mode: EraserMode,
    filter: EraserFilter,
    radius: f32,
    last: Point,
    layers: Vec<LayerState>,
}

impl EraseStroke {
    /// Beginnt eine Radierbewegung bei `at`. Radiert noch nichts – dazu [`Self::move_to`] aufrufen.
    #[must_use]
    pub fn begin(page: &Page, at: Point, radius: f32, mode: EraserMode) -> Self {
        Self {
            page: page.id,
            mode,
            filter: EraserFilter::All,
            radius,
            last: at,
            layers: page
                .layers
                .iter()
                .filter(|l| l.visible)
                .map(LayerState::new)
                .collect(),
        }
    }

    /// Nur bestimmte Striche radieren (selektiver Radierer).
    #[must_use]
    pub const fn with_filter(mut self, filter: EraserFilter) -> Self {
        self.filter = filter;
        self
    }

    /// Radius ab der nächsten Bewegung (mitwachsender Radierer).
    pub const fn set_radius(&mut self, radius: f32) {
        self.radius = radius;
    }

    #[must_use]
    pub const fn page(&self) -> PageId {
        self.page
    }

    /// Radiert entlang der Strecke von der letzten Position bis `to`.
    /// Gibt das Rechteck des geänderten Bereichs zurück (`None` = nichts geändert).
    pub fn move_to(&mut self, page: &mut Page, to: Point) -> Option<Rect> {
        let cap = Capsule::new(self.last, to, self.radius);
        self.last = to;
        if page.id != self.page {
            return None;
        }
        let mut dirty = Rect::EMPTY;
        for state in &mut self.layers {
            let Some(layer) = page.layers.iter_mut().find(|l| l.id == state.layer) else {
                continue;
            };
            if let Some(r) = state.erase(layer, cap, self.mode, self.filter) {
                include_rect(&mut dirty, &r);
            }
        }
        (!dirty.is_empty()).then_some(dirty)
    }

    /// Beendet die Bewegung und liefert den einen Undo-Schritt (bereits angewendet).
    #[must_use]
    pub fn finish(self, page: &Page) -> Option<Transaction> {
        if page.id != self.page {
            return None;
        }
        let mut changes = Vec::new();
        for state in self.layers {
            if let Some(layer) = page.layers.iter().find(|l| l.id == state.layer) {
                changes.extend(state.transaction(page.id, layer));
            }
        }
        (!changes.is_empty()).then(|| Transaction::new(changes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Document;
    use crate::edit;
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

    fn doc(n: usize) -> Document {
        let mut doc = Document::new("t");
        doc.pages[0].active_layer_mut().items = (0..n).map(|i| line(i as f32 * 10.0)).collect();
        doc
    }

    fn gesture(
        doc: &mut Document,
        path: &[Point],
        r: f32,
        mode: EraserMode,
    ) -> Option<Transaction> {
        let page = &mut doc.pages[0];
        let mut e = EraseStroke::begin(page, path[0], r, mode);
        for &p in path {
            e.move_to(page, p);
        }
        e.finish(page)
    }

    #[test]
    fn filter_keeps_other_pen_kinds() {
        let mut d = doc(2);
        if let Some(Item::Stroke(s)) = d.pages[0].layers[0].items.get_mut(1) {
            s.style.pen = crate::stroke::PenKind::Highlighter;
        }
        let path = [Point::new(50.0, -5.0), Point::new(50.0, 15.0)];
        let run = |d: &mut Document, f: EraserFilter| {
            let page = &mut d.pages[0];
            let mut e =
                EraseStroke::begin(page, path[0], 2.0, EraserMode::WholeStroke).with_filter(f);
            for &p in &path {
                e.move_to(page, p);
            }
            e.finish(page)
        };
        let mut only_hl = d.clone();
        assert!(run(&mut only_hl, EraserFilter::Highlighter).is_some());
        let left: Vec<bool> = only_hl.pages[0].layers[0]
            .items
            .iter()
            .map(|i| matches!(i, Item::Stroke(s) if s.style.pen == crate::stroke::PenKind::Highlighter))
            .collect();
        assert_eq!(left, [false]);
        let mut only_ink = d.clone();
        assert!(run(&mut only_ink, EraserFilter::Ink).is_some());
        let left: Vec<bool> = only_ink.pages[0].layers[0]
            .items
            .iter()
            .map(|i| matches!(i, Item::Stroke(s) if s.style.pen == crate::stroke::PenKind::Highlighter))
            .collect();
        assert_eq!(left, [true]);
        assert!(run(&mut d, EraserFilter::All).is_some());
        assert!(d.pages[0].layers[0].items.is_empty());
    }

    #[test]
    fn one_gesture_is_one_minimal_undo_step() {
        let mut d = doc(10);
        let before = d.clone();
        // Senkrecht durch alle Linien bei x=50, dann quer zurück durch Linie 3.
        let path = [
            Point::new(50.0, -5.0),
            Point::new(50.0, 40.0),
            Point::new(20.0, 30.0),
        ];
        let tx = gesture(&mut d, &path, 2.0, EraserMode::Partial).expect("Änderung erwartet");
        let after = d.clone();
        // Nur getroffene Striche stehen im Undo-Schritt, unberührte nicht.
        let untouched: HashSet<ItemId> = before.pages[0].layers[0]
            .items
            .iter()
            .map(Item::id)
            .filter(|id| after.pages[0].layers[0].items.iter().any(|i| i.id() == *id))
            .collect();
        assert!(!untouched.is_empty());
        for c in &tx.changes {
            let (Change::InsertItems { items, .. } | Change::RemoveItems { items, .. }) = c else {
                panic!("nur Elementänderungen erwartet");
            };
            assert!(items.iter().all(|i| !untouched.contains(&i.id())));
        }
        let mut h = History::default();
        h.record_applied(tx);
        h.undo(&mut d).unwrap().unwrap();
        assert_eq!(d, before);
        h.redo(&mut d).unwrap().unwrap();
        assert_eq!(d, after);
        h.undo(&mut d).unwrap().unwrap();
        assert_eq!(d, before);
    }

    #[test]
    fn matches_old_disc_eraser_for_short_steps() {
        // Ganzer-Strich-Modus: gleiche Ergebnisse wie der bisherige Weg (Kreise in r/2-Schritten).
        let path: Vec<Point> = (0..60)
            .map(|i| {
                Point::new(
                    5.0 + i as f32 * 1.5,
                    3.0 + (i as f32 * 0.3).sin() * 40.0 + 40.0,
                )
            })
            .collect();
        let mut d = doc(10);
        let mut old = d.pages[0].layers[0].items.clone();
        for w in path.windows(2) {
            if let Some(n) = edit::erase_items_along(&old, w[0], w[1], 3.0, EraserMode::WholeStroke)
            {
                old = n;
            }
        }
        gesture(&mut d, &path, 3.0, EraserMode::WholeStroke);
        assert_eq!(d.pages[0].layers[0].items, old);
    }

    #[test]
    fn partial_leaves_nothing_inside_the_swept_path() {
        let mut d = doc(10);
        let path = [Point::new(10.0, -5.0), Point::new(90.0, 95.0)];
        gesture(&mut d, &path, 3.0, EraserMode::Partial).expect("Änderung");
        for item in &d.pages[0].layers[0].items {
            let Item::Stroke(s) = item else { continue };
            for w in s.points.windows(2) {
                let dist =
                    eraser::segment_segment_distance(w[0].pos(), w[1].pos(), path[0], path[1]);
                // Halbe Strichbreite 1 + Radius 3; Schnittkanten liegen genau darauf.
                assert!(dist >= 4.0 - 1e-3, "{dist}");
            }
        }
    }

    #[test]
    fn untouched_gesture_creates_no_undo_step() {
        let mut d = doc(3);
        let before = d.clone();
        assert!(
            gesture(
                &mut d,
                &[Point::new(200.0, 200.0), Point::new(250.0, 250.0)],
                5.0,
                EraserMode::Partial
            )
            .is_none()
        );
        assert_eq!(d, before);
    }

    #[test]
    fn whole_stroke_undo_restores_order_across_layers() {
        let mut d = doc(6);
        let top = crate::Layer {
            items: vec![line(5.0), line(15.0)],
            ..crate::Layer::default()
        };
        d.pages[0].layers.push(top);
        let before = d.clone();
        let tx = gesture(
            &mut d,
            &[Point::new(30.0, -5.0), Point::new(30.0, 32.0)],
            1.0,
            EraserMode::WholeStroke,
        )
        .expect("Änderung");
        assert_eq!(d.pages[0].layers[0].items.len(), 2);
        assert!(d.pages[0].layers[1].items.is_empty());
        let mut h = History::default();
        h.record_applied(tx);
        h.undo(&mut d).unwrap().unwrap();
        assert_eq!(d, before);
    }
}
