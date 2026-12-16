//! Lasso-Auswahl und Bearbeitung ausgewählter Elemente (verschieben,
//! skalieren, drehen, umfärben, kopieren, einfügen, löschen).
//!
//! Alle Bearbeitungen liefern eine [`Transaction`], damit sie wie jede andere
//! Aktion rückgängig gemacht werden können.

use crate::color::Rgba;
use crate::document::{Item, Page};
pub use crate::geom::Affine;
use crate::geom::{Point, Rect};
use crate::history::{Change, Transaction};
use crate::id::ItemId;
use std::collections::HashSet;

impl Item {
    /// Kopie des Elements, abgebildet mit `t`.
    #[must_use]
    pub fn transformed(&self, t: &Affine) -> Self {
        match self {
            Self::Stroke(s) => {
                let mut s = s.clone();
                for p in &mut s.points {
                    let q = t.apply(p.pos());
                    p.x = q.x;
                    p.y = q.y;
                }
                if let Some(c) = &mut s.curve {
                    for q in c.iter_mut() {
                        *q = t.apply(*q);
                    }
                }
                let k = t.mean_scale();
                if k.is_finite() && k > 0.0 {
                    s.style.width = (s.style.width * k).clamp(0.05, 500.0);
                }
                Self::Stroke(s)
            }
            Self::Image(i) => {
                let mut i = i.clone();
                i.placement = i.placement.then(*t);
                Self::Image(i)
            }
            Self::Text(x) => {
                let mut x = x.clone();
                x.placement = x.placement.then(*t);
                Self::Text(x)
            }
        }
    }

    /// Kopie in neuer Farbe; die Deckkraft (z. B. Textmarker) bleibt erhalten.
    #[must_use]
    pub fn recolored(&self, color: Rgba) -> Self {
        match self {
            Self::Stroke(s) => {
                let mut s = s.clone();
                s.style.color = Rgba {
                    a: s.style.color.a,
                    ..color
                };
                // Füllung einer Form wechselt mit, Deckkraft bleibt.
                if let Some(f) = &mut s.style.fill {
                    f.color = Rgba {
                        a: f.color.a,
                        ..color
                    };
                }
                Self::Stroke(s)
            }
            Self::Image(_) => self.clone(),
            Self::Text(x) => {
                let mut x = x.clone();
                x.color = Rgba {
                    a: x.color.a,
                    ..color
                };
                // Klebeband zeigt nur seine Fläche: die muss mit umgefärbt werden.
                if x.tape
                    && let Some(f) = x.fill
                {
                    x.fill = Some(Rgba { a: f.a, ..color });
                }
                Self::Text(x)
            }
        }
    }

    /// Kopie mit neuer ID (zum Einfügen/Duplizieren).
    #[must_use]
    pub fn with_new_id(&self) -> Self {
        match self {
            Self::Stroke(s) => {
                let mut s = s.clone();
                s.id = ItemId::new();
                Self::Stroke(s)
            }
            Self::Image(i) => {
                let mut i = i.clone();
                i.id = ItemId::new();
                Self::Image(i)
            }
            Self::Text(x) => {
                let mut x = x.clone();
                x.id = ItemId::new();
                Self::Text(x)
            }
        }
    }

    /// Liegt das Element innerhalb des Lassos?
    fn inside_lasso(&self, lasso: &[Point], lasso_bounds: &Rect) -> bool {
        if !self.bounds().intersects(lasso_bounds) {
            return false;
        }
        match self {
            Self::Stroke(s) => {
                // Großteil der Strichlänge im Lasso: kleine Überstände sind erlaubt.
                stroke_inside_share(s, lasso) >= LASSO_MIN_INSIDE
            }
            Self::Image(img) => {
                // 3×3 Stichproben über die Bildfläche.
                grid_inside(lasso, |u, v| img.placement.apply(Point::new(u, v)))
            }
            Self::Text(t) => {
                let (w, h) = (t.width, t.height());
                grid_inside(lasso, |u, v| t.placement.apply(Point::new(u * w, v * h)))
            }
        }
    }
}

/// Anteil der Strichlänge innerhalb des Lassos (0…1).
///
/// Gewichtet nach Länge, nicht nach Punktzahl: Linien aus Vorlagen (Gitter,
/// Achsen eines Koordinatensystems) haben nur zwei Punkte. Lag ein Endpunkt
/// knapp außerhalb, waren das 50 % der Punkte und die ganze Linie fiel aus der
/// Auswahl, obwohl sie fast vollständig umkreist war. Lange Abschnitte werden
/// in Stücke von höchstens [`LASSO_SAMPLE`] Punkt geteilt (Handschrift hat
/// ohnehin kurze Abschnitte, kostet also nicht mehr als vorher).
fn stroke_inside_share(s: &crate::stroke::Stroke, lasso: &[Point]) -> f32 {
    let Some(first) = s.points.first() else {
        return 0.0;
    };
    let mut total = 0.0_f32;
    let mut inside = 0.0_f32;
    for w in s.points.windows(2) {
        let (a, b) = (w[0].pos(), w[1].pos());
        let len = a.distance(b);
        if !len.is_finite() || len <= f32::EPSILON {
            continue;
        }
        let n = (len / LASSO_SAMPLE).ceil().clamp(1.0, 64.0);
        let piece = len / n;
        for k in 0..n as u32 {
            let t = (k as f32 + 0.5) / n;
            if point_in_polygon(a + (b - a) * t, lasso) {
                inside += piece;
            }
            total += piece;
        }
    }
    if total <= f32::EPSILON {
        // Punkt oder Strich ohne Ausdehnung.
        return if point_in_polygon(first.pos(), lasso) {
            1.0
        } else {
            0.0
        };
    }
    inside / total
}

