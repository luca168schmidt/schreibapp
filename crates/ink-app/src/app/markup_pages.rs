//! Markup-Bibliothek auf mehreren Seiten: Sticker (die gespeicherten
//! Auswahlen) oder die aktuelle Auswahl an derselben Stelle auf mehrere
//! Seiten gleichzeitig einfügen – ein Undo-Schritt für alle Seiten.
//!
//! Die Seiten werden in der Sticker-Ablage eingegeben („1-3, 5“ oder „alle“);
//! ist das Feld leer, verhält sich die Ablage wie bisher.

use super::SchreibApp;
use crate::settings::Tool;
use ink_core::history::{Change, Transaction};
use ink_core::selection;
use ink_core::{Document, Item, ItemId, Point, Rect};

#[derive(Debug, Default)]
pub(crate) struct MarkupPages {
    /// Seitenbereich (1-basiert) wie beim PDF-Export; leer = nur aktuelle Seite.
    pub(crate) range: String,
}

/// Seiten aus der Eingabe (0-basiert). `Ok(None)`: Feld leer.
pub(crate) fn parse_targets(text: &str, pages: usize) -> Result<Option<Vec<usize>>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if t.eq_ignore_ascii_case("alle") {
        return Ok(Some((0..pages).collect()));
    }
    let v = crate::toolbar::parse_page_range(t, pages)?;
    if v.is_empty() {
        return Err("Keine Seite angegeben".to_owned());
    }
    Ok(Some(v))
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

/// Eingefügte Elemente einer Seite: (Seite, neue IDs).
pub(crate) type Placed = (usize, Vec<ItemId>);

/// Kopien von `items` mit der Mitte bei `center` (Seitenpunkte) auf jede Seite
/// in `targets`, je Seite innerhalb des Seitenrands gehalten. Liefert eine
/// Transaktion und je Seite die neuen IDs.
pub(crate) fn place_on_pages(
    doc: &Document,
    items: &[Item],
    targets: &[usize],
    center: Point,
) -> Option<(Transaction, Vec<Placed>)> {
    let b = bounds_of(items);
    if items.is_empty() || b.is_empty() {
        return None;
    }
    let mid = (b.min + b.max) * 0.5;
    let half = Point::new(b.width() * 0.5, b.height() * 0.5);
    let mut changes: Vec<Change> = Vec::new();
    let mut placed = Vec::new();
    for &i in targets {
        let Some(page) = doc.pages.get(i) else {
            continue;
        };
        let (w, h) = page.size.dimensions();
        let target = Point::new(
            center
                .x
                .clamp(half.x.min(w * 0.5), (w - half.x).max(w * 0.5)),
            center
                .y
                .clamp(half.y.min(h * 0.5), (h - half.y).max(h * 0.5)),
        );
        if let Some((tx, ids)) = selection::paste_items(page, items, target - mid) {
            changes.extend(tx.changes);
            placed.push((i, ids));
        }
    }
    (!changes.is_empty()).then(|| (Transaction::new(changes), placed))
}

impl SchreibApp {
    /// Zeile in der Sticker-Ablage: Seitenbereich und „Auswahl dorthin kopieren“.
    pub(crate) fn markup_pages_ui(&mut self, ui: &mut egui::Ui) {
        let n = self.tab.doc.pages.len();
        ui.horizontal(|ui| {
            ui.label("Auf Seiten");
            let parsed = parse_targets(&self.markup_pages.range, n);
            let tip = match &parsed {
                Err(e) => e.clone(),
                Ok(_) => "Sticker antippen fügt ihn auf all diesen Seiten an derselben Stelle ein"
                    .to_owned(),
            };
            ui.add(
                egui::TextEdit::singleline(&mut self.markup_pages.range)
                    .id_salt("markup-seiten")
                    .hint_text("z. B. 1-3, 5 oder alle")
                    .desired_width(130.0),
            )
            .on_hover_text(tip);
            let ok = matches!(parsed, Ok(Some(_)));
            if self.selection_count() > 0
                && ui
                    .add_enabled(ok, egui::Button::new("Auswahl dorthin"))
                    .on_hover_text("Ausgewähltes an derselben Stelle auf diese Seiten kopieren")
                    .clicked()
            {
                self.copy_selection_to_pages();
            }
        });
    }

    /// Seitenbereich der Ablage (`None`: leer oder ungültig → nur aktuelle Seite).
    fn markup_targets(&mut self) -> Option<Vec<usize>> {
        match parse_targets(&self.markup_pages.range, self.tab.doc.pages.len()) {
            Ok(t) => t,
            Err(e) => {
                self.set_status(format!("Seiten: {e}"), true);
                None
            }
        }
    }

    /// Sticker `index` einfügen: mit Seitenbereich auf allen diesen Seiten
    /// (Mitte der Ansicht der aktuellen Seite), sonst wie bisher.
    pub(crate) fn insert_sticker_on_pages(&mut self, index: usize) {
        let targets = if self.markup_pages.range.trim().is_empty() {
            None
        } else {
            match self.markup_targets() {
                Some(t) => Some(t),
                None => return,
            }
        };
        let Some(targets) = targets else {
            self.insert_sticker(index);
            return;
        };
        let Some(s) = self
            .stickers
            .list
            .as_ref()
            .and_then(|l| l.get(index))
            .cloned()
        else {
            return;
        };
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        for a in s.assets {
            self.tab.doc.add_asset(a);
        }
        let cur = self
            .tab
            .current_page
            .min(self.tab.doc.pages.len().saturating_sub(1));
        let slots = crate::canvas::layout_pages(&self.tab.doc);
        let canvas = self.last_canvas;
        let center = match slots.get(cur) {
            Some(slot) if canvas.width() > 0.0 => {
                self.tab.camera.page_point(canvas, slot, canvas.center())
            }
            _ => {
                let (w, h) = self
                    .tab
                    .doc
                    .pages
                    .get(cur)
                    .map_or((0.0, 0.0), |p| p.size.dimensions());
                Point::new(w * 0.5, h * 0.5)
            }
        };
        self.apply_on_pages(&s.items, &targets, center, cur, "Sticker einfügen");
    }

