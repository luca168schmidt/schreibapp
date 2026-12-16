//! Seitenoperationen als rückgängig machbare Transaktionen.

use crate::document::{Document, Page, PageSize};
use crate::history::{Change, Transaction};
use crate::id::{LayerId, PageId};
use crate::paper::{Background, PaperTemplate};

/// Neue leere Seite, die Format und Vorlage von `like` übernimmt
/// (Endlos-Seiten beginnen wieder mit Starthöhe).
#[must_use]
pub fn blank_like(like: Option<&Page>) -> Page {
    match like {
        Some(p) => {
            let size = match p.size {
                PageSize::Endless { .. } => PageSize::endless(),
                s => s,
            };
            // Neben einer PDF-Seite entsteht leeres Papier im selben Format.
            let bg = match &p.background {
                Background::Pdf { paper, .. } => Background::Paper(paper.clone()),
                b => b.clone(),
            };
            Page::new(size, bg)
        }
        None => Page::default(),
    }
}

/// Fügt eine leere Seite an Position `at` ein (Vorlage wie die Nachbarseite).
#[must_use]
pub fn insert_blank(doc: &Document, at: usize) -> Transaction {
    let at = at.min(doc.pages.len());
    let like = doc.pages.get(at.saturating_sub(1)).or(doc.pages.first());
    Transaction::new(vec![Change::InsertPage {
        at,
        page: Box::new(blank_like(like.map(|p| &**p))),
    }])
}

/// Kopie der Seite mit neuen IDs für Seite, Ebenen und Elemente.
#[must_use]
pub fn duplicate(page: &Page) -> Page {
    let mut copy = page.clone();
    copy.id = PageId::new();
    for layer in &mut copy.layers {
        layer.id = LayerId::new();
        for item in &mut layer.items {
            *item = item.with_new_id();
        }
    }
    copy
}

/// Dupliziert die Seite `index` direkt dahinter.
#[must_use]
pub fn duplicate_at(doc: &Document, index: usize) -> Option<Transaction> {
    let page = doc.pages.get(index)?;
    Some(Transaction::new(vec![Change::InsertPage {
        at: index + 1,
        page: Box::new(duplicate(page)),
    }]))
}

/// Löscht die Seite `index`. Die letzte verbleibende Seite wird nicht gelöscht.
#[must_use]
pub fn delete_at(doc: &Document, index: usize) -> Option<Transaction> {
    if doc.pages.len() <= 1 {
        return None;
    }
    let page = doc.pages.get(index)?;
    Some(Transaction::new(vec![Change::RemovePage {
        at: index,
        page: Box::new((**page).clone()),
    }]))
}