/// Längste Teilstrecke beim Prüfen eines Strichs gegen das Lasso (Punkt).
const LASSO_SAMPLE: f32 = 4.0;

/// 3×3 Stichproben (Koordinaten 0…1 über die Fläche) – genug davon im Lasso?
fn grid_inside(lasso: &[Point], at: impl Fn(f32, f32) -> Point) -> bool {
    let mut inside = 0;
    for gy in 0..3 {
        for gx in 0..3 {
            if point_in_polygon(at(0.1 + 0.4 * gx as f32, 0.1 + 0.4 * gy as f32), lasso) {
                inside += 1;
            }
        }
    }
    inside as f32 >= LASSO_MIN_INSIDE * 9.0
}

/// Anteil eines Elements (Strichlänge bzw. Fläche), der im Lasso liegen muss.
const LASSO_MIN_INSIDE: f32 = 0.6;

/// Gerade-Ungerade-Regel; der Polygonzug wird implizit geschlossen.
#[must_use]
pub fn point_in_polygon(p: Point, poly: &[Point]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) {
            let x = (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x;
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Welche Elemente das Lasso erfasst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LassoFilter {
    #[default]
    All,
    /// Handschrift ohne Textmarker.
    Ink,
    Highlighter,
    Text,
    Images,
}

impl LassoFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Ink,
        Self::Highlighter,
        Self::Text,
        Self::Images,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "Alles",
            Self::Ink => "Schrift",
            Self::Highlighter => "Textmarker",
            Self::Text => "Text",
            Self::Images => "Bilder",
        }
    }

    #[must_use]
    pub fn accepts(self, item: &Item) -> bool {
        let hl = |i: &Item| matches!(i, Item::Stroke(s) if s.style.pen == crate::stroke::PenKind::Highlighter);
        match self {
            Self::All => true,
            Self::Ink => matches!(item, Item::Stroke(_)) && !hl(item),
            Self::Highlighter => hl(item),
            Self::Text => matches!(item, Item::Text(_)),
            Self::Images => matches!(item, Item::Image(_)),
        }
    }
}

/// Wie [`lasso_hits`], aber nur Elemente, die `filter` erfasst.
#[must_use]
pub fn lasso_hits_filtered(page: &Page, lasso: &[Point], filter: LassoFilter) -> Vec<ItemId> {
    let ids: HashSet<ItemId> = lasso_hits(page, lasso).into_iter().collect();
    page.visible_items()
        .filter(|it| ids.contains(&it.id()) && filter.accepts(it))
        .map(Item::id)
        .collect()
}

/// „Platz einfügen“: sichtbare Elemente, die ganz unterhalb von `y` beginnen
/// und die `filter` erfasst.
#[must_use]
pub fn items_below(page: &Page, y: f32, filter: LassoFilter) -> Vec<ItemId> {
    page.visible_items()
        .filter(|it| filter.accepts(it) && it.bounds().min.y >= y)
        .map(Item::id)
        .collect()
}

/// Ecken des Rechtecks zwischen `a` und `b` (als Lasso-Polygon).
#[must_use]
pub fn rect_lasso(a: Point, b: Point) -> Vec<Point> {
    vec![a, Point::new(b.x, a.y), b, Point::new(a.x, b.y)]
}

/// IDs der sichtbaren Elemente innerhalb des Lassos (unten nach oben).
#[must_use]
pub fn lasso_hits(page: &Page, lasso: &[Point]) -> Vec<ItemId> {
    if lasso.len() < 3 {
        return Vec::new();
    }
    let mut bounds = Rect::EMPTY;
    for &p in lasso {
        bounds.include_point(p);
    }
    page.visible_items()
        .filter(|it| it.inside_lasso(lasso, &bounds))
        .map(Item::id)
        .collect()
}

/// Umgebendes Rechteck der ausgewählten Elemente.
#[must_use]
pub fn selection_bounds(page: &Page, ids: &HashSet<ItemId>) -> Rect {
    let mut r = Rect::EMPTY;
    for it in page.visible_items().filter(|it| ids.contains(&it.id())) {
        let b = it.bounds();
        if !b.is_empty() {
            r.include_point(b.min);
            r.include_point(b.max);
        }
    }
    r
}

/// Kopien der ausgewählten Elemente in Zeichenreihenfolge.
#[must_use]
pub fn collect_items(page: &Page, ids: &HashSet<ItemId>) -> Vec<Item> {
    page.visible_items()
        .filter(|it| ids.contains(&it.id()))
        .cloned()
        .collect()
}

/// Ersetzt jedes ausgewählte Element durch `f(element)` (ein Undo-Schritt).
///
/// Geänderte Elemente bekommen eine neue ID: Der Netz-Cache erkennt Änderungen
/// an der ID, und auch Rückgängig stellt so die alte ID (und damit das alte
/// Netz) wieder her. Liefert die Transaktion und die IDs der Auswahl danach.
fn map_items(
    page: &Page,
    ids: &HashSet<ItemId>,
    f: impl Fn(&Item) -> Item,
) -> (Transaction, HashSet<ItemId>) {
    let mut changes = Vec::new();
    let mut after = HashSet::new();
    for layer in &page.layers {
        for (at, item) in layer.items.iter().enumerate() {
            if !ids.contains(&item.id()) {
                continue;
            }
            let new = f(item);
            if new == *item {
                after.insert(item.id());
                continue;
            }
            let new = new.with_new_id();
            after.insert(new.id());
            changes.push(Change::ReplaceItem {
                page: page.id,
                layer: layer.id,
                at,
                old: item.clone(),
                new,
            });
        }
    }
    (Transaction::new(changes), after)
}