    /// Auswahl an derselben Stelle auf die Seiten der Ablage kopieren (ohne die
    /// eigene Seite). Die Auswahl bleibt auf dem Original.
    pub(crate) fn copy_selection_to_pages(&mut self) {
        self.lasso_up();
        let Some(targets) = self.markup_targets() else {
            return;
        };
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let src = sel.page;
        let items = selection::collect_items(page, &sel.ids);
        let b = bounds_of(&items);
        let center = (b.min + b.max) * 0.5;
        let targets: Vec<usize> = targets.into_iter().filter(|&i| i != src).collect();
        if targets.is_empty() {
            self.set_status("Keine anderen Seiten angegeben", true);
            return;
        }
        let ids = sel.ids.clone();
        let Some((tx, placed)) = place_on_pages(&self.tab.doc, &items, &targets, center) else {
            return;
        };
        let n = placed.len();
        self.execute_with_selection(tx, src, ids, "Auf Seiten kopieren");
        self.set_status(
            if n == 1 {
                "Auf 1 Seite kopiert".to_owned()
            } else {
                format!("Auf {n} Seiten kopiert")
            },
            false,
        );
    }

    fn apply_on_pages(
        &mut self,
        items: &[Item],
        targets: &[usize],
        center: Point,
        cur: usize,
        what: &str,
    ) {
        let Some((tx, placed)) = place_on_pages(&self.tab.doc, items, targets, center) else {
            return;
        };
        // Auswahl auf der aktuellen Seite (falls dabei), sonst auf der ersten.
        let (sel_page, ids) = placed
            .iter()
            .find(|(p, _)| *p == cur)
            .or_else(|| placed.first())
            .map(|(p, ids)| (*p, ids.iter().copied().collect()))
            .unwrap_or_default();
        if self.settings.tool != Tool::Lasso {
            self.settings.tool = Tool::Lasso;
            self.settings_changed();
        }
        let n = placed.len();
        self.execute_with_selection(tx, sel_page, ids, what);
        self.set_status(format!("Auf {n} Seiten eingefügt"), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::document::Page;
    use ink_core::{PageSize, Stroke, StrokePoint, StrokeStyle};

    fn stroke(pts: &[(f32, f32)]) -> Item {
        let mut s = Stroke::new(StrokeStyle::default());
        for (i, &(x, y)) in pts.iter().enumerate() {
            s.push(StrokePoint::new(x, y, 1.0), i as f32);
        }
        Item::Stroke(s)
    }

    fn doc(n: usize) -> Document {
        let mut d = Document::new("T");
        d.pages = (0..n).map(|_| Page::default().into()).collect();
        d
    }

    #[test]
    fn targets_parse_like_export_range() {
        assert_eq!(parse_targets("  ", 5), Ok(None));
        assert_eq!(parse_targets("alle", 3), Ok(Some(vec![0, 1, 2])));
        assert_eq!(parse_targets("1-2, 4", 5), Ok(Some(vec![0, 1, 3])));
        assert!(parse_targets("9", 5).is_err());
    }

    #[test]
    fn items_land_at_same_place_on_every_page_in_one_step() {
        let mut d = doc(3);
        let items = vec![
            stroke(&[(10.0, 10.0), (30.0, 10.0)]),
            stroke(&[(10.0, 20.0), (30.0, 30.0)]),
        ];
        let (tx, placed) =
            place_on_pages(&d, &items, &[0, 2, 7], Point::new(100.0, 200.0)).unwrap();
        // Seite 7 gibt es nicht.
        assert_eq!(placed.len(), 2);
        assert_eq!(tx.changes.len(), 2);
        tx.apply(&mut d).unwrap();
        for i in [0, 2] {
            let b = bounds_of(&d.pages[i].visible_items().cloned().collect::<Vec<_>>());
            let c = (b.min + b.max) * 0.5;
            assert!((c.x - 100.0).abs() < 1.0 && (c.y - 200.0).abs() < 1.0);
        }
        assert_eq!(d.pages[1].item_count(), 0);
        // Neue IDs je Seite.
        assert_ne!(placed[0].1, placed[1].1);
    }

    #[test]
    fn placement_stays_on_small_pages() {
        let mut d = doc(1);
        *d.pages[0] = Page::new(
            PageSize::Custom {
                width: 100.0,
                height: 100.0,
            },
            ink_core::Background::Paper(ink_core::PaperTemplate::blank()),
        );
        let items = vec![stroke(&[(0.0, 0.0), (40.0, 40.0)])];
        let (tx, _) = place_on_pages(&d, &items, &[0], Point::new(500.0, 500.0)).unwrap();
        tx.apply(&mut d).unwrap();
        let b = bounds_of(&d.pages[0].visible_items().cloned().collect::<Vec<_>>());
        assert!(b.max.x <= 101.0 && b.max.y <= 101.0);
        assert!(place_on_pages(&d, &[], &[0], Point::ZERO).is_none());
    }
}
