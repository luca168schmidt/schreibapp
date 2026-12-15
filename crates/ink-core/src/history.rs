//! Rückgängig/Wiederholen (unbegrenzt) über umkehrbare Änderungen.
//!
//! Jede Benutzeraktion wird als [`Transaction`] aus einer oder mehreren
//! [`Change`]s ausgeführt. Eine Änderung speichert alles, was zu ihrer
//! Umkehrung nötig ist, sodass Rückgängig/Wiederholen unabhängig davon
//! funktioniert, wie die Aktion entstanden ist (Stift, Radierer, Lasso …).

use crate::document::{Document, Item};
use crate::id::{LayerId, PageId};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq)]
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
        }
    }

    fn page(&self) -> PageId {
        match self {
            Self::InsertItems { page, .. } | Self::RemoveItems { page, .. } => *page,
        }
    }

    fn apply(&self, doc: &mut Document) -> Result<(), HistoryError> {
        let (page_id, layer_id) = match self {
            Self::InsertItems { page, layer, .. } | Self::RemoveItems { page, layer, .. } => {
                (*page, *layer)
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
        }
        Ok(())
    }
}

/// Eine Benutzeraktion, die als Ganzes rückgängig gemacht wird.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Transaction {
    pub changes: Vec<Change>,
}

impl Transaction {
    #[must_use]
    pub fn new(changes: Vec<Change>) -> Self {
        Self { changes }
    }

    fn pages(&self) -> BTreeSet<PageId> {
        self.changes.iter().map(Change::page).collect()
    }

    fn apply(&self, doc: &mut Document) -> Result<(), HistoryError> {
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
#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
}

impl History {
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
        self.undo.push(tx);
        self.redo.clear();
        Ok(pages)
    }

    /// Legt eine Aktion auf den Undo-Stapel, die bereits auf das Dokument
    /// angewendet wurde (z. B. live beim Radieren). Leert den Redo-Stapel.
    pub fn record_applied(&mut self, tx: Transaction) {
        if !tx.changes.is_empty() {
            self.undo.push(tx);
            self.redo.clear();
        }
    }

    /// Macht die letzte Aktion rückgängig. `None`, wenn nichts rückgängig zu machen ist.
    pub fn undo(&mut self, doc: &mut Document) -> Option<Result<BTreeSet<PageId>, HistoryError>> {
        let tx = self.undo.pop()?;
        Some(match tx.inverse().apply(doc) {
            Ok(()) => {
                let pages = tx.pages();
                self.redo.push(tx);
                Ok(pages)
            }
            Err(e) => Err(e),
        })
    }

    /// Wiederholt die zuletzt rückgängig gemachte Aktion.
    pub fn redo(&mut self, doc: &mut Document) -> Option<Result<BTreeSet<PageId>, HistoryError>> {
        let tx = self.redo.pop()?;
        Some(match tx.apply(doc) {
            Ok(()) => {
                let pages = tx.pages();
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
}