/// Sortierte, eindeutige, gültige Seitenindizes.
fn normalized(doc: &Document, indices: &[usize]) -> Vec<usize> {
    let mut v: Vec<usize> = indices
        .iter()
        .copied()
        .filter(|&i| i < doc.pages.len())
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Löscht mehrere Seiten in einem Undo-Schritt. Mindestens eine Seite bleibt
/// immer übrig; wären alle betroffen, passiert nichts (`None`).
#[must_use]
pub fn delete_many(doc: &Document, indices: &[usize]) -> Option<Transaction> {
    let idx = normalized(doc, indices);
    if idx.is_empty() || idx.len() >= doc.pages.len() {
        return None;
    }
    // Von hinten nach vorn, damit die Indizes gültig bleiben.
    let changes = idx
        .iter()
        .rev()
        .filter_map(|&i| {
            Some(Change::RemovePage {
                at: i,
                page: Box::new((**doc.pages.get(i)?).clone()),
            })
        })
        .collect();
    Some(Transaction::new(changes))
}

/// Dupliziert mehrere Seiten in einem Undo-Schritt. Die Kopien stehen in der
/// ursprünglichen Reihenfolge direkt hinter der letzten ausgewählten Seite.
#[must_use]
pub fn duplicate_many(doc: &Document, indices: &[usize]) -> Option<Transaction> {
    let idx = normalized(doc, indices);
    let last = *idx.last()?;
    let changes = idx
        .iter()
        .enumerate()
        .filter_map(|(k, &i)| {
            Some(Change::InsertPage {
                at: last + 1 + k,
                page: Box::new(duplicate(doc.pages.get(i)?)),
            })
        })
        .collect();
    Some(Transaction::new(changes))
}

/// Setzt den Titel der Seite `index` (getrimmt). `None`, wenn unverändert.
#[must_use]
pub fn set_title(doc: &Document, index: usize, title: &str) -> Option<Transaction> {
    let p = doc.pages.get(index)?;
    let new = title.trim().to_owned();
    (new != p.title).then(|| {
        let mut changes = vec![Change::SetPageTitle {
            page: p.id,
            old: p.title.clone(),
            new: new.clone(),
        }];
        // Ohne Titel kein Lesezeichen: dessen Farbe fällt mit weg.
        if new.is_empty() && p.bookmark_color.is_some() {
            changes.push(Change::SetPageBookmarkColor {
                page: p.id,
                old: p.bookmark_color,
                new: None,
            });
        }
        Transaction::new(changes)
    })
}

/// Farben für Lesezeichen (Name, Farbe); `None` an der Seite = erste Farbe.
pub const BOOKMARK_COLORS: [(&str, crate::color::Rgba); 6] = [
    ("Blau", crate::color::Rgba::rgb(0x2F, 0x6F, 0xED)),
    ("Rot", crate::color::Rgba::rgb(0xE5, 0x39, 0x35)),
    ("Orange", crate::color::Rgba::rgb(0xF5, 0x9E, 0x0B)),
    ("Grün", crate::color::Rgba::rgb(0x2E, 0x7D, 0x32)),
    ("Violett", crate::color::Rgba::rgb(0x7C, 0x4D, 0xFF)),
    ("Grau", crate::color::Rgba::rgb(0x75, 0x75, 0x75)),
];

/// Setzt die Lesezeichenfarbe der Seite `index`. `None`, wenn unverändert.
#[must_use]
pub fn set_bookmark_color(
    doc: &Document,
    index: usize,
    color: Option<crate::color::Rgba>,
) -> Option<Transaction> {
    let p = doc.pages.get(index)?;
    (p.bookmark_color != color).then(|| {
        Transaction::new(vec![Change::SetPageBookmarkColor {
            page: p.id,
            old: p.bookmark_color,
            new: color,
        }])
    })
}

/// Eintrag im Inhaltsverzeichnis (ein benanntes Lesezeichen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TocEntry<'a> {
    pub page: usize,
    pub title: &'a str,
    /// Farbe des Lesezeichens (Standard: erste der [`BOOKMARK_COLORS`]).
    pub color: crate::color::Rgba,
}

/// Inhaltsverzeichnis mit Farben, in Seitenreihenfolge.
#[must_use]
pub fn bookmarks(doc: &Document) -> Vec<TocEntry<'_>> {
    doc.pages
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.title.is_empty())
        .map(|(i, p)| TocEntry {
            page: i,
            title: p.title.as_str(),
            color: p.bookmark_color.unwrap_or(BOOKMARK_COLORS[0].1),
        })
        .collect()
}

/// Inhaltsverzeichnis: (Seitenindex, Titel) aller Seiten mit Titel.
#[must_use]
pub fn table_of_contents(doc: &Document) -> Vec<(usize, &str)> {
    doc.pages
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.title.is_empty())
        .map(|(i, p)| (i, p.title.as_str()))
        .collect()
}

/// Seiten (mit ihren Bildern und PDF-Hintergründen) zum Einfügen in ein
/// anderes Dokument kopieren.
#[derive(Debug, Clone, Default)]
pub struct PageClipboard {
    pub pages: Vec<Page>,
    pub assets: Vec<crate::asset::Asset>,
}

