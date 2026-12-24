//! Rückgängig/Wiederholen (unbegrenzt) über umkehrbare Änderungen.
//!
//! Jede Benutzeraktion wird als [`Transaction`] aus einer oder mehreren
//! [`Change`]s ausgeführt. Eine Änderung speichert alles, was zu ihrer
//! Umkehrung nötig ist, sodass Rückgängig/Wiederholen unabhängig davon
//! funktioniert, wie die Aktion entstanden ist (Stift, Radierer, Lasso …).

use crate::document::{Document, Item, Page, PageSize};
use crate::id::{LayerId, PageId};
use crate::paper::Background;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Change {
    /// Fügt `items` ab Position `at` in die Ebene ein.
    InsertItems {
        page: PageId,
        layer: LayerId,
        at: usize,
        items: Vec<Item>,
    },
    /// Entfernt die (zusammenhängenden) `items` ab Position `at` aus der Ebene.
    RemoveItems {
        page: PageId,
        layer: LayerId,
        at: usize,
        items: Vec<Item>,
    },
    /// Fügt eine Seite an Position `at` ein.
    InsertPage { at: usize, page: Box<Page> },
    /// Entfernt die Seite an Position `at` (muss `page` sein).
    RemovePage { at: usize, page: Box<Page> },
    /// Verschiebt die Seite von Position `from` nach `to` (Index nach dem Verschieben).
    MovePage { from: usize, to: usize },
    /// Wechselt den Hintergrund (Papiervorlage) einer Seite.
    SetBackground {
        page: PageId,
        old: Background,
        new: Background,
    },
    /// Ersetzt das Element an Position `at` (Lasso: verschieben, drehen, umfärben …).
    ReplaceItem {
        page: PageId,
        layer: LayerId,
        at: usize,
        old: Item,
        new: Item,
    },
    /// Wechselt das Format einer Seite.
    SetPageSize {
        page: PageId,
        old: PageSize,
        new: PageSize,
    },
    /// Ändert die Lern-Markierungen einer Seite.
    SetPageMarks {
        page: PageId,
        old: Vec<crate::document::PageMark>,
        new: Vec<crate::document::PageMark>,
    },
    /// Ändert den Titel einer Seite (Inhaltsverzeichnis).
    SetPageTitle {
        page: PageId,
        old: String,
        new: String,
    },
    /// Ändert die Farbe des Lesezeichens einer Seite.
    SetPageBookmarkColor {
        page: PageId,
        old: Option<crate::color::Rgba>,
        new: Option<crate::color::Rgba>,
    },
    /// Ändert den Maßstab einer Seite (Messwerkzeug).
    SetPageScale {
        page: PageId,
        old: Option<crate::measure::MeasureScale>,
        new: Option<crate::measure::MeasureScale>,
    },
}

impl Change {
    fn inverse(&self) -> Self {
        match self.clone() {
            Self::InsertItems {
                page,
                layer,
                at,
                items,
            } => Self::RemoveItems {
                page,
                layer,
                at,
                items,
            },
            Self::RemoveItems {
                page,
                layer,
                at,
                items,
            } => Self::InsertItems {
                page,
                layer,
                at,
                items,
            },
            Self::ReplaceItem {
                page,
                layer,
                at,
                old,
                new,
            } => Self::ReplaceItem {
                page,
                layer,
                at,
                old: new,
                new: old,
            },
            Self::InsertPage { at, page } => Self::RemovePage { at, page },
            Self::RemovePage { at, page } => Self::InsertPage { at, page },
            Self::MovePage { from, to } => Self::MovePage { from: to, to: from },
            Self::SetBackground { page, old, new } => Self::SetBackground {
                page,
                old: new,
                new: old,
            },
            Self::SetPageSize { page, old, new } => Self::SetPageSize {
                page,
                old: new,
                new: old,
            },
            Self::SetPageMarks { page, old, new } => Self::SetPageMarks {
                page,
                old: new,
                new: old,
            },
            Self::SetPageTitle { page, old, new } => Self::SetPageTitle {
                page,
                old: new,
                new: old,
            },
            Self::SetPageBookmarkColor { page, old, new } => Self::SetPageBookmarkColor {
                page,
                old: new,
                new: old,
            },
            Self::SetPageScale { page, old, new } => Self::SetPageScale {
                page,
                old: new,
                new: old,
            },
        }
    }