/// Verschiebt/skaliert/dreht die Auswahl.
#[must_use]
pub fn transform_items(
    page: &Page,
    ids: &HashSet<ItemId>,
    t: &Affine,
) -> (Transaction, HashSet<ItemId>) {
    if t.is_identity() {
        return (Transaction::default(), ids.clone());
    }
    map_items(page, ids, |it| it.transformed(t))
}

/// Färbt die Auswahl um.
#[must_use]
pub fn recolor_items(
    page: &Page,
    ids: &HashSet<ItemId>,
    color: Rgba,
) -> (Transaction, HashSet<ItemId>) {
    map_items(page, ids, |it| it.recolored(color))
}

/// Ändert die Strichstärke der ausgewählten Striche um `factor` (Text und
/// Bilder bleiben unverändert).
#[must_use]
pub fn scale_stroke_widths(
    page: &Page,
    ids: &HashSet<ItemId>,
    factor: f32,
) -> (Transaction, HashSet<ItemId>) {
    if !factor.is_finite() || factor <= 0.0 {
        return (Transaction::default(), ids.clone());
    }
    map_items(page, ids, |it| match it {
        Item::Stroke(s) => {
            let mut s = s.clone();
            s.style.width = (s.style.width * factor).clamp(0.05, 500.0);
            Item::Stroke(s)
        }
        _ => it.clone(),
    })
}

/// Holt die Auswahl nach vorn (`to_front`, ans Ende der Ebene, wird zuletzt
/// gezeichnet) oder nach hinten (an den Anfang). Die Reihenfolge innerhalb der
/// Auswahl bleibt erhalten; IDs bleiben gleich. Ein Undo-Schritt.
#[must_use]
pub fn reorder_items(page: &Page, ids: &HashSet<ItemId>, to_front: bool) -> Transaction {
    let mut changes = Vec::new();
    for layer in &page.layers {
        let (picked, rest): (Vec<Item>, Vec<Item>) = layer
            .items
            .iter()
            .cloned()
            .partition(|it| ids.contains(&it.id()));
        if picked.is_empty() {
            continue;
        }
        let new: Vec<Item> = if to_front {
            rest.into_iter().chain(picked).collect()
        } else {
            picked.into_iter().chain(rest).collect()
        };
        if new == layer.items {
            continue;
        }
        changes.extend(
            crate::edit::replace_layer(page.id, layer.id, layer.items.clone(), new).changes,
        );
    }
    Transaction::new(changes)
}

/// Oberstes sichtbares Element unter `pt` (Striche mit Toleranz `tol`, Text
/// und Bilder über ihr Rechteck), so wie es auf dem Bildschirm oben liegt.
#[must_use]
pub fn item_at(page: &Page, pt: Point, tol: f32) -> Option<ItemId> {
    // In Bildschirm-Reihenfolge: ein Strich über einem (später eingefügten) Bild
    // liegt sichtbar oben und wird auch zuerst getroffen.
    page.items_top_down().find_map(|item| {
        let hit = match item {
            Item::Stroke(s) => crate::eraser::touches(s, pt, tol),
            Item::Text(_) | Item::Image(_) => item.bounds().contains(pt),
        };
        hit.then(|| item.id())
    })
}

/// Fügt Kopien von `items` (neue IDs, um `offset` verschoben) oben auf der Seite
/// ein. Liefert die Transaktion und die IDs der eingefügten Elemente.
#[must_use]
pub fn paste_items(
    page: &Page,
    items: &[Item],
    offset: Point,
) -> Option<(Transaction, Vec<ItemId>)> {
    let layer = page.layers.last()?;
    if items.is_empty() {
        return None;
    }
    let t = Affine::translate(offset);
    // Kopien bilden eigene Gruppen (sonst würde das Original mit ausgewählt).
    let mut groups: std::collections::HashMap<ItemId, ItemId> = std::collections::HashMap::new();
    let new: Vec<Item> = items
        .iter()
        .map(|it| {
            let mut n = it.transformed(&t).with_new_id();
            if let Some(g) = n.extra().group() {
                let fresh = *groups.entry(g).or_default();
                n.extra_mut().set_group(Some(fresh));
            }
            n
        })
        .collect();
    let ids = new.iter().map(Item::id).collect();
    let tx = Transaction::new(vec![Change::InsertItems {
        page: page.id,
        layer: layer.id,
        at: layer.items.len(),
        items: new,
    }]);
    Some((tx, ids))
}

/// Erweitert eine Auswahl um alle Elemente derselben Gruppen.
#[must_use]
pub fn expand_to_groups(page: &Page, ids: &HashSet<ItemId>) -> HashSet<ItemId> {
    let groups: HashSet<ItemId> = page
        .layers
        .iter()
        .flat_map(|l| &l.items)
        .filter(|it| ids.contains(&it.id()))
        .filter_map(|it| it.extra().group())
        .collect();
    if groups.is_empty() {
        return ids.clone();
    }
    let mut out = ids.clone();
    for it in page.layers.iter().flat_map(|l| &l.items) {
        if it.extra().group().is_some_and(|g| groups.contains(&g)) {
            out.insert(it.id());
        }
    }
    out
}