impl PageClipboard {
    /// Kopiert die Seiten `indices` aus `doc`.
    #[must_use]
    pub fn copy(doc: &Document, indices: &[usize]) -> Self {
        let pages: Vec<Page> = normalized(doc, indices)
            .into_iter()
            .filter_map(|i| doc.pages.get(i).map(|p| (**p).clone()))
            .collect();
        let mut ids = std::collections::HashSet::new();
        for p in &pages {
            if let Some((id, _)) = p.background.pdf() {
                ids.insert(id.clone());
            }
            for l in &p.layers {
                for it in &l.items {
                    if let crate::document::Item::Image(img) = it {
                        ids.insert(img.asset.clone());
                    }
                }
            }
        }
        let assets = doc
            .assets
            .values()
            .filter(|a| ids.contains(&a.id))
            .cloned()
            .collect();
        Self { pages, assets }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// Fügt Kopien (mit neuen IDs) ab Position `at` ein. Die benötigten
    /// Assets werden sofort ins Dokument übernommen (unbenutzte Assets werden
    /// beim Speichern ohnehin weggelassen).
    #[must_use]
    pub fn paste(&self, doc: &mut Document, at: usize) -> Option<Transaction> {
        if self.pages.is_empty() {
            return None;
        }
        for a in &self.assets {
            doc.add_asset(a.clone());
        }
        let at = at.min(doc.pages.len());
        let changes = self
            .pages
            .iter()
            .enumerate()
            .map(|(k, p)| Change::InsertPage {
                at: at + k,
                page: Box::new(duplicate(p)),
            })
            .collect();
        Some(Transaction::new(changes))
    }
}

/// Verschiebt die Seite `from` an Position `to`.
#[must_use]
pub fn move_to(doc: &Document, from: usize, to: usize) -> Option<Transaction> {
    let n = doc.pages.len();
    (from < n && to < n && from != to)
        .then(|| Transaction::new(vec![Change::MovePage { from, to }]))
}

/// Setzt den Hintergrund der angegebenen Seiten (nur wo er sich ändert).
#[must_use]
pub fn set_background(doc: &Document, pages: &[usize], bg: &Background) -> Transaction {
    Transaction::new(
        pages
            .iter()
            .filter_map(|&i| doc.pages.get(i))
            .filter(|p| p.background != *bg)
            .map(|p| Change::SetBackground {
                page: p.id,
                old: p.background.clone(),
                new: bg.clone(),
            })
            .collect(),
    )
}

/// Setzt die Papiervorlage der Seiten. PDF-Seiten behalten ihr PDF; die
/// Vorlage liegt dort als Muster darüber.
#[must_use]
pub fn set_template(doc: &Document, pages: &[usize], t: &PaperTemplate) -> Transaction {
    Transaction::new(
        pages
            .iter()
            .filter_map(|&i| doc.pages.get(i))
            .filter(|p| p.background.template() != t)
            .map(|p| Change::SetBackground {
                page: p.id,
                old: p.background.clone(),
                new: p.background.with_template(t.clone()),
            })
            .collect(),
    )
}

/// Live-Vorschau einer Hintergrundänderung (z. B. Ziehen im Farbwähler):
/// Das Dokument ändert sich sofort, der Undo-Eintrag entsteht erst bei
/// [`BackgroundPreview::finish`] – ein Schritt für die ganze Änderung.
#[derive(Debug, Default)]
pub struct BackgroundPreview {
    originals: Vec<(PageId, Background)>,
}

impl BackgroundPreview {
    /// Setzt die Vorlage der Seiten sofort und merkt sich beim ersten Mal das Original.
    pub fn set(&mut self, doc: &mut Document, pages: &[usize], t: &PaperTemplate) {
        for &i in pages {
            let Some(p) = doc.pages.get_mut(i) else {
                continue;
            };
            if !self.originals.iter().any(|(id, _)| *id == p.id) {
                self.originals.push((p.id, p.background.clone()));
            }
            p.background = p.background.with_template(t.clone());
        }
    }

    #[must_use]
    pub fn is_active(&self) -> bool {
        !self.originals.is_empty()
    }