    /// Seite, deren Inhalt (Netze) sich ändert. `None` bei reinem Umsortieren.
    fn page(&self) -> Option<PageId> {
        match self {
            Self::InsertItems { page, .. }
            | Self::RemoveItems { page, .. }
            | Self::ReplaceItem { page, .. }
            | Self::SetBackground { page, .. }
            | Self::SetPageSize { page, .. } => Some(*page),
            Self::InsertPage { page, .. } | Self::RemovePage { page, .. } => Some(page.id),
            Self::MovePage { .. }
            | Self::SetPageMarks { .. }
            | Self::SetPageTitle { .. }
            | Self::SetPageBookmarkColor { .. } => None,
            Self::SetPageScale { .. } => None,
        }
    }

    fn page_mut(doc: &mut Document, id: PageId) -> Result<&mut Page, HistoryError> {
        doc.pages
            .iter_mut()
            .find(|p| p.id == id)
            .map(|p| &mut **p)
            .ok_or(HistoryError::PageNotFound(id))
    }

    fn apply(&self, doc: &mut Document) -> Result<(), HistoryError> {
        let (page_id, layer_id) = match self {
            Self::InsertItems { page, layer, .. }
            | Self::RemoveItems { page, layer, .. }
            | Self::ReplaceItem { page, layer, .. } => (*page, *layer),
            Self::InsertPage { at, page } => {
                if *at > doc.pages.len() {
                    return Err(HistoryError::OutOfRange);
                }
                doc.pages.insert(*at, (**page).clone().into());
                return Ok(());
            }
            Self::RemovePage { at, page } => {
                if doc.pages.get(*at).map(|p| p.id) != Some(page.id) {
                    return Err(HistoryError::PageNotFound(page.id));
                }
                doc.pages.remove(*at);
                return Ok(());
            }
            Self::MovePage { from, to } => {
                if *from >= doc.pages.len() || *to >= doc.pages.len() {
                    return Err(HistoryError::OutOfRange);
                }
                let p = doc.pages.remove(*from);
                doc.pages.insert(*to, p);
                return Ok(());
            }
            Self::SetBackground { page, new, .. } => {
                Self::page_mut(doc, *page)?.background = new.clone();
                return Ok(());
            }
            Self::SetPageSize { page, new, .. } => {
                Self::page_mut(doc, *page)?.size = *new;
                return Ok(());
            }
            Self::SetPageMarks { page, new, .. } => {
                Self::page_mut(doc, *page)?.marks.clone_from(new);
                return Ok(());
            }
            Self::SetPageTitle { page, new, .. } => {
                Self::page_mut(doc, *page)?.title.clone_from(new);
                return Ok(());
            }
            Self::SetPageBookmarkColor { page, new, .. } => {
                Self::page_mut(doc, *page)?.bookmark_color = *new;
                return Ok(());
            }
            Self::SetPageScale { page, new, .. } => {
                Self::page_mut(doc, *page)?.scale.clone_from(new);
                return Ok(());
            }
        };
        let layer = doc
            .pages
            .iter_mut()
            .find(|p| p.id == page_id)
            .ok_or(HistoryError::PageNotFound(page_id))?
            .layers
            .iter_mut()
            .find(|l| l.id == layer_id)
            .ok_or(HistoryError::LayerNotFound(layer_id))?;
        match self {
            Self::InsertItems { at, items, .. } => {
                if *at > layer.items.len() {
                    return Err(HistoryError::OutOfRange);
                }
                layer.items.splice(*at..*at, items.iter().cloned());
            }
            Self::RemoveItems { at, items, .. } => {
                let end = at + items.len();
                if end > layer.items.len() {
                    return Err(HistoryError::OutOfRange);
                }
                layer.items.drain(*at..end);
            }
            Self::ReplaceItem { at, old, new, .. } => {
                let slot = layer.items.get_mut(*at).ok_or(HistoryError::OutOfRange)?;
                if slot.id() != old.id() {
                    return Err(HistoryError::OutOfRange);
                }
                *slot = new.clone();
            }
            _ => {}
        }
        Ok(())
    }
}

