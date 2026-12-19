//! Schwärzen in der App: Bereich einfügen (langer Druck auf leere Fläche) oder
//! eine Auswahl abdecken. Entfernt wird beim PDF-Export (siehe `ink_core::redact`).

use super::SchreibApp;
use ink_core::document::Item;
use ink_core::history::{Change, Transaction};
use ink_core::{Point, Rect, redact};

/// Größe eines neuen Schwärzungs-Bereichs (Punkt): etwa eine Textzeile.
const NEW_SIZE: (f32, f32) = (160.0, 24.0);

const HINT: &str = "Geschwärzt – beim PDF-Export wird die Seite als Bild eingebettet, \
                    der Inhalt darunter ist dann dauerhaft entfernt";

impl SchreibApp {
    /// Schwarzen Bereich an der Druckstelle bzw. in der Mitte einfügen (ausgewählt,
    /// mit dem Lasso verschieb- und skalierbar).
    pub(crate) fn insert_redaction(&mut self, at: Option<(usize, Point)>) {
        if self.tab.is_placeholder() || self.show_library {
            return;
        }
        let r = Rect::new(Point::ZERO, Point::new(NEW_SIZE.0, NEW_SIZE.1));
        self.insert_at = at;
        self.insert_items_centered(
            &[Item::Stroke(redact::redaction(r))],
            Vec::new(),
            "Schwärzen",
        );
        self.set_status(HINT, false);
    }

    /// Deckt die Auswahl mit einem schwarzen Bereich ab (die Elemente bleiben in
    /// der Notiz, Rückgängig entfernt nur die Schwärzung).
    pub(crate) fn redact_selection(&mut self) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let items = ink_core::selection::collect_items(page, &sel.ids);
        let Some(r) = redact::cover(&items) else {
            return;
        };
        let Some(layer) = page.layers.last() else {
            return;
        };
        let tx = Transaction::new(vec![Change::InsertItems {
            page: page.id,
            layer: layer.id,
            at: layer.items.len(),
            items: vec![Item::Stroke(redact::redaction(r))],
        }]);
        self.tab.selection = None;
        self.apply(tx, "Schwärzen");
        self.set_status(HINT, false);
    }
}