    /// Beendet die Vorschau. Die Transaktion ist bereits angewendet und gehört
    /// mit `History::record_applied` auf den Undo-Stapel.
    #[must_use]
    pub fn finish(&mut self, doc: &Document) -> Transaction {
        Transaction::new(
            std::mem::take(&mut self.originals)
                .into_iter()
                .filter_map(|(id, old)| {
                    let page = doc.pages.iter().find(|p| p.id == id)?;
                    (page.background != old).then(|| Change::SetBackground {
                        page: id,
                        old,
                        new: page.background.clone(),
                    })
                })
                .collect(),
        )
    }
}

/// Setzt das Format der angegebenen Seiten. Endlos-Seiten wachsen dabei
/// sofort so weit, dass vorhandener Inhalt Platz hat.
#[must_use]
pub fn set_size(doc: &Document, pages: &[usize], size: PageSize) -> Transaction {
    Transaction::new(
        pages
            .iter()
            .filter_map(|&i| doc.pages.get(i))
            // PDF-Seiten behalten das Format ihres PDFs.
            .filter(|p| p.background.pdf().is_none())
            .filter(|p| match (p.size, size) {
                // Endlos → Endlos: nur bei anderer Breite (Ausrichtung); die Länge bleibt.
                (PageSize::Endless { width: a, .. }, PageSize::Endless { width: b, .. }) => {
                    (a - b).abs() > 0.5
                }
                (old, new) => old != new,
            })
            .map(|p| {
                // Endlos → Endlos behält die bisherige Länge.
                let size = match (p.size, size) {
                    (PageSize::Endless { height, .. }, PageSize::Endless { width, .. }) => {
                        PageSize::Endless { width, height }
                    }
                    _ => size,
                };
                let new = size.grown_for(content_bottom(p)).unwrap_or(size);
                Change::SetPageSize {
                    page: p.id,
                    old: p.size,
                    new,
                }
            })
            .collect(),
    )
}

/// Markierung auf den Seiten `pages` umschalten: Haben alle sie schon, wird sie entfernt,
/// sonst bei allen gesetzt. `None`, wenn sich nichts ändert.
#[must_use]
pub fn toggle_mark(
    doc: &Document,
    pages: &[usize],
    mark: crate::document::PageMark,
) -> Option<Transaction> {
    let targets: Vec<&Page> = pages
        .iter()
        .filter_map(|&i| doc.pages.get(i).map(|p| &**p))
        .collect();
    let all = !targets.is_empty() && targets.iter().all(|p| p.marks.contains(&mark));
    let changes: Vec<Change> = targets
        .into_iter()
        .filter_map(|p| {
            let mut new = p.marks.clone();
            if all {
                new.retain(|m| *m != mark);
            } else if !new.contains(&mark) {
                new.push(mark);
                new.sort();
            }
            (new != p.marks).then(|| Change::SetPageMarks {
                page: p.id,
                old: p.marks.clone(),
                new,
            })
        })
        .collect();
    (!changes.is_empty()).then(|| Transaction::new(changes))
}

/// Unterster Inhalt der Seite (Punkt), 0 bei leerer Seite.
#[must_use]
pub fn content_bottom(page: &Page) -> f32 {
    page.layers
        .iter()
        .flat_map(|l| l.items.iter())
        .map(|i| i.bounds().max.y)
        .filter(|y| y.is_finite())
        .fold(0.0_f32, f32::max)
}

/// Höchstens so viel leerer Platz (in A4-Höhen) entsteht unter dem Inhalt durch Scrollen.
pub const MAX_EMPTY_PAGES: f32 = 10.0;

/// Lässt eine Endlos-Seite wachsen, wenn Inhalt (`content_bottom`) oder die
/// Ansicht (`view_bottom`, beides in Seitenkoordinaten) ihr unteres Viertel
/// erreicht. Das Wachsen ist kein eigener Undo-Schritt: Die Seite wird nie
/// automatisch kürzer, sodass Rückgängig keine Inhalte abschneidet.
/// Gibt `true` zurück, wenn die Seite gewachsen ist.
pub fn grow_endless(page: &mut Page, content_bottom: f32, view_bottom: Option<f32>) -> bool {
    match endless_growth(page, content_bottom, view_bottom) {
        Some(s) => {
            page.size = s;
            true
        }
        None => false,
    }
}

/// Wie [`grow_endless`], ändert aber nichts: die neue Größe, falls die Seite wachsen muss.
/// (Die App prüft das jeden Frame; schreibend zugreifen soll sie nur, wenn nötig.)
#[must_use]
pub fn endless_growth(
    page: &Page,
    content_bottom: f32,
    view_bottom: Option<f32>,
) -> Option<PageSize> {
    let PageSize::Endless { .. } = page.size else {
        return None;
    };
    let step = PageSize::A4.dimensions().1;
    let mut target = content_bottom;
    if let Some(v) = view_bottom {
        // Beim Scrollen höchstens MAX_EMPTY_PAGES leere A4-Höhen unter dem Inhalt anlegen.
        target = target.max(v.min(content_bottom + step * MAX_EMPTY_PAGES));
    }
    page.size.grown_for(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Rgba;
    use crate::document::Item;
    use crate::history::History;
    use crate::paper::{PaperKind, PaperTemplate};
    use crate::stroke::{Stroke, StrokePoint, StrokeStyle};

    fn doc3() -> Document {
        let mut d = Document::default();
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(10.0, 10.0, 0.5), 0.0);
        s.push(StrokePoint::new(20.0, 900.0, 0.5), 0.0);
        d.pages[0].active_layer_mut().items.push(Item::Stroke(s));
        d.pages[0].background = Background::Paper(PaperTemplate::of_kind(PaperKind::Lined));
        d.pages.push(Page::default().into());
        d.pages.push(Page::default().into());
        d
    }

    fn run(d: &mut Document, h: &mut History, f: impl FnOnce(&Document) -> Transaction) {
        let tx = f(d);
        h.execute(d, tx).unwrap();
    }

    #[test]
    fn insert_duplicate_move_delete_with_undo() {
        let mut d = doc3();
        let before = d.clone();
        let mut h = History::default();
        run(&mut d, &mut h, |d| insert_blank(d, 1));
        assert_eq!(d.pages.len(), 4);
        // Neue Seite übernimmt die Vorlage der Seite davor.
        assert_eq!(d.pages[1].background, d.pages[0].background);
        assert_eq!(d.pages[1].item_count(), 0);

        run(&mut d, &mut h, |d| duplicate_at(d, 0).unwrap());
        assert_eq!(d.pages[1].item_count(), 1);
        assert_ne!(d.pages[1].id, d.pages[0].id);
        assert_ne!(
            d.pages[1].layers[0].items[0].id(),
            d.pages[0].layers[0].items[0].id()
        );

        let moved = d.pages[0].id;
        run(&mut d, &mut h, |d| move_to(d, 0, 4).unwrap());
        assert_eq!(d.pages[4].id, moved);
        run(&mut d, &mut h, |d| delete_at(d, 4).unwrap());
        assert!(d.pages.iter().all(|p| p.id != moved));

        while h.can_undo() {
            h.undo(&mut d).unwrap().unwrap();
        }
        assert_eq!(d, before);
    }

    #[test]
    fn last_page_cannot_be_deleted() {
        let d = Document::default();
        assert!(delete_at(&d, 0).is_none());
        assert!(move_to(&d, 0, 0).is_none());
    }

    #[test]
    fn template_change_on_written_page_keeps_content() {
        let mut d = doc3();
        let content = d.pages[0].layers.clone();
        let mut h = History::default();
        let grid = Background::Paper(PaperTemplate::of_kind(PaperKind::Grid));
        run(&mut d, &mut h, |d| set_background(d, &[0, 1, 2], &grid));
        assert!(d.pages.iter().all(|p| p.background == grid));
        assert_eq!(d.pages[0].layers, content);
        // Unveränderte Seiten erzeugen keine Änderung.
        assert!(set_background(&d, &[0], &grid).changes.is_empty());
        h.undo(&mut d).unwrap().unwrap();
        assert_eq!(d.pages[0].background, doc3().pages[0].background);
    }

    #[test]
    fn switching_to_endless_fits_existing_content() {
        let mut d = doc3();
        let mut h = History::default();
        run(&mut d, &mut h, |d| set_size(d, &[0], PageSize::endless()));
        let (_, height) = d.pages[0].size.dimensions();
        // Inhalt reicht bis y≈900 → Seite ist mindestens zwei A4-Höhen hoch.
        assert!(height > 1600.0, "{height}");
        // Erneut „Endlos“ wählen ändert nichts.
        assert!(set_size(&d, &[0], PageSize::endless()).changes.is_empty());
        h.undo(&mut d).unwrap().unwrap();
        assert_eq!(d.pages[0].size, PageSize::A4);
    }

    #[test]
    fn endless_grows_by_writing_and_scrolling_but_not_endlessly() {
        let mut d = doc3();
        let mut h = History::default();
        run(&mut d, &mut h, |d| set_size(d, &[1], PageSize::endless()));
        let page = &mut d.pages[1];
        let a4 = PageSize::A4.dimensions().1;
        // Leere Seite, Ansicht oben: kein Wachstum.
        assert!(!grow_endless(page, 0.0, Some(300.0)));
        // Schreiben ins letzte Viertel → eine A4-Höhe mehr.
        assert!(grow_endless(page, a4 - 100.0, None));
        assert!((page.size.dimensions().1 - 2.0 * a4).abs() < 0.01);
        // Scrollen bis ans Ende → wächst weiter, aber höchstens MAX_EMPTY_PAGES leere A4-Höhen.
        for _ in 0..50 {
            let bottom = page.size.dimensions().1;
            grow_endless(page, a4 - 100.0, Some(bottom));
        }
        let hgt = page.size.dimensions().1;
        let content = a4 - 100.0;
        assert!(
            hgt <= content + (MAX_EMPTY_PAGES + 1.25) * a4 + 0.01,
            "{hgt}"
        );
        assert!(hgt >= content + MAX_EMPTY_PAGES * a4 - 0.01, "{hgt}");
        // Feste Formate wachsen nie.
        assert!(!grow_endless(&mut d.pages[0], 5000.0, Some(5000.0)));
    }

    #[test]
    fn orientation_and_custom_size_keep_content_and_undo() {
        let mut d = doc3();
        let mut h = History::default();
        let strokes_before = d.pages[0]
            .layers
            .iter()
            .map(|l| l.items.len())
            .sum::<usize>();
        let quer = PageSize::A4.oriented(true);
        assert!(quer.is_landscape());
        assert_eq!(quer.describe(), "A4 quer");
        assert_eq!(quer.oriented(false), PageSize::A4);
        run(&mut d, &mut h, |d| set_size(d, &[0], quer));
        assert_eq!(d.pages[0].size, quer);
        let custom = PageSize::from_dimensions(
            100.0 * crate::document::PT_PER_MM,
            80.0 * crate::document::PT_PER_MM,
        );
        assert_eq!(custom.describe(), "100 × 80 mm");
        run(&mut d, &mut h, |d| set_size(d, &[0], custom));
        assert_eq!(d.pages[0].size, custom);
        let strokes_after = d.pages[0]
            .layers
            .iter()
            .map(|l| l.items.len())
            .sum::<usize>();
        assert_eq!(strokes_before, strokes_after);
        h.undo(&mut d);
        h.undo(&mut d);
        assert_eq!(d.pages[0].size, PageSize::A4);
    }

    #[test]
    fn endless_orientation_keeps_length() {
        let mut d = doc3();
        let mut h = History::default();
        run(&mut d, &mut h, |d| set_size(d, &[1], PageSize::endless()));
        grow_endless(&mut d.pages[1], 0.0, Some(5000.0));
        let len = d.pages[1].size.dimensions().1;
        let quer = d.pages[1].size.oriented(true);
        run(&mut d, &mut h, |d| set_size(d, &[1], quer));
        assert!(d.pages[1].size.is_landscape());
        assert!((d.pages[1].size.dimensions().1 - len).abs() < 0.01);
        // Nochmals „Endlos“ wählen ändert nichts.
        let tx = set_size(&d, &[1], d.pages[1].size);
        assert!(tx.changes.is_empty());
    }

    #[test]
    fn color_preview_is_one_undo_step() {
        let mut d = doc3();
        let mut h = History::default();
        let original = d.pages[0].background.clone();
        let mut t = original.template().clone();
        let mut prev = BackgroundPreview::default();
        for v in [10u8, 80, 160, 200] {
            t.paper_color = crate::Rgba::rgb(v, v, v);
            prev.set(&mut d, &[0, 1], &t);
        }
        assert!(prev.is_active());
        assert_eq!(
            d.pages[0].background.template().paper_color,
            crate::Rgba::rgb(200, 200, 200)
        );
        let tx = prev.finish(&d);
        assert_eq!(tx.changes.len(), 2);
        h.record_applied(tx);
        assert!(!prev.is_active());
        h.undo(&mut d);
        assert_eq!(d.pages[0].background, original);
        assert!(!h.can_undo());
        // Ohne Änderung entsteht kein Undo-Eintrag.
        let same = d.pages[2].background.template().clone();
        prev.set(&mut d, &[2], &same);
        assert!(prev.finish(&d).changes.is_empty());
    }

    #[test]
    fn delete_and_duplicate_many_in_one_undo_step() {
        let mut d = doc3();
        let mut h = History::default();
        d.pages.push(Page::default().into());
        let ids: Vec<_> = d.pages.iter().map(|p| p.id).collect();
        // Duplizieren von 0 und 2 → Kopien hinter Seite 2, in Reihenfolge.
        run(&mut d, &mut h, |d| duplicate_many(d, &[2, 0, 2]).unwrap());
        assert_eq!(d.pages.len(), 6);
        assert_eq!(
            d.pages[3].layers[0].items.len(),
            d.pages[0].layers[0].items.len()
        );
        assert_ne!(d.pages[3].id, ids[0]);
        assert_eq!(d.pages[5].id, ids[3]);
        h.undo(&mut d);
        assert_eq!(d.pages.iter().map(|p| p.id).collect::<Vec<_>>(), ids);
        // Löschen von 1 und 3 in einem Schritt, Undo stellt Reihenfolge wieder her.
        run(&mut d, &mut h, |d| delete_many(d, &[3, 1, 99]).unwrap());
        assert_eq!(
            d.pages.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![ids[0], ids[2]]
        );
        h.undo(&mut d);
        assert_eq!(d.pages.iter().map(|p| p.id).collect::<Vec<_>>(), ids);
        // Alle Seiten löschen geht nicht.
        assert!(delete_many(&d, &[0, 1, 2, 3]).is_none());
        assert!(delete_many(&d, &[]).is_none());
    }

    #[test]
    fn template_change_keeps_pdf() {
        use crate::asset::{Asset, AssetKind};
        let mut d = doc3();
        let mut h = History::default();
        let id = d.add_asset(Asset::new(AssetKind::Pdf, "x.pdf", b"%PDF".to_vec()));
        d.pages[1].background = Background::Pdf {
            asset: id.clone(),
            page: 3,
            paper: PaperTemplate::blank(),
        };
        let grid = PaperTemplate::of_kind(PaperKind::Grid);
        run(&mut d, &mut h, |d| set_template(d, &[0, 1], &grid));
        assert_eq!(d.pages[1].background.pdf(), Some((&id, 3)));
        assert_eq!(d.pages[1].background.template(), &grid);
        assert_eq!(d.pages[0].background, Background::Paper(grid));
        assert_eq!(d.used_assets().len(), 1);
        d.pages[1].background = Background::default();
        assert!(d.used_assets().is_empty());
    }

    #[test]
    fn pdf_pages_keep_size_and_neighbours_get_paper() {
        use crate::asset::{Asset, AssetKind};
        let mut d = doc3();
        let id = d.add_asset(Asset::new(AssetKind::Pdf, "x.pdf", b"%PDF".to_vec()));
        d.pages[1].background = Background::Pdf {
            asset: id,
            page: 0,
            paper: PaperTemplate::blank(),
        };
        d.pages[1].size = PageSize::from_dimensions(500.0, 700.0);
        assert!(set_size(&d, &[1], PageSize::A5).changes.is_empty());
        let fresh = blank_like(Some(&d.pages[1]));
        assert!(fresh.background.pdf().is_none());
        assert_eq!(fresh.size, d.pages[1].size);
    }

    #[test]
    fn marks_toggle_and_undo() {
        use crate::document::PageMark;
        let mut doc = doc3();
        let mut h = History::default();
        let tx = toggle_mark(&doc, &[0, 2], PageMark::Exam).unwrap_or_else(|| panic!("Änderung"));
        h.execute(&mut doc, tx).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(doc.pages[0].marks, [PageMark::Exam]);
        assert!(doc.pages[1].marks.is_empty());
        // Teilweise markiert → alle markieren; dann alle markiert → entfernen.
        let tx = toggle_mark(&doc, &[0, 1], PageMark::Exam).unwrap_or_else(|| panic!("Änderung"));
        h.execute(&mut doc, tx).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(doc.pages[1].marks, [PageMark::Exam]);
        let tx =
            toggle_mark(&doc, &[0, 1, 2], PageMark::Exam).unwrap_or_else(|| panic!("Änderung"));
        h.execute(&mut doc, tx).unwrap_or_else(|e| panic!("{e}"));
        assert!(doc.pages.iter().all(|p| p.marks.is_empty()));
        assert!(matches!(h.undo(&mut doc), Some(Ok(_))));
        assert!(doc.pages.iter().all(|p| p.marks == [PageMark::Exam]));
    }

    #[test]
    fn page_clipboard_copies_between_documents_with_assets() {
        use crate::asset::{Asset, AssetKind};
        use crate::document::{ImageItem, Item};
        let mut a = doc3();
        let id = a.add_asset(Asset::new(AssetKind::Png, "a.png", b"\x89PNGxx".to_vec()));
        a.pages[1]
            .active_layer_mut()
            .items
            .push(Item::Image(ImageItem::new(
                id.clone(),
                [2, 2],
                crate::geom::Point::new(50.0, 50.0),
                20.0,
            )));
        let clip = PageClipboard::copy(&a, &[1, 1, 7]);
        assert_eq!(clip.pages.len(), 1);
        assert_eq!(clip.assets.len(), 1);

        let mut b = Document::default();
        if b.pages.is_empty() {
            b.pages.push(Page::default().into());
        }
        let mut h = History::default();
        let tx = clip.paste(&mut b, 99);
        assert!(tx.is_some());
        if let Some(tx) = tx {
            assert!(h.execute(&mut b, tx).is_ok());
        }
        assert_eq!(b.pages.len(), 2);
        assert_ne!(b.pages[1].id, a.pages[1].id);
        assert!(b.assets.contains_key(&id));
        assert_eq!(b.used_assets().len(), 1);
    }

    #[test]
    fn titles_build_toc_and_undo() {
        let mut d = doc3();
        let mut h = History::default();
        assert!(set_title(&d, 1, "  ").is_none());
        if let Some(tx) = set_title(&d, 1, "  Kapitel 2 ") {
            assert!(h.execute(&mut d, tx).is_ok());
        }
        assert_eq!(table_of_contents(&d), vec![(1, "Kapitel 2")]);
        assert!(matches!(h.undo(&mut d), Some(Ok(_))));
        assert!(table_of_contents(&d).is_empty());
    }

    #[test]
    fn colored_bookmarks_build_toc_and_undo() {
        let mut d = doc3();
        let mut h = History::default();
        let red = BOOKMARK_COLORS[1].1;
        for (i, t) in [(2, "Anhang"), (0, "Einleitung")] {
            if let Some(tx) = set_title(&d, i, t) {
                assert!(h.execute(&mut d, tx).is_ok());
            }
        }
        if let Some(tx) = set_bookmark_color(&d, 2, Some(red)) {
            assert!(h.execute(&mut d, tx).is_ok());
        }
        assert!(set_bookmark_color(&d, 2, Some(red)).is_none());
        assert!(set_bookmark_color(&d, 9, Some(red)).is_none());
        let toc = bookmarks(&d);
        let rows: Vec<(usize, &str, Rgba)> =
            toc.iter().map(|e| (e.page, e.title, e.color)).collect();
        // Seitenreihenfolge; ohne eigene Farbe die Standardfarbe.
        assert_eq!(
            rows,
            vec![(0, "Einleitung", BOOKMARK_COLORS[0].1), (2, "Anhang", red)]
        );
        // Farbe rückgängig.
        assert!(matches!(h.undo(&mut d), Some(Ok(_))));
        assert_eq!(d.pages[2].bookmark_color, None);
        assert!(matches!(h.redo(&mut d), Some(Ok(_))));
        assert_eq!(d.pages[2].bookmark_color, Some(red));
        // Titel löschen entfernt das Lesezeichen samt Farbe – in einem Schritt.
        if let Some(tx) = set_title(&d, 2, "") {
            assert!(h.execute(&mut d, tx).is_ok());
        }
        assert_eq!(d.pages[2].bookmark_color, None);
        assert_eq!(bookmarks(&d).len(), 1);
        assert!(matches!(h.undo(&mut d), Some(Ok(_))));
        assert_eq!(d.pages[2].title, "Anhang");
        assert_eq!(d.pages[2].bookmark_color, Some(red));
    }

    #[test]
    fn pages_without_bookmark_color_deserialize() {
        // Ältere Seiten (Journal, Zwischenablage) kennen das Feld nicht.
        let p = Page::default();
        let mut v = serde_json::to_value(&p).unwrap();
        assert!(
            v.get("bookmark_color").is_none(),
            "leer wird nicht geschrieben"
        );
        v.as_object_mut().unwrap().remove("bookmark_color");
        let back: Page = serde_json::from_value(v).unwrap();
        assert_eq!(back.bookmark_color, None);
    }
}