/// Gehört irgendein Element der Auswahl zu einer Gruppe?
#[must_use]
pub fn has_group(page: &Page, ids: &HashSet<ItemId>) -> bool {
    page.layers
        .iter()
        .flat_map(|l| &l.items)
        .any(|it| ids.contains(&it.id()) && it.extra().group().is_some())
}

/// Fasst die Auswahl zu einer neuen Gruppe zusammen (ab zwei Elementen). Ein Undo-Schritt.
#[must_use]
pub fn group_items(page: &Page, ids: &HashSet<ItemId>) -> (Transaction, HashSet<ItemId>) {
    if ids.len() < 2 {
        return (Transaction::default(), ids.clone());
    }
    let g = ItemId::new();
    map_items(page, ids, |it| {
        let mut n = it.clone();
        n.extra_mut().set_group(Some(g));
        n
    })
}

/// Löst alle Gruppen der Auswahl auf. Ein Undo-Schritt.
#[must_use]
pub fn ungroup_items(page: &Page, ids: &HashSet<ItemId>) -> (Transaction, HashSet<ItemId>) {
    map_items(page, ids, |it| {
        let mut n = it.clone();
        n.extra_mut().set_group(None);
        n
    })
}

/// Setzt die Deckkraft (0–255) von Strichen und Text der Auswahl. Bilder bleiben.
#[must_use]
pub fn set_opacity(
    page: &Page,
    ids: &HashSet<ItemId>,
    alpha: u8,
) -> (Transaction, HashSet<ItemId>) {
    map_items(page, ids, |it| match it {
        Item::Stroke(s) => {
            let mut s = s.clone();
            s.style.color.a = alpha;
            Item::Stroke(s)
        }
        Item::Text(t) => {
            let mut t = t.clone();
            t.color.a = alpha;
            Item::Text(t)
        }
        Item::Image(_) => it.clone(),
    })
}

/// Setzt (oder entfernt mit `None`) den Link aller Elemente der Auswahl.
#[must_use]
pub fn set_link(
    page: &Page,
    ids: &HashSet<ItemId>,
    link: Option<&str>,
) -> (Transaction, HashSet<ItemId>) {
    let link = link.map(str::trim).filter(|l| !l.is_empty());
    map_items(page, ids, |it| {
        let mut n = it.clone();
        n.extra_mut().set_link(link.map(str::to_owned));
        n
    })
}