/// Eine Benutzeraktion, die als Ganzes rückgängig gemacht wird.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Transaction {
    pub changes: Vec<Change>,
}

impl Transaction {
    #[must_use]
    pub fn new(changes: Vec<Change>) -> Self {
        Self { changes }
    }

    fn pages(&self) -> BTreeSet<PageId> {
        self.changes.iter().filter_map(Change::page).collect()
    }

    /// Wendet die Aktion auf ein Dokument an (z. B. beim Wiederherstellen aus dem
    /// Journal). Schlägt ein Teil fehl, bleibt das Dokument unverändert.
    pub fn apply(&self, doc: &mut Document) -> Result<(), HistoryError> {
        for (i, c) in self.changes.iter().enumerate() {
            if let Err(e) = c.apply(doc) {
                // Bereits ausgeführte Teile zurückrollen, damit das Dokument konsistent bleibt.
                for done in self.changes[..i].iter().rev() {
                    let _ = done.inverse().apply(doc);
                }
                return Err(e);
            }
        }
        Ok(())
    }

    fn inverse(&self) -> Self {
        Self {
            changes: self.changes.iter().rev().map(Change::inverse).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryError {
    PageNotFound(PageId),
    LayerNotFound(LayerId),
    OutOfRange,
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PageNotFound(id) => write!(f, "Seite {id} nicht gefunden"),
            Self::LayerNotFound(id) => write!(f, "Ebene {id} nicht gefunden"),
            Self::OutOfRange => write!(f, "Elementindex außerhalb des gültigen Bereichs"),
        }
    }
}

impl std::error::Error for HistoryError {}

/// Undo-/Redo-Stapel eines Dokuments.
///
/// Zusätzlich merkt sich die Historie jede tatsächlich auf das Dokument
/// angewendete Änderung (auch Rückgängig/Wiederholen) in Reihenfolge, bis sie
/// mit [`History::take_applied`] abgeholt wird. Das Absturz-Journal schreibt
/// genau diese Folge mit: Auf den zuletzt gespeicherten Stand angewendet,
/// ergibt sie wieder das aktuelle Dokument.
#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    applied: Vec<Transaction>,
    revision: u64,
}

impl History {
    /// Zählt jeden Schritt, auch Rückgängig und Wiederholen: Gleicher Wert heißt,
    /// am Dokument ist seitdem nichts geschehen.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Führt eine Aktion aus und legt sie auf den Undo-Stapel. Leert den Redo-Stapel.
    /// Gibt die betroffenen Seiten zurück.
    pub fn execute(
        &mut self,
        doc: &mut Document,
        tx: Transaction,
    ) -> Result<BTreeSet<PageId>, HistoryError> {
        if tx.changes.is_empty() {
            return Ok(BTreeSet::new());
        }
        tx.apply(doc)?;
        let pages = tx.pages();
        self.applied.push(tx.clone());
        self.undo.push(tx);
        self.redo.clear();
        self.revision += 1;
        Ok(pages)
    }

    /// Legt eine Aktion auf den Undo-Stapel, die bereits auf das Dokument
    /// angewendet wurde (z. B. live beim Radieren). Leert den Redo-Stapel.
    pub fn record_applied(&mut self, tx: Transaction) {
        if !tx.changes.is_empty() {
            self.applied.push(tx.clone());
            self.undo.push(tx);
            self.redo.clear();
            self.revision += 1;
        }
    }

    /// Macht die letzte Aktion rückgängig. `None`, wenn nichts rückgängig zu machen ist.
    pub fn undo(&mut self, doc: &mut Document) -> Option<Result<BTreeSet<PageId>, HistoryError>> {
        let tx = self.undo.pop()?;
        self.revision += 1;
        let inverse = tx.inverse();
        Some(match inverse.apply(doc) {
            Ok(()) => {
                let pages = tx.pages();
                self.applied.push(inverse);
                self.redo.push(tx);
                Ok(pages)
            }
            Err(e) => Err(e),
        })
    }