/// Erster Link in der Auswahl (in Zeichenreihenfolge).
#[must_use]
pub fn link_of(page: &Page, ids: &HashSet<ItemId>) -> Option<String> {
    page.layers
        .iter()
        .flat_map(|l| &l.items)
        .filter(|it| ids.contains(&it.id()))
        .find_map(|it| it.extra().link().map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;
    use crate::history::History;
    use crate::stroke::{Stroke, StrokePoint, StrokeStyle};

    fn stroke(pts: &[(f32, f32)]) -> Item {
        let mut s = Stroke::new(StrokeStyle::default());
        for &(x, y) in pts {
            s.points.push(StrokePoint {
                x,
                y,
                pressure: 0.5,
                tilt_x: 0,
                tilt_y: 0,
                t_ms: 0,
            });
        }
        Item::Stroke(s)
    }

    fn doc_with(items: Vec<Item>) -> Document {
        let mut doc = Document::default();
        if doc.pages.is_empty() {
            doc.pages.push(Page::default().into());
        }
        doc.pages[0].active_layer_mut().items = items;
        doc
    }

    fn square(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<Point> {
        vec![
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ]
    }

    #[test]
    fn z_order_front_and_back_is_undoable() {
        let a = stroke(&[(0.0, 0.0), (10.0, 0.0)]);
        let b = stroke(&[(0.0, 5.0), (10.0, 5.0)]);
        let c = stroke(&[(0.0, 9.0), (10.0, 9.0)]);
        let (ia, ib, ic) = (a.id(), b.id(), c.id());
        let mut doc = doc_with(vec![a, b, c]);
        let mut history = History::default();
        let order = |doc: &Document| -> Vec<ItemId> {
            doc.pages[0].visible_items().map(Item::id).collect()
        };
        let sel: HashSet<ItemId> = [ia].into_iter().collect();
        let tx = reorder_items(&doc.pages[0], &sel, true);
        assert!(history.execute(&mut doc, tx).is_ok());
        assert_eq!(order(&doc), vec![ib, ic, ia]);
        let sel: HashSet<ItemId> = [ic, ia].into_iter().collect();
        let tx = reorder_items(&doc.pages[0], &sel, false);
        assert!(history.execute(&mut doc, tx).is_ok());
        assert_eq!(order(&doc), vec![ic, ia, ib]);
        // Schon ganz hinten: keine Änderung, kein Undo-Schritt.
        assert!(reorder_items(&doc.pages[0], &sel, false).changes.is_empty());
        assert!(history.undo(&mut doc).is_some_and(|r| r.is_ok()));
        assert_eq!(order(&doc), vec![ib, ic, ia]);
        assert!(history.undo(&mut doc).is_some_and(|r| r.is_ok()));
        assert_eq!(order(&doc), vec![ia, ib, ic]);
    }

    #[test]
    fn stroke_width_scaling_and_item_hit() {
        let a = stroke(&[(0.0, 0.0), (100.0, 0.0)]);
        let ia = a.id();
        let w0 = match &a {
            Item::Stroke(s) => s.style.width,
            _ => unreachable!(),
        };
        let mut doc = doc_with(vec![a]);
        let sel: HashSet<ItemId> = [ia].into_iter().collect();
        let (tx, after) = scale_stroke_widths(&doc.pages[0], &sel, 2.0);
        let mut history = History::default();
        assert!(history.execute(&mut doc, tx).is_ok());
        assert_eq!(after.len(), 1);
        let w1 = match doc.pages[0].visible_items().next() {
            Some(Item::Stroke(s)) => s.style.width,
            _ => unreachable!(),
        };
        assert!((w1 - 2.0 * w0).abs() < 1e-5);
        let id = doc.pages[0].visible_items().next().map(Item::id);
        assert_eq!(item_at(&doc.pages[0], Point::new(50.0, 1.0), 3.0), id);
        assert_eq!(item_at(&doc.pages[0], Point::new(50.0, 30.0), 3.0), None);
    }

    #[test]
    fn affine_compose_and_rotate() {
        let c = Point::new(10.0, 10.0);
        let r = Affine::rotate_about(c, std::f32::consts::FRAC_PI_2);
        let p = r.apply(Point::new(20.0, 10.0));
        assert!(
            (p.x - 10.0).abs() < 1e-4 && (p.y - 20.0).abs() < 1e-4,
            "{p:?}"
        );
        let t = Affine::translate(Point::new(5.0, 0.0)).then(Affine::scale_about(c, 2.0, 2.0));
        let q = t.apply(Point::new(10.0, 10.0));
        assert!(
            (q.x - 20.0).abs() < 1e-4 && (q.y - 10.0).abs() < 1e-4,
            "{q:?}"
        );
        assert!((Affine::scale_about(c, 2.0, 2.0).mean_scale() - 2.0).abs() < 1e-5);
    }

    #[test]
    fn lasso_selects_mostly_enclosed_strokes() {
        let inside = stroke(&[(20.0, 20.0), (40.0, 30.0), (50.0, 40.0)]);
        // 40 % der Länge im Lasso (bis x = 100), 70 % im großzügigen (bis 130).
        let poking_out = stroke(&[
            (60.0, 30.0),
            (110.0, 30.0),
            (120.0, 30.0),
            (125.0, 30.0),
            (160.0, 30.0),
        ]);
        let outside = stroke(&[(200.0, 200.0), (220.0, 210.0)]);
        let ids: Vec<_> = [&inside, &poking_out, &outside]
            .iter()
            .map(|i| i.id())
            .collect();
        let doc = doc_with(vec![inside, poking_out, outside]);
        let hits = lasso_hits(&doc.pages[0], &square(0.0, 0.0, 100.0, 100.0));
        assert_eq!(hits, vec![ids[0]]);
        // Großzügiges Lasso nimmt auch den überstehenden Strich mit.
        let hits = lasso_hits(&doc.pages[0], &square(0.0, 0.0, 130.0, 100.0));
        assert_eq!(hits, vec![ids[0], ids[1]]);
    }

    #[test]
    fn rectangle_lasso_and_filter() {
        let ink = stroke(&[(20.0, 20.0), (40.0, 30.0)]);
        let mut hl = stroke(&[(30.0, 40.0), (60.0, 40.0)]);
        if let Item::Stroke(s) = &mut hl {
            s.style.pen = crate::stroke::PenKind::Highlighter;
        }
        let (id_ink, id_hl) = (ink.id(), hl.id());
        let doc = doc_with(vec![ink, hl]);
        let page = &doc.pages[0];
        let rect = rect_lasso(Point::new(10.0, 10.0), Point::new(80.0, 60.0));
        assert_eq!(rect.len(), 4);
        assert_eq!(
            lasso_hits_filtered(page, &rect, LassoFilter::All),
            vec![id_ink, id_hl]
        );
        assert_eq!(
            lasso_hits_filtered(page, &rect, LassoFilter::Ink),
            vec![id_ink]
        );
        assert_eq!(
            lasso_hits_filtered(page, &rect, LassoFilter::Highlighter),
            vec![id_hl]
        );
        assert!(lasso_hits_filtered(page, &rect, LassoFilter::Text).is_empty());
        // Rechteck von unten rechts nach oben links aufgezogen geht genauso.
        let back = rect_lasso(Point::new(80.0, 60.0), Point::new(10.0, 10.0));
        assert_eq!(lasso_hits(page, &back).len(), 2);
    }

    #[test]
    fn transform_recolor_and_undo() {
        let a = stroke(&[(0.0, 0.0), (10.0, 0.0)]);
        let b = stroke(&[(50.0, 50.0), (60.0, 50.0)]);
        let ida = a.id();
        let mut doc = doc_with(vec![a, b.clone()]);
        let before = doc.clone();
        let ids: HashSet<_> = [ida].into_iter().collect();
        let mut history = History::default();

        let t = Affine::translate(Point::new(5.0, 7.0)).then(Affine::scale_about(
            Point::new(5.0, 7.0),
            2.0,
            2.0,
        ));
        let (tx, ids) = transform_items(&doc.pages[0], &ids, &t);
        assert_eq!(tx.changes.len(), 1);
        assert!(!ids.contains(&ida), "neue ID nach Änderung");
        assert!(history.execute(&mut doc, tx).is_ok());
        let Item::Stroke(s) = &doc.pages[0].layers[0].items[0] else {
            panic!("Strich erwartet")
        };
        assert_eq!((s.points[1].x, s.points[1].y), (25.0, 7.0));
        assert!((s.style.width - StrokeStyle::default().width * 2.0).abs() < 1e-4);
        assert_eq!(
            doc.pages[0].layers[0].items[1], b,
            "nicht ausgewählt bleibt gleich"
        );

        let red = Rgba::rgb(200, 0, 0);
        let (tx, _) = recolor_items(&doc.pages[0], &ids, red);
        assert!(history.execute(&mut doc, tx).is_ok());
        let Item::Stroke(s) = &doc.pages[0].layers[0].items[0] else {
            panic!("Strich erwartet")
        };
        assert_eq!((s.style.color.r, s.style.color.g), (200, 0));

        assert!(matches!(history.undo(&mut doc), Some(Ok(_))));
        assert!(matches!(history.undo(&mut doc), Some(Ok(_))));
        assert_eq!(doc, before);
    }

    #[test]
    fn paste_creates_new_ids_on_top() {
        let a = stroke(&[(0.0, 0.0), (10.0, 0.0)]);
        let mut doc = doc_with(vec![a.clone()]);
        let ids: HashSet<_> = [a.id()].into_iter().collect();
        let copied = collect_items(&doc.pages[0], &ids);
        let Some((tx, new_ids)) = paste_items(&doc.pages[0], &copied, Point::new(20.0, 20.0))
        else {
            panic!("einfügen");
        };
        let mut history = History::default();
        assert!(history.execute(&mut doc, tx).is_ok());
        let items = &doc.pages[0].layers[0].items;
        assert_eq!(items.len(), 2);
        assert_ne!(new_ids[0], a.id());
        assert_eq!(items[1].id(), new_ids[0]);
        assert_eq!(items[1].bounds().min.x, a.bounds().min.x + 20.0);
    }

    #[test]
    fn lasso_ignores_hidden_layers() {
        let a = stroke(&[(10.0, 10.0), (20.0, 20.0)]);
        let mut doc = doc_with(vec![a]);
        doc.pages[0].layers[0].visible = false;
        assert!(lasso_hits(&doc.pages[0], &square(0.0, 0.0, 50.0, 50.0)).is_empty());
    }

    #[test]
    fn text_is_selected_moved_scaled_and_recolored() {
        use crate::document::TextItem;
        let t = TextItem::new(
            "Hallo Welt".into(),
            vec!["Hallo Welt".into()],
            20.0,
            Rgba::BLACK,
            100.0,
            Point::new(50.0, 50.0),
        );
        let id = t.id;
        let mut doc = doc_with(vec![Item::Text(t)]);
        let hits = lasso_hits(&doc.pages[0], &square(40.0, 40.0, 160.0, 90.0));
        assert_eq!(hits, vec![id]);
        let ids: HashSet<_> = hits.into_iter().collect();
        let t2 = Affine::scale_about(Point::new(50.0, 50.0), 2.0, 2.0);
        let (tx, ids) = transform_items(&doc.pages[0], &ids, &t2);
        let mut history = History::default();
        assert!(history.execute(&mut doc, tx).is_ok());
        let (tx, _) = recolor_items(&doc.pages[0], &ids, Rgba::rgb(0, 0, 200));
        assert!(history.execute(&mut doc, tx).is_ok());
        let Item::Text(t) = &doc.pages[0].layers[0].items[0] else {
            panic!("Text erwartet")
        };
        let b = t.bounds();
        assert!((b.max.x - 250.0).abs() < 1e-3, "{b:?}");
        assert!((b.max.y - (50.0 + 2.0 * 26.0)).abs() < 1e-3, "{b:?}");
        assert_eq!(t.color.b, 200);
        assert!(t.contains(Point::new(200.0, 90.0)));
        assert!(!t.contains(Point::new(260.0, 90.0)));
    }

    #[test]
    fn items_below_takes_only_items_starting_below_line() {
        let doc = doc_with(vec![
            stroke(&[(10.0, 10.0), (40.0, 15.0)]),
            stroke(&[(10.0, 100.0), (40.0, 105.0)]),
        ]);
        let page = &doc.pages[0];
        let ids = items_below(page, 50.0, LassoFilter::All);
        assert_eq!(ids.len(), 1);
        assert_eq!(Some(ids[0]), page.visible_items().nth(1).map(Item::id));
        assert!(items_below(page, 50.0, LassoFilter::Text).is_empty());
    }

    /// Achteck um `r` (Rand `pad`), Ecken um `cut` abgeschnitten – wie ein
    /// von Hand gezogenes Lasso, das die Ecken nicht ganz erwischt.
    fn octagon(r: Rect, pad: f32, cut: f32) -> Vec<Point> {
        let (x0, y0, x1, y1) = (r.min.x - pad, r.min.y - pad, r.max.x + pad, r.max.y + pad);
        vec![
            Point::new(x0 + cut, y0),
            Point::new(x1 - cut, y0),
            Point::new(x1, y0 + cut),
            Point::new(x1, y1 - cut),
            Point::new(x1 - cut, y1),
            Point::new(x0 + cut, y1),
            Point::new(x0, y1 - cut),
            Point::new(x0, y0 + cut),
        ]
    }

    fn bounds_of(items: &[Item]) -> Rect {
        let mut r = Rect::EMPTY;
        for it in items {
            r.include_point(it.bounds().min);
            r.include_point(it.bounds().max);
        }
        r
    }

    #[test]
    fn lasso_takes_whole_coordinate_system_with_labels() {
        use crate::templates::{CoordSystem, Template};
        let items = Template::Coord(CoordSystem::default()).build();
        let texts = items.iter().filter(|i| matches!(i, Item::Text(_))).count();
        assert!(texts > 10, "Beschriftung fehlt");
        let lasso = octagon(bounds_of(&items), 4.0, 35.0);
        // Das Lasso schneidet Endpunkte von Gitterlinien ab (Linien aus zwei
        // Punkten): genau der Fall, in dem früher ein Teil fehlte.
        let clipped = items
            .iter()
            .filter(|i| match i {
                Item::Stroke(s) => s.points.iter().any(|p| !point_in_polygon(p.pos(), &lasso)),
                _ => false,
            })
            .count();
        assert!(clipped > 0);
        let all: Vec<ItemId> = items.iter().map(Item::id).collect();
        let doc = doc_with(items);
        assert_eq!(lasso_hits(&doc.pages[0], &lasso), all);
        // Auch als Rechteck-Lasso knapp am Gitter (unten/rechts 2 pt zu eng).
        let b = bounds_of(&doc.pages[0].visible_items().cloned().collect::<Vec<_>>());
        let tight = rect_lasso(
            Point::new(b.min.x - 1.0, b.min.y - 1.0),
            Point::new(b.max.x - 2.0, b.max.y - 2.0),
        );
        let hits = lasso_hits(&doc.pages[0], &tight);
        assert!(
            hits.len() + 2 >= all.len(),
            "{} von {} erfasst",
            hits.len(),
            all.len()
        );
    }

    #[test]
    fn lasso_takes_mixed_item_types() {
        use crate::document::{ImageItem, TextItem};
        let ink = stroke(&[(20.0, 20.0), (60.0, 25.0), (80.0, 60.0)]);
        let mut hl = stroke(&[(10.0, 90.0), (150.0, 90.0)]);
        if let Item::Stroke(s) = &mut hl {
            s.style.pen = crate::stroke::PenKind::Highlighter;
        }
        let dot = stroke(&[(100.0, 100.0)]);
        let text = Item::Text(TextItem::new(
            "Hallo\nWelt".into(),
            vec!["Hallo".into(), "Welt".into()],
            12.0,
            Rgba::rgb(0, 0, 0),
            60.0,
            Point::new(30.0, 110.0),
        ));
        let note = Item::Text(TextItem::sticky_note(
            "Notiz".into(),
            12.0,
            50.0,
            Rgba::rgb(0xFF, 0xF1, 0x76),
            Point::new(110.0, 20.0),
        ));
        let img = Item::Image(ImageItem::new(
            crate::asset::AssetId::of(b"bild"),
            [40, 20],
            Point::new(60.0, 160.0),
            80.0,
        ));
        let items = vec![ink, hl, dot, text, note, img];
        let all: Vec<ItemId> = items.iter().map(Item::id).collect();
        let lasso = octagon(bounds_of(&items), 3.0, 6.0);
        let doc = doc_with(items);
        let page = &doc.pages[0];
        assert_eq!(lasso_hits(page, &lasso), all);
        let ids: HashSet<ItemId> = all.iter().copied().collect();
        let got: Vec<ItemId> = collect_items(page, &ids).iter().map(Item::id).collect();
        assert_eq!(got, all, "alle Typen in Zeichenreihenfolge");
        let b = selection_bounds(page, &ids);
        for it in page.visible_items() {
            assert!(b.contains(it.bounds().min) && b.contains(it.bounds().max));
        }
    }

    #[test]
    fn lasso_over_several_templates_takes_each_completely() {
        // Gruppen gibt es im Datenmodell nicht: Vorlagen bestehen aus einzelnen
        // Strichen und Textfeldern. Ein Lasso um mehrere muss alle Teile erfassen.
        use crate::templates::{CoordSystem, Table, Template};
        let coord = Template::Coord(CoordSystem::default()).build();
        let shift = Affine::translate(Point::new(0.0, 360.0));
        let table: Vec<Item> = Template::Table(Table::default())
            .build()
            .iter()
            .map(|i| i.transformed(&shift))
            .collect();
        let across = stroke(&[(-10.0, 200.0), (150.0, 330.0), (300.0, 420.0)]);
        let mut items = coord;
        items.extend(table);
        items.push(across);
        let all: Vec<ItemId> = items.iter().map(Item::id).collect();
        let lasso = octagon(bounds_of(&items), 4.0, 25.0);
        let doc = doc_with(items);
        assert_eq!(lasso_hits(&doc.pages[0], &lasso), all);
    }

    #[test]
    fn grouping_is_undoable_and_selects_together() {
        let a = stroke(&[(0.0, 0.0), (10.0, 0.0)]);
        let b = stroke(&[(50.0, 50.0), (60.0, 50.0)]);
        let c = stroke(&[(90.0, 90.0), (95.0, 90.0)]);
        let (ida, idb, idc) = (a.id(), b.id(), c.id());
        let mut doc = doc_with(vec![a, b, c]);
        let mut h = History::default();
        let ids: HashSet<ItemId> = [ida, idb].into_iter().collect();
        assert!(!has_group(&doc.pages[0], &ids));
        let (tx, grouped) = group_items(&doc.pages[0], &ids);
        h.execute(&mut doc, tx).unwrap();
        let page = &doc.pages[0];
        assert!(has_group(page, &grouped));
        // Ein Element anwählen wählt die ganze Gruppe, nicht mehr.
        let one: HashSet<ItemId> = [*grouped.iter().next().unwrap()].into_iter().collect();
        assert_eq!(expand_to_groups(page, &one), grouped);
        let other: HashSet<ItemId> = [idc].into_iter().collect();
        assert_eq!(expand_to_groups(page, &other), other);
        // Gruppe bleibt beim Verschieben (neue IDs) erhalten.
        let (tx, moved) = transform_items(page, &grouped, &Affine::translate(Point::new(5.0, 0.0)));
        h.execute(&mut doc, tx).unwrap();
        let first: HashSet<ItemId> = [*moved.iter().next().unwrap()].into_iter().collect();
        assert_eq!(expand_to_groups(&doc.pages[0], &first), moved);
        // Kopien bekommen eine eigene Gruppe.
        let copies = collect_items(&doc.pages[0], &moved);
        let (tx, pasted) = paste_items(&doc.pages[0], &copies, Point::new(0.0, 100.0)).unwrap();
        h.execute(&mut doc, tx).unwrap();
        let p1: HashSet<ItemId> = [pasted[0]].into_iter().collect();
        assert_eq!(expand_to_groups(&doc.pages[0], &p1).len(), 2);
        assert!(expand_to_groups(&doc.pages[0], &p1).is_disjoint(&moved));
        h.undo(&mut doc).unwrap().unwrap();
        h.undo(&mut doc).unwrap().unwrap();
        // Aufheben (und rückgängig machen).
        let (tx, plain) = ungroup_items(&doc.pages[0], &grouped);
        h.execute(&mut doc, tx).unwrap();
        assert!(!has_group(&doc.pages[0], &plain));
        h.undo(&mut doc).unwrap().unwrap();
        assert!(has_group(&doc.pages[0], &grouped));
        h.undo(&mut doc).unwrap().unwrap();
        assert!(!has_group(&doc.pages[0], &[ida, idb].into_iter().collect()));
        // Einzelnes Element: keine Gruppe.
        let (tx, _) = group_items(&doc.pages[0], &other);
        assert!(tx.changes.is_empty());
    }

    #[test]
    fn opacity_and_link_change_selection_only() {
        let a = stroke(&[(0.0, 0.0), (10.0, 0.0)]);
        let b = stroke(&[(50.0, 50.0), (60.0, 50.0)]);
        let (ida, idb) = (a.id(), b.id());
        let mut doc = doc_with(vec![a, b]);
        let mut h = History::default();
        let ids: HashSet<ItemId> = [ida].into_iter().collect();
        let (tx, new) = set_opacity(&doc.pages[0], &ids, 128);
        h.execute(&mut doc, tx).unwrap();
        let alphas: Vec<u8> = doc.pages[0]
            .visible_items()
            .filter_map(|it| it.as_stroke().map(|s| s.style.color.a))
            .collect();
        assert_eq!(alphas, vec![128, 255]);
        let (tx, linked) = set_link(&doc.pages[0], &new, Some(" https://example.org "));
        h.execute(&mut doc, tx).unwrap();
        assert_eq!(
            link_of(&doc.pages[0], &linked).as_deref(),
            Some("https://example.org")
        );
        assert_eq!(link_of(&doc.pages[0], &[idb].into_iter().collect()), None);
        let (tx, cleared) = set_link(&doc.pages[0], &linked, Some("  "));
        h.execute(&mut doc, tx).unwrap();
        assert_eq!(link_of(&doc.pages[0], &cleared), None);
        for _ in 0..3 {
            h.undo(&mut doc).unwrap().unwrap();
        }
        assert!(
            doc.pages[0]
                .visible_items()
                .all(|it| it.as_stroke().is_some_and(|s| s.style.color.a == 255))
        );
    }

    #[test]
    fn tap_hits_what_lies_on_top_on_screen() {
        // Bild nach dem Strich eingefügt: in der Liste weiter oben, auf dem
        // Bildschirm aber unter der Handschrift. Früher traf das Antippen des
        // Strichs das Bild.
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(0.0, 50.0, 0.5), 0.0);
        s.push(StrokePoint::new(100.0, 50.0, 0.5), 0.0);
        let stroke = Item::Stroke(s);
        let img = Item::Image(crate::document::ImageItem::new(
            crate::asset::AssetId::of(b"x"),
            [100, 100],
            Point::new(50.0, 50.0),
            100.0,
        ));
        let text = Item::Text(crate::document::TextItem::new(
            "a".into(),
            vec!["a".into()],
            12.0,
            Rgba::rgb(0, 0, 0),
            40.0,
            Point::new(80.0, 45.0),
        ));
        let (sid, iid, tid) = (stroke.id(), img.id(), text.id());
        let doc = doc_with(vec![text, stroke, img]);
        let page = &doc.pages[0];
        assert_eq!(item_at(page, Point::new(30.0, 50.0), 3.0), Some(sid));
        assert_eq!(item_at(page, Point::new(30.0, 80.0), 3.0), Some(iid));
        // Text liegt über allem.
        assert_eq!(item_at(page, Point::new(90.0, 50.0), 3.0), Some(tid));
    }

    #[test]
    fn recoloring_tape_changes_its_visible_fill() {
        let tape = crate::document::TextItem::tape_over(
            Rect::new(Point::ZERO, Point::new(50.0, 10.0)),
            Rgba::rgb(0x40, 0x80, 0xC0),
        );
        let red = Rgba::rgb(200, 0, 0);
        let Item::Text(t) = Item::Text(tape).recolored(red) else {
            unreachable!()
        };
        assert_eq!(t.fill.map(|f| (f.r, f.g, f.b)), Some((200, 0, 0)));
    }
}