    /// Wiederholt die zuletzt rückgängig gemachte Aktion.
    pub fn redo(&mut self, doc: &mut Document) -> Option<Result<BTreeSet<PageId>, HistoryError>> {
        let tx = self.redo.pop()?;
        self.revision += 1;
        Some(match tx.apply(doc) {
            Ok(()) => {
                let pages = tx.pages();
                self.applied.push(tx.clone());
                self.undo.push(tx);
                Ok(pages)
            }
            Err(e) => Err(e),
        })
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.applied.clear();
    }

    /// Seit dem letzten Aufruf angewendete Änderungen, in Reihenfolge.
    pub fn take_applied(&mut self) -> Vec<Transaction> {
        std::mem::take(&mut self.applied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::{Stroke, StrokePoint, StrokeStyle};

    fn stroke(x: f32) -> Item {
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(x, 0.0, 1.0), 0.0);
        Item::Stroke(s)
    }

    fn ids(doc: &Document) -> Vec<f32> {
        doc.pages[0].layers[0]
            .items
            .iter()
            .map(|i| match i {
                Item::Stroke(s) => s.points[0].x,
                Item::Image(_) | Item::Text(_) => f32::NAN,
            })
            .collect()
    }

    fn insert(doc: &Document, at: usize, x: f32) -> Transaction {
        let p = &doc.pages[0];
        Transaction::new(vec![Change::InsertItems {
            page: p.id,
            layer: p.layers[0].id,
            at,
            items: vec![stroke(x)],
        }])
    }

    #[test]
    fn undo_redo_sequence() {
        let mut doc = Document::new("t");
        let mut h = History::default();
        for x in [1.0, 2.0, 3.0] {
            let at = doc.pages[0].layers[0].items.len();
            let tx = insert(&doc, at, x);
            h.execute(&mut doc, tx).unwrap();
        }
        assert_eq!(ids(&doc), vec![1.0, 2.0, 3.0]);
        h.undo(&mut doc).unwrap().unwrap();
        h.undo(&mut doc).unwrap().unwrap();
        assert_eq!(ids(&doc), vec![1.0]);
        h.redo(&mut doc).unwrap().unwrap();
        assert_eq!(ids(&doc), vec![1.0, 2.0]);
        // Neue Aktion verwirft den Redo-Stapel.
        let tx = insert(&doc, 2, 9.0);
        h.execute(&mut doc, tx).unwrap();
        assert!(!h.can_redo());
        assert!(h.redo(&mut doc).is_none());
        assert_eq!(ids(&doc), vec![1.0, 2.0, 9.0]);
        // Alles rückgängig.
        while let Some(r) = h.undo(&mut doc) {
            r.unwrap();
        }
        assert!(ids(&doc).is_empty());
    }

    #[test]
    fn compound_transaction_replaces_item() {
        // Wie beim pixelgenauen Radieren: ein Strich wird durch zwei ersetzt.
        let mut doc = Document::new("t");
        let mut h = History::default();
        let tx = insert(&doc, 0, 1.0);
        h.execute(&mut doc, tx).unwrap();
        let (page, layer) = (doc.pages[0].id, doc.pages[0].layers[0].id);
        let old = doc.pages[0].layers[0].items.clone();
        let tx = Transaction::new(vec![
            Change::RemoveItems {
                page,
                layer,
                at: 0,
                items: old,
            },
            Change::InsertItems {
                page,
                layer,
                at: 0,
                items: vec![stroke(5.0), stroke(6.0)],
            },
        ]);
        let pages = h.execute(&mut doc, tx).unwrap();
        assert!(pages.contains(&page));
        assert_eq!(ids(&doc), vec![5.0, 6.0]);
        h.undo(&mut doc).unwrap().unwrap();
        assert_eq!(ids(&doc), vec![1.0]);
        h.redo(&mut doc).unwrap().unwrap();
        assert_eq!(ids(&doc), vec![5.0, 6.0]);
    }

    #[test]
    fn invalid_change_is_rolled_back() {
        let mut doc = Document::new("t");
        let mut h = History::default();
        let (page, layer) = (doc.pages[0].id, doc.pages[0].layers[0].id);
        let tx = Transaction::new(vec![
            Change::InsertItems {
                page,
                layer,
                at: 0,
                items: vec![stroke(1.0)],
            },
            Change::InsertItems {
                page,
                layer,
                at: 99,
                items: vec![stroke(2.0)],
            },
        ]);
        assert_eq!(h.execute(&mut doc, tx), Err(HistoryError::OutOfRange));
        assert!(ids(&doc).is_empty());
        assert!(!h.can_undo());
    }

    #[test]
    fn empty_transaction_is_ignored() {
        let mut doc = Document::new("t");
        let mut h = History::default();
        h.execute(&mut doc, Transaction::default()).unwrap();
        assert!(!h.can_undo());
    }

    #[test]
    fn page_operations_undo_redo() {
        use crate::paper::{PaperKind, PaperTemplate};
        let mut doc = Document::default();
        doc.pages.push(Page::default().into());
        let before = doc.clone();
        let extra = Page::default();
        let first = doc.pages[0].id;
        let tpl = PaperTemplate {
            kind: PaperKind::Grid,
            ..PaperTemplate::default()
        };
        let tx = Transaction::new(vec![
            Change::InsertPage {
                at: 1,
                page: Box::new(extra.clone()),
            },
            Change::MovePage { from: 0, to: 2 },
            Change::SetBackground {
                page: first,
                old: doc.pages[0].background.clone(),
                new: Background::Paper(tpl.clone()),
            },
            Change::SetPageSize {
                page: first,
                old: PageSize::A4,
                new: PageSize::A5,
            },
        ]);
        let mut h = History::default();
        h.execute(&mut doc, tx).unwrap();
        assert_eq!(doc.pages.len(), 3);
        assert_eq!(doc.pages[0].id, extra.id);
        assert_eq!(doc.pages[2].id, first);
        assert_eq!(doc.pages[2].background, Background::Paper(tpl));
        assert_eq!(doc.pages[2].size, PageSize::A5);
        let after = doc.clone();
        h.undo(&mut doc).unwrap().unwrap();
        assert_eq!(doc, before);
        h.redo(&mut doc).unwrap().unwrap();
        assert_eq!(doc, after);

        // Seite entfernen und wiederherstellen.
        let page = Box::new((*doc.pages[1]).clone());
        h.execute(
            &mut doc,
            Transaction::new(vec![Change::RemovePage { at: 1, page }]),
        )
        .unwrap();
        assert_eq!(doc.pages.len(), 2);
        h.undo(&mut doc).unwrap().unwrap();
        assert_eq!(doc, after);
    }

    #[test]
    fn removing_wrong_page_fails_and_rolls_back() {
        let mut doc = Document::default();
        let before = doc.clone();
        let tx = Transaction::new(vec![
            Change::InsertPage {
                at: 0,
                page: Box::new(Page::default()),
            },
            Change::RemovePage {
                at: 0,
                page: Box::new(Page::default()),
            },
        ]);
        assert!(History::default().execute(&mut doc, tx).is_err());
        assert_eq!(doc, before);
    }

    #[test]
    fn applied_log_replays_to_same_document() {
        let mut doc = Document::default();
        let start = doc.clone();
        let mut h = History::default();
        let tx = insert(&doc, 0, 1.0);
        h.execute(&mut doc, tx).unwrap();
        let tx = insert(&doc, 1, 2.0);
        h.execute(&mut doc, tx).unwrap();
        h.undo(&mut doc).unwrap().unwrap();
        h.redo(&mut doc).unwrap().unwrap();
        h.undo(&mut doc).unwrap().unwrap();
        // Live angewendet (wie beim Radieren), danach nur aufgezeichnet.
        let tx = insert(&doc, 0, 3.0);
        tx.apply(&mut doc).unwrap();
        h.record_applied(tx);
        let log = h.take_applied();
        assert_eq!(log.len(), 6);
        assert!(h.take_applied().is_empty());
        let mut replay = start;
        for tx in &log {
            // Über MessagePack, wie im Journal.
            let bytes = rmp_serde::to_vec_named(tx).unwrap();
            let back: Transaction = rmp_serde::from_slice(&bytes).unwrap();
            back.apply(&mut replay).unwrap();
        }
        assert_eq!(replay, doc);
        assert_eq!(ids(&doc), vec![3.0, 1.0]);
    }
}
